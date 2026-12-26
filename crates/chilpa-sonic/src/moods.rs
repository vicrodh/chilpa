//! The mood each track is in: the one it stands out in against the rest of
//! the library, or none.
//!
//! The scores themselves say little of that. A quiet library scores high in
//! relaxed from end to end, and relaxed and melancholic rise together, so the
//! same music would fill both.

use crate::recordings::{copies, Recordings};
use crate::{order, Result};
use chilpa_library::store::sonic::copies::Recording;
use chilpa_library::store::sonic::moods::Rejection;
use chilpa_library::store::sonic::{Model, Scored};
use chilpa_library::store::tags::{mood_score, Suggestion, MOOD_WORDS};
use chilpa_library::Library;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// The moods in the order they are shown, by the key Tags knows them by, with
/// their names in English.
pub const MOODS: [(&str, &str); 5] =
    [("mood.sad", "Melancholic"), ("mood.relaxed", "Relaxed"), ("mood.aggressive", "Intense"), ("mood.happy", "Happy"), ("mood.party", "Party")];

/// A mood with fewer tracks than this is not offered yet.
pub const FEWEST: usize = 20;
/// The share of the library a track has to be above in its best mood.
const STANDS_OUT: f32 = 0.70;
/// How much more it has to stand out in another mood to move there, so it
/// does not jump back and forth as the library is analyzed.
const MARGIN: f32 = 0.05;
const COVERS: usize = 4;

/// One mood on the shelf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoodCard {
    pub key: &'static str,
    /// In English; whoever shows it translates it.
    pub name: &'static str,
    /// Its tracks, one per recording.
    pub tracks: usize,
    /// Whether they are enough to offer it.
    pub enough: bool,
    pub covers: Vec<String>,
}

/// A recording in a mood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its best copy.
    pub track: i64,
    /// How many copies of it can play.
    pub copies: usize,
}

/// A mood opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mood {
    /// Its recordings, the ones that stand out the most first.
    pub tracks: Vec<Entry>,
    /// The same tracks in the order Play takes them.
    pub play: Vec<i64>,
}

/// The analyzed copies of one recording, the best one first.
struct Group {
    copies: Vec<Scored>,
    /// Which of `MOODS` it is in.
    mood: Option<usize>,
}

/// How far up a mood each score is, from the numbers in `MOOD_WORDS`.
fn level(scores: &[f32; 6], mood: usize) -> f32 {
    MOOD_WORDS.iter().find(|(key, ..)| *key == MOODS[mood].0).map_or(0.0, |(_, _, index)| mood_score(scores, *index))
}

fn place_of(key: &str) -> Option<usize> {
    MOODS.iter().position(|(known, _)| *known == key)
}

fn grouped(mut scored: Vec<Scored>) -> Vec<Group> {
    scored.sort_by_key(|track| (Reverse(track.recording.quality), track.recording.track));
    let mut recordings = Recordings::default();
    let mut groups: Vec<Group> = Vec::new();
    for track in scored {
        let at = recordings.place(&track.recording);
        match groups.get_mut(at) {
            Some(group) => group.copies.push(track),
            None => groups.push(Group { copies: vec![track], mood: None }),
        }
    }
    groups
}

/// Puts each recording in its mood. `was` holds the mood each track had.
fn assign(groups: &mut [Group], was: &HashMap<i64, String>, rejections: &[Rejection]) {
    let ladders: Vec<Vec<f32>> = (0..MOODS.len())
        .map(|mood| {
            let mut ladder: Vec<f32> = groups.iter().map(|group| level(&group.copies[0].scores, mood)).collect();
            ladder.sort_unstable_by(f32::total_cmp);
            ladder
        })
        .collect();
    let mut turned_down: Vec<Recordings> = MOODS.iter().map(|_| Recordings::default()).collect();
    for rejection in rejections {
        if let Some(mood) = place_of(&rejection.mood) {
            turned_down[mood].place(&rejection.recording);
        }
    }
    for group in groups {
        let ranks: [Option<f32>; MOODS.len()] = std::array::from_fn(|mood| {
            let refused = group.copies.iter().any(|copy| turned_down[mood].find(&copy.recording).is_some());
            (!refused).then(|| percentile(&ladders[mood], level(&group.copies[0].scores, mood)))
        });
        let had = group.copies.iter().find_map(|copy| was.get(&copy.recording.track)).and_then(|key| place_of(key));
        group.mood = choose(&ranks, had);
    }
}

