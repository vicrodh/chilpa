//! The mood each track is in: the one it stands out in against the rest of
//! the library, or none.
//!
//! The scores themselves say little of that. A quiet library scores high in
//! relaxed from end to end, and relaxed and melancholic rise together, so the
//! same music would fill both.

use crate::turn::Turn;
use crate::{order, Result};
use chilpa_library::store::recordings::{RecordingId, Recordings};
use chilpa_library::store::sonic::moods::Rejection;
use chilpa_library::store::sonic::{Model, Scored};
use chilpa_library::store::tags::{mood_score, Suggestion, MOOD_WORDS};
use chilpa_library::Library;
use std::collections::{BTreeSet, HashMap, HashSet};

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

/// The analyzed copies of one recording and their scores, the best one first.
struct Group {
    id: RecordingId,
    copies: Vec<(i64, [f32; 6])>,
    /// Which of `MOODS` it is in.
    mood: Option<usize>,
}

impl Group {
    /// The copy that stands for it, and what it scores.
    fn best(&self) -> &(i64, [f32; 6]) {
        &self.copies[0]
    }
}

/// How far up a mood each score is, from the numbers in `MOOD_WORDS`.
fn level(scores: &[f32; 6], mood: usize) -> f32 {
    MOOD_WORDS.iter().find(|(key, ..)| *key == MOODS[mood].0).map_or(0.0, |(_, _, index)| mood_score(scores, *index))
}

fn place_of(key: &str) -> Option<usize> {
    MOODS.iter().position(|(known, _)| *known == key)
}

fn grouped(recordings: &Recordings, scored: Vec<Scored>) -> Vec<Group> {
    let scores: HashMap<i64, [f32; 6]> = scored.into_iter().map(|track| (track.track, track.scores)).collect();
    let ids: BTreeSet<RecordingId> = scores.keys().map(|track| recordings.of(*track)).collect();
    ids.into_iter()
        .map(|id| Group { id, copies: recordings.copies(id).iter().filter_map(|copy| Some((copy.track, *scores.get(&copy.track)?))).collect(), mood: None })
        // One analyzed between the two reads is there the next time.
        .filter(|group| !group.copies.is_empty())
        .collect()
}

/// What was turned down, by recording and mood.
fn turned_down(recordings: &Recordings, rejections: &[Rejection]) -> HashSet<(RecordingId, usize)> {
    let mut found = HashSet::new();
    for rejection in rejections {
        if let Some(mood) = place_of(&rejection.mood) {
            found.extend(recordings.marked(&rejection.marks).into_iter().map(|id| (id, mood)));
            found.extend(rejection.track.map(|track| (recordings.of(track), mood)));
        }
    }
    found
}

