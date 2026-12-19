//! AI Lists: playlists and recommendations a model makes. Its plugin owns the
//! workflow and talks to the model; this keeps every call to it off the
//! window thread, and asks it nothing while the screen is hidden (ADR-018).
use crate::Chilpa;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::mpsc,
    time::{Duration, Instant},
};

/// The folder every list goes into. A product name, not translated.
pub(crate) const FOLDER: &str = "AI Lists";
/// The keys of the rows under review in the shared track list: the row's
/// place after the colon.
const ROW_KEY: &str = "slop:";

#[derive(Default)]
pub(crate) struct State {
    selected: String,
    snapshot: Value,
    options: Value,
    error: String,
    pending: Option<Reply>,
    last_poll: Option<Instant>,
    /// The listener's commands behind the one in flight, in their order:
    /// two quick clicks are two commands.
    queued: VecDeque<(String, String)>,
    /// Moves when the rows under review change, for the track list to read
    /// them again.
    rows_rev: i32,
    /// What each row under review plays, as the track list last read them.
    paths: Vec<String>,
    /// The request in flight is the screen's own status poll.
    polling: bool,
    /// A command of the listener ended and the status after it is not read yet.
    settling: bool,
    /// Recent changed with the last command: read the options again.
    stale_options: bool,
    /// That read is in flight: the screen keeps asking until it lands, or
    /// a model chosen or a history cleared would show only after a visit.
    reading: bool,
    /// Rows taken out or moved that the plugin has not answered yet: until
    /// it has, a status read keeps the rows as the screen already has them.
    edits: u32,
}
type Reply = mpsc::Receiver<(String, Result<Value, String>)>;
impl State {
    fn sent(&mut self, reply: Reply, poll: bool) {
        self.pending = Some(reply);
        self.polling = poll;
        self.last_poll = Some(Instant::now());
    }
    /// Takes the reply in flight, if it is in.
    fn receive(&mut self) {
        let Some((method, result)) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.pending = None;
        // Only a status read ends the wait: Recent read again after a command
        // says nothing of where the request stands.
        self.settling = match method.as_str() {
            "slop.status" => false,
            // Recent, the model and the screen's own choices leave the
            // request as it was.
            "slop.options" | "slop.forget" | "slop.examples" | "slop.model" => self.settling,
            _ => true,
        };
        if matches!(method.as_str(), "slop.remove" | "slop.move") {
            self.edits = self.edits.saturating_sub(1);
        }
        if method == "slop.options" {
            self.reading = false;
        }
        self.stale_options |= matches!(method.as_str(), "slop.create" | "slop.open" | "slop.forget" | "slop.start" | "slop.examples" | "slop.refine" | "slop.model");
        match result {
            Ok(mut value) => match method.as_str() {
                "slop.options" => self.options = value,
                "slop.status" => {
                    if self.edits > 0 {
                        value["rows"] = self.snapshot["rows"].clone();
                    }
                    if value["rows"] != self.snapshot["rows"] {
                        self.rows_rev = self.rows_rev.wrapping_add(1);
                    }
                    self.snapshot = value
                }
                _ => self.last_poll = None,
            },
            Err(error) => self.error = error,
        }
    }
    /// The screen waits on the listener's command: queued, in flight, or
    /// answered without the status after it read. Its own poll is no wait.
    /// A row taken out or moved shows at once, so a second quick click
    /// names the row the listener sees, not the one the plugin still has
    /// there. A row the screen does not have is left for the plugin to refuse.
    fn edit_rows(&mut self, action: &str, input: &Value) {
        self.edits += 1;
        let Some(rows) = self.snapshot["rows"].as_array_mut() else { return };
        let len = rows.len();
        let at = |key: &str| input[key].as_u64().map(|n| n as usize).filter(|n| *n < len);
        match (action, at("row"), at("to")) {
            ("remove", Some(row), _) => { rows.remove(row); }
            ("move", Some(row), Some(to)) if row != to => {
                let moved = rows.remove(row);
                rows.insert(to, moved);
            }
            _ => return,
        }
        self.rows_rev = self.rows_rev.wrapping_add(1);
    }
    /// Options a command changed are still to be read.
    fn reading(&self) -> bool {
        self.stale_options || self.reading
    }
    fn busy(&self) -> bool {
        !self.queued.is_empty() || self.settling || (self.pending.is_some() && !self.polling)
    }
}
impl Chilpa {
    /// What the AI Lists screen shows. Called by the screen alone, on its
    /// timer while it shows: each call may ask the plugin for its status,
    /// at most every 350 ms.
    pub fn slop_lists_json(&mut self) -> String {
        self.slop_lists.receive();
        if self.slop_lists.pending.is_none() {
            if let Some((action, text)) = self.slop_lists.queued.pop_front() {
                self.slop_lists_send(&action, &text);
            }
        }
        let plugins = self.slop_list_plugins();
        if !plugins.contains(&self.slop_lists.selected) {
            self.natives.broker.revoke(&self.slop_lists.selected);
            self.slop_lists = State::default();
            if let Some(id) = plugins.first() {
                self.slop_lists.selected = id.clone();
                self.slop_request("slop.options", json!({}), false);
                // The screen waits for the plugin's status, a request
                // under way included, before it shows anything as settled.
                self.slop_lists.settling = true;
            }
        }
        if !self.slop_lists.selected.is_empty() && self.slop_lists.pending.is_none() {
            if std::mem::take(&mut self.slop_lists.stale_options) {
                self.slop_request("slop.options", json!({}), true);
                self.slop_lists.reading = true;
            } else if self.slop_lists.last_poll.is_none_or(|t| t.elapsed() > Duration::from_millis(350)) {
                self.slop_request("slop.status", json!({}), true);
            }
        }
        let folders: Vec<_> = self.playlist_folders().into_iter().map(|f| json!({"id":f.id,"name":f.name})).collect();
        let state = &self.slop_lists;
        json!({"installed":!plugins.is_empty(),"plugin":state.selected,"name":self.natives.display_name(&state.selected),
            "options":state.options,"sources":crate::playlist_import::with_icons(crate::plugin_broker::sources(&self.natives), &Self::plugins_dir()),
            "folders":folders,"folder":FOLDER,"state":state.snapshot,"error":state.error,"pending":state.busy(),"reading":state.reading(),"rows_rev":state.rows_rev}).to_string()
    }

