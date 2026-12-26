//! Infinite play: when the queue is about to run out, more like the track it
//! ends with comes in at its end, `BATCH` at a time, as QBZ's ∞ does.
//!
//! The track the queue ends with is the seed. What comes in, in this order:
//!
//! 1. what its server holds alike, for a track of a server that offers it
//!    (`chilpa_servers::mix`);
//! 2. the songs Last.fm holds alike, found in the library by title and
//!    artist (`Library::match_tracks`);
//! 3. the library's tracks whose analysis sounds closest to it
//!    (`Library::similar_to_at_least`), four of an artist at most.
//!
//! For a track on this computer the analysis is asked before Last.fm: it
//! heard that very file, and it needs no network. The seed alone is enough.
//!
//! The first of them that brings tracks of the seed's own origin (this
//! computer, that server) is what comes in; only when none does are the
//! others' tracks taken. Nothing already queued comes in again, nor what
//! the blacklist hides, nor what played lately while something else can. A
//! seed that brought nothing is not asked about again.
//!
//! "Play a mix like this" in a track's menu plays it and asks the same for
//! it at once, switch or not.
//!
//! The asking runs on a thread of its own, one at a time, only while the
//! switch is on and the queue is within `LOW` of its end, or for a mix; the
//! window's thread only looks at two numbers until then (ADR-018).

use chilpa_library::store::plugin_reads::MatchItem;
use chilpa_library::Library;
use chilpa_models::RemoteEntry;
use chilpa_servers::{Credential, Net, Server};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError};

/// Where the switch is kept.
pub(crate) const KEY: &str = "queue.infinite";
/// Tracks left after the playing one that call for more.
const LOW: usize = 2;
/// How many come in at a time.
pub(crate) const BATCH: usize = 25;
/// What played lately, kept out while something else can come in.
const RECENT: usize = 200;
/// Songs asked of Last.fm for one seed.
const ASKED: usize = 50;
/// The closest tracks looked at in the analysis: more than come in, for one
/// artist can fill the first of them.
const NEAR: usize = 500;
/// The most by one artist among what the analysis brings.
const PER_ARTIST: usize = 4;

#[derive(Default)]
pub(crate) struct Infinite {
    pub(crate) on: bool,
    /// The playing position and the queue's length when last looked at:
    /// nothing is counted again until one of them moves.
    looked: Option<(usize, usize)>,
    /// The seed being asked about, whether it is a mix asked from a menu,
    /// and where its tracks come back.
    job: Option<(String, bool, Receiver<Vec<String>>)>,
    /// Seeds that brought nothing.
    spent: HashSet<String>,
}

impl Infinite {
    pub(crate) fn kept(on: bool) -> Self {
        Self { on, ..Self::default() }
    }
}

/// What the thread is handed, read on the window's thread.
pub(crate) struct Seed {
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) artist: String,
    /// A server that offers songs alike, its key and the track's id there.
    pub(crate) server: Option<(Server, Credential, String)>,
    /// Everything queued now.
    pub(crate) queued: HashSet<String>,
    /// The blacklist hides something: what it hides is left out here, so a
    /// batch fills with what can play.
    pub(crate) hiding: bool,
}

/// Where a queue entry comes from: this computer, one server, one source.
fn origin(path: &str) -> String {
    if let Some(entry) = RemoteEntry::parse(path) {
        return format!("server/{}", entry.source.instance);
    }
    if let Some((plugin, _)) = crate::source_opener::of_plugin(path) {
        return format!("source/{plugin}");
    }
    "local".into()
}

