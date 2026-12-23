//! A song of a server goes to the storage as the file the server keeps. The
//! review only asks how long it is; the bytes come after the review is
//! approved, into a folder that goes away once the sync succeeds. Nothing is
//! ever written on the server.
use crate::{container, extension, Here, Sources};
use chilpa_core::{Call, FetchError, RangedRequest};
use chilpa_sync::Cancellation;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// A song that breaks off, or a reason of this computer's own.
enum Failed { Here, Song(String) }
/// Holds an offline copy in place while it is read.
pub type Lease = Arc<dyn Send + Sync>;
/// Enough of a file to tell its container.
const HEAD: usize = 4096;

/// Where a song comes from, by the id of its sync input.
pub trait Origin {
    /// The signed request for the server's own file.
    fn request(&self, id: &str) -> Result<RangedRequest, String>;
    /// The verified copy kept for offline listening, when there is one.
    fn kept(&self, id: &str, cancel: &Cancellation) -> Option<(PathBuf, Lease)>;
    fn title(&self, id: &str) -> String;
}

/// What a server says of a song before any of it is brought.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// `length` is 0 when the server does not say it.
    There { length: u64, extension: String },
    /// The server answers, and not with the song.
    Gone,
    /// The server answers that it will not, now or to me: of the song it says nothing.
    Refused,
    /// The server does not answer.
    Silent,
}

#[derive(Debug)]
pub enum Stopped {
    Cancelled,
    Folder,
    Space { required: u64, available: u64 },
    /// These did not come. The next review goes on without them.
    Songs(Vec<(String, String)>),
}

/// Asks for the first bytes of a song.
pub fn ask(request: &RangedRequest, codec: Option<&str>) -> Answer {
    let mut headers = request.headers.clone();
    headers.push(("Range".into(), format!("bytes=0-{}", HEAD - 1)));
    headers.push(("Accept-Encoding".into(), "identity".into()));
    let called = Call { method: "GET", url: &request.url, headers: &headers, body: None, timeout: Duration::from_secs(20), max_bytes: 4 * HEAD };
    let named = |head: &[u8]| {
        let hint = extension(codec);
        container(head, codec.unwrap_or(hint), Some(hint)).to_owned()
    };
    let reply = match chilpa_core::call_server(&called) {
        Ok(reply) => reply,
        // It sends the whole song whatever was asked: it is there, of a length it is not asked for again.
        Err(FetchError::TooLarge) => return Answer::There { length: 0, extension: named(&[]) },
        Err(_) => return Answer::Silent,
    };
    if reply.status >= 500 || matches!(reply.status, 401 | 403 | 429) {
        return Answer::Refused;
    }
    let kind = reply.headers.get("content-type").map_or("", |kind| kind.split(';').next().unwrap_or("").trim());
    let audio = kind.starts_with("audio/") || matches!(kind, "application/octet-stream" | "binary/octet-stream" | "application/ogg" | "video/mp4");
    if !matches!(reply.status, 200 | 206) || !audio {
        return Answer::Gone;
    }
    let length = match reply.status {
        206 => reply.headers.get("content-range").and_then(|range| range.rsplit('/').next()?.trim().parse().ok()).unwrap_or(0),
        _ => reply.body.len() as u64,
    };
    Answer::There { length, extension: named(&reply.body) }
}

/// Whether the server did not deliver this version of a song in the last day.
/// The marks are beside the folder of the songs, which a good sync removes.
pub fn refused(folder: &Path, id: &str, version: &str) -> bool { recent(&marks(folder).join(staged_name(id, version))) }
fn recent(mark: &Path) -> bool {
    std::fs::metadata(mark).and_then(|mark| mark.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age < Duration::from_secs(24 * 60 * 60))
}
fn marks(folder: &Path) -> PathBuf { folder.with_extension("refused") }
fn mark(folder: &Path, name: &str) {
    let marks = marks(folder);
    for old in std::fs::read_dir(&marks).into_iter().flatten().flatten().filter(|old| !recent(&old.path())) { let _ = std::fs::remove_file(old.path()); }
    let _ = std::fs::create_dir_all(&marks).and_then(|()| std::fs::write(marks.join(name), b""));
}
fn staged_name(id: &str, version: &str) -> String { format!("{:x}", Sha256::digest(format!("{id}\n{version}"))) }

/// Removes the folder of a sync that ended well.
pub fn clear(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder);
}
/// Removes all a profile left here.
pub fn forget(folder: &Path) {
    clear(folder);
    let _ = std::fs::remove_dir_all(marks(folder));
}

