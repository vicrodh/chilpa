//! Infinite play: when the queue is about to run out, more like the track it
//! ends with comes in at its end, `BATCH` at a time, as QBZ's ∞ does.
//!
//! The track the queue ends with is the seed, and it alone is enough. What
//! comes in for a track on this computer, each filling what the one before
//! left of the batch:
//!
//! 1. the library's tracks that sound like it (`chilpa_sonic::nearest`);
//! 2. the songs Last.fm holds alike, found in the library by title and
//!    artist (`Library::match_tracks`);
//! 3. the rest of what is analyzed, the closest first: with Last.fm off
//!    there is still something.
//!
//! The analysis brings four of an artist at most. For a track of a server,
//! its server is asked first (`chilpa_servers::mix`), then Last.fm, then the
//! analysis, and the first of them that brings tracks of that same server is
//! what comes in; only when none does are the others' tracks taken.
//!
//! What comes in is told by its recording, wherever it was found: nothing of
//! which any copy is queued or already coming comes in again, nor what played
//! lately in any copy while something else can. Of each the best copy that
//! can play comes, from where the seed is when there is one, and never one the
//! blacklist hides. In one batch a song comes once, however long its versions
//! are. A seed that brought nothing is not asked about again.
//!
//! No Qt, no facade and no network of its own here. The library is read, and
//! whoever calls lends the network and Last.fm.

use chilpa_library::store::plugin_reads::MatchItem;
use chilpa_library::store::recordings::{song, Recording};
use chilpa_library::Library;
use chilpa_models::RemoteEntry;
use chilpa_servers::{Credential, Net, Server};
use chilpa_sonic::{nearest, Near};
use std::collections::{HashMap, HashSet};

/// Tracks left after the playing one that call for more.
const LOW: usize = 2;
/// How many come in at a time.
pub const BATCH: usize = 25;
/// What played lately, kept out while something else can come in.
const RECENT: usize = 200;
/// The closest recordings looked at in the analysis: more than come in, for
/// one artist can fill the first of them.
const NEAR: usize = 500;
/// The most by one artist among what the analysis brings.
const PER_ARTIST: usize = 4;

/// What the thread is handed, read on the window's thread.
pub struct Seed {
    pub path: String,
    pub title: String,
    pub artist: String,
    /// A server that offers songs alike, its key and the track's id there.
    pub server: Option<(Server, Credential, String)>,
    /// Everything queued now.
    pub queued: HashSet<String>,
    /// The blacklist hides something: what it hides is left out here, so a
    /// batch fills with what can play.
    pub hiding: bool,
}

/// A track that comes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coming {
    pub entry: String,
    /// The entries of every copy of it, its own among them: with any of them
    /// in the queue by the time it gets there, it stays out.
    pub copies: Vec<String>,
}

/// Where a queue entry comes from: this computer, one server, one source.
fn origin(path: &str) -> String {
    RemoteEntry::parse(path).map_or_else(|| "local".into(), |entry| format!("{}/{}", entry.source.provider, entry.source.instance))
}

/// Asks Last.fm for songs alike: artist and title in, artist and title out,
/// `None` when it could not be asked.
type Like<'a> = dyn Fn(&str, &str) -> Option<Vec<(String, String)>> + 'a;

/// Up to `BATCH` to follow `seed`, by the rules at the top.
pub fn more(seed: &Seed, net: &dyn Net, lib: &Library, like: &Like) -> Vec<Coming> {
    let mut batch = Batch::new(seed, lib);
    let mut alike = std::iter::once_with(|| sounding_alike(seed, lib)).flatten().peekable();
    if batch.mine == "local" {
        while !batch.is_full() {
            let Some(found) = alike.next_if(|found| found.near) else { break };
            batch.take(&found.recording, true);
        }
        if !batch.is_full() {
            batch.take_tracks(&from_lastfm(seed, lib, like));
        }
        while !batch.is_full() {
            let Some(found) = alike.next() else { break };
            batch.take(&found.recording, true);
        }
    } else {
        batch.take_tracks(&from_server(seed, net, lib));
        if batch.own.is_empty() {
            batch.take_tracks(&from_lastfm(seed, lib, like));
        }
        if batch.own.is_empty() {
            while !batch.is_full() {
            let Some(found) = alike.next() else { break };
                batch.take(&found.recording, true);
            }
        }
    }
    batch.chosen()
}

/// What is coming in, with each recording judged once, whoever brings it.
struct Batch<'a> {
    seed: &'a Seed,
    lib: &'a Library,
    /// Where the seed comes from.
    mine: String,
    /// The entries of everything queued or coming.
    there: HashSet<String>,
    recent: HashSet<String>,
    songs: HashSet<u64>,
    /// How many of each artist the analysis brought, apart for what played
    /// lately, so that takes nobody's turn from what did not.
    by_artist: HashMap<(bool, u64), usize>,
    own: Vec<Coming>,
    own_lately: Vec<Coming>,
    others: Vec<Coming>,
    others_lately: Vec<Coming>,
}

