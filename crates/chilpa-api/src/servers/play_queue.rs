//! The queue a server keeps, by the listener's hand and never by itself:
//! "Save the queue to this server" keeps there the queue's tracks that are
//! the server's, in the order they play, with the one playing and where;
//! "Play the queue saved on this server" takes in the one it keeps, the
//! tracks the library has of it, and plays it from where it was left.
//!
//! The server is asked on a thread of its own, one request at a time; how it
//! went is said once, as the servers' notice.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

use chilpa_servers::{Credential, Server};

use super::net;

pub(crate) enum Done {
    Kept(usize),
    Taken { entries: Vec<String>, current: usize, position_ms: u64 },
    Nothing,
    Failed(String),
}

pub(crate) struct Job {
    label: String,
    done: Receiver<Done>,
}

/// The queue entries of a kept queue that the library has, the place of
/// the one playing among them and where in it. `has` says whether the
/// library has an entry.
pub(crate) fn taken(stored: &chilpa_library::StoredServer, kept: chilpa_servers::play_queue::Kept, has: impl Fn(&str) -> bool) -> Done {
    let mut entries = Vec::new();
    let mut current = None;
    for id in &kept.ids {
        let entry = net::entry(stored, id);
        if !has(&entry) {
            continue;
        }
        if kept.current.as_deref() == Some(id.as_str()) && current.is_none() {
            current = Some(entries.len());
        }
        entries.push(entry);
    }
    if entries.is_empty() {
        return Done::Nothing;
    }
    let position_ms = if current.is_some() { kept.position_ms } else { 0 };
    Done::Taken { entries, current: current.unwrap_or(0), position_ms }
}

impl crate::Chilpa {
    /// A server row's entries for its kept queue, on a kind that keeps one.
    pub(crate) fn server_queue_row(&mut self, provider: &str, values: &mut Vec<String>, options: &mut Vec<String>) {
        if !chilpa_servers::Kind::from_provider(provider).is_some_and(chilpa_servers::play_queue::offered) {
            return;
        }
        values.push("queue_save".into());
        options.push(chilpa_i18n::t("Save the queue to this server"));
        values.push("queue_load".into());
        options.push(chilpa_i18n::t("Play the queue saved on this server"));
    }

    /// The server, as a request is built for it, when it is enabled and keeps
    /// a queue; otherwise why not, as the notice says it.
    fn queue_server(&mut self, source: i64) -> Result<(chilpa_library::StoredServer, Server, Credential), String> {
        let stored = self.library().and_then(|lib| lib.server(source).ok().flatten()).filter(|s| s.enabled).ok_or_else(|| chilpa_i18n::t("that server is disabled"))?;
        if chilpa_core::network::current().offline {
            return Err(chilpa_i18n::t("Chilpa is in offline mode."));
        }
        let unopened = || chilpa_i18n::t_args("{} could not be asked: its sign-in could not be opened.", &[&stored.label]);
        let keys = self.servers.keys.clone().ok_or_else(unopened)?;
        match (net::server(&stored), net::key(&keys, &stored)) {
            (Some(server), Some(key)) if chilpa_servers::play_queue::offered(server.kind) => Ok((stored, server, key)),
            _ => Err(unopened()),
        }
    }

    fn say_queue(&mut self, text: String) {
        self.servers.notice.0 += 1;
        self.servers.notice.1 = text;
    }

    /// Keeps on the server the queue's tracks that are its own.
    pub fn save_queue_to_server(&mut self, source: i64) {
        if self.servers.queue_job.is_some() {
            return;
        }
        let (stored, server, key) = match self.queue_server(source) {
            Ok(found) => found,
            Err(why) => return self.say_queue(why),
        };
        let mut ids = Vec::new();
        let mut current = None;
        for at in self.full_queue_order() {
            if self.removed.get(at).copied().unwrap_or(false) {
                continue;
            }
            let Some(entry) = self.queue.get(at).and_then(|path| chilpa_models::RemoteEntry::parse(path)) else { continue };
            if entry.source.instance != stored.instance {
                continue;
            }
            if at == self.now.index && (self.now.playing || self.now.paused) && current.is_none() {
                current = Some(entry.external_id.clone());
            }
            ids.push(entry.external_id);
        }
        if ids.is_empty() {
            return self.say_queue(chilpa_i18n::t_args("The queue has no track of {}.", &[&stored.label]));
        }
        let position_ms = (self.now.seconds.max(0.0) * 1000.0) as u64;
        let (said, done) = channel();
        let spawned = std::thread::Builder::new().name("chilpa-server-queue".into()).spawn(move || {
            let result = chilpa_servers::play_queue::keep(&net::Network, &server, &key, &ids, current.as_deref(), position_ms);
            let _ = said.send(match result {
                Ok(()) => Done::Kept(ids.len().min(chilpa_servers::play_queue::MOST)),
                Err(failure) => Done::Failed(failure.to_string()),
            });
        });
        if spawned.is_ok() {
            self.servers.queue_job = Some(Job { label: stored.label, done });
        }
    }

