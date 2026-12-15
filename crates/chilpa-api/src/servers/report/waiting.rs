//! The plays a server could not count yet: heard with Chilpa offline, from
//! an offline copy away from home, or while the server did not answer. They
//! wait on disk and go when the server answers again, with the time they
//! started, so a count is never lost to a trip or a restart.
//!
//! A server that answered and refused a count will refuse it again: that
//! count is let go. One that was removed or turned off takes nothing.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use chilpa_servers::{Credential, Failure, Net, Server};
use serde::{Deserialize, Serialize};

/// The most counts that wait. Past it the oldest is let go: about sixty
/// hours of music.
pub(super) const MOST: usize = 1_000;
/// How often the waiting counts are tried while nothing else is sent.
pub(super) const RETRY: Duration = Duration::from_secs(10 * 60);
/// The most sent at a time, so what plays now is not told late behind a
/// trip's worth of counts; the rest go at the next try.
const ROUND: usize = 100;
/// Where they wait, under the servers' data folder.
const FILE: &str = "counts-waiting.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Count {
    pub entry: String,
    pub started_ms: i64,
}

/// The counts that wait, as they are on disk.
pub(super) struct Waiting {
    path: PathBuf,
    counts: Vec<Count>,
}

impl Waiting {
    pub(super) fn open() -> Self {
        Self::at(chilpa_dirs::data().join("servers").join(FILE))
    }

    /// A file that cannot be read is nothing waiting.
    pub(super) fn at(path: PathBuf) -> Self {
        let counts = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Vec<Count>>(&bytes).ok()).unwrap_or_default();
        Self { path, counts }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }

    /// Whether a count of this server waits.
    pub(super) fn holds_server(&self, instance: &str) -> bool {
        self.counts.iter().any(|count| instance_of(&count.entry).as_deref() == Some(instance))
    }

    /// Keeps a count to send later, once.
    pub(super) fn keep(&mut self, count: Count) {
        if self.counts.contains(&count) {
            return;
        }
        self.counts.push(count);
        let over = self.counts.len().saturating_sub(MOST);
        self.counts.drain(..over);
        self.save();
    }

    /// Sends the waiting counts of `only` that server, or of every one, up to
    /// `ROUND` of them. A server that does not answer keeps the rest of its
    /// counts for later without being asked again this time. `find` is the server a count's
    /// entry is on, its key and the track's id there; `None` when it was
    /// removed or turned off.
    pub(super) fn send(&mut self, net: &dyn Net, only: Option<&str>, find: impl Fn(&str) -> Option<(String, Server, Credential, String)>) {
        if self.counts.is_empty() {
            return;
        }
        let mut down = BTreeSet::new();
        let mut kept = Vec::new();
        let mut tried = 0;
        for count in std::mem::take(&mut self.counts) {
            let instance = instance_of(&count.entry).unwrap_or_default();
            if tried == ROUND || only.is_some_and(|only| only != instance) || down.contains(&instance) {
                kept.push(count);
                continue;
            }
            tried += 1;
            let Some((_, server, key, id)) = find(&count.entry) else { continue };
            match chilpa_servers::report::count(net, &server, &key, &id, count.started_ms) {
                Ok(()) => {}
                Err(Failure::Unreachable(_) | Failure::Busy(_)) => {
                    down.insert(instance);
                    kept.push(count);
                }
                Err(error) => chilpa_core::trace_playback("servers", "count_refused", format_args!("error={error:?}")),
            }
        }
        self.counts = kept;
        self.save();
    }

    /// Written whole through a file beside it, so a cut leaves the old list
    /// or the new one; nothing waiting is no file.
    fn save(&self) {
        if self.counts.is_empty() {
            let _ = std::fs::remove_file(&self.path);
            return;
        }
        let Some(folder) = self.path.parent() else { return };
        let Ok(bytes) = serde_json::to_vec(&self.counts) else { return };
        let next = self.path.with_extension("json.next");
        let written = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&next, bytes)).and_then(|()| std::fs::rename(&next, &self.path));
        if let Err(error) = written {
            chilpa_core::trace_playback("servers", "counts_not_kept", format_args!("error={error}"));
        }
    }
}