/// The mood with the highest rank if it stands out, keeping the one it had
/// while no other beats it by `MARGIN`.
fn choose(ranks: &[Option<f32>; MOODS.len()], had: Option<usize>) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (mood, rank) in ranks.iter().enumerate() {
        if let Some(rank) = rank.filter(|rank| best.is_none_or(|(_, most)| *rank > most)) {
            best = Some((mood, rank));
        }
    }
    let (mood, rank) = best?;
    if let Some((had, kept)) = had.and_then(|had| ranks[had].map(|kept| (had, kept))) {
        if rank - kept < MARGIN && kept >= STANDS_OUT - MARGIN {
            return Some(had);
        }
    }
    (rank >= STANDS_OUT).then_some(mood)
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

/// What each track is in, worked out again and kept. Shows `model` in place
/// of the one shown until now once it has heard as many tracks, or has none
/// left to hear, and lets the other go. Says whether anything changed.
pub(crate) fn settle(library: &Library, model: &Model, only_played: bool) -> Result<bool> {
    let mut shown = library.sonic_shown()?;
    if shown.as_ref().is_some_and(|shown| shown != model) {
        let heard = library.sonic_count(model)?;
        let before = shown.as_ref().map_or(Ok(0), |shown| library.sonic_count(shown))?;
        if heard > 0 && (heard >= before || library.sonic_finished(model, only_played)?) {
            shown = Some(model.clone());
        }
    }
    let Some(shown) = shown else { return Ok(false) };
    let changed = work_out(library, &shown)?;
    if shown == *model {
        library.drop_other_sonic_models(model)?;
    }
    Ok(changed)
}

/// The same for a library that was analyzed before there were moods to keep,
/// so that nothing has to wait for the next track heard.
pub(crate) fn settle_first(library: &Library) -> Result<bool> {
    match library.sonic_shown()? {
        Some(shown) if !library.sonic_moods_of(&[])?.1 => work_out(library, &shown),
        _ => Ok(false),
    }
}

fn work_out(library: &Library, shown: &Model) -> Result<bool> {
    loop {
        let rejections = library.sonic_rejections()?;
        let mut groups = grouped(library.sonic_scored(shown)?);
        assign(&mut groups, &library.sonic_moods()?, &rejections);
        let mut moods: HashMap<i64, &str> = HashMap::new();
        for group in &groups {
            if let Some(mood) = group.mood {
                moods.extend(group.copies.iter().map(|copy| (copy.recording.track, MOODS[mood].0)));
            }
        }
        // One turned down meanwhile starts it over.
        if let Some(changed) = library.set_sonic_moods(shown, &moods, &rejections)? {
            return Ok(changed);
        }
    }
}

/// The analyzed recordings, each with its mood: the one kept, or worked out
/// here before any was.
fn shelf(library: &Library) -> Result<Vec<Group>> {
    let Some(model) = library.sonic_shown()? else { return Ok(Vec::new()) };
    let mut groups = grouped(library.sonic_scored(&model)?);
    let kept = library.sonic_moods()?;
    if kept.is_empty() {
        assign(&mut groups, &kept, &library.sonic_rejections()?);
    } else {
        for group in &mut groups {
            group.mood = group.copies.iter().find_map(|copy| kept.get(&copy.recording.track)).and_then(|key| place_of(key));
        }
    }
    Ok(groups)
}

/// The groups of one mood, the ones that stand out the most first.
fn members(groups: &[Group], mood: usize) -> Vec<&Group> {
    let mut members: Vec<&Group> = groups.iter().filter(|group| group.mood == Some(mood)).collect();
    let score = |group: &Group| level(&group.copies[0].scores, mood);
    members.sort_by(|a, b| score(b).total_cmp(&score(a)).then(a.copies[0].recording.track.cmp(&b.copies[0].recording.track)));
    members
}

/// The five moods: how many tracks each has, and four covers.
pub fn moods(library: &Library) -> Result<Vec<MoodCard>> {
    let groups = shelf(library)?;
    MOODS
        .iter()
        .enumerate()
        .map(|(mood, (key, name))| {
            let members = members(&groups, mood);
            let first: Vec<i64> = members.iter().take(COVERS * 25).map(|group| group.copies[0].recording.track).collect();
            Ok(MoodCard { key, name, tracks: members.len(), enough: members.len() >= FEWEST, covers: library.sonic_covers(&first, COVERS)? })
        })
        .collect()
}

