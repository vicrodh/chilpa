//! A server's covers, fetched in runs of their own on the sync's thread
//! (`Order::Covers`): its playlists' first, so the sidebar and the playlist
//! cards show theirs before a large catalogue is done, then its records'.
//!
//! One walk asks for both. What changes between them is the store a cover
//! is kept in and the name of its file. A playlist's cover the library no
//! longer names goes with a sweep (`sweep`).

use super::super::cover_file;
use super::super::keys::Keys;
use super::super::net;
use super::covers_dir;
use chilpa_servers::{Credential, Net, Server};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Cover size asked for: the window's largest.
const COVER: u32 = 1200;

/// What one run of cover fetches may take: covers and time. The rest wait
/// behind whatever else was asked of the thread, and go on after it.
pub(crate) const COVERS_PER_RUN: usize = 200;
const COVERS_TIME: Duration = Duration::from_secs(60);

/// The start of the name a playlist's cover is kept under, in the server's
/// covers folder; a record's is its id alone.
const PLAYLIST: &str = "playlist-";

/// Playlists' covers one sweep takes out at most: the rest go at a later one.
pub(crate) const SWEPT: usize = 500;

/// Where the next run of server covers picks up: playlists first so the
/// sidebar and playlist cards show their covers before large catalogues finish
/// fetching every album, then records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoverCursor {
    Playlists(i64),
    Albums(i64),
}

impl CoverCursor {
    pub(crate) const fn start() -> Self {
        Self::Playlists(0)
    }
}

/// Whose covers a walk asks for.
#[derive(Clone, Copy)]
enum Kind {
    Playlists,
    Records,
}

/// What the server gave for a cover, worked out before the library is held:
/// an AVIF cover is decoded here. `None` is a cover it could not give now;
/// `Some(None)`, one it has not, or that is no picture.
type Given = Option<Option<(Vec<u8>, &'static str)>>;

/// How a walk over one kind of covers ended.
enum Walked {
    /// Asked to stop, or the server is gone, changed, or may not be sent its
    /// credential: nothing more is asked this run.
    Ended,
    /// Out of time after this one: the next run starts after it.
    OutOfTime(i64),
    /// Every pending one it took was asked for, `asked` of them, this one
    /// last; `full` when it took as many as it had room for.
    Through { last: i64, asked: usize, full: bool },
}

/// What a run of covers works with, once it found its server.
struct Run<'a> {
    lib: &'a chilpa_library::Library,
    net: &'a dyn Net,
    gate: &'a Mutex<()>,
    server: Server,
    key: Credential,
    dir: PathBuf,
    source: i64,
    stopped: &'a dyn Fn() -> bool,
    /// Asked with the gate held, before each write.
    gone: &'a dyn Fn() -> bool,
    began: Instant,
    /// Covers the server could not give now.
    missed: usize,
    /// The cover of one of its playlists changed.
    changed: bool,
}

/// Fetches covers of the server's playlists and records that have none yet:
/// at most `COVERS_PER_RUN` of them, for at most `COVERS_TIME`. Where the next
/// run starts, or `None` when none is left to ask for this time.
///
/// A cover the server says it does not have (404, 410), or that is not a
/// picture the window draws, is not asked for again until the server names
/// another. One it could not give now (another status, no answer) is asked
/// for again at a later sync, up to `COVER_TRIES` times. What a cover is
/// kept as goes by its bytes (`cover_file::kept`): an AVIF one as a JPEG.
///
/// The first run after a sync also asks again, once per folder, for the
/// covers kept before that, that the window cannot draw (`cover_file::heal`).
#[cfg(test)]
pub(crate) fn covers(lib: &chilpa_library::Library, net: &dyn Net, keys: &Keys, gate: &Mutex<()>, source: i64, after: i64, stopped: &dyn Fn() -> bool) -> Option<i64> {
    let start = if after == 0 { CoverCursor::start() } else { CoverCursor::Albums(after) };
    covers_from(lib, net, keys, gate, source, start, stopped, &mut false).map(|cursor| match cursor {
        CoverCursor::Playlists(last) | CoverCursor::Albums(last) => last,
    })
}