    /// Whether an approved AI Lists plugin runs. It reads the running set
    /// and asks the plugin nothing, so the sidebar can ask it as it draws.
    pub fn slop_lists_available(&self) -> bool {
        !self.slop_list_plugins().is_empty()
    }

    fn slop_list_plugins(&self) -> Vec<String> {
        let mut ids = self.natives.ids();
        ids.sort();
        ids.retain(|id| self.natives.makes_slop_lists(id));
        ids
    }

    /// The listener's command on the screen, with its JSON payload.
    pub fn slop_lists_command(&mut self, action: &str, payload: &str) {
        if matches!(action, "cancel" | "reset") {
            self.natives.broker.revoke(&self.slop_lists.selected);
        }
        if matches!(action, "remove" | "move") {
            let input: Value = serde_json::from_str(payload).unwrap_or_default();
            self.slop_lists.edit_rows(action, &input);
        }
        self.slop_lists_send(action, payload);
    }

    /// Sends a command, or queues it behind the one in flight.
    fn slop_lists_send(&mut self, action: &str, payload: &str) {
        if self.slop_lists.pending.is_some() {
            self.slop_lists.queued.push_back((action.into(), payload.into()));
            return;
        }
        let mut input: Value = serde_json::from_str(payload).unwrap_or_else(|_| json!({}));
        if !input.is_object() { input = json!({}); }
        self.slop_lists.error.clear();
        let method = match action {
            "options" => "slop.options",
            "start" => "slop.start",
            "status" => "slop.status",
            "choose" => "slop.choose",
            "again" => "slop.again",
            "remove" => "slop.remove",
            "move" => "slop.move",
            "rename" => "slop.rename",
            "open" => "slop.open",
            "forget" => "slop.forget",
            "examples" => "slop.examples",
            "refine" => "slop.refine",
            "model" => "slop.model",
            "cancel" => "slop.cancel",
            "reset" => "slop.reset",
            "create" => {
                let target = input["target"].as_str().filter(|t| !t.is_empty()).unwrap_or("local").to_string();
                let catalogs: Vec<String> = crate::plugin_broker::sources(&self.natives).iter()
                    .filter_map(|v| v["id"].as_str().map(str::to_owned)).collect();
                input["target"] = json!(target);
                input["grant"] = json!(self.natives.broker.grant(&self.slop_lists.selected, &[target], &catalogs));
                // The folder is found or made on the request's thread, with
                // the library's own connection there.
                input["folder"] = json!(FOLDER);
                "slop.create"
            }
            _ => return,
        };
        self.slop_request(method, input, false);
    }