/// One mood: its tracks, and the order to play them in, shuffled by `seed`.
pub fn mood(library: &Library, key: &str, seed: u64) -> Result<Mood> {
    let Some(at) = place_of(key) else { return Ok(Mood::default()) };
    let groups = shelf(library)?;
    let mut tracks = Vec::new();
    let mut artists = Vec::new();
    for group in members(&groups, at) {
        let recording = &group.copies[0].recording;
        let copies = copies(library, recording)?;
        let track = copies.first().map_or(recording.track, |best| best.track);
        tracks.push(Entry { track, copies: copies.len().max(1) });
        artists.push((track, recording.artist_key()));
    }
    Ok(Mood { tracks, play: order::shuffled(&artists, seed) })
}

/// The mood of each of these tracks that is in one.
pub fn moods_of(library: &Library, tracks: &[i64]) -> Result<HashMap<i64, &'static str>> {
    let (kept, any) = library.sonic_moods_of(tracks)?;
    if any {
        return Ok(kept.into_iter().filter_map(|(track, key)| Some((track, MOODS[place_of(&key)?].0))).collect());
    }
    let wanted: HashSet<i64> = tracks.iter().copied().collect();
    let mut found = HashMap::new();
    for group in shelf(library)? {
        if let Some(mood) = group.mood {
            found.extend(group.copies.iter().map(|copy| copy.recording.track).filter(|track| wanted.contains(track)).map(|track| (track, MOODS[mood].0)));
        }
    }
    Ok(found)
}

/// Every analyzed track that is in a mood and does not carry its word yet,
/// for Tags to offer.
pub fn suggestions(library: &Library) -> Result<Vec<Suggestion>> {
    let already = library.word_members()?;
    let mut found = Vec::new();
    for group in shelf(library)? {
        let Some(mood) = group.mood else { continue };
        let key = MOODS[mood].0;
        for copy in &group.copies {
            let track = copy.recording.track;
            if !already.get(key).is_some_and(|tracks| tracks.contains(&track)) {
                found.push(Suggestion { tag_key: key.to_string(), reason: "mood", track, score: level(&copy.scores, mood) });
            }
        }
    }
    Ok(found)
}

/// "Not this one": takes a track's recording out of a mood for good, every
/// copy of it, whatever model hears it later. `false` when there is no such
/// mood or track.
pub fn reject(library: &Library, key: &str, track: i64) -> Result<bool> {
    let Some((recording, ids)) = place_of(key).map(|_| with_copies(library, track)).transpose()?.flatten() else { return Ok(false) };
    library.reject_sonic(key, &recording, &ids)?;
    Ok(true)
}

/// Takes that back, and the recording is in the mood again. `false` when it
/// was not turned down.
pub fn undo(library: &Library, key: &str, track: i64) -> Result<bool> {
    let Some((recording, ids)) = with_copies(library, track)? else { return Ok(false) };
    // What is put back joins the others, so they have to be there.
    settle_first(library)?;
    let mut one = Recordings::default();
    one.place(&recording);
    let rejections: Vec<i64> = library.sonic_rejections()?.into_iter()
        .filter(|rejection| rejection.mood == key && one.find(&rejection.recording).is_some()).map(|rejection| rejection.id).collect();
    if rejections.is_empty() {
        return Ok(false);
    }
    let Some(model) = library.sonic_shown()? else { return library.restore_sonic(&rejections, &Model::new("", 0), key, &[]).map(|()| true) };
    let analyzed: Vec<i64> = library.sonic_vectors_of(&model, &ids)?.into_iter().map(|(track, _)| track).collect();
    library.restore_sonic(&rejections, &model, key, &analyzed)?;
    Ok(true)
}

fn with_copies(library: &Library, track: i64) -> Result<Option<(Recording, Vec<i64>)>> {
    let Some(recording) = library.recordings_of(&[track])?.pop() else { return Ok(None) };
    let ids = copies(library, &recording)?.into_iter().map(|copy| copy.track).collect();
    Ok(Some((recording, ids)))
}

#[cfg(test)]
mod tests;
