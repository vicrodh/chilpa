//! The listener's tags, as the window asks for them: the cloud, the menus,
//! the editor, occasion lists and suggestions. Every answer is JSON the
//! tags shell reads; the work is the library's (`chilpa_library::store::tags`).
//!
//! A selection the window names holds ids: a positive id is a track or a
//! record of the library, a negative one an item a source lists, which is
//! kept under the identity its stars are kept under (`marks.rs`).

mod menu;
mod pack;
mod reader;

use pack::{pack, Word};

use crate::Chilpa;
use chilpa_library::store::tags::{SourceItem, TagRule, GROUPS, MOOD_WORDS};
use chilpa_tag_ideas::{length, tag_json, Given};
use serde_json::{json, Value};

/// What the window selected, split into what the library holds and what a
/// source lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Selection {
    pub tracks: Vec<i64>,
    pub albums: Vec<i64>,
    /// (source, kind, identity)
    pub items: Vec<(String, String, String)>,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.tracks.len() + self.albums.len() + self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The ids in a JSON list, numbers or numeric strings.
pub(crate) fn ids_of(json: &str) -> Vec<i64> {
    let list: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    list.iter().filter_map(|value| value.as_i64().or_else(|| value.as_str().and_then(|text| text.parse().ok()))).collect()
}

/// An entry of the Library's tag column, named as [`label`] names its tag:
/// Chilpa's own words in the listener's language. The key stays the stored
/// name, the one a query reads.
pub(crate) fn column_entry((mut entry, word): (crate::FacetEntry, Option<String>)) -> crate::FacetEntry {
    entry.label = if word.is_some() { chilpa_tag_ideas::shown(word.as_deref(), &entry.key) } else { entry.label };
    entry
}

fn error_json(error: impl std::fmt::Display) -> String {
    json!({"error": error.to_string()}).to_string()
}

fn rule_of(doc: &Value) -> TagRule {
    let list = |key: &str| doc[key].as_array().into_iter().flatten().filter_map(Value::as_i64).collect::<Vec<_>>();
    TagRule { all_of: list("all_of"), any_of: list("any_of"), none_of: list("none_of") }
}

impl Chilpa {
    /// Splits the window's ids. `kind` is "tracks" (or "track") or "album"
    /// (or "albums").
    pub(crate) fn tag_selection(&self, kind: &str, ids: &[i64]) -> Selection {
        let records = kind.starts_with("album");
        let mut out = Selection::default();
        let wanted: Vec<i64> = ids.iter().copied().filter(|id| *id < 0).collect();
        let identities = if wanted.is_empty() { Vec::new() } else { self.catalog.rating_identities() };
        for id in ids {
            if *id > 0 {
                if records { out.albums.push(*id) } else { out.tracks.push(*id) }
                continue;
            }
            let found = identities.iter().find(|(actual, found, _, _)| {
                *found == *id && if records { actual == "album" || actual == "playlist" } else { actual == "track" }
            });
            if let Some((_, _, source, identity)) = found {
                let item = (source.clone(), if records { "album".to_string() } else { "track".to_string() }, identity.clone());
                if !out.items.contains(&item) {
                    out.items.push(item);
                }
            }
        }
        out
    }

    /// Puts a tag on the selection or takes it off, and writes again the
    /// occasion lists that read it. Returns how many links changed.
    pub(crate) fn tag_apply(&mut self, tag: i64, selection: &Selection, on: bool, origin: &str) -> usize {
        let Some(lib) = self.library() else { return 0 };
        let items: Vec<SourceItem> = selection
            .items
            .iter()
            .map(|(source, kind, identity)| SourceItem { source, kind, identity, isrc: None })
            .collect();
        let changed = lib.tag_tracks(tag, &selection.tracks, on, origin).unwrap_or(0)
            + lib.tag_albums(tag, &selection.albums, on, origin).unwrap_or(0)
            + lib.tag_source_items(tag, &items, on, origin).unwrap_or(0);
        if changed > 0 {
            let _ = lib.rebuild_tag_lists(Some(&[tag]));
        }
        changed
    }

    /// For each tag, how many of the selection carry it and how many only
    /// through their record.
    pub(crate) fn tag_counts(&mut self, selection: &Selection) -> std::collections::BTreeMap<i64, (usize, usize)> {
        let mut counts = std::collections::BTreeMap::new();
        let Some(lib) = self.library() else { return counts };
        let parts = [
            lib.tag_counts_for_tracks(&selection.tracks).unwrap_or_default(),
            lib.tag_counts_for_albums(&selection.albums).unwrap_or_default(),
            lib.tag_counts_for_source(&selection.items).unwrap_or_default(),
        ];
        for part in parts {
            for (tag, (have, record)) in part {
                let entry: &mut (usize, usize) = counts.entry(tag).or_default();
                entry.0 += have;
                entry.1 += record;
            }
        }
        counts
    }