/// Up to `BATCH` queue entries to follow `seed`, by the rules at the top.
/// `like` asks Last.fm for songs alike: artist and title in, artist and
/// title out, `None` when it could not be asked.
pub(crate) fn more(seed: &Seed, net: &dyn Net, lib: &Library, like: &dyn Fn(&str, &str) -> Option<Vec<(String, String)>>) -> Vec<String> {
    let recent: HashSet<String> = lib.recently_played(RECENT).unwrap_or_default().into_iter().map(|t| t.track.external_id).collect();
    let mine = origin(&seed.path);
    let mut seen: HashSet<String> = seed.queued.clone();
    seen.insert(seed.path.clone());
    let (mut own_lately, mut others): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let (server, lastfm, analysis) = (|| from_server(seed, net, lib), || from_lastfm(seed, lib, like), || from_analysis(seed, lib, &recent));
    let finders: [&dyn Fn() -> Vec<String>; 3] = if mine == "local" { [&analysis, &lastfm, &server] } else { [&server, &lastfm, &analysis] };
    for find in finders {
        let found: Vec<String> = find().into_iter().filter(|p| seen.insert(p.clone())).collect();
        let (own, rest): (Vec<String>, Vec<String>) = found.into_iter().partition(|p| origin(p) == mine);
        let (fresh, lately): (Vec<String>, Vec<String>) = own.into_iter().partition(|p| !recent.contains(p));
        if !fresh.is_empty() {
            return fresh.into_iter().take(BATCH).collect();
        }
        own_lately.extend(lately);
        others.extend(rest);
    }
    // The seed's own origin, even played lately, before another one.
    if !own_lately.is_empty() {
        return own_lately.into_iter().take(BATCH).collect();
    }
    let (fresh, lately): (Vec<String>, Vec<String>) = others.into_iter().partition(|p| !recent.contains(p));
    if fresh.is_empty() { lately } else { fresh }.into_iter().take(BATCH).collect()
}

/// The library's playable entries of these ids, in their order. While the
/// blacklist hides something, what it hides is left out.
fn playable(lib: &Library, ids: &[i64], hiding: bool) -> Vec<String> {
    playable_by_id(lib, ids, hiding).into_iter().map(|(_, path)| path).collect()
}

/// The same, each with its id.
fn playable_by_id(lib: &Library, ids: &[i64], hiding: bool) -> Vec<(i64, String)> {
    let paths = lib.playable_track_paths(ids).unwrap_or_default();
    let hidden = if hiding {
        lib.blacklist_hidden_tracks(ids).unwrap_or_default()
    } else {
        HashSet::new()
    };
    ids.iter()
        .filter(|&id| !hidden.contains(id))
        .filter_map(|id| Some((*id, paths.get(id)?.clone())))
        .collect()
}

fn from_server(seed: &Seed, net: &dyn Net, lib: &Library) -> Vec<String> {
    let Some((server, key, id)) = &seed.server else { return Vec::new() };
    let Some(entry) = RemoteEntry::parse(&seed.path) else { return Vec::new() };
    let ids = match chilpa_servers::mix::similar(net, server, key, id, BATCH * 2) {
        Ok(ids) => ids,
        Err(failure) => {
            eprintln!("chilpa-infinite: the server could not be asked for songs alike: {failure}");
            return Vec::new();
        }
    };
    let tracks: Vec<i64> = ids
        .into_iter()
        .filter_map(|id| lib.track_by_entry(&RemoteEntry::new(entry.source.clone(), id).to_entry()).ok().flatten().map(|(track, _)| track))
        .collect();
    playable(lib, &tracks, seed.hiding)
}

fn from_lastfm(seed: &Seed, lib: &Library, like: &dyn Fn(&str, &str) -> Option<Vec<(String, String)>>) -> Vec<String> {
    if seed.title.trim().is_empty() || seed.artist.trim().is_empty() {
        return Vec::new();
    }
    let Some(songs) = like(&seed.artist, &seed.title) else { return Vec::new() };
    let items: Vec<MatchItem> = songs.iter().map(|(artist, title)| MatchItem { title, artist, album: "", isrc: "" }).collect();
    let rows = lib.match_tracks(&items, 1).unwrap_or_default();
    let ids: Vec<i64> = rows.into_iter().filter_map(|found| found.into_iter().next()).map(|row| row.id).collect();
    playable(lib, &ids, seed.hiding)
}

