//! Chilpa's words for the moods, and the tracks that sound like some others.
//! What is offered of either for a tag, `chilpa-tag-ideas` says.

use crate::store::sonic::vector::{centre, dot};
use crate::store::query::Node;
use crate::store::Library;
use std::collections::HashSet;

/// Chilpa's mood words: the key kept in `tags.word_key`, the name in
/// English (shown translated) and the score it reads. `mood.party` reads
/// party and danceability together.
pub const MOOD_WORDS: [(&str, &str, usize); 5] = [
    ("mood.relaxed", "Relaxed", 2),
    ("mood.happy", "Happy", 0),
    ("mood.sad", "Melancholic", 1),
    ("mood.party", "Party", 4),
    ("mood.aggressive", "Intense", 3),
];

/// Fewer analyzed tracks than this say nothing together.
const MIN_MEMBERS: usize = 5;

/// A mood word's score among the analyzer's six.
pub fn mood_score(scores: &[f32; 6], index: usize) -> f32 {
    if index == 4 { (scores[4] + scores[5]) / 2.0 } else { scores[index] }
}

impl Library {
    /// The closest `limit` of these, one of each recording, and none of a
    /// recording that `taken` holds a copy of.
    fn one_of_each(&self, mut near: Vec<(f32, i64)>, mut taken: HashSet<i64>, limit: usize) -> rusqlite::Result<Vec<(f32, i64)>> {
        near.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut out = Vec::new();
        for (score, track) in near {
            if out.len() == limit {
                break;
            }
            if taken.contains(&track) {
                continue;
            }
            let copies = self.recording_of(track)?.map(|recording| recording.copies).unwrap_or_default();
            if !copies.iter().any(|copy| taken.contains(&copy.track)) {
                out.push((score, track));
            }
            taken.extend(copies.iter().map(|copy| copy.track));
        }
        Ok(out)
    }

    /// Up to `limit` library tracks that sound like `seeds`, closest first,
    /// one of each recording and none of what a seed or an excluded one is a
    /// copy of. Each comes with the seed it sits nearest to, and all were
    /// heard by one model. `None`
    /// when fewer than `MIN_MEMBERS` seeds are analyzed: a centre of so few
    /// says nothing. Only tracks a plugin may be given come back
    /// (`library_ids`), inside `within` when there is one.
    pub fn similar_to(&self, seeds: &[i64], within: Option<&Node>, exclude: &HashSet<i64>, limit: usize) -> rusqlite::Result<Option<(usize, Vec<(i64, i64)>)>> {
        let Some(model) = self.sonic_shown()? else { return Ok(None) };
        let known = self.sonic_vectors_of(&model, seeds)?;
        if known.len() < MIN_MEMBERS {
            return Ok(None);
        }
        let Some(centre) = centre(known.iter().map(|(_, vector)| vector.as_slice())) else { return Ok(None) };
        let inside: HashSet<i64> = self.library_ids(within)?.into_iter().collect();
        let taken: HashSet<i64> = seeds.iter().chain(exclude).copied().collect();
        let mut near: Vec<(f32, i64)> = Vec::new();
        self.sonic_vectors(&model, |track, vector| {
            if !taken.contains(&track) && inside.contains(&track) {
                near.push((dot(vector, &centre), track));
            }
        })?;
        let found: Vec<i64> = self.one_of_each(near, taken, limit.max(1))?.into_iter().map(|(_, track)| track).collect();
        let nearest = |vector: &[f32]| known.iter().max_by(|a, b| dot(&a.1, vector).total_cmp(&dot(&b.1, vector))).map_or(0, |(id, _)| *id);
        let found = self.sonic_vectors_of(&model, &found)?.into_iter().map(|(track, vector)| (track, nearest(&vector))).collect();
        Ok(Some((known.len(), found)))
    }
}