    /// Every tag, by name.
    pub fn tags_json(&mut self) -> String {
        let Some(lib) = self.library() else { return "[]".into() };
        Value::Array(lib.tags().unwrap_or_default().iter().map(tag_json).collect()).to_string()
    }

    /// Lays the words out; see `pack`.
    pub fn tags_pack_json(&self, words_json: &str, width: f64, height: f64) -> String {
        let words: Vec<Word> = serde_json::from_str(words_json).unwrap_or_default();
        let placed = pack(&words, width, height);
        let hidden = placed.iter().filter(|word| !word.shown).count();
        json!({"words": placed, "hidden": hidden}).to_string()
    }

    /// Plays what the picked tags select together: the library's tracks and
    /// the sources' tracks.
    pub fn tags_play(&mut self, picked_json: &str, shuffled: bool) -> bool {
        let picked = ids_of(picked_json);
        let rule = TagRule { all_of: picked, ..Default::default() };
        let Some(lib) = self.library() else { return false };
        let ids = lib.tagged_track_ids(&rule).unwrap_or_default();
        let mut paths: Vec<String> = lib.tracks_by_ids(&ids).unwrap_or_default().into_iter().map(|track| crate::browse::row_of(track).path).collect();
        let listed = lib.tagged_source_tracks(&rule).unwrap_or_default();
        paths.extend(listed.iter().map(|(source, identity)| crate::source_opener::entry_of(source, identity)));
        if paths.is_empty() {
            self.now.error = chilpa_i18n::t("nothing carries those tags yet");
            return false;
        }
        self.play_list(&paths, shuffled);
        true
    }

    /// The editor's view of a selection: the tags on it, every tag to pick
    /// from, and Chilpa's five words.
    pub fn tags_editor_json(&mut self, kind: &str, ids_json: &str) -> String {
        let selection = self.tag_selection(kind, &ids_of(ids_json));
        let counts = self.tag_counts(&selection);
        let Some(lib) = self.library() else { return "{}".into() };
        let tags = lib.tags().unwrap_or_default();
        let on: Vec<Value> = tags
            .iter()
            .filter_map(|tag| counts.get(&tag.id).map(|(have, record)| {
                let mut row = tag_json(tag);
                row["have"] = json!(have);
                row["record"] = json!(record);
                row
            }))
            .collect();
        let all: Vec<Value> = tags.iter().map(tag_json).collect();
        let everywhere: Vec<i64> = counts.iter().filter(|(_, (have, _))| *have == selection.len()).map(|(tag, _)| *tag).collect();
        let words = chilpa_tag_ideas::words(lib, &everywhere).unwrap_or_default();
        json!({"kind": kind, "total": selection.len(), "tags": on, "all": all, "words": words}).to_string()
    }

    /// Puts a tag on the selection, or takes it off. A `tag` of zero means
    /// the tag named `name`, made if there is none.
    pub fn tags_apply_json(&mut self, kind: &str, ids_json: &str, name: &str, tag: i64, on: bool) -> String {
        let selection = self.tag_selection(kind, &ids_of(ids_json));
        let Some(lib) = self.library() else { return error_json("no library") };
        let tag = if tag > 0 {
            tag
        } else {
            match lib.create_tag(name, "mine") {
                Ok(id) => id,
                Err(error) => return error_json(error),
            }
        };
        let changed = self.tag_apply(tag, &selection, on, "hand");
        json!({"tag": tag, "changed": changed}).to_string()
    }

    /// Takes one of Chilpa's mood words for the selection.
    pub fn tags_accept_word(&mut self, kind: &str, ids_json: &str, key: &str) -> String {
        let selection = self.tag_selection(kind, &ids_of(ids_json));
        let Some(at) = MOOD_WORDS.iter().position(|(known, _, _)| *known == key) else { return error_json("unknown word") };
        let Some(lib) = self.library() else { return error_json("no library") };
        let tag = match lib.word_tag(key, MOOD_WORDS[at].1, "mood") {
            Ok(id) => id,
            Err(error) => return error_json(error),
        };
        let changed = self.tag_apply(tag, &selection, true, "accepted");
        json!({"tag": tag, "changed": changed}).to_string()
    }

    /// Renames, moves to another group or deletes a tag:
    /// `{"op": "rename" | "regroup" | "delete", "id", "name"?, "group"?}`.
    pub fn tags_edit_json(&mut self, doc: &str) -> String {
        let doc: Value = serde_json::from_str(doc).unwrap_or_default();
        let id = doc["id"].as_i64().unwrap_or(0);
        let Some(lib) = self.library() else { return error_json("no library") };
        let done = match doc["op"].as_str().unwrap_or("") {
            "rename" => lib.rename_tag(id, doc["name"].as_str().unwrap_or("")),
            "regroup" => lib.regroup_tag(id, doc["group"].as_str().filter(|group| GROUPS.contains(group)).unwrap_or("mine")),
            "delete" => lib.delete_tag(id).and_then(|()| lib.rebuild_tag_lists(None).map(|_| ())),
            _ => return error_json("unknown edit"),
        };
        match done {
            Ok(()) => json!({"ok": true}).to_string(),
            Err(rusqlite::Error::InvalidParameterName(why)) if why == "another tag has that name" => error_json(chilpa_i18n::t("Another tag already has that name.")),
            Err(error) => error_json(error),
        }
    }

