//! What sounds like a track.

use crate::Result;
use chilpa_library::store::recordings::Recording;
use chilpa_library::store::sonic::played::Played;
use chilpa_library::store::sonic::vector::dot;
use chilpa_library::Library;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// What is this close, of everything analyzed, sounds like it: the nearest
/// five in a hundred. With ten tracks analyzed none does, for the nearest of
/// ten may be nothing alike.
const NEAR: usize = 20;
/// The tracks played last that the seeds are looked for in.
const PLAYED: usize = 500;
/// Played as lately as this, against the last thing played, counts by how
/// much; what is older counts by when.
const LATELY: i64 = 30 * 24 * 60 * 60;
const SEEDS: usize = 5;

/// A recording that sounds like another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alike {
    /// Its best copy.
    pub track: i64,
    pub copies: usize,
    /// Among the closest there are, and not only the closest left.
    pub near: bool,
}

/// A recording that sounds like another, with all its copies.
pub struct Near {
    pub recording: Recording,
    pub near: bool,
}

/// Up to `limit` recordings of the library by how close they sound to
/// `track`, the closest first, without its own. `None` when neither it nor a
/// copy of it is analyzed.
pub fn like(library: &Library, track: i64, limit: usize) -> Result<Option<Vec<Alike>>> {
    let Some(nearest) = nearest(library, track)? else { return Ok(None) };
    let found = nearest.take(limit).map(|found| found.map(|found| {
        let here = found.recording.here().count();
        // One it was heard in can play, so there is always a best.
        let best = found.recording.here().next().map_or(track, |copy| copy.track);
        Alike { track: best, copies: here, near: found.near }
    }));
    found.collect::<Result<_>>().map(Some)
}

/// The same with every copy of each, for whoever chooses among them. A
/// recording is looked up when it is asked for, so whoever has enough stops.
pub fn nearest(library: &Library, track: i64) -> Result<Option<Nearest<'_>>> {
    let Some(model) = library.sonic_shown()? else { return Ok(None) };
    let Some(own) = library.recording_of(track)? else { return Ok(None) };
    let ids: Vec<i64> = std::iter::once(track).chain(own.here().map(|copy| copy.track)).collect();
    let Some((_, centre)) = library.sonic_vectors_of(&model, &ids)?.into_iter().next() else { return Ok(None) };
    let mut order: Vec<(f32, i64)> = Vec::new();
    library.sonic_vectors(&model, |other, vector| order.push((dot(vector, &centre), other)))?;
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let taken: HashSet<i64> = own.copies.iter().map(|copy| copy.track).collect();
    let near = order.len() / NEAR;
    order.retain(|(_, other)| !taken.contains(other));
    Ok(Some(Nearest { library, order: order.into_iter(), near, taken }))
}

pub struct Nearest<'a> {
    library: &'a Library,
    order: std::vec::IntoIter<(f32, i64)>,
    /// How many of the ones that are left are near.
    near: usize,
    /// The copies of what it was asked for and of what it gave.
    taken: HashSet<i64>,
}

impl Iterator for Nearest<'_> {
    type Item = Result<Near>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let (_, track) = self.order.next()?;
            let near = self.near > 0;
            self.near = self.near.saturating_sub(1);
            if self.taken.contains(&track) {
                continue;
            }
            match self.library.recording_of(track) {
                Ok(Some(recording)) => {
                    self.taken.extend(recording.copies.iter().map(|copy| copy.track));
                    return Some(Ok(Near { recording, near }));
                }
                // It left the library meanwhile.
                Ok(None) => {}
                Err(error) => return Some(Err(error)),
            }
        }
    }
}

/// Up to five tracks heard lately, by different artists, that something can
/// sound like: the best copy of each. What was played of any copy of a
/// recording, on this computer or on a server, counts for it.
pub fn like_seeds(library: &Library) -> Result<Vec<i64>> {
    let Some(model) = library.sonic_shown()? else { return Ok(Vec::new()) };
    let mut heard: Vec<(Played, Recording)> = Vec::new();
    let mut place: HashMap<i64, usize> = HashMap::new();
    for played in library.sonic_played(PLAYED)? {
        // The latest comes first, so the time each one keeps is its last.
        if let Some(at) = place.get(&played.track) {
            heard[*at].0.plays += played.plays;
        } else if let Some(recording) = library.recording_of(played.track)? {
            place.extend(recording.copies.iter().map(|copy| (copy.track, heard.len())));
            heard.push((played, recording));
        }
    }
    let last = heard.iter().map(|(played, _)| played.last_played).max().unwrap_or(0);
    heard.sort_by_key(|(played, _)| {
        let lately = last - played.last_played <= LATELY;
        (!lately, if lately { Reverse(played.plays) } else { Reverse(0) }, Reverse(played.last_played), played.track)
    });
    let mut artists = HashSet::new();
    let mut seeds = Vec::new();
    for (_, recording) in heard {
        if seeds.len() == SEEDS {
            break;
        }
        // Without a copy here none can be analyzed.
        let here: Vec<i64> = recording.here().map(|copy| copy.track).collect();
        let Some(best) = recording.here().next() else { continue };
        if !artists.contains(&best.artist) && !library.sonic_vectors_of(&model, &here)?.is_empty() {
            artists.insert(best.artist);
            seeds.push(best.track);
        }
    }
    Ok(seeds)
}

#[cfg(test)]
mod tests;
