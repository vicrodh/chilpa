//! "Same recording, no tag yet": the other copies of what carries a tag.

use crate::dismiss::Refused;
use crate::idea::{by_name, Idea, Reason};
use crate::Result;
use chilpa_library::store::recordings::{RecordingId, Recordings};
use chilpa_library::store::tags::Tag;
use chilpa_library::Library;
use std::collections::{HashMap, HashSet};

/// One idea for each tag that some copy lacks, by name.
pub(crate) fn copies(library: &Library, tags: &[Tag], tagged: &HashMap<i64, HashSet<i64>>, recordings: &Recordings, refused: &Refused) -> Result<Vec<Idea>> {
    let none = HashSet::new();
    let mut coded: HashMap<i64, HashSet<RecordingId>> = HashMap::new();
    for (tag, isrc) in library.tagged_codes()? {
        // Of a source item its length is not known, and a code may be on
        // several songs: it counts when a single recording here has it.
        let here: HashSet<RecordingId> = library.tracks_with_code(&isrc)?.into_iter().map(|track| recordings.of(track)).collect();
        if here.len() == 1 {
            coded.entry(tag).or_default().extend(here);
        }
    }
    let mut ideas = Vec::new();
    for tag in tags {
        let own = tagged.get(&tag.id).unwrap_or(&none);
        let mut wanted: HashSet<RecordingId> = own.iter().map(|track| recordings.of(*track)).collect();
        wanted.extend(coded.get(&tag.id).into_iter().flatten());
        let turned_down = refused.of_tag(tag, recordings);
        let lacking: Vec<i64> = wanted.difference(&turned_down).flat_map(|id| recordings.copies(*id)).map(|copy| copy.track).filter(|track| !own.contains(track)).collect();
        let tracks = library.tracks_to_offer(&lacking)?;
        if !tracks.is_empty() {
            ideas.push(Idea::of(library, tag, Reason::Copy, tracks)?);
        }
    }
    ideas.sort_by(by_name);
    Ok(ideas)
}
