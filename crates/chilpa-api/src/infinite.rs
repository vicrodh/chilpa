//! Infinite play on the queue: when it is about to run out, more like the
//! track it ends with comes in at its end. What comes in is worked out by
//! `chilpa-infinite`; here are the switch, the thread it runs on and the
//! queue.
//!
//! "Play a mix like this" in a track's menu plays it and asks the same for
//! it at once, switch or not.
//!
//! The asking runs on a thread of its own, one at a time, only while the
//! switch is on and the queue is near its end, or for a mix; the
//! window's thread only looks at two numbers until then (ADR-018).

use chilpa_infinite::{more, seed_at, Coming, Seed};
use chilpa_library::Library;
use chilpa_models::RemoteEntry;
use chilpa_servers::{Credential, Server};
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, TryRecvError};

/// Where the switch is kept.
pub(crate) const KEY: &str = "queue.infinite";
/// Songs asked of Last.fm for one seed.
const ASKED: usize = 50;

#[derive(Default)]
pub(crate) struct Infinite {
    pub(crate) on: bool,
    /// The playing position and the queue's length when last looked at:
    /// nothing is counted again until one of them moves.
    looked: Option<(usize, usize)>,
    /// The seed being asked about, whether it is a mix asked from a menu,
    /// and where its tracks come back.
    job: Option<(String, bool, Receiver<Vec<Coming>>)>,
    /// Seeds that brought nothing.
    spent: HashSet<String>,
}

impl Infinite {
    pub(crate) fn kept(on: bool) -> Self {
        Self { on, ..Self::default() }
    }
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
    fn take_infinite(&mut self, seed: String, mix: bool, found: Vec<Coming>) {
        let entries: Vec<String> = found.iter().map(|coming| coming.entry.clone()).collect();
        // What cannot play now (an unmounted folder, a server that does not
        // answer) stays out, as `enqueue` keeps it out, without its error.
        let refused = self.library().and_then(|lib| lib.unplayable_entries(&entries).ok()).unwrap_or_default();
        // What the blacklist hides stays out too, as `playable` keeps it out
        // of every other queue: the list may have changed while the thread
        // was asking.
        let hidden = self.blacklisted_entries(&entries);
        // The queue may have changed as well: neither it nor another copy of
        // it comes in twice.
        let queued: HashSet<&String> = self.queue.iter().collect();
        let fresh: Vec<String> = found
            .into_iter()
            .filter(|coming| !coming.copies.iter().any(|copy| queued.contains(copy)) && !refused.contains(&coming.entry) && !hidden.contains(&coming.entry))
            .map(|coming| coming.entry)
            .collect();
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