/// `covers`, from `start`. `changed` is set when the cover of one of the
/// server's playlists changed, even in a run that stops halfway. A run from
/// the start sweeps first what an earlier one left (`sweep`), and a run that
/// changed a playlist's cover sweeps the file it replaced.
#[allow(clippy::too_many_arguments)]
pub(crate) fn covers_from(
    lib: &chilpa_library::Library,
    net: &dyn Net,
    keys: &Keys,
    gate: &Mutex<()>,
    source: i64,
    start: CoverCursor,
    stopped: &dyn Fn() -> bool,
    changed: &mut bool,
) -> Option<CoverCursor> {
    let opening = gate.lock().unwrap_or_else(|error| error.into_inner());
    let stored = lib.server(source).ok().flatten().filter(|s| s.enabled)?;
    let (server, key) = (net::server(&stored)?, net::key(keys, &stored)?);
    let session = super::super::session::Scope::of(&stored);
    drop(opening);
    let gone = || stopped() || lib.server(source).ok().flatten().is_none_or(|now| !now.enabled || !session.matches(&now));
    let dir = covers_dir(&stored.instance);
    let _ = std::fs::create_dir_all(&dir);
    if start == CoverCursor::start() {
        let healed = cover_file::heal(lib, gate, &dir, stopped, &gone);
        if healed > 0 {
            eprintln!("chilpa-servers: covers of source {source}: {healed} kept in a form the window cannot draw, asked again");
        }
        swept(lib, gate, &dir, source, &gone);
    }
    let mut run = Run { lib, net, gate, server, key, dir, source, stopped, gone: &gone, began: Instant::now(), missed: 0, changed: false };
    let next = run.through(start);
    if run.missed > 0 {
        eprintln!("chilpa-servers: covers of source {source}: {} not given now, asked again at a later sync", run.missed);
    }
    if run.changed {
        *changed = true;
        swept(lib, gate, &run.dir, source, &gone);
    }
    next
}

/// Sweeps `dir` with the gate held, unless the run was told to stop or its
/// server went.
fn swept(lib: &chilpa_library::Library, gate: &Mutex<()>, dir: &Path, source: i64, gone: &dyn Fn() -> bool) {
    let _sweeping = gate.lock().unwrap_or_else(|error| error.into_inner());
    if gone() {
        return;
    }
    let swept = sweep(lib, dir);
    if swept > 0 {
        eprintln!("chilpa-servers: covers of source {source}: {swept} playlist covers no longer named, taken out");
    }
}

/// Takes out of `dir` the playlists' covers no row of the library names:
/// the server stopped naming one, the playlist went, or a newer one took its
/// place. At most `SWEPT` of them; the rest go at a later sweep. Its caller
/// holds the gate, so no run of covers is between keeping a file and naming
/// it. How many went.
pub(crate) fn sweep(lib: &chilpa_library::Library, dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let kept: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(|name| name.starts_with(PLAYLIST)))
        .map(|entry| entry.path())
        .collect();
    if kept.is_empty() {
        return 0;
    }
    // Any row may name one: a copy of the playlist's is still shown.
    let Ok(named) = lib.protected_cache_artwork(dir) else { return 0 };
    kept.iter().filter(|path| !named.contains(*path)).take(SWEPT).filter(|path| std::fs::remove_file(path).is_ok()).count()
}