fn from_analysis(seed: &Seed, lib: &Library, recent: &HashSet<String>) -> Vec<String> {
    let Some(id) = library_id(lib, &seed.path) else { return Vec::new() };
    let Ok(Some((_, found))) = lib.similar_to_at_least(1, &[id], None, &HashSet::from([id]), NEAR) else { return Vec::new() };
    let near: Vec<i64> = found.into_iter().map(|(id, _)| id).collect();
    let key = |name: &str| name.trim().to_lowercase();
    let names: HashMap<i64, (String, String)> =
        lib.rows_by_id(&near).unwrap_or_default().into_iter().map(|row| (row.id, (key(&row.artist), key(&row.title)))).collect();
    // What played lately comes last, so it takes no artist's turn from what
    // did not.
    let (fresh, lately): (Vec<_>, Vec<_>) = playable_by_id(lib, &near, seed.hiding)
        .into_iter()
        .filter(|(_, path)| !seed.queued.contains(path))
        .partition(|(_, path)| !recent.contains(path));
    // Another copy of a song sounds closest of all, and is the same song.
    let mut songs = HashSet::from([(key(&seed.artist), key(&seed.title))]);
    let mut taken: HashMap<String, usize> = HashMap::new();
    let mut entries = Vec::new();
    for (id, path) in fresh.into_iter().chain(lately) {
        let Some((artist, title)) = names.get(&id) else { continue };
        let by = taken.entry(artist.clone()).or_default();
        if *by < PER_ARTIST && songs.insert((artist.clone(), title.clone())) {
            *by += 1;
            entries.push(path);
        }
    }
    entries.truncate(BATCH * 2);
    entries
}

/// The position of the seed when fewer than `LOW` tracks are left after
/// the playing one, in the order the queue is walked: the last one not
/// removed. `None` while enough are left.
fn seed_at(order: &[usize], playing: usize, removed: &[bool]) -> Option<usize> {
    let kept = |i: &&usize| !removed.get(**i).copied().unwrap_or(false);
    let at = order.iter().position(|&i| i == playing)?;
    if order[at + 1..].iter().filter(kept).count() >= LOW {
        return None;
    }
    order.iter().rev().find(kept).copied()
}

/// The library's id of a queue entry, on this computer or on a server.
fn library_id(lib: &Library, path: &str) -> Option<i64> {
    if RemoteEntry::is_remote(path) {
        return lib.track_by_entry(path).ok().flatten().map(|(id, _)| id);
    }
    let local = lib.source_id("local", "default").ok()?;
    lib.track_by_path(local, std::path::Path::new(path)).ok().flatten()
}

impl crate::Chilpa {
    /// Whether the queue goes on by itself when it runs out.
    pub fn infinite(&self) -> bool {
        self.infinite.on
    }

    pub fn set_infinite(&mut self, on: bool) {
        self.remember_preference(KEY, &on.to_string());
        self.infinite.on = on;
        self.infinite.looked = None;
        self.infinite.spent.clear();
    }