/// Puts each recording in its mood. `was` holds the mood each track had.
fn assign(groups: &mut [Group], was: &HashMap<i64, String>, turned_down: &HashSet<(RecordingId, usize)>) {
    let ladders: Vec<Vec<f32>> = (0..MOODS.len())
        .map(|mood| {
            let mut ladder: Vec<f32> = groups.iter().map(|group| level(&group.best().1, mood)).collect();
            ladder.sort_unstable_by(f32::total_cmp);
            ladder
        })
        .collect();
    for group in groups {
        let ranks: [Option<f32>; MOODS.len()] = std::array::from_fn(|mood| {
            (!turned_down.contains(&(group.id, mood))).then(|| percentile(&ladders[mood], level(&group.best().1, mood)))
        });
        let had = group.copies.iter().find_map(|(track, _)| was.get(track)).and_then(|key| place_of(key));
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
/// left to hear, and lets the other go. Says whether anything changed. What
/// was worked out waits for its `turn` to be written, and is not again.
pub(crate) fn settle(library: &Library, model: &Model, only_played: bool, turn: &Turn) -> Result<bool> {
    let mut shown = library.sonic_shown()?;
    if shown.as_ref().is_some_and(|shown| shown != model) {
        let heard = library.sonic_count(model)?;
        let before = shown.as_ref().map_or(Ok(0), |shown| library.sonic_count(shown))?;
        if heard > 0 && (heard >= before || library.sonic_finished(model, only_played)?) {
            shown = Some(model.clone());
        }
    }
    let Some(shown) = shown else { return Ok(false) };
    let changed = work_out(library, &shown, turn)?;
    if shown == *model {
        // The moods are what they are now. What is left of it goes the next
        // time they are worked out.
        if let Err(error) = turn.wait(|| library.drop_other_sonic_models(model)) {
            eprintln!("chilpa-sonic: the models before were not let go of: {error}");
        }
    }
    Ok(changed)
}

/// The same for a library that was analyzed before there were moods to keep,
/// so that nothing has to wait for the next track heard.
pub(crate) fn settle_first(library: &Library, turn: &Turn) -> Result<bool> {
    if library.sonic_shelf()?.is_some() {
        return Ok(false);
    }
    library.sonic_shown()?.map_or(Ok(false), |shown| work_out(library, &shown, turn))
}

fn work_out(library: &Library, shown: &Model, turn: &Turn) -> Result<bool> {
    loop {
        let rejections = library.sonic_rejections()?;
        let recordings = library.recordings()?;
        let mut groups = grouped(&recordings, library.sonic_scored(shown)?);
        assign(&mut groups, &library.sonic_moods()?, &turned_down(&recordings, &rejections));
        let mut moods: HashMap<i64, &str> = HashMap::new();
        for group in &groups {
            if let Some(mood) = group.mood {
                moods.extend(group.copies.iter().map(|(track, _)| (*track, MOODS[mood].0)));
            }
        }
        // One turned down meanwhile starts it over.
        if let Some(changed) = turn.wait(|| library.set_sonic_moods(shown, &moods, &rejections))? {
            return Ok(changed);
        }
    }
}

/// The analyzed recordings, each with its mood: the one kept, or worked out
/// here before any was.
fn shelf(library: &Library) -> Result<(Recordings, Vec<Group>)> {
    let Some(model) = library.sonic_shown()? else { return Ok(Default::default()) };
    let recordings = library.recordings()?;
    let mut groups = grouped(&recordings, library.sonic_scored(&model)?);
    let kept = library.sonic_moods()?;
    if library.sonic_shelf()?.is_none() {
        assign(&mut groups, &kept, &turned_down(&recordings, &library.sonic_rejections()?));
    } else {
        for group in &mut groups {
            group.mood = group.copies.iter().find_map(|(track, _)| kept.get(track)).and_then(|key| place_of(key));
        }
    }
    Ok((recordings, groups))
}

/// The groups of one mood, the ones that stand out the most first.
fn members(groups: &[Group], mood: usize) -> Vec<&Group> {
    let mut members: Vec<&Group> = groups.iter().filter(|group| group.mood == Some(mood)).collect();
    let score = |group: &Group| level(&group.best().1, mood);
    members.sort_by(|a, b| score(b).total_cmp(&score(a)).then(a.best().0.cmp(&b.best().0)));
    members
}

/// The five moods: how many tracks each has, and four covers.
pub fn moods(library: &Library) -> Result<Vec<MoodCard>> {
    let (_, groups) = shelf(library)?;
    MOODS
        .iter()
        .enumerate()
        .map(|(mood, (key, name))| {
            let members = members(&groups, mood);
            let first: Vec<i64> = members.iter().take(COVERS * 25).map(|group| group.best().0).collect();
            Ok(MoodCard { key, name, tracks: members.len(), enough: members.len() >= FEWEST, covers: library.sonic_covers(&first, COVERS)? })
        })
        .collect()
}

/// One mood: its tracks, and the order to play them in, shuffled by `seed`.
pub fn mood(library: &Library, key: &str, seed: u64) -> Result<Mood> {
    let Some(at) = place_of(key) else { return Ok(Mood::default()) };
    let (recordings, groups) = shelf(library)?;
    let mut tracks = Vec::new();
    let mut artists = Vec::new();
    for group in members(&groups, at) {
        // One it was heard in can play, so there is always a best.
        let mut here = recordings.copies(group.id).iter().filter(|copy| copy.playable_here);
        let Some(best) = here.next() else { continue };
        tracks.push(Entry { track: best.track, copies: 1 + here.count() });
        artists.push((best.track, best.artist));
    }
    Ok(Mood { tracks, play: order::shuffled(&artists, seed) })
}

/// The mood of each of these tracks that is in one, as they were last worked
/// out. It only looks them up, so a menu can wait for it.
pub fn moods_of(library: &Library, tracks: &[i64]) -> Result<HashMap<i64, &'static str>> {
    let kept = library.sonic_moods_of(tracks)?;
    Ok(kept.into_iter().filter_map(|(track, key)| Some((track, MOODS[place_of(&key)?].0))).collect())
}

/// Every analyzed track that is in a mood and does not carry its word yet,
/// for Tags to offer.
pub fn suggestions(library: &Library) -> Result<Vec<Suggestion>> {
    let already = library.word_members()?;
    let mut found = Vec::new();
    for group in shelf(library)?.1 {
        let Some(mood) = group.mood else { continue };
        let key = MOODS[mood].0;
        for (track, scores) in group.copies {
            if !already.get(key).is_some_and(|tracks| tracks.contains(&track)) {
                found.push(Suggestion { tag_key: key.to_string(), reason: "mood", track, score: level(&scores, mood) });
            }
        }
    }
    Ok(found)
}

/// "Not this one": takes a track's recording out of a mood for good, every
/// copy of it, whatever model hears it later. `false` when there is no such
/// mood or track.
pub fn reject(library: &Library, key: &str, track: i64) -> Result<bool> {
    if place_of(key).is_none() {
        return Ok(false);
    }
    let Some(recording) = library.recording_of(track)? else { return Ok(false) };
    let copies: Vec<i64> = recording.copies.iter().map(|copy| copy.track).collect();
    library.reject_sonic(key, track, &copies)?;
    Ok(true)
}

/// Takes that back, and the recording is in the mood again. `false` when it
/// was not turned down.
pub fn undo(library: &Library, key: &str, track: i64) -> Result<bool> {
    let Some(recording) = library.recording_of(track)? else { return Ok(false) };
    // What is put back joins the others, so they have to be there.
    settle_first(library, &Turn::at_once())?;
    let rejections: Vec<i64> = library.sonic_rejections()?.into_iter()
        .filter(|rejection| rejection.mood == key && (rejection.track.is_some_and(|track| recording.holds(track)) || recording.is_marked(&rejection.marks)))
        .map(|rejection| rejection.id).collect();
    if rejections.is_empty() {
        return Ok(false);
    }
    let Some(model) = library.sonic_shown()? else { return library.restore_sonic(&rejections, &Model::new("", 0), key, &[]).map(|()| true) };
    let here: Vec<i64> = recording.here().map(|copy| copy.track).collect();
    let analyzed: Vec<i64> = library.sonic_vectors_of(&model, &here)?.into_iter().map(|(track, _)| track).collect();
    library.restore_sonic(&rejections, &model, key, &analyzed)?;
    Ok(true)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod recording_tests;