/// The server a queue entry is on.
fn instance_of(entry: &str) -> Option<String> {
    chilpa_models::RemoteEntry::parse(entry).map(|remote| remote.source.instance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_servers::{Client, Reply, Request};
    use std::sync::Mutex;

    /// Answers as it was loaded, in order; an empty answer is that nothing
    /// came back.
    struct Answers {
        replies: Mutex<Vec<Option<&'static str>>>,
        asked: Mutex<Vec<String>>,
    }

    impl Answers {
        fn new(replies: &[Option<&'static str>]) -> Self {
            Self { replies: Mutex::new(replies.to_vec()), asked: Mutex::new(Vec::new()) }
        }
    }

    impl Net for Answers {
        fn send(&self, request: &Request) -> Result<Reply, String> {
            self.asked.lock().unwrap().push(request.url.clone());
            let mut replies = self.replies.lock().unwrap();
            let reply = (!replies.is_empty()).then(|| replies.remove(0)).flatten();
            reply.map(|body| Reply { status: 200, headers: Default::default(), body: body.as_bytes().to_vec() }).ok_or_else(|| "the server could not be reached".to_string())
        }
    }

    const OK: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;
    const REFUSED: &str = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":70,"message":"no such song"}}}"#;

    fn entry(instance: &str, id: &str) -> String {
        chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("subsonic", instance), id).to_entry()
    }

    fn count(instance: &str, id: &str, started_ms: i64) -> Count {
        Count { entry: entry(instance, id), started_ms }
    }

    fn find(entry: &str) -> Option<(String, Server, Credential, String)> {
        let remote = chilpa_models::RemoteEntry::parse(entry)?;
        if remote.source.instance == "gone" {
            return None;
        }
        let client = Client { version: "0.1.6".into(), platform: "Linux".into(), device: "desk".into(), id: "4f1c9a0b2d3e4f50".into() };
        let server = chilpa_servers::subsonic::server(&format!("https://{}.example.org", remote.source.instance), client, Vec::new(), Vec::new());
        Some((remote.source.instance, server, Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false }, remote.external_id))
    }

    #[test]
    fn counts_wait_on_disk_once_each_and_the_oldest_go_past_the_most() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("servers").join(FILE);
        let mut waiting = Waiting::at(path.clone());
        assert!(waiting.is_empty() && !path.exists());
        waiting.keep(count("home", "s1", 1_000));
        waiting.keep(count("home", "s1", 1_000));
        waiting.keep(count("home", "s1", 2_000));
        let again = Waiting::at(path.clone());
        assert_eq!(again.counts, [count("home", "s1", 1_000), count("home", "s1", 2_000)], "the same play once, a second play apart");
        assert!(again.holds_server("home") && !again.holds_server("work"));

        let mut full = Waiting::at(folder.path().join("full.json"));
        for at in 0..(MOST as i64 + 3) {
            full.keep(count("home", "s1", at));
        }
        assert_eq!(full.counts.len(), MOST);
        assert_eq!(full.counts[0].started_ms, 3, "the oldest went");

        std::fs::write(&path, b"not a list").unwrap();
        assert!(Waiting::at(path).is_empty(), "a file that cannot be read is nothing waiting");
    }

    #[test]
    fn a_server_that_answers_takes_its_counts_with_their_time_and_one_that_does_not_keeps_them() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let mut waiting = Waiting::at(path.clone());
        for one in [count("home", "s1", 1_000), count("away", "a1", 2_000), count("home", "s2", 3_000), count("away", "a2", 4_000), count("gone", "g1", 5_000), count("home", "s3", 6_000)] {
            waiting.keep(one);
        }
        // home takes s1, refuses s2 for good and takes s3; away answers nothing.
        let net = Answers::new(&[Some(OK), None, Some(REFUSED), Some(OK)]);
        waiting.send(&net, None, find);
        assert_eq!(waiting.counts, [count("away", "a1", 2_000), count("away", "a2", 4_000)], "away keeps both and is asked once");
        let asked = net.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 4, "{asked:?}");
        assert!(asked[0].contains("https://home.example.org/rest/scrobble.view?") && asked[0].contains("&id=s1&submission=true&time=1000"), "{}", asked[0]);

        let net = Answers::new(&[Some(OK), Some(OK)]);
        waiting.send(&net, Some("home"), find);
        assert!(net.asked.lock().unwrap().is_empty(), "only that server's counts");
        waiting.send(&net, Some("away"), find);
        assert!(waiting.is_empty() && !path.exists(), "nothing waiting is no file");

        for at in 0..(ROUND as i64 + 2) {
            waiting.keep(count("home", "s1", at));
        }
        let net = Answers::new(&[Some(OK); ROUND + 2]);
        waiting.send(&net, None, find);
        assert_eq!(net.asked.lock().unwrap().len(), ROUND, "a round at a time");
        assert_eq!(waiting.counts, [count("home", "s1", ROUND as i64), count("home", "s1", ROUND as i64 + 1)], "the newest wait for the next");
    }
}
