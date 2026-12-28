//! What is there before the ideas come: the tags and the occasion lists.

use crate::names::{length, tag_json};
use crate::Result;
use chilpa_library::store::tags::TagRule;
use chilpa_library::Library;
use serde_json::{json, Value};

/// The covers of an occasion list.
const COVERS: usize = 4;

/// Every tag with its weight, which is its use with nothing picked and the
/// tracks it shares with what is picked otherwise, what the pick selects, and
/// the occasion lists.
pub fn cloud(library: &Library, picked: &[i64]) -> Result<Value> {
    let tags = library.tags()?;
    // One that is gone picks nothing.
    let picked: Vec<i64> = picked.iter().copied().filter(|id| tags.iter().any(|tag| tag.id == *id)).collect();
    let shared = if picked.is_empty() { None } else { Some(library.tag_co_counts(&picked)?) };
    let rule = TagRule { all_of: picked.clone(), ..Default::default() };
    let (count, ms) = library.tagged_duration(&rule)?;
    let listed = library.tagged_source_tracks(&rule)?.len() as i64;
    let words: Vec<Value> = tags.iter().map(|tag| {
        let mut word = tag_json(tag);
        word["value"] = json!(shared.as_ref().map_or(tag.uses, |shared| shared.get(&tag.id).copied().unwrap_or(0)));
        word["picked"] = json!(picked.contains(&tag.id));
        word
    }).collect();
    Ok(json!({"tags": words, "picked": picked, "count": count + listed, "ms": ms, "listed": listed, "length": length(ms), "lists": lists(library)?}))
}

/// The occasion lists, with their rules, how many tracks they hold and up to
/// four covers.
pub fn lists(library: &Library) -> Result<Value> {
    let rows: Result<Vec<Value>> = library.tag_lists()?.into_iter().map(|list| {
        Ok(json!({"playlist": list.playlist_id, "name": list.name, "count": library.playlist_entries(list.playlist_id)?.len(),
                  "covers": library.playlist_covers(list.playlist_id, COVERS)?, "all_of": list.rule.all_of, "any_of": list.rule.any_of,
                  "none_of": list.rule.none_of, "minutes": list.minutes, "per_artist": list.per_artist}))
    }).collect();
    Ok(Value::Array(rows?))
}
