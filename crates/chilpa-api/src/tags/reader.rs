//! Suggestions, read on the queries thread: they walk the analyzer's
//! vectors and can take a second on a large library.

use super::{label, word_label};
use crate::Reader;
use chilpa_library::store::tags::{mood_suggestions, Suggestion};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// The listener's own tags "sounds like" looks at, the most used first.
const LEARNED: usize = 5;
/// A tag with fewer uses than this teaches nothing.
const LEARNED_FROM: i64 = 5;
/// Rows a group sends; its count says how many there are.
const ROWS: usize = 200;
/// Vectors read at a time.
const PAGE: usize = 1000;

impl Reader {
    /// The suggestions, grouped by tag and reason. With `mood` off, only
    /// other copies of a tagged recording are offered: the rest needs the
    /// analyzer.
    pub fn tags_suggestions_json(&self, mood: bool) -> String {
        let lib = &self.lib;
        let dismissed = lib.dismissed_suggestions().unwrap_or_default();
        let tags = lib.tags().unwrap_or_default();
        let mut found: Vec<Suggestion> = Vec::new();
        if mood {
            let scores = lib.mood_scores().unwrap_or_default();
            found.extend(mood_suggestions(&scores, &lib.word_members().unwrap_or_default()));
            let mut own: Vec<_> = tags.iter().filter(|tag| tag.word_key.is_none() && tag.uses >= LEARNED_FROM).collect();
            own.sort_by(|a, b| b.uses.cmp(&a.uses));
            let learned: Vec<i64> = own.into_iter().take(LEARNED).map(|tag| tag.id).collect();
            found.extend(lib.similar_suggestions(&learned, PAGE).unwrap_or_default());
        }
        found.extend(lib.recording_suggestions().unwrap_or_default());
        found.retain(|s| !dismissed.contains(&(s.tag_key.clone(), format!("track:{}", s.track))));

        let by_id: HashMap<i64, &chilpa_library::store::tags::Tag> = tags.iter().map(|tag| (tag.id, tag)).collect();
        let mut groups: BTreeMap<(usize, String, &'static str), Vec<Suggestion>> = BTreeMap::new();
        for suggestion in found {
            let rank = match suggestion.reason { "mood" => 0, "similar" => 1, _ => 2 };
            groups.entry((rank, suggestion.tag_key.clone(), suggestion.reason)).or_default().push(suggestion);
        }
        let mut out: Vec<Value> = Vec::new();
        for ((_, key, reason), mut list) in groups {
            list.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.track.cmp(&b.track)));
            let count = list.len();
            let ids: Vec<i64> = list.iter().take(ROWS).map(|s| s.track).collect();
            let scores: HashMap<i64, f32> = list.iter().map(|s| (s.track, s.score)).collect();
            let rows: Vec<Value> = lib
                .tracks_by_ids(&ids)
                .unwrap_or_default()
                .into_iter()
                .map(|track| json!({"id": track.id, "title": track.title, "artist": track.artist, "score": scores.get(&track.id)}))
                .collect();
            let tag = key.strip_prefix("tag:").and_then(|id| id.parse::<i64>().ok()).and_then(|id| by_id.get(&id));
            let (name, group) = match tag {
                Some(tag) => (label(tag), tag.group.clone()),
                None => (word_label(&key), "mood".to_string()),
            };
            out.push(json!({"key": key, "label": name, "group": group, "reason": reason, "count": count, "tracks": rows}));
        }
        json!({"groups": out}).to_string()
    }
}
