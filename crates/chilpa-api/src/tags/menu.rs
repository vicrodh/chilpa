//! The "Tags" entry of the track and record menus.
//!
//! A submenu of toggles: the tags already on the selection and then the
//! most used, up to `SHOWN`. A check means every item carries it; "2 of 3"
//! that some do. A tag a track carries only through its record cannot be
//! taken off the track, so its toggle is off. Chilpa's mood words come
//! after, when Moods is on; everything else is in the editor.

use super::ids_of;
use crate::Chilpa;
use chilpa_tag_ideas::{label, word_label, words_for};
use serde_json::{json, Value};

/// How many tags the menu shows before "Find or add a tag".
const SHOWN: usize = 8;

impl Chilpa {
    /// The submenu for the selection, as a list of one entry, or an empty
    /// list when nothing in it can take a tag.
    pub fn tags_menu_json(&mut self, kind: &str, ids_json: &str) -> String {
        let selection = self.tag_selection(kind, &ids_of(ids_json));
        if selection.is_empty() {
            return "[]".into();
        }
        let total = selection.len();
        let counts = self.tag_counts(&selection);
        let suggest = self.moods.on() == Some(true) && self.moods.prefs().suggest_tags();
        let Some(lib) = self.library() else { return "[]".into() };
        let words = if suggest { words_for(lib, &selection.tracks).unwrap_or_default() } else { Vec::new() };
        let mut tags = lib.tags().unwrap_or_default();
        tags.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| chilpa_collate::natural(&a.name, &b.name)));
        let (on, rest): (Vec<_>, Vec<_>) = tags.into_iter().partition(|tag| counts.contains_key(&tag.id));
        let room = SHOWN.saturating_sub(on.len());
        let shown: Vec<_> = on.into_iter().chain(rest.into_iter().take(room)).collect();

        let mut children: Vec<Value> = vec![json!({"act": "tags:find", "text": chilpa_i18n::t("Find or add a tag…")})];
        if !shown.is_empty() {
            children.push(json!({"separator": true}));
        }
        for tag in &shown {
            let (have, record) = counts.get(&tag.id).copied().unwrap_or((0, 0));
            let everywhere = have == total;
            let only_record = have > 0 && record == have;
            let hint = if only_record && everywhere {
                chilpa_i18n::t("from its record")
            } else if have > 0 && !everywhere {
                chilpa_i18n::t_args("{} of {}", &[&have.to_string(), &total.to_string()])
            } else {
                String::new()
            };
            children.push(json!({
                "act": format!("tags:toggle:{}", tag.id), "text": label(tag), "checked": everywhere,
                "keepOpen": true, "hint": hint, "enabled": !(only_record && everywhere), "group": tag.group,
            }));
        }
        if !words.is_empty() {
            children.push(json!({"note": true, "text": chilpa_i18n::t("Suggested by Mood")}));
            for key in &words {
                children.push(json!({"act": format!("tags:word:{key}"), "text": word_label(key), "group": "mood"}));
            }
        }
        children.push(json!({"separator": true}));
        children.push(json!({"act": "tags:edit", "text": chilpa_i18n::t("Edit tags…")}));
        json!([{"act": "tags", "text": chilpa_i18n::t("Tags"), "submenu": true, "children": children}]).to_string()
    }

    /// Does what a "tags:" entry asks. Returns `{"edit": true}` when the
    /// editor has to open, or what changed.
    pub fn tags_call_json(&mut self, act: &str, kind: &str, ids_json: &str) -> String {
        let mut parts = act.splitn(3, ':');
        let (_, what, arg) = (parts.next(), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        match what {
            "toggle" => {
                let Ok(tag) = arg.parse::<i64>() else { return json!({"error": "unknown tag"}).to_string() };
                let selection = self.tag_selection(kind, &ids_of(ids_json));
                let have = self.tag_counts(&selection).get(&tag).map_or(0, |(have, _)| *have);
                let on = have < selection.len();
                let changed = self.tag_apply(tag, &selection, on, "hand");
                json!({"tag": tag, "on": on, "changed": changed}).to_string()
            }
            "word" => self.tags_accept_word(kind, ids_json, arg),
            "find" | "edit" => json!({"edit": true, "focus": what == "find"}).to_string(),
            _ => json!({"error": "unknown action"}).to_string(),
        }
    }
}