    /// Takes in the queue the server keeps and plays it from where it was.
    pub fn play_queue_from_server(&mut self, source: i64) {
        if self.servers.queue_job.is_some() {
            return;
        }
        let (stored, server, key) = match self.queue_server(source) {
            Ok(found) => found,
            Err(why) => return self.say_queue(why),
        };
        let (said, done) = channel();
        let label = stored.label.clone();
        let spawned = std::thread::Builder::new().name("chilpa-server-queue".into()).spawn(move || {
            let result = match chilpa_servers::play_queue::kept(&net::Network, &server, &key) {
                Ok(Some(kept)) => match chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path()) {
                    Ok(lib) => taken(&stored, kept, |entry| lib.track_by_entry(entry).ok().flatten().is_some()),
                    Err(error) => Done::Failed(error.to_string()),
                },
                Ok(None) => Done::Nothing,
                Err(failure) => Done::Failed(failure.to_string()),
            };
            let _ = said.send(result);
        });
        if spawned.is_ok() {
            self.servers.queue_job = Some(Job { label, done });
        }
    }

    /// What `poll_servers` does for a kept queue: says how it went, and
    /// plays one taken in.
    pub(crate) fn poll_server_queue(&mut self) {
        let Some(job) = &self.servers.queue_job else { return };
        let done = match job.done.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Done::Failed(chilpa_i18n::t("the server could not be reached")),
        };
        let label = job.label.clone();
        self.servers.queue_job = None;
        let text = match done {
            Done::Kept(count) => chilpa_i18n::tf(
                "Saved {} track of the queue to {}.",
                "Saved {} tracks of the queue to {}.",
                count as i64,
                &[&count.to_string(), &label],
            ),
            Done::Taken { entries, current, position_ms } => {
                // What cannot play now stays out, as when a list is played;
                // the one playing keeps where it was only if it is there.
                let chosen = entries[current].clone();
                let kept = self.playable(&entries);
                let Some(start) = kept.iter().position(|entry| *entry == chosen).or((!kept.is_empty()).then_some(0)) else {
                    return self.say_queue(chilpa_i18n::t_args("{} keeps no queue of yours with tracks of your library.", &[&label]));
                };
                let at = (kept[start] == chosen && position_ms > 0).then(|| Duration::from_millis(position_ms));
                let (device, _) = self.chosen_output();
                // The queue comes from the server, not from the page open.
                let origin = self.browse_origin.take();
                let first = self.replace_queue_from(kept, Some(start));
                self.browse_origin = origin;
                let Some(first) = first else { return };
                let count = self.queue.len();
                self.spawn_from(first, &device, false, at, crate::Relaunch::Track);
                chilpa_i18n::tf("Playing {} track of the queue kept on {}.", "Playing {} tracks of the queue kept on {}.", count as i64, &[&count.to_string(), &label])
            }
            Done::Nothing => chilpa_i18n::t_args("{} keeps no queue of yours with tracks of your library.", &[&label]),
            Done::Failed(why) => chilpa_i18n::t_args("{} could not be asked: {}", &[&label, &why]),
        };
        self.say_queue(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored() -> chilpa_library::StoredServer {
        chilpa_library::StoredServer {
            source_id: 7, provider: "subsonic".into(), instance: "0123456789abcdef".into(), label: "Home".into(), reachable: true, enabled: true,
            address: "https://home.example.org".into(), account: "lab".into(), identity: String::new(), product: String::new(), libraries: "[]".into(),
            details: "{}".into(), offline_folder: String::new(), added_at: 0, session_revision: 0, synced_at: None, tracks: 0, albums: 0,
        }
    }

    fn kept(ids: &[&str], current: Option<&str>) -> chilpa_servers::play_queue::Kept {
        chilpa_servers::play_queue::Kept { ids: ids.iter().map(|id| id.to_string()).collect(), current: current.map(str::to_string), position_ms: 61_500, by: String::new() }
    }

    #[test]
    fn a_kept_queue_comes_in_as_the_library_has_it_from_the_one_playing() {
        let has = |entry: &str| !entry.ends_with("/gone");
        let Done::Taken { entries, current, position_ms } = taken(&stored(), kept(&["s1", "gone", "s3"], Some("s3")), has) else { panic!("a queue") };
        assert_eq!(entries, ["remote:subsonic/0123456789abcdef/s1", "remote:subsonic/0123456789abcdef/s3"], "what the library has, in order");
        assert_eq!((current, position_ms), (1, 61_500), "from the one playing, where it was");
        let Done::Taken { current, position_ms, .. } = taken(&stored(), kept(&["s1", "s3"], Some("gone")), has) else { panic!("a queue") };
        assert_eq!((current, position_ms), (0, 0), "the one playing is not in the library: from the start");
        assert!(matches!(taken(&stored(), kept(&["gone"], None), has), Done::Nothing), "nothing the library has is nothing");
    }
}