    /// What `poll` does for infinite play: takes in what came back, and asks
    /// for more when the queue is within `LOW` of its end.
    pub(crate) fn advance_infinite(&mut self) {
        if let Some((seed, mix, said)) = &self.infinite.job {
            match said.try_recv() {
                Ok(found) => {
                    let (seed, mix) = (seed.clone(), *mix);
                    self.infinite.job = None;
                    self.take_infinite(seed, mix, found);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.infinite.job = None,
            }
        }
        if !self.infinite.on || self.queue.is_empty() || !self.now.playing || self.repeat() != chilpa_core::queue_playback::Repeat::Off {
            return;
        }
        let at = (self.now.index, self.queue.len());
        if self.infinite.looked == Some(at) {
            return;
        }
        self.infinite.looked = Some(at);
        let Some(last) = seed_at(&self.full_queue_order(), self.now.index, &self.removed) else { return };
        let path = self.queue[last].clone();
        if !self.infinite.spent.contains(&path) {
            self.ask_infinite(path, false);
        }
    }

    /// Plays the track now, and brings `BATCH` more like it in behind it
    /// as infinite play would, with its switch on or off.
    pub fn play_mix(&mut self, path: &str) {
        self.play_from(&[path.to_string()], 0);
        if self.queue.first().is_some_and(|first| first == path) {
            self.infinite.spent.remove(path);
            self.ask_infinite(path.to_string(), true);
        }
    }

    /// Starts the thread that looks for more like `path`. One at a time: a
    /// mix takes the place of whatever was being asked, and an infinite ask
    /// waits for its turn.
    fn ask_infinite(&mut self, path: String, mix: bool) {
        if !mix && self.infinite.job.is_some() {
            return;
        }
        let seed = self.infinite_seed(path.clone());
        let (said, heard) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("chilpa-infinite".into()).spawn(move || {
            let found = match Library::open_read_only(&Library::default_path()) {
                Ok(lib) => more(&seed, &crate::servers::net::Network, &lib, &|artist, title| crate::scrobble::lastfm::similar_tracks(artist, title, ASKED)),
                Err(error) => {
                    eprintln!("chilpa-infinite: the library could not be read: {error}");
                    Vec::new()
                }
            };
            let _ = said.send(found);
        });
        match spawned {
            Ok(_) => self.infinite.job = Some((path, mix, heard)),
            Err(error) => eprintln!("chilpa-infinite: no thread to look for more: {error}"),
        }
    }

    /// The seed as the thread needs it: its words, and its server's key
    /// when that server offers songs alike.
    fn infinite_seed(&mut self, path: String) -> Seed {
        let row = self.rows_for_paths(std::slice::from_ref(&path)).into_iter().next();
        let (title, artist) = row.map(|r| (r.title, r.artist)).unwrap_or_default();
        let hiding = self.catalog.blacklist().active();
        Seed { server: self.mixing_server(&path), title, artist, queued: self.queue.iter().cloned().collect(), hiding, path }
    }

    fn mixing_server(&mut self, path: &str) -> Option<(Server, Credential, String)> {
        let entry = RemoteEntry::parse(path)?;
        let keys = self.servers.keys.clone()?;
        let lib = self.library()?;
        let stored = lib.servers().ok()?.into_iter().find(|s| s.instance == entry.source.instance && s.enabled)?;
        let kind = chilpa_servers::Kind::from_provider(&stored.provider)?;
        if !chilpa_servers::mix::offered(kind) {
            return None;
        }
        Some((crate::servers::net::server(&stored)?, crate::servers::net::key(&keys, &stored)?, entry.external_id))
    }

    /// Puts what came back at the end of the queue, with no page as its
    /// origin, never starting playback by itself; a seed that brought
    /// nothing new is spent. A mix whose track left the queue is let go.
    fn take_infinite(&mut self, seed: String, mix: bool, found: Vec<String>) {
        // What cannot play now (an unmounted folder, a server that does not
        // answer) stays out, as `enqueue` keeps it out, without its error.
        let refused = self.library().and_then(|lib| lib.unplayable_entries(&found).ok()).unwrap_or_default();
        // What the blacklist hides stays out too, as `playable` keeps it out
        // of every other queue: the list may have changed while the thread
        // was asking.
        let hidden = self.blacklisted_entries(&found);
        let queued: HashSet<&String> = self.queue.iter().collect();
        let fresh: Vec<String> = found.into_iter().filter(|p| !queued.contains(p) && !refused.contains(p) && !hidden.contains(p)).collect();
        let wanted = if mix { queued.contains(&seed) } else { self.infinite.on && !self.queue.is_empty() };
        if !wanted {
            return;
        }
        if fresh.is_empty() {
            eprintln!("chilpa-infinite: nothing more like the end of the queue");
            self.infinite.spent.insert(seed);
            return;
        }
        eprintln!("chilpa-infinite: {} tracks came in at the end of the queue", fresh.len());
        let browsing = self.browse_origin.take();
        let tracks: Vec<std::path::PathBuf> = fresh.iter().map(std::path::PathBuf::from).collect();
        self.insert_queued(&tracks, crate::QueuePlacement::Original);
        self.browse_origin = browsing;
    }
}

#[cfg(test)]
mod tests;
