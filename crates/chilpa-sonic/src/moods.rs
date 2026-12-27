//! The mood each track is in: the one it stands out in against the rest of
//! the library, or none.
//!
//! The scores themselves say little of that. A quiet library scores high in
//! relaxed from end to end, and relaxed and melancholic rise together, so the
//! same music would fill both.

use crate::turn::Turn;
use crate::{order, Result};
use chilpa_library::store::recordings::{RecordingId, Recordings};
use chilpa_library::store::sonic::at_once::HeardIn;
use chilpa_library::store::sonic::moods::Rejection;
use chilpa_library::store::sonic::{Model, Scored};
use chilpa_library::store::tags::{mood_score, Suggestion, MOOD_WORDS};
use chilpa_library::Library;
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

/// One mood with everything in it, for whoever offers its tracks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    pub key: &'static str,
    /// In English; whoever shows it translates it.
    pub name: &'static str,
    /// Its recordings, the ones that stand out the most first.
    pub tracks: Vec<Entry>,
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
    // They come by track.
    let scores = |track: i64| scored.binary_search_by_key(&track, |scored| scored.track).ok().map(|at| scored[at].scores);
    let mut ids: Vec<RecordingId> = scored.iter().map(|track| recordings.of(track.track)).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .map(|id| Group { id, copies: recordings.copies(id).iter().filter_map(|copy| Some((copy.track, scores(copy.track)?))).collect(), mood: None })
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
fn assign(groups: &mut [Group], was: impl Fn(i64) -> Option<usize>, turned_down: &HashSet<(RecordingId, usize)>) {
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
        let had = group.copies.iter().find_map(|(track, _)| was(*track));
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
        let was = library.sonic_moods()?;
        assign(&mut groups, |track| was.get(&track).and_then(|key| place_of(key)), &turned_down(&recordings, &rejections));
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

/// Every recording, and the analyzed ones with their moods.
fn shelf(library: &Library) -> Result<(Recordings, Vec<Group>)> {
    if library.sonic_shown()?.is_none() {
        return Ok(Default::default());
    }
    let recordings = library.recordings_at_once()?;
    let groups = Learned::read(library)?.shelf(library, &recordings)?;
    Ok((recordings, groups))
}

/// What the moods are told from, apart from the recordings: whoever is in a
/// hurry reads the two at once.
#[derive(Default)]
pub struct Learned {
    model: Option<Model>,
    scores: Vec<(HeardIn, [f32; 6])>,
    /// The mood each track was last put in, by track.
    kept: Vec<(i64, usize)>,
    /// What was turned down, when the moods are still to be worked out.
    unsettled: Option<Vec<Rejection>>,
}

impl Learned {
    pub fn read(library: &Library) -> Result<Self> {
        let Some(model) = library.sonic_shown()? else { return Ok(Self::default()) };
        let unsettled = if library.sonic_shelf()?.is_none() { Some(library.sonic_rejections()?) } else { None };
        let mut kept = Vec::new();
        library.each_sonic_mood(|track, key| kept.extend(place_of(key).map(|mood| (track, mood))))?;
        Ok(Self { scores: library.sonic_scores_at_once(&model)?, model: Some(model), kept, unsettled })
    }

    /// The analyzed recordings, each with its mood: the one kept, or worked
    /// out here before any was.
    fn shelf(self, library: &Library, recordings: &Recordings) -> Result<Vec<Group>> {
        let Some(model) = self.model else { return Ok(Vec::new()) };
        let mut groups = grouped(recordings, library.sonic_scored_still(&model, self.scores, recordings)?);
        let kept = |track: i64| self.kept.binary_search_by_key(&track, |(track, _)| *track).ok().map(|at| self.kept[at].1);
        if let Some(rejections) = self.unsettled {
            assign(&mut groups, kept, &turned_down(recordings, &rejections));
        } else {
            for group in &mut groups {
                group.mood = group.copies.iter().find_map(|(track, _)| kept(*track));
            }
        }
        Ok(groups)
    }
}

/// The groups of one mood, the ones that stand out the most first.
fn members(groups: &[Group], mood: usize) -> Vec<&Group> {
    let score = |group: &Group| level(&group.best().1, mood);
    let mut members: Vec<(f32, &Group)> = groups.iter().filter(|group| group.mood == Some(mood)).map(|group| (score(group), group)).collect();
    members.sort_unstable_by(|(a, one), (b, other)| b.total_cmp(a).then(one.best().0.cmp(&other.best().0)));
    members.into_iter().map(|(_, group)| group).collect()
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
    let tracks = entries(&recordings, &groups, at);
    let play = shuffled(&recordings, tracks.iter().map(|entry| entry.track), seed);
    Ok(Mood { tracks, play })
}

fn entries(recordings: &Recordings, groups: &[Group], mood: usize) -> Vec<Entry> {
    let entry = |group: &Group| {
        // One it was heard in can play, so there is always a best.
        let mut here = recordings.copies(group.id).iter().filter(|copy| copy.playable_here);
        Some(Entry { track: here.next()?.track, copies: 1 + here.count() })
    };
    members(groups, mood).into_iter().filter_map(entry).collect()
}

/// The five moods with all their tracks, for whoever has read the recordings
/// and needs them for more than this.
pub fn shelves(library: &Library, recordings: &Recordings, learned: Learned) -> Result<Vec<Shelf>> {
    let groups = learned.shelf(library, recordings)?;
    Ok(MOODS.iter().enumerate().map(|(mood, (key, name))| Shelf { key, name, tracks: entries(recordings, &groups, mood) }).collect())
}

/// These tracks in the order Play takes a mood: shuffled by `seed`, and no
/// artist filling a stretch.
pub fn shuffled(recordings: &Recordings, tracks: impl IntoIterator<Item = i64>, seed: u64) -> Vec<i64> {
    let artist = |track| recordings.copy(track).map_or(0, |copy| copy.artist);
    let artists: Vec<(i64, u64)> = tracks.into_iter().map(|track| (track, artist(track))).collect();
    order::shuffled(&artists, seed)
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