    fn slop_request(&mut self, method: &str, mut input: Value, poll: bool) {
        let natives = self.natives.clone();
        let owner = self.slop_lists.selected.clone();
        let method = method.to_string();
        let (tx, rx) = mpsc::channel();
        self.slop_lists.sent(rx, poll);
        std::thread::spawn(move || {
            let result = (|| {
                if method == "slop.create" {
                    input["folder"] = json!(ai_lists_folder()?);
                }
                natives.call(&owner, &method, input, Duration::from_secs(45))
            })();
            let _ = tx.send((method, result));
        });
    }

    /// Plays the list on the screen, in its order, or adds it to the queue.
    /// A library row plays its file or its server's track; a source row,
    /// its source's track; an album row, the record's tracks.
    pub fn slop_lists_play(&mut self, queue_only: bool) -> bool {
        let rows: Vec<Value> = self.slop_lists.snapshot["rows"].as_array().cloned().unwrap_or_default();
        let local = |row: &Value| row["source"] == "local";
        let number = |text: &Value| text.as_str().and_then(|s| s.parse::<i64>().ok());
        let track_ids: Vec<i64> = rows.iter().filter(|r| local(r)).filter_map(|r| number(&r["ref"])).collect();
        let files: std::collections::HashMap<i64, String> = self.library()
            .and_then(|lib| lib.tracks_by_ids(&track_ids).ok()).unwrap_or_default().into_iter()
            .map(|track| (track.id, crate::browse::row_of(track).path)).collect();
        let mut paths = Vec::new();
        for row in &rows {
            let reference = row["ref"].as_str().unwrap_or_default();
            if reference.is_empty() {
                if let Some(album) = number(&row["album_ref"]).filter(|_| local(row)) {
                    paths.extend(self.album_paths(&[album]));
                }
            } else if local(row) {
                paths.extend(number(&row["ref"]).and_then(|id| files.get(&id).cloned()));
            } else if let Some(source) = row["source"].as_str() {
                paths.push(crate::source_opener::entry_of(source, reference));
            }
        }
        if paths.is_empty() {
            return false;
        }
        if queue_only { self.enqueue_here(&paths) } else { self.play_from(&paths, 0) }
        true
    }

    /// The list under review as the app's track rows, each with its key, so
    /// the shared track list draws them, plays from any of them, and moves
    /// or takes them out through the plugin. A library row is the library's
    /// own; a source row carries what the plugin knows of it.
    pub fn slop_lists_rows(&mut self) -> (Vec<crate::TrackEntry>, Vec<String>) {
        let rows: Vec<Value> = self.slop_lists.snapshot["rows"].as_array().cloned().unwrap_or_default();
        let number = |text: &Value| text.as_str().and_then(|s| s.parse::<i64>().ok());
        let ids: Vec<i64> = rows.iter().filter(|r| r["source"] == "local").filter_map(|r| number(&r["ref"])).collect();
        let mut library: std::collections::HashMap<i64, crate::TrackRow> = self.library()
            .and_then(|lib| lib.tracks_by_ids(&ids).ok()).unwrap_or_default().into_iter()
            .map(|track| (track.id, crate::browse::row_of(track))).collect();
        let blacklist = self.catalog.blacklist();
        // A list that is off or empty hides nothing: the library is not asked.
        let hidden = if blacklist.active() {
            self.library().and_then(|lib| lib.blacklist_hidden_tracks(&ids).ok()).unwrap_or_default()
        } else {
            Default::default()
        };
        let mut entries = Vec::with_capacity(rows.len());
        let mut keys = Vec::with_capacity(rows.len());
        let mut paths = Vec::with_capacity(rows.len());
        for (index, row) in rows.iter().enumerate() {
            let local = number(&row["ref"]).filter(|_| row["source"] == "local");
            let own = local.and_then(|id| library.remove(&id));
            let track = own.unwrap_or_else(|| source_row(row));
            let blocked = match local {
                Some(id) => hidden.contains(&id),
                None => blacklist.hides_track(&crate::blacklist::TrackFacts { artist: &track.artist, composers: &[],
                    album_title: &track.album, album_artist: "", genres: &[] }),
            };
            if blocked {
                // Its place stays, so a key still names the row it was made for.
                paths.push(String::new());
                continue;
            }
            paths.push(track.path.clone());
            entries.push(crate::TrackEntry::Track(track));
            keys.push(format!("{ROW_KEY}{index}"));
        }
        self.slop_lists.paths = paths;
        (entries, keys)
    }

    /// Whether the row under review with this key is the one sounding.
    pub(crate) fn slop_lists_row_playing(&self, key: &str) -> bool {
        let Some(index) = row_index(key) else { return false };
        self.now.playing && self.slop_lists.paths.get(index).is_some_and(|path| !path.is_empty() && *path == self.now.path)
    }