    /// What a rule would hold: `{"matched", "picked", "ms"}`.
    pub fn tag_list_preview_json(&mut self, doc: &str) -> String {
        let doc: Value = serde_json::from_str(doc).unwrap_or_default();
        let Some(lib) = self.library() else { return "{}".into() };
        match lib.tag_list_preview(&rule_of(&doc), doc["minutes"].as_i64(), doc["per_artist"].as_i64()) {
            Ok((matched, picked, ms)) => json!({"matched": matched, "picked": picked, "ms": ms, "length": length(ms)}).to_string(),
            Err(error) => error_json(error),
        }
    }

    /// Makes or changes an occasion list: `{"playlist"?, "name", "all_of",
    /// "any_of", "none_of", "minutes"?, "per_artist"?}`.
    pub fn tag_list_save_json(&mut self, doc: &str) -> String {
        let doc: Value = serde_json::from_str(doc).unwrap_or_default();
        let Some(lib) = self.library() else { return error_json("no library") };
        let playlist = doc["playlist"].as_i64().filter(|id| *id > 0);
        match lib.save_tag_list(playlist, doc["name"].as_str().unwrap_or(""), &rule_of(&doc), doc["minutes"].as_i64(), doc["per_artist"].as_i64()) {
            Ok(id) => json!({"playlist": id}).to_string(),
            Err(rusqlite::Error::InvalidParameterName(why)) if why == "a list needs a tag" => error_json(chilpa_i18n::t("Pick at least one tag for the list.")),
            Err(rusqlite::Error::InvalidParameterName(why)) if why == "empty list name" => error_json(chilpa_i18n::t("Give the list a name.")),
            Err(error) => error_json(error),
        }
    }

    /// "Save as playlist": a hand-made copy of what a list holds now.
    /// Whether a playlist is an occasion list, written from its tags.
    pub fn is_tag_list(&mut self, playlist: i64) -> bool {
        self.library().is_some_and(|lib| lib.tag_list(playlist).ok().flatten().is_some())
    }

    pub fn tag_list_copy_json(&mut self, playlist: i64, name: &str) -> String {
        let Some(lib) = self.library() else { return error_json("no library") };
        match lib.copy_playlist(playlist, name) {
            Ok(id) => json!({"playlist": id}).to_string(),
            Err(error) => error_json(error),
        }
    }

    pub fn tags_export(&mut self, path: &str) -> String {
        let Some(lib) = self.library() else { return error_json("no library") };
        let doc = match lib.export_tags() {
            Ok(doc) => doc,
            Err(error) => return error_json(error),
        };
        let count = doc["tags"].as_array().map_or(0, Vec::len);
        match std::fs::write(path, serde_json::to_vec_pretty(&doc).unwrap_or_default()) {
            Ok(()) => json!({"tags": count}).to_string(),
            Err(error) => error_json(error),
        }
    }

    pub fn tags_import(&mut self, path: &str) -> String {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => return error_json(error),
        };
        let Ok(doc) = serde_json::from_str::<Value>(&text) else { return error_json(chilpa_i18n::t("That file is not a tags file.")) };
        let Some(lib) = self.library() else { return error_json("no library") };
        match lib.import_tags(&doc) {
            Ok(done) => {
                let note = chilpa_i18n::t_args("{} tags read, {} not found here", &[&done.tags.to_string(), &done.missing.to_string()]);
                let _ = lib.rebuild_tag_lists(None);
                json!({"tags": done.tags, "links": done.links, "missing": done.missing, "note": note}).to_string()
            }
            Err(_) => error_json(chilpa_i18n::t("That file is not a tags file.")),
        }
    }

    /// Where the library is and what the listener chose, for the ideas of the
    /// Tags page: `Moods::on` as its switch says it, whatever its plugin does.
    pub fn tag_ideas_given(&mut self) -> (std::path::PathBuf, Given) {
        let offers = chilpa_moods::OFFERS_TAGS;
        let mention = offers && self.preference("ui.tags.mentionMoods").as_deref() != Some("false") && !matches!(self.moods.face(), chilpa_moods::Face::Unavailable { .. });
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_nanos() as u64);
        (chilpa_library::Library::default_path(), Given { moods: self.moods.on() == Some(true), suggest: self.moods.prefs().suggest_tags(), copies: offers, mention, seed })
    }
}

#[cfg(test)]
mod tests;
