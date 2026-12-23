//! Smart playlists, composed: `chilpa-smart-lists` keeps and runs the rules,
//! and here they meet the library's readers, the queue and the files.

use crate::navigation::{Route, Screen};
use crate::rating_switch::on;
use crate::{Chilpa, Reader, TrackRow};
use chilpa_smart_lists::{document, eval, from_json, store, weekly};
use serde_json::json;

impl Reader {
    /// A smart playlist run now: its page's document and its rows.
    pub fn smart_list_page(&self, id: i64) -> (String, Vec<TrackRow>) {
        let (page, rows) = document::page(&self.lib, id, eval::now(), on());
        (page.to_string(), rows.into_iter().map(crate::browse::row_of).collect())
    }

    /// The Home's lists of the week, as JSON.
    pub fn weekly_lists(&self) -> String { weekly::shelf(&self.lib, eval::now()).to_string() }

    /// What rules being edited would choose.
    pub fn smart_list_preview(&self, rules: &str) -> String { document::preview(&self.lib, rules, eval::now(), on()).to_string() }

    /// The library's names that go with what is typed in a rule, as JSON.
    pub fn smart_list_names(&self, field: &str, typed: &str) -> String { json!(document::suggestions(&self.lib, field, typed)).to_string() }

    /// A Refine query as rules, with the names and genres it reads as.
    pub fn smart_list_from_query(&self, query: &str) -> String {
        use crate::library_query::{read, resolve_names, widen_genres};
        let query = read(query).and_then(|node| {
            let node = node.ok_or_else(|| chilpa_i18n::t("Write a query first."))?;
            let genres: Vec<String> = self.lib.genres().unwrap_or_default().into_iter().map(|(name, _)| name).collect();
            Ok(widen_genres(&resolve_names(&node.ungrouped(), &self.lib.query_vocabulary().unwrap_or_default()), &genres))
        });
        document::from_query(query).to_string()
    }
}

impl Chilpa {
    /// Every smart playlist by name and rules; none is run.
    pub fn smart_lists_json(&mut self) -> String { self.library().map_or_else(|| json!([]), |lib| document::catalog(lib, on())).to_string() }

    /// One smart playlist as it is kept, to edit.
    pub fn smart_list_json(&mut self, id: i64) -> String { self.library().map_or_else(|| json!({ "id": 0 }), |lib| document::stored(lib, id, on())).to_string() }

    pub(crate) fn smart_list_name(&mut self, id: i64) -> String {
        self.library().map(|lib| document::name(lib, id)).unwrap_or_default()
    }

    /// Keeps the rules under a name, as a new list when `id` is zero.
    /// Answers `{id, error}`.
    pub fn save_smart_list(&mut self, id: i64, name: &str, description: &str, rules: &str) -> String {
        self.smart_write(|lib| {
            let definition = from_json(rules)?;
            if id == 0 { return store::create(lib, name, description, &definition, eval::now()); }
            store::update(lib, id, name, description, &definition, eval::now()).map(|()| id)
        })
    }

    /// Keeps these tracks as a playlist of its own. Answers `{id, error}`.
    pub fn freeze_smart_list(&mut self, name: &str, description: &str, tracks: &[i64]) -> String {
        self.smart_write(|lib| store::freeze(lib, name, description, tracks))
    }

    pub fn delete_smart_list(&mut self, id: i64) -> String { self.smart_write(|lib| store::delete(lib, id).map(|()| id)) }
    pub fn show_smart_list(&mut self, id: i64, visible: bool) -> String { self.smart_write(|lib| store::set_visible(lib, id, visible).map(|()| id)) }
    pub fn move_smart_list(&mut self, id: i64, step: i64) -> String { self.smart_write(|lib| store::move_by(lib, id, step).map(|()| id)) }

    fn smart_write(&mut self, write: impl FnOnce(&chilpa_library::Library) -> Result<i64, store::StoreError>) -> String {
        document::written(self.library().map(write)).to_string()
    }

    /// Puts a smart playlist's tracks where `action` says: "play",
    /// "shuffle", "queue", "next" or "later".
    pub fn use_smart_list(&mut self, id: i64, action: &str, paths: &[String]) {
        if paths.is_empty() { return; }
        let origin = Route { screen: Screen::SmartPlaylist, id, key: String::new() };
        let name = self.smart_list_name(id);
        self.with_queue_origin(self.origin_for_route(&origin), |api| match action {
            "queue" => api.enqueue_here(paths),
            "next" => api.play_next_here(paths),
            "later" => { api.play_later_here(paths, &name); }
            _ => {
                if !api.start_list(paths, action == "shuffle") { return; }
                if let Some(Err(error)) = api.library().filter(|_| id > 0).map(|lib| store::record_play(lib, id, eval::now())) {
                    eprintln!("smart-lists: the play was not counted: {error}");
                }
            }
        });
    }

    /// The name the save dialog suggests for one.
    pub fn smart_export_name(&mut self, id: i64, plain: bool) -> String {
        format!("{}.{}", self.smart_list_name(id), if plain { "json" } else { "m3u8" })
    }

    /// Writes a smart playlist's rows to a file, as any list.
    pub fn export_smart_list(&mut self, id: i64, rows: Vec<TrackRow>, path: &std::path::Path, plain: bool) -> crate::playlist_export::Exported {
        let description = self.library().and_then(|lib| store::get(lib, id).ok().flatten()).map(|list| list.description).unwrap_or_default();
        let name = self.smart_list_name(id);
        self.export_rows((name, description, rows), path, plain)
    }
}

/// What a rule can be made of, for the editor.
pub fn smart_list_editor_json() -> String { document::editor(on()).to_string() }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const RULES: &str = r#"{"version":1,"root":{"match_mode":"all","rules":[]},"sort":{"field":"title"}}"#;

    fn reader() -> Reader {
        let lib = chilpa_library::Library::in_memory().unwrap();
        lib.connection().execute_batch("INSERT INTO sources(id, provider, instance) VALUES (7, 'local', 'x');
            INSERT INTO genres(id, name) VALUES (1, 'Jazz');
            INSERT INTO tracks(id, source_id, external_id, title, title_key, artist, duration_ms, added_at) VALUES (1, 7, '/b.flac', 'B', 'b', 'Ana', 1000, 1), (2, 7, '/a.flac', 'A', 'a', 'Ana', 1000, 1);
            INSERT INTO track_genres(track_id, genre_id) VALUES (1, 1);").unwrap();
        Reader::of(lib)
    }

    #[test]
    fn a_page_brings_its_rows_in_the_order_of_its_rules() {
        let reader = reader();
        let id = store::create(&reader.lib, "All", "", &from_json(RULES).unwrap(), 1).unwrap();
        let (page, rows) = reader.smart_list_page(id);
        let page: Value = serde_json::from_str(&page).unwrap();
        assert_eq!((page["name"].as_str(), page["count"].as_u64()), (Some("All"), Some(2)));
        assert_eq!(rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert!(reader.smart_list_page(id + 1).1.is_empty(), "one that is gone has no rows");
    }

    #[test]
    fn a_refine_query_becomes_rules_or_says_why_not() {
        let reader = reader();
        let made: Value = serde_json::from_str(&reader.smart_list_from_query("genre:jazz")).unwrap();
        assert_eq!(made["error"], "");
        let preview: Value = serde_json::from_str(&reader.smart_list_preview(&made["definition"].to_string())).unwrap();
        assert_eq!(preview["matched"], 1);
        let empty: Value = serde_json::from_str(&reader.smart_list_from_query("  ")).unwrap();
        assert_ne!(empty["error"], "");
    }
}
