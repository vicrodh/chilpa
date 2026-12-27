//! The moods as tags to be, and "Ready to become tags".

use crate::dismiss::Refused;
use crate::idea::{best_copies, by_name, covers, Idea, Reason};
use crate::Result;
use chilpa_library::store::recordings::{RecordingId, Recordings};
use chilpa_library::store::tags::{tag_of_word, Tag};
use chilpa_library::Library;
use chilpa_sonic::{shelves, shuffled, Learned, FEWEST, MOODS};
use std::collections::{HashMap, HashSet};

/// The most ideas in "Ready to become tags".
const READY: usize = 3;

/// What each mood has that its tag does not, in the order of the moods. A
/// mood with fewer than 20 tracks is not offered, nor one that is no tag yet
/// while fewer than 20 are left of it. The ones that stand out the most come
/// first.
pub(crate) fn moods(library: &Library, tags: &[Tag], tagged: &HashMap<i64, HashSet<i64>>, recordings: &Recordings, refused: &Refused) -> Result<Vec<Idea>> {
    let mut ideas = Vec::new();
    for mood in shelves(library, recordings, Learned::read(library)?)? {
        if mood.tracks.len() < FEWEST {
            continue;
        }
        let tag = tag_of_word(tags, mood.key, mood.name);
        let own = tag.and_then(|tag| tagged.get(&tag.id));
        let mut out = refused.of(mood.key, recordings);
        out.extend(tag.into_iter().flat_map(|tag| refused.of_tag(tag, recordings)));
        out.extend(own.into_iter().flatten().map(|track| recordings.of(*track)));
        let left: Vec<RecordingId> = mood.tracks.iter().map(|entry| recordings.of(entry.track)).filter(|id| !out.contains(id)).collect();
        let left = best_copies(library, recordings, &left)?;
        let fewest = if tag.is_some() { 1 } else { FEWEST };
        if left.len() < fewest {
            continue;
        }
        ideas.push(Idea {
            key: mood.key.to_string(),
            tag: tag.map(Tag::which),
            name: tag.map_or_else(|| mood.name.to_string(), |tag| tag.name.clone()),
            word: tag.map_or_else(|| Some(mood.key.to_string()), |tag| tag.word_key.clone()),
            reason: Reason::Mood,
            covers: covers(library, &left)?,
            tracks: left,
        });
    }
    Ok(ideas)
}

/// Puts the tracks in the order Play takes a mood.
pub(crate) fn shuffle(ideas: &mut [Idea], recordings: &Recordings, seed: u64) {
    for idea in ideas.iter_mut().filter(|idea| idea.reason == Reason::Mood) {
        idea.tracks = shuffled(recordings, std::mem::take(&mut idea.tracks), seed);
    }
}

/// Whether a mood could be among the three, beside `others` for the tags there
/// are. One that is no tag goes after them, so its scores need not be read
/// once they are enough.
pub(crate) fn moods_count(tags: &[Tag], others: usize) -> bool {
    others < READY || MOODS.iter().any(|(key, name)| tag_of_word(tags, key, name).is_some())
}

/// Up to three: more for the tags there are, and then the moods that are
/// none, the ones with the most tracks first.
pub(crate) fn ready(mut ideas: Vec<Idea>) -> Vec<Idea> {
    ideas.sort_by(|a, b| a.tag.is_none().cmp(&b.tag.is_none()).then(b.tracks.len().cmp(&a.tracks.len())).then_with(|| by_name(a, b)));
    ideas.truncate(READY);
    ideas
}