impl<'a> Batch<'a> {
    fn new(seed: &'a Seed, lib: &'a Library) -> Self {
        let mut there = seed.queued.clone();
        there.insert(seed.path.clone());
        Self {
            seed, lib, mine: origin(&seed.path), there,
            recent: lib.recently_played(RECENT).unwrap_or_default().into_iter().map(|t| t.track.external_id).collect(),
            songs: song(&seed.artist, &seed.title).into_iter().collect(), by_artist: HashMap::new(),
            own: Vec::new(), own_lately: Vec::new(), others: Vec::new(), others_lately: Vec::new(),
        }
    }

    fn is_full(&self) -> bool {
        self.own.len() >= BATCH
    }

    /// The recordings of these tracks, in their order.
    fn take_tracks(&mut self, tracks: &[i64]) {
        for track in tracks {
            match self.lib.recording_of(*track) {
                Ok(Some(recording)) => self.take(&recording, false),
                Ok(None) => {}
                Err(error) => unread(&error),
            }
        }
    }

    /// `few` keeps its artist to `PER_ARTIST`.
    fn take(&mut self, recording: &Recording, few: bool) {
        if let Err(error) = self.judge(recording, few) {
            unread(&error);
        }
    }

    fn judge(&mut self, recording: &Recording, few: bool) -> chilpa_sonic::Result<()> {
        let ids: Vec<i64> = recording.copies.iter().map(|copy| copy.track).collect();
        let entries = self.lib.track_paths(&ids)?;
        if entries.values().any(|entry| self.there.contains(entry)) {
            return Ok(());
        }
        let playable = self.lib.playable_track_paths(&ids)?;
        let hidden = if self.seed.hiding { self.lib.blacklist_hidden_tracks(&ids)? } else { HashSet::new() };
        let mut open = recording.copies.iter().filter(|copy| playable.contains_key(&copy.track) && !hidden.contains(&copy.track));
        let mine = open.clone().find(|copy| origin(&playable[&copy.track]) == self.mine);
        let Some(best) = mine.or_else(|| open.next()) else { return Ok(()) };
        let lately = entries.values().any(|entry| self.recent.contains(entry));
        let by = self.by_artist.entry((lately, best.artist)).or_default();
        if (few && *by >= PER_ARTIST) || best.song.is_some_and(|song| !self.songs.insert(song)) {
            return Ok(());
        }
        *by += usize::from(few);
        self.there.extend(entries.values().cloned());
        let coming = Coming { entry: playable[&best.track].clone(), copies: ids.iter().filter_map(|id| entries.get(id).cloned()).collect() };
        match (mine.is_some(), lately) {
            (true, false) => self.own.push(coming),
            (true, true) => self.own_lately.push(coming),
            (false, false) => self.others.push(coming),
            (false, true) => self.others_lately.push(coming),
        }
        Ok(())
    }

    /// The seed's own origin, even played lately, before another one.
    fn chosen(self) -> Vec<Coming> {
        let mut found = [self.own, self.own_lately, self.others, self.others_lately].into_iter().find(|found| !found.is_empty()).unwrap_or_default();
        found.truncate(BATCH);
        found
    }
}

fn unread(error: &impl std::fmt::Display) {
    eprintln!("chilpa-infinite: the library could not be read: {error}");
}

fn from_server(seed: &Seed, net: &dyn Net, lib: &Library) -> Vec<i64> {
    let Some((server, key, id)) = &seed.server else { return Vec::new() };
    let Some(entry) = RemoteEntry::parse(&seed.path) else { return Vec::new() };
    let ids = match chilpa_servers::mix::similar(net, server, key, id, BATCH * 2) {
        Ok(ids) => ids,
        Err(failure) => {
            eprintln!("chilpa-infinite: the server could not be asked for songs alike: {failure}");
            return Vec::new();
        }
    };
    ids.into_iter()
        .filter_map(|id| lib.track_by_entry(&RemoteEntry::new(entry.source.clone(), id).to_entry()).ok().flatten().map(|(track, _)| track))
        .collect()
}

fn from_lastfm(seed: &Seed, lib: &Library, like: &Like) -> Vec<i64> {
    if seed.title.trim().is_empty() || seed.artist.trim().is_empty() {
        return Vec::new();
    }
    let Some(songs) = like(&seed.artist, &seed.title) else { return Vec::new() };
    let items: Vec<MatchItem> = songs.iter().map(|(artist, title)| MatchItem { title, artist, album: "", isrc: "" }).collect();
    let rows = lib.match_tracks(&items, 1).unwrap_or_default();
    rows.into_iter().filter_map(|found| found.into_iter().next()).map(|row| row.id).collect()
}

/// What the analysis brings, the closest first, as far as it is looked at.
fn sounding_alike<'a>(seed: &Seed, lib: &'a Library) -> impl Iterator<Item = Near> + use<'a> {
    let found = library_id(lib, &seed.path).and_then(|id| nearest(lib, id).unwrap_or_else(|error| {
        unread(&error);
        None
    }));
    found.into_iter().flatten().take(NEAR).map_while(|found| found.map_err(|error| unread(&error)).ok())
}

/// The position of the seed when fewer than `LOW` tracks are left after
/// the playing one, in the order the queue is walked: the last one not
/// removed. `None` while enough are left.
pub fn seed_at(order: &[usize], playing: usize, removed: &[bool]) -> Option<usize> {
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

#[cfg(test)]
mod copies_tests;
#[cfg(test)]
mod tests;
