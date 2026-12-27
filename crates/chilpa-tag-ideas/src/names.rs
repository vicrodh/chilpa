//! What a tag is called on the screen, and what a screen is told of it.

use chilpa_library::store::tags::{Tag, MOOD_WORDS};
use serde_json::{json, Value};

/// The names of `MOOD_WORDS`, for the catalogs.
const _: [&str; 5] = [
    chilpa_i18n::mark("Relaxed"),
    chilpa_i18n::mark("Happy"),
    chilpa_i18n::mark("Melancholic"),
    chilpa_i18n::mark("Party"),
    chilpa_i18n::mark("Intense"),
];

/// A name in the listener's language when it is Chilpa's own word and nobody
/// gave it another.
pub fn shown(word: Option<&str>, name: &str) -> String {
    let own = MOOD_WORDS.iter().any(|(key, own, _)| Some(*key) == word && *own == name);
    if own { chilpa_i18n::t(name) } else { name.to_string() }
}

pub fn label(tag: &Tag) -> String {
    shown(tag.word_key.as_deref(), &tag.name)
}

/// The same for one of Chilpa's words that may be no tag yet.
pub fn word_label(key: &str) -> String {
    MOOD_WORDS.iter().find(|(known, _, _)| *known == key).map_or_else(|| key.to_string(), |(_, name, _)| chilpa_i18n::t(name))
}

pub fn tag_json(tag: &Tag) -> Value {
    json!({"id": tag.id, "label": label(tag), "name": tag.name, "group": tag.group, "uses": tag.uses, "word": tag.word_key})
}

/// How long something runs, as the listener reads it: "2 h 05 min".
pub fn length(ms: i64) -> String {
    let minutes = (ms.max(0) + 30_000) / 60_000;
    if minutes >= 60 {
        chilpa_i18n::t_args("{} h {} min", &[&(minutes / 60).to_string(), &format!("{:02}", minutes % 60)])
    } else {
        chilpa_i18n::t_args("{} min", &[&minutes.to_string()])
    }
}
