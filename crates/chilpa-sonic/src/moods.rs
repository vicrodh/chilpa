//! The lists made of what the analyzer heard: one per mood, and one that
//! sounds like each of the tracks played the most.
//!
//! A track belongs to one mood at most, the one it stands out in against the
//! rest of the library. The scores themselves say little of that: a quiet
//! library scores high in calm from end to end, and calm and melancholy rise
//! together, so the same music would fill both.

use chilpa_library::store::mood::{GeneratedList, ScoredTrack};
use chilpa_library::{Library, PlaylistEntry};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// The share of the library a track has to be above in its best mood.
const STANDS_OUT: f32 = 0.70;
/// A mood with fewer tracks than this has no list.
const FEWEST: usize = 20;
const PER_LIST: usize = 25;
const PER_ARTIST: usize = 4;
/// How far apart two copies of a recording may be when only their names say
/// they are the same.
const SAME_LENGTH_MS: i64 = 3_000;

/// What a mood is made from, in the order `ScoredTrack::scores` keeps.
type Score = fn(&[f32; 6]) -> f32;

/// The key each list is kept under, its name and its score.
const MOODS: [(&str, &str, Score); 5] = [
    ("calm", "Calm", |s| s[2]),
    ("melancholy", "Melancholy", |s| s[1]),
    ("happy", "Happy", |s| s[0]),
    ("party", "Party", |s| (s[4] + s[5]) * 0.5),
    ("aggressive", "Aggressive", |s| s[3]),
];

/// What making the lists came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rebuilt {
    /// The lists that hold tracks.
    pub lists: usize,
    /// Whether any of them is not what it was.
    pub changed: bool,
}

/// Makes the lists from the tracks analyzed with `version` or later.
///
/// A mood left with too few tracks has its list emptied, never deleted: the
/// list keeps its id for when the mood fills up, and no other is touched.
pub fn rebuild(library: &Library, version: i64) -> Result<Rebuilt, String> {
    let said = |error: rusqlite::Error| error.to_string();
    let tracks = library.mood_scored(version).map_err(said)?;
    if tracks.is_empty() {
        return Ok(Rebuilt { lists: 0, changed: false });
    }
    let singles = one_of_each(&tracks);
    let mut lists: Vec<GeneratedList> = MOODS
        .iter()
        .zip(by_mood(&tracks, &singles))
        .map(|((key, name, score), mut members)| {
            members.sort_by(|a, b| score(&b.scores).total_cmp(&score(&a.scores)).then(a.id.cmp(&b.id)));
            let picked = if members.len() < FEWEST { Vec::new() } else { pick(members) };
            list(*key, (*name).to_string(), &picked)
        })
        .collect();
    let mut seeds: Vec<&ScoredTrack> = singles.iter().copied().filter(|track| track.plays > 0).collect();
    seeds.sort_by_key(|track| (Reverse(track.plays), track.id));
    seeds.truncate(2);
    let near = library.mood_closeness(version, &seeds.iter().map(|seed| seed.id).collect::<Vec<_>>()).map_err(said)?;
    for ((key, seed), near) in ["like-1", "like-2"].into_iter().zip(seeds).zip(near) {
        let mut others: Vec<(f32, &ScoredTrack)> =
            singles.iter().filter(|track| track.id != seed.id).filter_map(|track| near.get(&track.id).map(|close| (*close, *track))).collect();
        others.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
        let picked = pick(std::iter::once(seed).chain(others.into_iter().map(|(_, track)| track)));
        lists.push(list(key, format!("Like {}", seed.title), &picked));
    }
    let changed = library.save_generated_lists(&lists).map_err(said)?;
    Ok(Rebuilt { lists: lists.iter().filter(|list| !list.entries.is_empty()).count(), changed })
}

/// The tracks of each mood, in the order of `MOODS`. Each track is in the one
/// where it ranks highest among all of `tracks`, or in none.
fn by_mood<'a>(tracks: &[ScoredTrack], placed: &[&'a ScoredTrack]) -> [Vec<&'a ScoredTrack>; 5] {
    let mut ladders = MOODS.map(|(_, _, score)| tracks.iter().map(|track| score(&track.scores)).collect::<Vec<f32>>());
    ladders.iter_mut().for_each(|ladder| ladder.sort_unstable_by(f32::total_cmp));
    let mut moods: [Vec<&ScoredTrack>; 5] = Default::default();
    for &track in placed {
        let mut best = (0, -1.0);
        for (at, ((_, _, score), ladder)) in MOODS.iter().zip(&ladders).enumerate() {
            let rank = percentile(ladder, score(&track.scores));
            if rank > best.1 {
                best = (at, rank);
            }
        }
        if best.1 >= STANDS_OUT {
            moods[best.0].push(track);
        }
    }
    moods
}

/// The share of the others in the sorted `ladder` that `value` is above. The
/// ones level with it count as half above.
fn percentile(ladder: &[f32], value: f32) -> f32 {
    if ladder.len() < 2 {
        return 0.0;
    }
    let below = ladder.partition_point(|other| *other < value);
    let level = ladder.partition_point(|other| *other <= value) - below;
    (below as f32 + level.saturating_sub(1) as f32 / 2.0) / (ladder.len() - 1) as f32
}

/// One copy of each recording, the best one. Copies share an ISRC, a
/// recording MBID, or the artist, the title and nearly the length.
fn one_of_each(tracks: &[ScoredTrack]) -> Vec<&ScoredTrack> {
    let mut ordered: Vec<&ScoredTrack> = tracks.iter().collect();
    ordered.sort_by_key(|track| (Reverse(track.quality), track.id));
    let mut codes: HashSet<(u8, &str)> = HashSet::new();
    let mut names: HashMap<(String, String), Vec<i64>> = HashMap::new();
    ordered.retain(|track| {
        let mut known = false;
        for (kind, code) in [(0, &track.isrc), (1, &track.recording_mbid)] {
            let code = code.as_deref().unwrap_or_default().trim();
            // A copy dropped by one of its codes still lends the other to
            // the next, which may carry only that one.
            known |= !code.is_empty() && !codes.insert((kind, code));
        }
        if !track.title.trim().is_empty() && !track.artist.trim().is_empty() {
            let lengths = names.entry((track.artist_key(), track.title.trim().to_lowercase())).or_default();
            known |= lengths.iter().any(|length| (length - track.duration_ms).abs() <= SAME_LENGTH_MS);
            lengths.push(track.duration_ms);
        }
        !known
    });
    ordered
}

/// The first `PER_LIST`, at most `PER_ARTIST` by the same artist.
fn pick<'a>(ordered: impl IntoIterator<Item = &'a ScoredTrack>) -> Vec<&'a ScoredTrack> {
    let mut taken: HashMap<String, usize> = HashMap::new();
    ordered
        .into_iter()
        .filter(|track| {
            let taken = taken.entry(track.artist_key()).or_default();
            *taken += 1;
            *taken <= PER_ARTIST
        })
        .take(PER_LIST)
        .collect()
}

fn list(key: &'static str, name: String, tracks: &[&ScoredTrack]) -> GeneratedList {
    let entries = tracks
        .iter()
        .map(|track| PlaylistEntry { track_id: Some(track.id), source_id: Some(track.source_id), external_id: track.external_id.clone() })
        .collect();
    GeneratedList { key, name, entries }
}

#[cfg(test)]
mod tests;
