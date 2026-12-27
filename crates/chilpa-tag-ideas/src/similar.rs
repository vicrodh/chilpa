//! Tracks that sound like the ones that carry a tag.

use crate::dismiss::Refused;
use crate::idea::{best_copies, Idea, Reason};
use crate::Result;
use chilpa_library::store::recordings::Recordings;
use chilpa_library::store::sonic::at_once::HeardIn;
use chilpa_library::store::sonic::vector::{centre, dot};
use chilpa_library::store::tags::{tag_of_word, Tag, TagId};
use chilpa_library::Library;
use chilpa_sonic::MOODS;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// The tags looked at, the most used first.
const TAGS: usize = 5;
/// Fewer analyzed tracks with a tag than this teach nothing about it.
const FEWEST: usize = 5;
/// The most tracks a tag is learned from, spread over all it has: a few
/// hundred say as much as thousands, and each is a vector in memory.
const LEARNED_FROM: usize = 256;
/// The most tracks offered for a tag.
const OFFERED: usize = 25;

/// A tag's centre and how close its own tracks sit to it.
struct Learned<'a> {
    tag: &'a Tag,
    centre: Vec<f32>,
    threshold: f32,
}

/// What sounds like a tag, the closest first.
pub(crate) struct Near {
    tag: i64,
    tracks: Vec<(f32, HeardIn)>,
}

fn learn<'a>(library: &Library, tag: &'a Tag, own: &HashSet<i64>) -> Result<Option<Learned<'a>>> {
    let Some(model) = library.sonic_shown()? else { return Ok(None) };
    let mut own: Vec<i64> = own.iter().copied().collect();
    own.sort_unstable();
    let spread = own.iter().step_by(own.len().div_ceil(LEARNED_FROM).max(1)).copied().collect::<Vec<_>>();
    let vectors = library.sonic_vectors_of(&model, &spread)?;
    if vectors.len() < FEWEST {
        return Ok(None);
    }
    let Some(centre) = centre(vectors.iter().map(|(_, vector)| vector.as_slice())) else { return Ok(None) };
    let closeness: Vec<f32> = vectors.iter().map(|(_, vector)| dot(vector, &centre)).collect();
    let mean = closeness.iter().sum::<f32>() / closeness.len() as f32;
    let spread = (closeness.iter().map(|close| (close - mean).powi(2)).sum::<f32>() / closeness.len() as f32).sqrt();
    Ok(Some(Learned { tag, centre, threshold: mean - spread }))
}

/// What sounds like each of the listener's own most used tags, its own tracks
/// included. One pass over the vectors whatever the number of tags, with one
/// in memory at a time for each thread.
pub(crate) fn near(library: &Library, tags: &[Tag], tagged: &HashMap<i64, HashSet<i64>>) -> Result<Vec<Near>> {
    let Some(model) = library.sonic_shown()? else { return Ok(Vec::new()) };
    let none = HashSet::new();
    let uses = |tag: &Tag| tagged.get(&tag.id).map_or(0, HashSet::len);
    // The tag of a mood grows from it, and Chilpa's words are all moods.
    let moods: HashSet<TagId> = MOODS.iter().filter_map(|(key, name)| tag_of_word(tags, key, name)).map(Tag::which).collect();
    let mut own: Vec<&Tag> = tags.iter().filter(|tag| tag.word_key.is_none() && !moods.contains(&tag.which()) && uses(tag) >= FEWEST).collect();
    own.sort_by_key(|tag| Reverse(uses(tag)));
    let mut learned = Vec::new();
    for tag in own.into_iter().take(TAGS) {
        learned.extend(learn(library, tag, tagged.get(&tag.id).unwrap_or(&none))?);
    }
    if learned.is_empty() {
        return Ok(Vec::new());
    }
    let found: Vec<[Vec<(f32, HeardIn)>; TAGS]> = library.sonic_vectors_at_once(&model, |found: &mut [Vec<(f32, HeardIn)>; TAGS], heard, vector| {
        for (of, near) in learned.iter().zip(found) {
            let close = dot(vector, &of.centre);
            if close >= of.threshold {
                near.push((close, heard));
            }
        }
    })?;
    Ok(learned.iter().enumerate().map(|(at, of)| {
        let mut tracks: Vec<(f32, HeardIn)> = found.iter().flat_map(|part| &part[at]).copied().collect();
        tracks.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.track.cmp(&b.1.track)));
        Near { tag: of.tag.id, tracks }
    }).collect())
}

/// Up to 25 recordings for each tag, each by its best copy to be seen, and
/// none that a copy already carries the tag of.
pub(crate) fn similar(library: &Library, tags: &[Tag], near: Vec<Near>, tagged: &HashMap<i64, HashSet<i64>>, recordings: &Recordings, refused: &Refused) -> Result<Vec<Idea>> {
    let Some(model) = library.sonic_shown()? else { return Ok(Vec::new()) };
    let mut ideas = Vec::new();
    for Near { tag, tracks: near } in near {
        let Some(tag) = tags.iter().find(|known| known.id == tag) else { continue };
        // What has it and what was turned down go before the cut, or they
        // would leave no room for the others.
        let mut taken = refused.of_tag(tag, recordings);
        taken.extend(tagged.get(&tag.id).into_iter().flatten().map(|track| recordings.of(*track)));
        let mut tracks = Vec::new();
        for (_, heard) in near {
            if tracks.len() == OFFERED {
                break;
            }
            // One whose file has other music by now was not heard.
            let id = recordings.of(heard.track);
            if taken.contains(&id) || !library.sonic_still(&model, heard, recordings)? {
                continue;
            }
            taken.insert(id);
            tracks.extend(best_copies(library, recordings, &[id])?);
        }
        if !tracks.is_empty() {
            ideas.push(Idea::of(library, tag, Reason::Similar, tracks)?);
        }
    }
    Ok(ideas)
}
