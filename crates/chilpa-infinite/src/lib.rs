//! Infinite play: when the queue is about to run out, more like the track it
//! ends with comes in at its end, `BATCH` at a time, as QBZ's ∞ does.
//!
//! The track the queue ends with is the seed, and it alone is enough. What
//! comes in for a track on this computer, each filling what the one before
//! left of the batch:
//!
//! 1. the library's tracks that sound like it (`chilpa_sonic::like`);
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
//! Nothing already queued comes in again, nor another copy of it, nor what
//! the blacklist hides, nor what played lately while something else can. A
//! seed that brought nothing is not asked about again.
//!
//! No Qt, no facade and no network of its own here. The library is read, and
//! whoever calls lends the network and Last.fm.

use chilpa_library::store::plugin_reads::MatchItem;
use chilpa_library::Library;
use chilpa_models::RemoteEntry;
use chilpa_servers::{Credential, Net, Server};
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

/// Where a queue entry comes from: this computer, one server, one source.
fn origin(path: &str) -> String {
    RemoteEntry::parse(path).map_or_else(|| "local".into(), |entry| format!("{}/{}", entry.source.provider, entry.source.instance))
}

/// A track that can come in: its id in the library and its queue entry.
type Found = (i64, String);
/// Asks Last.fm for songs alike: artist and title in, artist and title out,
/// `None` when it could not be asked.
type Like<'a> = dyn Fn(&str, &str) -> Option<Vec<(String, String)>> + 'a;

/// Up to `BATCH` queue entries to follow `seed`, by the rules at the top.
pub fn more(seed: &Seed, net: &dyn Net, lib: &Library, like: &Like) -> Vec<String> {
    let recent: HashSet<String> = lib.recently_played(RECENT).unwrap_or_default().into_iter().map(|t| t.track.external_id).collect();
    if origin(&seed.path) == "local" {
        return more_here(seed, lib, like, &recent);
    }
    let mine = origin(&seed.path);
    let mut seen: HashSet<String> = seed.queued.clone();
    seen.insert(seed.path.clone());
    let (mut own_lately, mut others): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let (server, lastfm, analysis) = (|| from_server(seed, net, lib), || from_lastfm(seed, lib, like), || {
        let (near, rest) = from_analysis(seed, lib, &recent);
        near.into_iter().chain(rest).collect()
    });
    let finders: [&dyn Fn() -> Vec<Found>; 3] = [&server, &lastfm, &analysis];
    for find in finders {
        let found: Vec<String> = find().into_iter().map(|(_, path)| path).filter(|p| seen.insert(p.clone())).collect();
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

/// The same for a track on this computer: what sounds like it, filled up with
/// Last.fm's and then with the rest of the analysis.
fn more_here(seed: &Seed, lib: &Library, like: &Like, recent: &HashSet<String>) -> Vec<String> {
    let (near, rest) = from_analysis(seed, lib, recent);
    let mut songs = HashSet::from([(key(&seed.artist), key(&seed.title))]);
    let mut seen: HashSet<String> = seed.queued.clone();
    seen.insert(seed.path.clone());
    let (mut own, mut own_lately, mut others): (Vec<String>, Vec<String>, Vec<String>) = Default::default();
    let mut take = |found: Vec<Found>| {
        let names = names(lib, &found);
        for (id, path) in found {
            let another = names.get(&id).is_some_and(|name| !songs.insert(name.clone()));
            if another || !seen.insert(path.clone()) {
                continue;
            }
            match (origin(&path) == "local", recent.contains(&path)) {
                (true, false) => own.push(path),
                (true, true) => own_lately.push(path),
                (false, _) => others.push(path),
            }
        }
        own.len() < BATCH
    };
    let _ = take(near) && take(from_lastfm(seed, lib, like)) && take(rest);
    let (fresh, lately): (Vec<String>, Vec<String>) = others.into_iter().partition(|p| !recent.contains(p));
    let mut found = [own, own_lately, fresh, lately].into_iter().find(|found| !found.is_empty()).unwrap_or_default();
    found.truncate(BATCH);
    found
}

fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The artist and the title of each, to tell one song from another.
fn names(lib: &Library, found: &[Found]) -> HashMap<i64, (String, String)> {
    let ids: Vec<i64> = found.iter().map(|(id, _)| *id).collect();
    lib.rows_by_id(&ids).unwrap_or_default().into_iter().map(|row| (row.id, (key(&row.artist), key(&row.title)))).collect()
}

/// The library's playable entries of these ids, in their order. While the
/// blacklist hides something, what it hides is left out.
fn playable(lib: &Library, ids: &[i64], hiding: bool) -> Vec<Found> {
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

fn from_server(seed: &Seed, net: &dyn Net, lib: &Library) -> Vec<Found> {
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

fn from_lastfm(seed: &Seed, lib: &Library, like: &Like) -> Vec<Found> {
    if seed.title.trim().is_empty() || seed.artist.trim().is_empty() {
        return Vec::new();
    }
    let Some(songs) = like(&seed.artist, &seed.title) else { return Vec::new() };
    let items: Vec<MatchItem> = songs.iter().map(|(artist, title)| MatchItem { title, artist, album: "", isrc: "" }).collect();
    let rows = lib.match_tracks(&items, 1).unwrap_or_default();
    let ids: Vec<i64> = rows.into_iter().filter_map(|found| found.into_iter().next()).map(|row| row.id).collect();
    playable(lib, &ids, seed.hiding)
}

/// What the analysis brings: what sounds like the seed, and apart what is
/// only the closest of the rest. Both the closest first.
fn from_analysis(seed: &Seed, lib: &Library, recent: &HashSet<String>) -> (Vec<Found>, Vec<Found>) {
    let Some(id) = library_id(lib, &seed.path) else { return Default::default() };
    let alike = match chilpa_sonic::like(lib, id, NEAR) {
        Ok(alike) => alike.unwrap_or_default(),
        Err(error) => {
            eprintln!("chilpa-infinite: the analysis could not be read: {error}");
            return Default::default();
        }
    };
    let ids: Vec<i64> = alike.iter().map(|alike| alike.track).collect();
    let near: HashSet<i64> = alike.iter().filter(|alike| alike.near).map(|alike| alike.track).collect();
    let found = playable(lib, &ids, seed.hiding);
    let names = names(lib, &found);
    // What played lately comes last, so it takes no artist's turn from what
    // did not.
    let (fresh, lately): (Vec<_>, Vec<_>) =
        found.into_iter().filter(|(_, path)| !seed.queued.contains(path)).partition(|(_, path)| !recent.contains(path));
    let mut taken: HashMap<&str, usize> = HashMap::new();
    let mut kept: Vec<Found> = fresh.into_iter().chain(lately).filter(|(id, _)| {
        let Some((artist, _)) = names.get(id) else { return false };
        let by = taken.entry(artist).or_default();
        *by += 1;
        *by <= PER_ARTIST
    }).collect();
    let rest = kept.extract_if(.., |(id, _)| !near.contains(id)).collect();
    (kept, rest)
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
mod tests;
