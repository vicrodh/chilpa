//! Chilpa's own words for a selection of tracks.

use crate::names::word_label;
use crate::Result;
use chilpa_library::store::tags::{tag_of_word, MOOD_WORDS};
use chilpa_library::Library;
use serde_json::{json, Value};
use std::collections::HashSet;

/// The most moods offered for a selection.
const OFFERED: usize = 3;

/// The words of the moods the tracks are in, that not all of those carry yet.
pub fn words_for(library: &Library, tracks: &[i64]) -> Result<Vec<&'static str>> {
    if tracks.is_empty() {
        return Ok(Vec::new());
    }
    let (moods, tags, tagged) = (chilpa_sonic::moods_of(library, tracks)?, library.tag_words()?, library.tagged_tracks()?);
    let left: HashSet<&str> = moods.into_iter().filter(|(track, key)| {
        let word = MOOD_WORDS.iter().find(|(known, _, _)| known == key);
        let tag = word.and_then(|(_, name, _)| tag_of_word(&tags, key, name));
        !tag.and_then(|tag| tagged.get(&tag.id)).is_some_and(|own| own.contains(track))
    }).map(|(_, key)| key).collect();
    Ok(MOOD_WORDS.iter().map(|(key, _, _)| *key).filter(|key| left.contains(key)).take(OFFERED).collect())
}

/// The five words, to be put on whatever is selected, but for the ones all of
/// it carries by a tag in `everywhere`.
pub fn words(library: &Library, everywhere: &[i64]) -> Result<Value> {
    let tags = library.tag_words()?;
    Ok(MOOD_WORDS.iter()
        .filter(|(key, name, _)| !tag_of_word(&tags, key, name).is_some_and(|tag| everywhere.contains(&tag.id)))
        .map(|(key, _, _)| json!({"key": key, "label": word_label(key)})).collect())
}