    /// A row's action from the shared track list: play from it, take it out,
    /// or move it to another row's place.
    pub(crate) fn slop_lists_row_action(&mut self, key: &str, action: &str, target: &str) -> bool {
        let Some(index) = row_index(key) else { return false };
        match action {
            "play" => {
                let (entries, keys) = self.slop_lists_rows();
                let paths: Vec<(usize, String)> = entries.into_iter().zip(keys.iter().map(|key| row_index(key).unwrap_or_default()))
                    .filter_map(|(entry, at)| match entry { crate::TrackEntry::Track(t) if t.available && !t.path.is_empty() => Some((at, t.path)), _ => None }).collect();
                let Some(start) = paths.iter().position(|(at, _)| *at >= index) else { return false };
                let paths: Vec<String> = paths.into_iter().map(|(_, path)| path).collect();
                self.play_from(&paths, start);
            }
            "remove" => self.slop_lists_command("remove", &json!({"row": index}).to_string()),
            "move" => match row_index(target) {
                Some(to) if to != index => self.slop_lists_command("move", &json!({"row": index, "to": to}).to_string()),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// The menu of a row under review: play from it, or take it out.
    pub(crate) fn slop_lists_row_menu(&self) -> Vec<Value> {
        let item = |act: &str, label: &str| json!({"act": act, "text": chilpa_i18n::t(label)});
        vec![item("play", chilpa_i18n::mark("Play from here")), item("listen:remove", chilpa_i18n::mark("Take out"))]
    }
}

/// The row's place from its key in the shared track list.
pub(crate) fn row_index(key: &str) -> Option<usize> {
    key.strip_prefix(ROW_KEY)?.parse().ok()
}

/// A source's track under review, as a list draws it: it plays through its
/// source, like the whole list does.
fn source_row(row: &Value) -> crate::TrackRow {
    let text = |name: &str| row[name].as_str().unwrap_or_default().to_string();
    let reference = text("ref");
    let path = match row["source"].as_str() {
        Some(source) if !reference.is_empty() && source != "local" => crate::source_opener::entry_of(source, &reference),
        _ => String::new(),
    };
    let quality = &row["quality"];
    crate::TrackRow {
        id: 0,
        available: !path.is_empty(),
        path,
        title: text("title"),
        artist: text("artist"),
        album: text("album"),
        album_id: 0,
        disc: 0,
        number: 0,
        position: String::new(),
        duration_ms: row["duration_ms"].as_u64().unwrap_or(0),
        plays: 0,
        quality: crate::quality::Quality::of_codec(quality["codec"].as_str().unwrap_or_default(),
            quality["bits"].as_u64().map(|b| b as u8), quality["rate"].as_u64().map(|r| r as u32)),
        bit_depth: quality["bits"].as_u64().map(|b| b as u8),
        artwork_path: String::new(),
        composer: String::new(),
        disc_subtitle: String::new(),
        work: String::new(),
        section: String::new(),
        root_work_id: 0,
        composer_target: String::new(),
        groups: None,
        explicit: None,
        ai_generated: None,
        credits: None,
    }
}

/// The id of the "AI Lists" folder, made the first time a list is saved.
fn ai_lists_folder() -> Result<i64, String> {
    let library = chilpa_library::Library::open_existing(&chilpa_library::Library::default_path()).map_err(|e| e.to_string())?;
    let folders = library.playlist_folders().map_err(|e| e.to_string())?;
    if let Some(folder) = folders.iter().find(|f| f.name == FOLDER) {
        return Ok(folder.id);
    }
    library.create_playlist_folder(FOLDER, "").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_the_blacklist_hides_leave_the_list_and_keys_keep_their_rows() {
        let directory = tempfile::tempdir().unwrap();
        let mut api = crate::Chilpa::new();
        // A library of the test's own, never the profile's.
        api.library = Some(chilpa_library::Library::open(&directory.path().join("library.sqlite3")).unwrap());
        api.catalog.set_blacklist(std::sync::Arc::new(crate::blacklist::Blacklist::of(&["Blocked"], &[], &[])));
        api.slop_lists.snapshot = json!({"rows": [
            {"source": "fixture", "ref": "track:1", "title": "One", "artist": "Kept"},
            {"source": "fixture", "ref": "track:2", "title": "Two", "artist": "Blocked"},
            {"source": "fixture", "ref": "track:3", "title": "Three", "artist": "Kept", "album": "Record"},
        ]});
        let (entries, keys) = api.slop_lists_rows();
        assert_eq!(entries.len(), 2);
        assert_eq!(keys, [format!("{ROW_KEY}0"), format!("{ROW_KEY}2")]);
        assert_eq!(api.slop_lists.paths.len(), 3, "a hidden row keeps its place");
        assert!(api.slop_lists.paths[1].is_empty());
    }
    fn reply(method: &str, value: Value) -> Reply {
        let (tx, rx) = mpsc::channel();
        tx.send((method.into(), Ok(value))).unwrap();
        rx
    }
    #[test]
    fn reading_recent_after_a_command_does_not_end_the_wait() {
        let mut state = State::default();
        state.sent(reply("slop.start", json!({})), false);
        state.receive();
        assert!(state.stale_options);
        state.sent(reply("slop.options", json!({"recent":[{"id":"1"}]})), true);
        state.receive();
        assert!(state.busy(), "Recent read, the status after the command not yet");
        state.sent(reply("slop.status", json!({"phase":"asking","busy":true})), true);
        state.receive();
        assert!(!state.busy());
        assert_eq!(state.snapshot["phase"], "asking");
    }
    #[test]
    fn forgetting_hiding_the_examples_or_changing_the_model_does_not_hold_the_screen() {
        for method in ["slop.forget", "slop.examples", "slop.model"] {
            let mut state = State::default();
            state.sent(reply(method, json!({})), false);
            assert!(state.busy(), "{method} in flight");
            state.receive();
            assert!(!state.busy(), "{method} answered");
            assert!(state.stale_options, "Recent, the examples or the model read again");
        }
    }
    #[test]
    fn a_row_taken_out_or_moved_shows_at_once_and_an_older_status_does_not_bring_it_back() {
        let titles = |state: &State| -> Vec<String> {
            state.snapshot["rows"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap().to_string()).collect()
        };
        let rows = |names: &[&str]| json!({"phase": "review", "rows": names.iter().map(|n| json!({"title": n})).collect::<Vec<_>>()});
        let mut state = State { snapshot: rows(&["A", "B", "C"]), ..Default::default() };
        state.edit_rows("remove", &json!({"row": 0}));
        state.edit_rows("move", &json!({"row": 1, "to": 0}));
        assert_eq!(titles(&state), ["C", "B"], "the second click names the rows on screen");
        assert_eq!(state.rows_rev, 2, "the track list reads them again each time");
        state.sent(reply("slop.status", rows(&["A", "B", "C"])), true);
        state.receive();
        assert_eq!(titles(&state), ["C", "B"], "a status read sent before the plugin took them");
        for method in ["slop.remove", "slop.move"] {
            state.sent(reply(method, json!({})), false);
            state.receive();
        }
        state.sent(reply("slop.status", rows(&["C", "B"])), true);
        state.receive();
        assert_eq!((titles(&state), state.rows_rev, state.edits), (vec!["C".to_string(), "B".to_string()], 2, 0));
        state.edit_rows("remove", &json!({"row": 9}));
        assert_eq!((titles(&state).len(), state.rows_rev), (2, 2), "a row the screen does not have is the plugin's to refuse");
    }
    #[test]
    fn the_screen_keeps_reading_until_the_options_a_command_changed_are_in() {
        let mut state = State::default();
        state.sent(reply("slop.model", json!({})), false);
        state.receive();
        assert!(!state.busy() && state.reading(), "the buttons are free, the options are due");
        state.stale_options = false;
        state.reading = true;
        state.sent(reply("slop.options", json!({"model": "large"})), true);
        assert!(state.reading(), "the read is in flight");
        state.receive();
        assert!(!state.reading());
        assert_eq!(state.options["model"], "large");
    }
    #[test]
    fn the_screens_own_poll_never_holds_it_busy() {
        let mut state = State::default();
        for _ in 0..3 {
            state.sent(reply("slop.status", json!({"phase":"idle"})), true);
            assert!(!state.busy(), "a poll in flight");
            state.receive();
            assert!(!state.busy(), "a poll answered");
        }
    }
    #[test]
    fn a_command_holds_the_screen_busy_until_the_status_after_it_is_read() {
        let mut state = State::default();
        state.queued.push_back(("start".into(), "{}".into()));
        assert!(state.busy(), "queued behind a poll");
        state.queued.clear();
        state.sent(reply("slop.start", json!({"run":"1"})), false);
        assert!(state.busy(), "in flight");
        state.receive();
        assert!(state.busy(), "answered, the status after it not read yet");
        assert!(state.stale_options, "a new request goes into Recent");
        state.sent(reply("slop.status", json!({"phase":"asking","busy":true})), true);
        assert!(state.busy(), "the poll after it in flight");
        state.receive();
        assert!(!state.busy(), "the status after it read");
        assert_eq!(state.snapshot["phase"], "asking");
    }
}