/// A stable 64-bit FNV-1a tag for a server's cover id so a replaced playlist
/// cover lands at a fresh filename inside the server's cache folder.
fn cover_tag(cover: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in cover.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

impl Run<'_> {
    /// The playlists' covers from `start`, and the records' in the room left.
    fn through(&mut self, start: CoverCursor) -> Option<CoverCursor> {
        let mut room = COVERS_PER_RUN;
        let after = match start {
            CoverCursor::Playlists(after) => match self.walk(Kind::Playlists, after, room) {
                Walked::Ended => return None,
                Walked::OutOfTime(last) | Walked::Through { last, full: true, .. } => return Some(CoverCursor::Playlists(last)),
                Walked::Through { asked, .. } => {
                    room -= asked;
                    0
                }
            },
            CoverCursor::Albums(after) => after,
        };
        match self.walk(Kind::Records, after, room) {
            Walked::Ended => None,
            Walked::OutOfTime(last) => Some(CoverCursor::Albums(last)),
            Walked::Through { last, full, .. } => full.then_some(CoverCursor::Albums(last)),
        }
    }

    /// Asks for the covers of `kind` still pending after `after`, at most
    /// `room` of them, and keeps what comes.
    fn walk(&mut self, kind: Kind, after: i64, room: usize) -> Walked {
        let pending = match kind {
            Kind::Playlists => self.lib.pending_server_playlist_covers_after(self.source, after, room),
            Kind::Records => self.lib.pending_server_covers_after(self.source, after, room),
        }
        .unwrap_or_default();
        let (asked, full) = (pending.len(), pending.len() >= room);
        let mut last = after;
        for (id, cover) in pending {
            if (self.stopped)() {
                return Walked::Ended;
            }
            if self.began.elapsed() >= COVERS_TIME {
                let what = match kind {
                    Kind::Playlists => "playlist",
                    Kind::Records => "record",
                };
                eprintln!("chilpa-servers: covers of source {}: run ended after {}s at {what} {last}", self.source, COVERS_TIME.as_secs());
                return Walked::OutOfTime(last);
            }
            last = id;
            // A credential that may not go to the server's address holds back
            // every cover: none is asked, and none is marked missed.
            let Ok(request) = chilpa_servers::cover(&self.server, &self.key, &cover, COVER) else { return Walked::Ended };
            let given: Given = match self.net.send(&request) {
                Ok(reply) if reply.status == 200 => Some(cover_file::kept(reply.body)),
                Ok(reply) if matches!(reply.status, 404 | 410) => Some(None),
                Ok(_) | Err(_) => None,
            };
            let _publishing = self.gate.lock().unwrap_or_else(|error| error.into_inner());
            if (self.gone)() {
                return Walked::Ended;
            }
            match kind {
                Kind::Playlists => self.keep_playlist_cover(id, &cover, given),
                Kind::Records => self.keep_record_cover(id, given),
            }
        }
        Walked::Through { last, asked, full }
    }

    /// A record's cover, kept under its id.
    fn keep_record_cover(&mut self, album: i64, given: Given) {
        let _ = match given {
            Some(Some((bytes, ext))) => {
                let path = self.dir.join(format!("{album}.{ext}"));
                let saved = std::fs::write(&path, &bytes).is_ok().then(|| path.display().to_string());
                self.lib.set_server_cover(album, saved.as_deref())
            }
            Some(None) => self.lib.set_server_cover(album, None),
            None => {
                self.missed += 1;
                self.lib.missed_server_cover(album)
            }
        };
    }

    /// A playlist's cover, kept under its id and a tag of the cover's, while
    /// the playlist still names that cover: a new one lands at a new name,
    /// and the file it replaced goes with the sweep at the end of the run.
    fn keep_playlist_cover(&mut self, playlist: i64, cover: &str, given: Given) {
        if self.lib.server_playlist_cover(playlist).ok().flatten().as_deref() != Some(cover) {
            return;
        }
        let kept = match given {
            Some(Some((bytes, ext))) => {
                let path = self.dir.join(format!("{PLAYLIST}{playlist}-{:016x}.{ext}", cover_tag(cover)));
                std::fs::write(&path, &bytes).is_ok().then(|| Some(path.display().to_string()))
            }
            Some(None) => Some(None),
            None => None,
        };
        match kept {
            Some(path) => self.changed |= self.lib.set_server_playlist_cover(playlist, cover, path.as_deref()).unwrap_or(false),
            None => {
                self.missed += 1;
                let _ = self.lib.missed_server_playlist_cover(playlist, cover);
            }
        }
    }
}

#[cfg(test)]
mod tests;
