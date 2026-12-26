//! What sounds like a track.

use crate::recordings::{copies, Recordings};
use crate::Result;
use chilpa_library::store::sonic::copies::{Played, Recording};
use chilpa_library::store::sonic::vector::dot;
use chilpa_library::store::sonic::Model;
use chilpa_library::Library;
use std::cmp::Reverse;
use std::collections::HashSet;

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

/// Up to `limit` recordings of the library by how close they sound to
/// `track`, the closest first, without its own. `None` when neither it nor a
/// copy of it is analyzed.
pub fn like(library: &Library, track: i64, limit: usize) -> Result<Option<Vec<Alike>>> {
    let Some(model) = library.sonic_shown()? else { return Ok(None) };
    let Some(recording) = library.recordings_of(&[track])?.pop() else { return Ok(None) };
    let own = copies(library, &recording)?;
    let ids: Vec<i64> = std::iter::once(track).chain(own.iter().map(|copy| copy.track)).collect();
    let Some((_, centre)) = library.sonic_vectors_of(&model, &ids)?.into_iter().next() else { return Ok(None) };
    let mut near: Vec<(f32, i64)> = Vec::new();
    library.sonic_vectors(&model, |other, vector| near.push((dot(vector, &centre), other)))?;
    near.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let nearest = near.len() / NEAR;
    let mut taken: HashSet<i64> = ids.into_iter().collect();
    near.retain(|(_, other)| !taken.contains(other));
    let mut found = Vec::new();
    for (at, (_, other)) in near.into_iter().enumerate() {
        if found.len() == limit {
            break;
        }
        if taken.contains(&other) {
            continue;
        }
        let Some(other) = library.recordings_of(&[other])?.pop() else { continue };
        let copies = copies(library, &other)?;
        taken.insert(other.track);
        taken.extend(copies.iter().map(|copy| copy.track));
        let best = copies.first().map_or(other.track, |best| best.track);
        found.push(Alike { track: best, copies: copies.len().max(1), near: at < nearest });
    }
    Ok(Some(found))
}

/// Up to five tracks heard lately, by different artists, that something can
/// sound like: the best copy of each. What was played of any copy of a
/// recording, on this computer or on a server, counts for it.
pub fn like_seeds(library: &Library) -> Result<Vec<i64>> {
    let Some(model) = library.sonic_shown()? else { return Ok(Vec::new()) };
    let mut recordings = Recordings::default();
    let mut heard: Vec<Played> = Vec::new();
    for played in library.sonic_played(PLAYED)? {
        // The latest comes first, so the time each one keeps is its last.
        match heard.get_mut(recordings.place(&played.recording)) {
            Some(same) => same.plays += played.plays,
            None => heard.push(played),
        }
    }
    let last = heard.iter().map(|played| played.last_played).max().unwrap_or(0);
    heard.sort_by_key(|played| {
        let lately = last - played.last_played <= LATELY;
        (!lately, if lately { Reverse(played.plays) } else { Reverse(0) }, Reverse(played.last_played), played.recording.track)
    });
    let mut artists = HashSet::new();
    let mut seeds = Vec::new();
    for played in heard {
        if seeds.len() == SEEDS {
            break;
        }
        let artist = played.recording.artist_key();
        if artists.contains(&artist) {
            continue;
        }
        if let Some(best) = analyzed_copy(library, &model, &played.recording)? {
            artists.insert(artist);
            seeds.push(best);
        }
    }
    Ok(seeds)
}

/// The best copy of a recording, when any of its copies is analyzed.
fn analyzed_copy(library: &Library, model: &Model, recording: &Recording) -> Result<Option<i64>> {
    let copies = copies(library, recording)?;
    let ids: Vec<i64> = copies.iter().map(|copy| copy.track).collect();
    Ok(if library.sonic_vectors_of(model, &ids)?.is_empty() { None } else { ids.first().copied() })
}

#[cfg(test)]
mod tests;
