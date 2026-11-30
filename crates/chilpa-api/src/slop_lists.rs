//! AI Lists: playlists and recommendations a model makes. Its plugin owns the
//! workflow and talks to the model; this keeps every call to it off the
//! window thread, and asks it nothing while the screen is hidden (ADR-018).
use crate::Chilpa;
use serde_json::{json, Value};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

/// The folder every list goes into. A product name, not translated.
pub(crate) const FOLDER: &str = "AI Lists";

#[derive(Default)]
pub(crate) struct State {
    selected: String,
    snapshot: Value,
    options: Value,
    error: String,
    pending: Option<Reply>,
    last_poll: Option<Instant>,
    queued: Option<(String, String)>,
    /// The request in flight is the screen's own status poll.
    polling: bool,
    /// A command of the listener ended and the status after it is not read yet.
    settling: bool,
    /// Recent changed with the last command: read the options again.
    stale_options: bool,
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
            // Recent and the screen's own choices leave the request as it was.
            "slop.options" | "slop.forget" | "slop.examples" => self.settling,
            _ => true,
        };
        self.stale_options |= matches!(method.as_str(), "slop.create" | "slop.open" | "slop.forget" | "slop.start" | "slop.examples");
        match result {
            Ok(value) => match method.as_str() {
                "slop.options" => self.options = value,
                "slop.status" => self.snapshot = value,
                _ => self.last_poll = None,
            },
            Err(error) => self.error = error,
        }
    }
    /// The screen waits on the listener's command: queued, in flight, or
    /// answered without the status after it read. Its own poll is no wait.
    fn busy(&self) -> bool {
        self.queued.is_some() || self.settling || (self.pending.is_some() && !self.polling)
    }
}
impl Chilpa {
    /// What the AI Lists screen shows. Called by the screen alone, on its
    /// timer while it shows: each call may ask the plugin for its status,
    /// at most every 350 ms.
    pub fn slop_lists_json(&mut self) -> String {
        self.slop_lists.receive();
        if self.slop_lists.pending.is_none() {
            if let Some((action, text)) = self.slop_lists.queued.take() {
                self.slop_lists_command(&action, &text);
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
            } else if self.slop_lists.last_poll.is_none_or(|t| t.elapsed() > Duration::from_millis(350)) {
                self.slop_request("slop.status", json!({}), true);
            }
        }
        let folders: Vec<_> = self.playlist_folders().into_iter().map(|f| json!({"id":f.id,"name":f.name})).collect();
        let state = &self.slop_lists;
        json!({"installed":!plugins.is_empty(),"plugin":state.selected,"name":self.natives.display_name(&state.selected),
            "options":state.options,"sources":crate::playlist_import::with_icons(crate::plugin_broker::sources(&self.natives), &Self::plugins_dir()),
            "folders":folders,"folder":FOLDER,"state":state.snapshot,"error":state.error,"pending":state.busy()}).to_string()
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
        if self.slop_lists.pending.is_some() {
            self.slop_lists.queued = Some((action.into(), payload.into()));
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
    fn forgetting_or_hiding_the_examples_does_not_hold_the_screen() {
        for method in ["slop.forget", "slop.examples"] {
            let mut state = State::default();
            state.sent(reply(method, json!({})), false);
            assert!(state.busy(), "{method} in flight");
            state.receive();
            assert!(!state.busy(), "{method} answered");
            assert!(state.stale_options, "Recent or the examples read again");
        }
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
        state.queued = Some(("start".into(), "{}".into()));
        assert!(state.busy(), "queued behind a poll");
        state.queued = None;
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
