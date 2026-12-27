//! Shared playlist identities across the local database and native catalogs.
use crate::{Chilpa, Playlist};
use serde_json::{json, Value};

pub(crate) fn execute(natives: &std::sync::Arc<crate::natives::Natives>, source: &str, mut input: Value) -> Result<Value, String> {
    let tracks = input.as_object_mut().and_then(|v| v.remove("initial_tracks"));
    let creating = input["action"] == "playlist.create";
    let mut result = natives.call(source, "page.action", input, std::time::Duration::from_secs(30))?;
    if creating {
        if let Some(tracks) = tracks.as_ref().and_then(Value::as_array).filter(|t| !t.is_empty()) {
            let reference = result["item"]["ref"].as_str().or_else(|| result["ref"].as_str()).map(str::to_owned);
            let mut completed = 0;
            if let Some(reference) = reference {
                for chunk in tracks.chunks(100) {
                    let request = json!({"action":"playlist.add","ref":reference,"tracks":chunk});
                    if natives.call(source, "page.action", request, std::time::Duration::from_secs(30)).is_err() { break; }
                    completed += chunk.len();
                }
            }
            if completed != tracks.len() {
                result["warning"] = json!(chilpa_i18n::t("The playlist was created, but some tracks could not be added. Open it before retrying."));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_refresh_waits_for_a_busy_host_without_blocking_the_window() {
        let directory = tempfile::tempdir().unwrap();
        let host = std::sync::Arc::new(std::sync::Mutex::new(crate::plugins::Plugins::new(directory.path().into()).unwrap()));
        let source = "app.example.music";
        assert!(host.lock().unwrap().playlists_due(source));
        let mut api = Chilpa::new();
        api.plugins = Some(host.clone());
        api.library_changed();
        let held = host.lock().unwrap();
        let started = std::time::Instant::now();
        api.refresh_playlist_sources();
        assert!(started.elapsed() < std::time::Duration::from_millis(250));
        assert!(api.sources.playlist_refresh_pending);
        assert!(!api.library_changed());
        drop(held);
        api.advance_sources();
        assert!(!api.sources.playlist_refresh_pending);
        assert!(api.library_changed());
        assert!(host.lock().unwrap().playlists_due(source));
        assert!(!host.lock().unwrap().playlists_due(source));
    }

    fn fixture_manifest() -> chilpa_plugin::Manifest {
        serde_json::from_value(json!({
            "id": "fixture", "name": "Fixture", "version": "1.0.0", "api_version": 1,
            "kind": "source", "runtime": "process"
        })).unwrap()
    }

    fn fixture_track(index: usize, with_members: bool) -> Value {
        let mut item = json!({
            "kind": "track", "ref": format!("track:{index}"),
            "title": format!("Track {index}"), "artist": "Artist"
        });
        if with_members { item["member"] = json!(format!("member:{index}")); }
        item
    }

    fn seeded_source_playlist(editable: bool, with_members: bool) -> (Chilpa, i64, Vec<i64>) {
        let api = Chilpa::new();
        crate::natives::tests::remember_source(&api.natives, fixture_manifest(), json!({"pages": true, "playlist_edit": true}));
        let items: Vec<Value> = (0..4).map(|index| fixture_track(index, with_members)).collect();
        let (playlist_id, ids) = api.catalog.seed_playlist_card("fixture", "playlist:10", editable, &items);
        (api, playlist_id, ids)
    }

    #[test]
    fn source_playlist_reorder_computes_before_slot_and_updates_cached_order() {
        let (mut api, playlist_id, ids) = seeded_source_playlist(true, true);
        let header: Value = serde_json::from_str(&api.native_card_header(playlist_id)).unwrap();
        assert_eq!(header["reorderable"], json!(true));

        assert_eq!(source_move_plan(&[2], 0, 4), Some(0));
        assert_eq!(source_move_plan(&[1], 2, 4), Some(3));
        assert_eq!(source_move_plan(&[0, 1], 3, 4), Some(4));
        assert_eq!(source_move_plan(&[2, 3], 0, 4), Some(0));

        assert!(api.move_in_playlist(playlist_id, 0, 2));
        let after: Vec<i64> = api.catalog.tracks(playlist_id).unwrap().into_iter().map(|t| t.id).collect();
        assert_eq!(after, vec![ids[1], ids[2], ids[0], ids[3]]);
        assert_eq!(api.sources.native_actions["fixture"]["pending"], json!(true));
        assert_eq!(api.sources.native_actions["fixture"]["rollback_ref"], json!("playlist:10"));
        assert!(!api.move_in_playlist(playlist_id, 2, 0), "cannot overlap while a native move is pending");
        assert_eq!(order(&api, playlist_id), after, "a refused move shows no order it did not send");

        api.sources.native_actions.clear();
        assert!(api.move_group_in_playlist(playlist_id, &[2, 3], 0));
        let grouped: Vec<i64> = api.catalog.tracks(playlist_id).unwrap().into_iter().map(|t| t.id).collect();
        assert_eq!(grouped, vec![ids[0], ids[3], ids[1], ids[2]]);
        assert!(!api.move_group_in_playlist(playlist_id, &[0, 1], 1), "no-op move is ignored");
    }

    #[test]
    fn read_only_or_memberless_source_playlist_cannot_reorder() {
        let (mut read_only, id, _) = seeded_source_playlist(false, true);
        let header: Value = serde_json::from_str(&read_only.native_card_header(id)).unwrap();
        assert_eq!(header["reorderable"], json!(false));
        assert!(!read_only.move_in_playlist(id, 0, 1));

        let (mut missing_members, id, _) = seeded_source_playlist(true, false);
        let header: Value = serde_json::from_str(&missing_members.native_card_header(id)).unwrap();
        assert_eq!(header["reorderable"], json!(false));
        assert!(!missing_members.move_in_playlist(id, 0, 1));
    }

    fn order(api: &Chilpa, playlist_id: i64) -> Vec<i64> {
        api.catalog.tracks(playlist_id).unwrap().into_iter().map(|track| track.id).collect()
    }

    /// Runs the fixture as a plugin that answers every call with `reply`, a
    /// JSON-RPC `result` or `error` member, or never when there is none.
    fn answering(api: &Chilpa, reply: Option<Value>) -> std::sync::Arc<chilpa_plugin::native::NativeClient> {
        use std::io::{BufRead, Write};
        let (client, (plugin_reads, mut plugin_writes)) = crate::natives::tests::channel();
        crate::natives::tests::started(&api.natives, fixture_manifest(), std::path::Path::new("/nonexistent"), &client);
        crate::natives::tests::remember_source(&api.natives, fixture_manifest(), json!({"pages": true, "playlist_edit": true}));
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(plugin_reads).lines().map_while(Result::ok) {
                let message: Value = serde_json::from_str(&line).unwrap();
                let Some(mut answer) = reply.clone() else { continue };
                answer["jsonrpc"] = json!("2.0");
                answer["id"] = message["id"].clone();
                if writeln!(plugin_writes, "{answer}").is_err() { break; }
            }
        });
        client
    }

    /// Takes in the plugin's answer to the action in flight.
    fn settled(api: &mut Chilpa) -> Value {
        let started = std::time::Instant::now();
        while api.sources.native_actions.get("fixture").is_some_and(|state| state["pending"] == true) {
            assert!(started.elapsed() < std::time::Duration::from_secs(10), "the plugin never answered");
            std::thread::sleep(std::time::Duration::from_millis(5));
            api.advance_sources();
        }
        api.sources.native_actions.get("fixture").cloned().unwrap_or_default()
    }

    #[test]
    fn a_source_move_keeps_its_order_only_when_the_source_confirms_it() {
        let cases = [
            (json!({"error": {"code": -32000, "message": "Service unavailable"}}), false),
            (json!({"result": {"read_only": true}}), false),
            (json!({"result": {"changed_refs": ["playlist:10"]}}), true),
        ];
        let mut wrong = Vec::new();
        for (reply, confirmed) in cases {
            let (mut api, playlist_id, ids) = seeded_source_playlist(true, true);
            let client = answering(&api, Some(reply.clone()));
            let moved = vec![ids[1], ids[2], ids[0], ids[3]];
            assert!(api.move_in_playlist(playlist_id, 0, 2));
            assert_eq!(order(&api, playlist_id), moved, "{reply}: the move shows before the answer");
            assert_eq!(api.catalog.saved_card_tracks(playlist_id), Some(moved.clone()), "{reply}: a save before the answer writes the move");
            assert_eq!(settled(&mut api)["pending"], json!(false), "{reply}");
            let (expected, shown) = (if confirmed { &moved } else { &ids }, order(&api, playlist_id));
            if &shown != expected { wrong.push(format!("{reply}: shows {shown:?}, expected {expected:?}")); }
            let saved = api.catalog.saved_card_tracks(playlist_id);
            if !confirmed && saved.as_ref() != Some(&ids) { wrong.push(format!("{reply}: saves {saved:?}, expected {ids:?}")); }
            client.stop();
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn a_failed_move_does_not_undo_an_order_read_from_the_source_meanwhile() {
        let (mut api, playlist_id, ids) = seeded_source_playlist(true, true);
        let client = answering(&api, Some(json!({"error": {"code": -32000, "message": "Service unavailable"}})));
        assert!(api.move_in_playlist(playlist_id, 0, 2));
        let read: Vec<Value> = [3, 0, 1, 2].into_iter().map(|index| fixture_track(index, true)).collect();
        api.catalog.seed_playlist_card("fixture", "playlist:10", true, &read);
        settled(&mut api);
        assert_eq!(order(&api, playlist_id), vec![ids[3], ids[0], ids[1], ids[2]], "the read is newer than the move");
        client.stop();
    }

    #[test]
    fn stopping_the_plugin_before_it_answers_puts_the_previous_order_back() {
        let (mut api, playlist_id, ids) = seeded_source_playlist(true, true);
        let client = answering(&api, None);
        assert!(api.move_in_playlist(playlist_id, 0, 2));
        assert_ne!(order(&api, playlist_id), ids);
        api.plugin_center_command("disable", &json!({"id": "fixture"}).to_string());
        assert_eq!(order(&api, playlist_id), ids, "its answer is discarded, so the move is not confirmed");
        client.stop();
    }
}

impl Chilpa {
    /// The playlists the plugins that are on keep.
    pub(crate) fn native_playlist_rows(&mut self) -> Vec<Playlist> {
        let mut rows = self.kept_native_playlists();
        rows.retain(|row| !self.catalog.turned_off(&row.source));
        rows
    }

    /// Every plugin's, on or off: a page left open and a folder still name theirs.
    pub(crate) fn kept_native_playlists(&mut self) -> Vec<Playlist> {
        for plugin in self.natives.ids() {
            if self.natives.library_kinds(&plugin).iter().any(|kind| kind == "playlists") {
                self.catalog.shelf(&format!("{plugin} section:playlists"));
            }
        }
        let cards = self.catalog.saved_playlist_summaries();
        let Some(lib) = self.library() else { return Vec::new() };
        let mut stored = lib.playlists().unwrap_or_default();
        let mut inserted = false;
        for card in &cards {
            if stored.iter().any(|p| p.provider == crate::source_opener::PROVIDER && p.instance == card.plugin && p.external_id == card.identity) { continue; }
            if let Ok(source) = lib.source_id(crate::source_opener::PROVIDER, &card.plugin) {
                inserted |= lib.sync_source_playlist(source, &card.identity, &card.title, "", Some(&card.art)).is_ok();
            }
        }
        if inserted { stored = lib.playlists().unwrap_or_default(); }
        let mut rows = Vec::new();
        for card in cards {
            let plugin = card.plugin.clone();
            let name = self.catalog.name(&plugin).unwrap_or_else(|| plugin.clone());
            let writable = self.natives.edits_playlists(&plugin) && card.editable;
            let Some(stored) = stored.iter().find(|p| p.provider == crate::source_opener::PROVIDER && p.instance == plugin && p.external_id == card.identity).cloned() else { continue };
            let mut row = crate::playlists::playlist_of(stored);
            row.id = card.id;
            row.source = plugin;
            row.provider = name;
            row.name = card.title;
            row.description = card.description;
            row.artwork_path = self.catalog.chosen_art_reference(&row.source, &card.identity).unwrap_or(card.art);
            row.track_count = card.track_count;
            row.updated_at = card.updated_at.unwrap_or(row.updated_at);
            row.writable = writable;
            rows.push(row);
        }
        rows
    }

    pub(crate) fn playlist_storage_id(&mut self, id: i64) -> Option<i64> {
        if id > 0 { return Some(id); }
        let row = self.kept_native_playlists().into_iter().find(|row| row.id == id)?;
        self.library()?.playlists().ok()?.into_iter()
            .find(|p| p.provider == crate::source_opener::PROVIDER && p.instance == row.source && p.external_id == row.external_id).map(|p| p.id)
    }

    pub(crate) fn mixed_playlist_entries(&mut self, ids: &[i64], persist: bool) -> Option<Vec<chilpa_library::PlaylistEntry>> {
        let mut entries = Vec::new();
        for id in ids {
            if *id >= 0 {
                let found = self.library()?.playlist_entries_for_tracks(&[*id]).ok()?;
                entries.push(found.into_iter().next()?);
            } else {
                let (track, art) = self.catalog.tracks_by_ids(&[*id]).into_iter().next()?;
                let lib = self.library()?;
                if !persist {
                    let known = lib.track_by_entry(&track.path).ok().flatten();
                    entries.push(chilpa_library::PlaylistEntry {
                        track_id: known.map(|(id, _)| id),
                        source_id: known.map(|(_, source)| source), external_id: track.path,
                    });
                    continue;
                }
                let source = lib.source_id(crate::source_opener::PROVIDER, &track.plugin).ok()?;
                let metadata = chilpa_library::PlaylistTrackMetadata {
                    external_id: track.path, title: track.title, artist: track.artist, album: track.album,
                    codec: track.format.as_ref().map(|f| f.codec.clone()),
                    sample_rate_hz: track.format.as_ref().and_then(|f| f.rate),
                    bit_depth: track.format.as_ref().and_then(|f| f.bits).map(u16::from),
                    duration_ms: track.duration_ms, artwork_path: (!art.is_empty()).then_some(art),
                    ..Default::default()
                };
                entries.push(lib.cache_playlist_tracks(source, &[metadata]).ok()?.into_iter().next()?);
            }
        }
        Some(entries)
    }

    fn playlist_refs(&mut self, ids: &[i64], plugin: &str) -> Option<Vec<String>> {
        let entries = self.mixed_playlist_entries(ids, false)?;
        entries.into_iter().map(|entry| {
            let (source, reference) = crate::source_opener::of_plugin(&entry.external_id)?;
            (source == plugin).then(|| reference.split('@').next().unwrap_or_default().to_string())
        }).collect()
    }

    /// Where a new playlist can be made, as the New playlist dialog's source
    /// chooser lists them: each with its icon, whether it takes the tracks,
    /// and a line to show under its name, what making it there does or why
    /// it cannot take them (`why`).
    pub fn playlist_sources_json(&mut self, ids: &[i64]) -> String {
        let mut rows = self.server_playlist_sources(ids);
        let root = Self::plugins_dir();
        for plugin in self.natives.ids() {
            if !self.natives.edits_playlists(&plugin) { continue; }
            let accepts = self.playlist_refs(ids, &plugin).is_some();
            let mut row = json!({"id":plugin,"name":self.catalog.name(&plugin).unwrap_or_else(|| plugin.clone()),
                "icon":crate::plugin_icons::image_url(&root, &plugin),"accepts":accepts,
                "detail":chilpa_i18n::t("Saved in your account there; only its own tracks")});
            if !accepts { row["why"] = chilpa_i18n::t("Only tracks from this source go in its playlists").into(); }
            rows.push(row);
        }
        rows.sort_by(|a,b| chilpa_collate::natural(a["name"].as_str().unwrap_or_default(), b["name"].as_str().unwrap_or_default()));
        json!(rows).to_string()
    }

    /// Dispatches a source mutation on the existing asynchronous action worker.
    pub fn write_source_playlist(&mut self, plugin: &str, id: i64, title: &str, description: &str, ids: &[i64], request: &str) -> bool {
        // A server makes the playlist itself; the picker adds to one of its
        // playlists as to any of the library's (`add_track_ids_to_playlist`).
        if id == 0 {
            if let Some(sent) = self.create_server_playlist(plugin, title, description, ids, request) {
                return sent;
            }
        }
        if !self.natives.edits_playlists(plugin) { return false; }
        let Some(tracks) = self.playlist_refs(ids, plugin) else { return false };
        let input = if id == 0 {
            if title.trim().is_empty() { return false; }
            json!({"action":"playlist.create","title":title,"description":description,"public":false,"initial_tracks":tracks,"request_id":request})
        } else {
            let Some(card) = self.catalog.card(id).filter(|c| c.plugin == plugin && c.metadata["editable"] == true) else { return false };
            if tracks.is_empty() || tracks.len() > 100 { return false; }
            json!({"action":"playlist.add","ref":card.identity,"tracks":tracks,"request_id":request})
        };
        if self.sources.native_actions.get(plugin).is_some_and(|s| s["pending"] == true) { return false; }
        self.sources_command("native", plugin, &input.to_string());
        true
    }

    pub fn refresh_playlist_sources(&mut self) {
        self.sources.playlist_refresh_pending = true;
        self.advance_playlist_refresh();
        for id in self.natives.ids() {
            if self.natives.library_kinds(&id).iter().any(|kind| kind == "playlists") {
                self.catalog.retry(&format!("{id} section:playlists"));
            }
        }
    }

    /// I keep an explicit refresh pending while a compatibility call owns the host.
    pub(crate) fn advance_playlist_refresh(&mut self) {
        if !self.sources.playlist_refresh_pending { return; }
        let refreshed = self.plugins.as_ref().and_then(|host| host.try_lock().ok()).map(|mut host| {
            host.refresh_playlist_reads();
        }).is_some();
        if refreshed || (self.plugins.is_none() && !self.plugins_starting()) {
            self.sources.playlist_refresh_pending = false;
            self.mark_library_changed();
        }
    }

    pub fn playlist_write_state(&mut self, plugin: &str) -> String {
        if let Some(state) = self.server_write_state(plugin) {
            return state;
        }
        self.advance_plugins();
        self.advance_sources();
        self.sources.native_actions.get(plugin).unwrap_or(&Value::Null).to_string()
    }

    pub fn order_playlist_folders(&mut self, ids: &[i64]) -> bool {
        self.library().is_some_and(|lib| lib.set_folder_order(ids).is_ok())
    }

    /// Reorders tracks of an editable native source playlist optimistically
    /// and dispatches `playlist.move` through the plugin action worker.
    pub(crate) fn move_group_in_source_playlist(&mut self, playlist_id: i64, rows: &[usize], to: usize) -> bool {
        let Some(card) = self.catalog.card(playlist_id) else { return false };
        if card.kind != crate::source_catalog::store::CardKind::Playlist || card.metadata["editable"] != true {
            return false;
        }
        if !self.natives.edits_playlists(&card.plugin) {
            return false;
        }
        if self.sources.native_actions.get(&card.plugin).is_some_and(|state| state["pending"] == true) {
            return false;
        }
        let Some(tracks) = self.catalog.tracks(playlist_id) else { return false };
        let count = tracks.len();
        if count < 2 || to >= count || rows.is_empty() || rows.iter().any(|&row| row >= count) {
            return false;
        }
        let mut picked = rows.to_vec();
        picked.sort_unstable();
        picked.dedup();
        let Some(before) = source_move_plan(&picked, to, count) else { return false };
        let members: Option<Vec<String>> = picked.iter().map(|&row| {
            tracks[row].metadata["member"].as_str().filter(|member| !member.is_empty()).map(str::to_owned)
        }).collect();
        let Some(members) = members else { return false };
        if !self.catalog.reorder_card_tracks(playlist_id, &picked, before) {
            return false;
        }
        let request = format!("move-{playlist_id}-{before}");
        let input = json!({
            "action": "playlist.move",
            "ref": card.identity,
            "members": members,
            "before": before,
            "request_id": request
        });
        self.sources_command("native", &card.plugin, &input.to_string());
        true
    }

    /// Settles the order a `playlist.move` showed before its answer. Anything
    /// but a write the source confirms (an error, a timeout, a read-only
    /// answer, a plugin stopped meanwhile) puts the replaced order back, and
    /// a running plugin is asked for the list again.
    pub(crate) fn settle_source_move(&mut self, source: &str, reference: &Value, confirmed: bool) {
        let Some(identity) = reference.as_str() else { return };
        self.catalog.settle_card_reorder(source, identity, confirmed);
        if !confirmed && self.natives.is_native(source) {
            self.catalog.invalidate_native_cards(source, std::slice::from_ref(reference));
        }
    }
}

/// Computes the 0-based `before` slot in the pre-move list matching drag-drop
/// semantics: dragging down inserts after `to` (`to + 1`), dragging up inserts
/// before `to`.
fn source_move_plan(rows: &[usize], to: usize, count: usize) -> Option<usize> {
    if rows.is_empty() || to >= count || rows.iter().any(|&row| row >= count) {
        return None;
    }
    Some(if rows.iter().any(|&row| row < to) { (to + 1).min(count) } else { to })
}
