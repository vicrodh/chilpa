//! Per-installation presentation preferences, kept outside replaceable packages.
use crate::Chilpa;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub integrate_albums: bool,
    pub integrate_tracks: bool,
    pub integrate_home: bool,
    pub genres_from_musicbrainz: bool,
    pub composers_from_musicbrainz: bool,
}

/// Whether a window preference is one of a source's own.
fn belongs_to_source(key: &str, id: &str) -> bool {
    let prefix = format!("ui.source.{id}");
    // A collection's saved route is kept under its base key, which starts
    // with the source's id and a space.
    key.starts_with(&format!("{prefix} ")) || key.starts_with(&format!("{prefix}.")) || key.starts_with(&format!("ui.source.collection.{id} "))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_removed_source_takes_its_collection_routes_along() {
        assert!(belongs_to_source("ui.source.fixture.discover.genres", "fixture"));
        assert!(belongs_to_source("ui.source.collection.fixture native:_host:v1:abc", "fixture"));
        assert!(!belongs_to_source("ui.source.collection.fixture2 native:_host:v1:abc", "fixture"));
        assert!(!belongs_to_source("ui.source.fixture2.discover.genres", "fixture"));
        assert!(!belongs_to_source("ui.tracks.columns", "fixture"));
    }
    #[test]
    fn forgetting_a_source_blanks_its_saved_preferences() {
        let mut app = crate::Chilpa::new();
        let route = "ui.source.collection.forgotten native:_host:v1:abc";
        app.remember_preference("ui.source.forgotten.discover.genres", "12");
        app.remember_preference(route, "forgotten native:_host:v1:def");
        app.remember_preference("ui.source.kept.discover.genres", "7");
        app.forget_source_preferences("forgotten");
        let gone = |value: Option<String>| value.is_none_or(|value| value.is_empty());
        assert!(gone(app.preference("ui.source.forgotten.discover.genres")), "the removed source's genres are forgotten on disk");
        assert!(gone(app.preference(route)), "the removed source's collection route is forgotten on disk");
        assert_eq!(app.preference("ui.source.kept.discover.genres").as_deref(), Some("7"), "another source keeps its own");
        app.remember_preference("ui.source.kept.discover.genres", "");
    }
    #[test]
    fn missing_genres_are_opt_in_and_the_choice_survives_other_switches() {
        let directory = tempfile::tempdir().unwrap();
        let id = "fixture";
        assert!(!read(directory.path(), id).genres_from_musicbrainz);
        std::fs::create_dir(directory.path().join(id)).unwrap();
        std::fs::write(directory.path().join(id).join("manifest.json"), "{}").unwrap();
        save(directory.path(), id, "integrate_albums", true).unwrap();
        assert!(!read(directory.path(), id).genres_from_musicbrainz);
        save(directory.path(), id, "genres_from_musicbrainz", true).unwrap();
        save(directory.path(), id, "integrate_tracks", true).unwrap();
        let restored = read(directory.path(), id);
        assert!(restored.genres_from_musicbrainz && restored.integrate_albums && restored.integrate_tracks);
        save(directory.path(), id, "genres_from_musicbrainz", false).unwrap();
        assert!(!read(directory.path(), id).genres_from_musicbrainz);
    }

    #[test]
    fn missing_composers_are_opt_in_and_the_choice_survives_other_switches() {
        let directory = tempfile::tempdir().unwrap();
        let id = "fixture";
        assert!(!read(directory.path(), id).composers_from_musicbrainz);
        std::fs::create_dir(directory.path().join(id)).unwrap();
        std::fs::write(directory.path().join(id).join("manifest.json"), "{}").unwrap();
        save(directory.path(), id, "integrate_albums", true).unwrap();
        assert!(!read(directory.path(), id).composers_from_musicbrainz);
        save(directory.path(), id, "composers_from_musicbrainz", true).unwrap();
        save(directory.path(), id, "integrate_tracks", true).unwrap();
        let restored = read(directory.path(), id);
        assert!(restored.composers_from_musicbrainz && restored.integrate_albums && restored.integrate_tracks);
        save(directory.path(), id, "composers_from_musicbrainz", false).unwrap();
        assert!(!read(directory.path(), id).composers_from_musicbrainz);
    }

    #[test]
    fn sidebar_visibility_keeps_local_and_server_lists_when_a_compatibility_plugin_is_disabled() {
        let directory = tempfile::tempdir().unwrap();
        let id = "app.example.music";
        let folder = directory.path().join(id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.json"), format!(r#"{{"id":"{id}","name":"Fixture","version":"1","api_version":1,"kind":"source","capabilities":[]}}"#)).unwrap();
        let wasm = wat::parse_str(r#"(module (memory (export "memory") 1)
            (func (export "chilpa_alloc") (param i32) (result i32) (i32.const 4096))
            (func (export "chilpa_api_version") (result i32) (i32.const 1)))"#).unwrap();
        std::fs::write(folder.join("plugin.wasm"), wasm).unwrap();
        let mut host = crate::plugins::Plugins::new(directory.path().into()).unwrap();
        host.load_all(); host.approve(id).unwrap(); host.reload_one(id);
        assert!(host.searchers().iter().any(|(source, _)| source == id));
        let host = std::sync::Arc::new(std::sync::Mutex::new(host));
        let library = chilpa_library::Library::in_memory().unwrap();
        let local = library.create_playlist(library.source_id("local", "default").unwrap(), "Local", "").unwrap();
        let plugin = library.create_playlist(library.source_id(id, "default").unwrap(), "Plugin", "").unwrap();
        let server = library.add_server(&chilpa_library::NewServer {
            provider:"example-server".into(),instance:"fixture".into(),label:"Server".into(),icon:"server".into(),
            address:"https://example.org".into(),account:"fixture".into(),identity:"fixture".into(),product:String::new(),
            libraries:"[]".into(),details:"{}".into(),offline_folder:String::new(),
        }).unwrap();
        let server_list = library.sync_source_playlist(server, "playlist:1", "Server", "", None).unwrap();
        let mut api = Chilpa::new(); api.library = Some(library); api.plugins = Some(host.clone());
        let visible = |api: &mut Chilpa| -> Vec<i64> {
            serde_json::from_str::<Value>(&api.sidebar_playlists("")).unwrap()["playlists"].as_array().unwrap()
                .iter().filter_map(|p| p["id"].as_i64()).collect()
        };
        let before = visible(&mut api);
        for id in [local, plugin, server_list] { assert!(before.contains(&id)); }
        let told = |api: &Chilpa, on| api.library.as_ref().unwrap().set_plugins_enabled(&[(id.into(), on)]).unwrap();
        { let mut host = host.lock().unwrap(); host.revoke(id).unwrap(); host.reload_one(id); }
        assert!(told(&api, false));
        let hidden = visible(&mut api);
        assert!(hidden.contains(&local) && hidden.contains(&server_list));
        assert!(!hidden.contains(&plugin));
        let managed: Vec<i64> = api.managed_playlists("", "all", "", "name", true, None).iter().map(|row| row.id).collect();
        assert!(managed.contains(&local) && managed.contains(&server_list) && !managed.contains(&plugin), "the manager lists what the sidebar may");
        assert!(!api.managed_playlist_sources().iter().any(|source| source == id));
        assert!(!api.cached_playlists().iter().any(|row| row.id == plugin));
        { let mut host = host.lock().unwrap(); host.approve(id).unwrap(); host.reload_one(id); }
        assert!(told(&api, true));
        assert!(visible(&mut api).contains(&plugin));
    }
}

pub(crate) fn read(root: &Path, id: &str) -> Preferences {
    if id.is_empty() || id.contains("..") || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-')) { return Preferences::default(); }
    std::fs::read(root.join(".integration").join(format!("{id}.json"))).ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

pub(crate) fn save(root: &Path, id: &str, field: &str, enabled: bool) -> Result<(), String> {
    if id.is_empty() || id.contains("..") || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
        || !root.join(id).join("manifest.json").is_file() { return Err("The plugin is not installed.".into()); }
    let mut preferences = read(root, id);
    match field {
        "integrate_albums" => preferences.integrate_albums = enabled,
        "integrate_tracks" => preferences.integrate_tracks = enabled,
        "integrate_home" => preferences.integrate_home = enabled,
        "genres_from_musicbrainz" => preferences.genres_from_musicbrainz = enabled,
        "composers_from_musicbrainz" => preferences.composers_from_musicbrainz = enabled,
        _ => return Err("Unknown integration preference.".into()),
    }
    let directory = root.join(".integration");
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let mut temporary = tempfile::NamedTempFile::new_in(&directory).map_err(|e| e.to_string())?;
    use std::io::Write;
    temporary.write_all(&serde_json::to_vec(&preferences).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    temporary.as_file().sync_all().map_err(|e| e.to_string())?;
    temporary.persist(directory.join(format!("{id}.json"))).map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) const GROUP_PLAYLISTS: &str = "navigation.groupSourcePlaylists";

impl Chilpa {
    pub fn group_playlists_by_source(&mut self, grouped: bool) {
        self.remember_preference(GROUP_PLAYLISTS, if grouped { "true" } else { "false" });
    }
    pub(crate) fn playlist_grouping_setting(&mut self, key: &str, value: &str) -> bool {
        if key != GROUP_PLAYLISTS || !matches!(value, "true" | "false") { return false; }
        self.remember_preference(key, value);
        true
    }
    pub fn request_track_quality(&self, id: i64, path: &str) {
        if id < 0 { self.catalog.want_quality(id); }
        else if crate::source_opener::of_plugin(path).is_some() {
            if let Some((track, _)) = self.catalog.track_by_path(path) { self.catalog.want_quality(track.id); }
        }
    }
    /// Installed native libraries that can contribute saved releases to Albums.
    pub fn album_libraries(&self) -> String { self.integrated_libraries("albums") }
    pub fn track_libraries(&self) -> String { self.integrated_libraries("tracks") }
    pub fn home_libraries(&self) -> String {
        let root = Self::plugins_dir();
        let mut rows: Vec<_> = self.natives.ids().into_iter()
            .filter(|id| self.natives.has_pages(id))
            .map(|id| json!({"id":id,"name":self.catalog.name(&id).unwrap_or_else(|| id.clone()),
                "icon":crate::plugin_icons::image_url(&root, &id),"enabled":read(&root, &id).integrate_home})).collect();
        rows.sort_by(|a,b| a["name"].as_str().cmp(&b["name"].as_str()));
        json!(rows).to_string()
    }
    fn integrated_libraries(&self, kind: &str) -> String {
        let root = Self::plugins_dir();
        let mut rows: Vec<_> = self.natives.ids().into_iter()
            .filter(|id| self.natives.library_kinds(id).iter().any(|k| k == kind))
            .map(|id| json!({"name":self.catalog.name(&id).unwrap_or_else(|| id.clone()),
                "enabled":if kind == "tracks" { read(&root, &id).integrate_tracks } else { read(&root, &id).integrate_albums },"icon":crate::plugin_icons::image_url(&root, &id),"id":id})).collect();
        rows.sort_by(|a,b| a["name"].as_str().cmp(&b["name"].as_str()));
        json!(rows).to_string()
    }

    pub(crate) fn show_album_library(&mut self, id: &str, enabled: bool) {
        if !self.natives.library_kinds(id).iter().any(|kind| kind == "albums") { return; }
        if let Err(error) = save(&Self::plugins_dir(), id, "integrate_albums", enabled) { self.now.error = error; return; }
        self.catalog.clear_integrated_index();
        self.copies.forget();
        if enabled { self.catalog.retry(&format!("{id} section:albums")); }
        self.mark_library_changed();
    }
    pub(crate) fn show_track_library(&mut self, id: &str, enabled: bool) {
        if !self.natives.library_kinds(id).iter().any(|kind| kind == "tracks") { return; }
        if let Err(error) = save(&Self::plugins_dir(), id, "integrate_tracks", enabled) { self.now.error = error; return; }
        self.catalog.clear_integrated_index();
        self.copies.forget();
        if enabled { self.catalog.retry(&format!("{id} section:tracks")); }
        self.mark_library_changed();
    }
    pub fn prepare_track_libraries(&self) {
        for id in self.natives.ids() {
            if read(&Self::plugins_dir(), &id).integrate_tracks && self.natives.library_kinds(&id).iter().any(|k| k == "tracks") {
                self.catalog.shelf(&format!("{id} section:tracks"));
            }
        }
    }
    pub(crate) fn forget_source_preferences(&mut self, id: &str) {
        // Saving the settings rewrites only the keys they still hold, so a
        // dropped key would stay on disk. Each one is blanked instead, which
        // every reader takes as never chosen.
        let keys: Vec<String> = chilpa_core::settings::load().window.into_iter()
            .filter(|(key, value)| belongs_to_source(key, id) && !value.is_empty()).map(|(key, _)| key).collect();
        for key in keys {
            if let Err(error) = chilpa_core::settings::update_value(&key, |_| Ok((String::new(), ()))) {
                eprintln!("preference reset failed: {error}");
            }
        }
    }

    /// Opted-in favorite albums share the global grid without importing track lists.
    pub fn integrated_albums(&mut self, text: &str, filter: &crate::Filter) -> Vec<crate::Album> {
        let root = Self::plugins_dir();
        let mut albums = Vec::new();
        for id in self.natives.ids() {
            if self.natives.library_kinds(&id).iter().any(|kind| kind == "albums") && read(&root, &id).integrate_albums {
                if filter.excluded_sources.contains(&format!("{}:{}", crate::source_opener::PROVIDER, id)) { continue; }
                albums.extend(self.source_shelf(&format!("{id} section:albums"), "", "", text).0.into_iter().filter(|a| {
                    let quality = self.catalog.card(a.id).and_then(|c| c.format).map(|f| f.quality()).unwrap_or_default();
                    let tier = match quality.tier { crate::quality::Tier::Lossy => "lossy", crate::quality::Tier::Lossless => "lossless", crate::quality::Tier::HiRes => "hires", crate::quality::Tier::Dsd => "dsd", _ => "unknown" };
                    (filter.qualities.is_empty() || filter.qualities.iter().any(|q| q == tier)) && (filter.formats.is_empty() || filter.formats.iter().any(|f| f.eq_ignore_ascii_case(&quality.format)))
                }));
            }
        }
        albums
    }
    /// The playlists a screen lists, the sidebar's and the manager's: a
    /// source that is off keeps its own in the cache and shows none.
    pub(crate) fn shown_playlists(&mut self) -> Vec<crate::Playlist> {
        self.source_panels();
        let active: std::collections::HashSet<_> = self.sources.listed.lock().unwrap_or_else(|e| e.into_inner()).iter()
            .filter(|plugin| matches!(plugin.state.as_str(), "fine" | "stumbling")).map(|plugin| plugin.id.clone()).collect();
        let servers = self.server_icons();
        self.playlists().into_iter().filter(|p| {
            if p.id < 0 { self.natives.is_native(&p.source) }
            else { p.mixed || active.contains(&p.source) || servers.contains_key(&p.source_id) }
        }).collect()
    }
    /// The servers that are on, with the icon their playlists wear.
    fn server_icons(&mut self) -> std::collections::HashMap<i64, String> {
        self.server_origins().into_iter().filter(|origin| origin.enabled).map(|origin| (origin.source_id, origin.icon)).collect()
    }
    /// Sidebar lists include native cached library cards without opening their tracks.
    pub fn sidebar_playlists(&mut self, query: &str) -> String {
        let shown = self.shown_playlists();
        let servers = self.server_icons();
        let root = Self::plugins_dir();
        let group_sources = self.preference(GROUP_PLAYLISTS).as_deref() == Some("true");
        let mut playlists: Vec<Value> = shown.into_iter().map(|p| {
            let mut row = serde_json::to_value(&p).unwrap_or_default();
            if let Some(card) = self.catalog.card(p.id) {
                row["contain_art"] = card.contain_art().into();
                row["native_ref"] = card.identity.into();
                row["native_folder"] = card.metadata["native_folder"].clone();
            }
            match servers.get(&p.source_id).filter(|_| !p.mixed) {
                Some(icon) => {
                    row["source_icon"] = icon.clone().into();
                    row["server"] = true.into();
                }
                None => row["source_icon"] = crate::plugin_icons::image_url(&root, &p.source).into(),
            }
            row
        }).collect();
        let words: Vec<_> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
        playlists.retain(|p| p["visible_sidebar"] == true && words.iter().all(|word| p["name"].as_str().unwrap_or_default().to_lowercase().contains(word)));
        let mut native_folders = Vec::new(); let mut folder_sources = Vec::new();
        for (position, source) in crate::plugin_sidebar::ordered(&root, self.natives.ids()).into_iter().enumerate() {
            let name = self.catalog.name(&source).unwrap_or_else(|| source.clone());
            let icon = crate::plugin_icons::image_url(&root, &source);
            let folder_icon = crate::plugin_icons::folder_image_url(&root, &source);
            let editable = self.natives.edits_folders(&source);
            folder_sources.push(json!({"id":source,"name":name,"icon":icon,"folder_icon":folder_icon,
                "position":position,"editable":editable}));
            if let Some(shelf) = self.catalog.stored_shelf(&format!("{source} section:playlists")) {
                if let Some(folders) = shelf.document["folders"].as_array() {
                    native_folders.extend(folders.iter().map(|folder| { let mut folder = folder.clone(); folder["source"] = source.clone().into(); folder["source_name"] = name.clone().into(); folder["source_icon"] = icon.clone().into(); folder["folder_icon"] = folder_icon.clone().into(); folder["editable"] = editable.into(); folder }));
                }
            }
        }
        json!({"group_sources":group_sources,"playlists":playlists,"folders":self.playlist_folders(),"native_folders":native_folders,"folder_sources":folder_sources}).to_string()
    }
}
