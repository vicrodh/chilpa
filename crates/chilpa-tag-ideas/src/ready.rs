//! The moods as tags to be, and "Ready to become tags".

use crate::dismiss::Refused;
use crate::idea::{by_name, covers, Idea, Reason};
use crate::Result;
use chilpa_library::store::recordings::{RecordingId, Recordings};
use chilpa_library::store::tags::Tag;
use chilpa_library::Library;
use chilpa_sonic::{shelves, shuffled, Learned, FEWEST};
use std::collections::{HashMap, HashSet};

/// The most ideas in "Ready to become tags".
const READY: usize = 3;

/// What each mood has that its tag does not, in the order of the moods. A
/// mood with fewer than 20 tracks is not offered, nor one that is no tag yet
/// while fewer than 20 are left of it. The ones that stand out the most come
/// first.
pub(crate) fn moods(library: &Library, learned: Learned, tags: &[Tag], tagged: &HashMap<i64, HashSet<i64>>, recordings: &Recordings, refused: &Refused) -> Result<Vec<Idea>> {
    let mut ideas = Vec::new();
    for mood in shelves(library, recordings, learned)? {
        if mood.tracks.len() < FEWEST {
            continue;
        }
        let tag = tags.iter().find(|tag| tag.word_key.as_deref() == Some(mood.key));
        let own = tag.and_then(|tag| tagged.get(&tag.id));
        let mut out: HashSet<RecordingId> = tag.map_or_else(|| refused.of(mood.key, recordings), |tag| refused.of_tag(tag, recordings));
        out.extend(own.into_iter().flatten().map(|track| recordings.of(*track)));
        let mut left: Vec<i64> = mood.tracks.iter().map(|entry| entry.track).filter(|track| !out.contains(&recordings.of(*track))).collect();
        let hidden = library.blacklist_hidden_tracks(&left)?;
        left.retain(|track| !hidden.contains(track));
        let fewest = if own.is_some() { 1 } else { FEWEST };
        if left.len() < fewest {
            continue;
        }
        ideas.push(Idea {
            key: mood.key.to_string(),
            tag: tag.map(|tag| tag.id),
            name: tag.map_or_else(|| mood.name.to_string(), |tag| tag.name.clone()),
            word: Some(mood.key.to_string()),
            reason: Reason::Mood,
            covers: covers(library, &left)?,
            tracks: left,
        });
    }
    Ok(ideas)
}

/// Puts the tracks in the order Play takes a mood.
pub(crate) fn shuffle(ideas: &mut [Idea], recordings: &Recordings, seed: u64) {
    // Each of a large library takes some hundredths of a second.
    std::thread::scope(|scope| {
        for idea in ideas.iter_mut().filter(|idea| idea.reason == Reason::Mood) {
            scope.spawn(move || idea.tracks = shuffled(recordings, std::mem::take(&mut idea.tracks), seed));
        }
    });
}

/// Up to three: more for the tags there are, and then the moods that are
/// none, the ones with the most tracks first.
pub(crate) fn ready(mut ideas: Vec<Idea>) -> Vec<Idea> {
    ideas.sort_by(|a, b| a.tag.is_none().cmp(&b.tag.is_none()).then(b.tracks.len().cmp(&a.tracks.len())).then_with(|| by_name(a, b)));
    ideas.truncate(READY);
    ideas
}
