//! Chilpa's own words for a selection of tracks.

use crate::names::word_label;
use crate::Result;
use chilpa_library::store::tags::{tag_of_word, MOOD_WORDS};
use chilpa_library::Library;
use serde_json::{json, Value};

/// The most moods offered for a selection.
const OFFERED: usize = 3;

/// The words of the moods the tracks are in, that not all of those carry yet.
pub fn words_for(library: &Library, tracks: &[i64]) -> Result<Vec<&'static str>> {
    let (moods, tags) = (chilpa_sonic::moods_of(library, tracks)?, library.tag_words()?);
    let mut offered = Vec::new();
    for (key, name, _) in &MOOD_WORDS {
        let own: Vec<i64> = moods.iter().filter(|(_, mood)| *mood == key).map(|(track, _)| *track).collect();
        // Only of these is it asked what they carry: a menu waits for it.
        let carry = match tag_of_word(&tags, key, name) {
            Some(tag) if !own.is_empty() => library.tag_counts_for_tracks(&own)?.get(&tag.id).map_or(0, |(have, _)| *have),
            _ => 0,
        };
        if carry < own.len() && offered.len() < OFFERED {
            offered.push(*key);
        }
    }
    Ok(offered)
}

/// The five words, to be put on whatever is selected, but for the ones all of
/// it carries by a tag in `everywhere`.
pub fn words(library: &Library, everywhere: &[i64]) -> Result<Value> {
    let tags = library.tag_words()?;
    Ok(MOOD_WORDS.iter()
        .filter(|(key, name, _)| !tag_of_word(&tags, key, name).is_some_and(|tag| everywhere.contains(&tag.id)))
        .map(|(key, _, _)| json!({"key": key, "label": word_label(key)})).collect())
}