impl Sources {
    /// Puts every song `ids` names within reach: the offline copy when there
    /// is one, else its bytes in `folder`. What an interrupted sync left there
    /// whole is not asked for again; what this one does not want is removed.
    /// `free` is how much the disk of `folder` has, `report` hears how many
    /// songs are here, which one is coming and how much of it.
    pub fn bring(&self, ids: &[&str], origin: &dyn Origin, folder: &Path, free: impl Fn(&Path) -> Option<u64>,
        cancel: &Cancellation, report: &mut dyn FnMut(usize, usize, &str, u64)) -> Result<(), Stopped> {
        let stopped = || cancel.check().is_err();
        let mut missing = Vec::new();
        let mut wanted = Vec::new();
        for (index, id) in ids.iter().enumerate() {
            if stopped() { return Err(Stopped::Cancelled); }
            report(index, ids.len(), &origin.title(id), 0);
            if let Some((path, lease)) = origin.kept(id, cancel) {
                if self.place(id, path, Some(lease)) { continue; }
            }
            let name = self.staged_name(id);
            let path = folder.join(&name);
            wanted.push(name);
            // The server says another length now: what a past sync left is not that song.
            let said = self.songs().get(*id).map_or(0, |song| song.length);
            let same = std::fs::metadata(&path).is_ok_and(|file| said == 0 || file.len() == said);
            if !same || !self.place(id, path.clone(), None) { missing.push((*id, path)); }
        }
        if stopped() { return Err(Stopped::Cancelled); }
        prune(folder, &wanted);
        if missing.is_empty() { return Ok(()); }
        std::fs::create_dir_all(folder).map_err(|_| Stopped::Folder)?;
        let required = missing.iter().map(|(id, _)| self.songs().get(*id).map_or(0, |song| song.length)).fold(0u64, u64::saturating_add);
        if let Some(available) = free(folder).filter(|free| *free < required) {
            return Err(Stopped::Space { required, available });
        }
        // Every song gets its turn, and those that failed another one at the end: one that does
        // not come says little of the rest, and a cut in the network passes.
        let mut done = ids.len() - missing.len();
        let mut lost = Vec::new();
        for last in [false, true] {
            for (id, path) in std::mem::take(&mut missing) {
                if stopped() { return Err(Stopped::Cancelled); }
                let title = origin.title(id);
                let limit = free(folder).unwrap_or(u64::MAX);
                let heard = std::cell::RefCell::new(&mut *report);
                let result = fetch(id, origin, &path, limit, cancel, &|bytes| (heard.borrow_mut())(done, ids.len(), &title, bytes));
                if stopped() { return Err(Stopped::Cancelled); }
                let why = match result {
                    Ok(()) if self.place(id, path.clone(), None) => { done += 1; continue; }
                    Ok(()) | Err(Failed::Here) => return Err(Stopped::Folder),
                    Err(Failed::Song(why)) => why,
                };
                match origin.request(id).map(|request| ask(&request, None)) {
                    Ok(Answer::There { length, .. }) if length > limit => return Err(Stopped::Space { required: length, available: limit }),
                    // Nothing more would come from it, and that is not the fault of this song.
                    Ok(Answer::Silent | Answer::Refused) | Err(_) => return Err(Stopped::Songs(vec![(title, why)])),
                    Ok(_) if last => { mark(folder, &self.staged_name(id)); lost.push((title, why)); }
                    Ok(_) => missing.push((id, path)),
                }
            }
        }
        if !lost.is_empty() { return Err(Stopped::Songs(lost)); }
        report(ids.len(), ids.len(), "", 0);
        Ok(())
    }

    fn staged_name(&self, id: &str) -> String {
        let version = self.songs().get(id).map(|song| song.version.clone()).unwrap_or_default();
        staged_name(id, &version)
    }

    /// Whether the file at `path` is there to be copied.
    fn place(&self, id: &str, path: PathBuf, lease: Option<Lease>) -> bool {
        let Some(length) = std::fs::metadata(&path).ok().filter(|file| file.is_file() && file.len() > 0).map(|file| file.len()) else { return false };
        self.songs().get_mut(id).map(|song| song.here = Some(Here { path, length, _lease: lease })).is_some()
    }
}

/// The name without `.part` is given only to a whole song.
fn fetch(id: &str, origin: &dyn Origin, path: &Path, limit: u64, cancel: &Cancellation, progress: &dyn Fn(u64)) -> Result<(), Failed> {
    let request = origin.request(id).map_err(Failed::Song)?;
    let part = path.with_extension("part");
    let result = (|| {
        let mut output = Kept { file: std::fs::File::create(&part).map_err(|_| Failed::Here)?, failed: false };
        let received = chilpa_core::download::server::download(&request, &mut output, limit, || cancel.check().is_err(), progress);
        if output.failed { return Err(Failed::Here); }
        received.map_err(Failed::Song)?;
        output.file.sync_all().map_err(|_| Failed::Here)?;
        drop(output);
        std::fs::rename(&part, path).map_err(|_| Failed::Here)
    })();
    if result.is_err() { let _ = std::fs::remove_file(&part); }
    result
}
/// Tells a disk that does not take the bytes from a server that does not send them.
struct Kept { file: std::fs::File, failed: bool }
impl std::io::Write for Kept {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> { self.file.write(bytes).inspect_err(|error| self.failed |= error.kind() != std::io::ErrorKind::Interrupted) }
    fn flush(&mut self) -> std::io::Result<()> { self.file.flush().inspect_err(|_| self.failed = true) }
}

fn prune(folder: &Path, wanted: &[String]) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if !entry.file_name().to_str().is_some_and(|name| wanted.iter().any(|kept| kept == name)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
