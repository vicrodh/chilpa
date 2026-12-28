//! Background catalog, installation and compatibility settings workflow.
#[path = "plugin_export.rs"]
pub(crate) mod export;
#[cfg(test)]
mod waiting_tests;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use chilpa_plugin_center::{latest_per_plugin, matches_filter, Page, Teller, View};
use crate::{plugins::Plugins, Chilpa, PreparedPlugin};
use chilpa_library::store::sonic::ANALYZER;
use serde_json::{json, Value};
use std::{path::PathBuf, sync::{Arc, Mutex, mpsc, atomic::{AtomicBool, Ordering}}};

pub(crate) struct PluginCenter {
    commands: Arc<mpsc::SyncSender<(String, Value)>>,
    view: Arc<View>,
    library_dirty: Arc<AtomicBool>,
    removed: Arc<Mutex<Vec<String>>>,
    refreshed: Arc<Mutex<Vec<String>>>,
    inbox: Arc<Mutex<crate::plugin_notifications::Inbox>>,
    playback: Arc<AtomicBool>,
    /// A quiet question is in the mailbox, not read yet: no other goes in.
    asking: Arc<AtomicBool>,
}

/// Room for one command of the user, one of maintenance and the answers of
/// the calls in flight, so that an answer never costs a click.
const MAILBOX: usize = 16;

impl PluginCenter {
    fn start(plugins: Arc<Mutex<Plugins>>, root: PathBuf, catalog: Arc<crate::source_catalog::Catalog>, playback_active: bool) -> Self {
        let (sender, receiver) = mpsc::sync_channel::<(String, Value)>(MAILBOX);
        let commands = Arc::new(sender);
        let view = Arc::new(View::default());
        let shared = view.clone();
        let library_dirty = Arc::new(AtomicBool::new(false));
        let changed = library_dirty.clone();
        let removed = Arc::new(Mutex::new(Vec::new()));
        let deleted = removed.clone();
        let refreshed = Arc::new(Mutex::new(Vec::new()));
        let reload = refreshed.clone();
        let inbox = Arc::new(Mutex::new(crate::plugin_notifications::Inbox::default()));
        let notifications = inbox.clone();
        let playback = Arc::new(AtomicBool::new(playback_active));
        let playing = playback.clone();
        let completions = Arc::downgrade(&commands);
        let asking = Arc::new(AtomicBool::new(false));
        let asked = asking.clone();
        let teller = Teller::new(changed.clone(), std::time::Duration::from_secs(3),
            |plugins: &Mutex<Plugins>| plugins.lock().ok().map(|host| host.catalog_states()), |states| crate::plugin_library::keep_states(states));
        std::thread::spawn(move || {
            // The start tells it once; a library busy then is told here.
            teller.until_kept(&plugins);
            let launcher = plugins.lock().ok().and_then(|host| host.compatibility_launcher());
            let mut evidence = crate::plugin_evidence::Evidence::load(&root.join(".repositories"),
                launcher.and_then(|launcher| launcher.inspection_revision()));
            let mut pending: Option<PreparedPlugin> = None;
            let mut state = json!({"repositories":[],"catalog":[],"installed":[],"form":null,"proposal":null,
                "web_sign_in":crate::web_sign_in::executable().is_some()});
            let mut page = Page::default();
            let mut updates = crate::plugin_notifications::Inbox::load(&root.join(".repositories"));
            *notifications.lock().unwrap() = updates.clone();
            loop {
                let (action, input) = match receiver.recv_timeout(std::time::Duration::from_secs(60)) {
                    Ok(command) => command,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if !shared.begin(true, "updates_tick") { continue; }
                        ("updates_tick".to_string(), json!({}))
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                if action.starts_with("updates_") {
                    let previous_revision = updates.revision();
                    let mut manager_changed = false;
                    let result = (|| {
                        let repositories = crate::plugins::catalogs(&root)?;
                        if matches!(action.as_str(), "updates_automatic" | "updates_read" | "updates_apply" | "updates_app_read") {
                            updates.action(&action, &input, &root.join(".repositories"))?;
                        }
                        let checked = (action == "updates_check" || updates.due()) && !chilpa_core::network::current().offline;
                        if checked { let _ = updates.check(&root, &plugins, &repositories, action == "updates_check"); }
                        let mut activated = Vec::new();
                        let applied = updates.apply(&root, &plugins, &repositories, &playing, &mut state, &mut activated)?;
                        reload.lock().unwrap().extend(activated);
                        if checked || applied {
                            manager_changed = true;
                            let _ = run("filter", &json!({}), &root, &plugins, &mut pending, &mut state, &mut evidence, &playing)?;
                            teller.tell(&plugins, |states| catalog.set_source_states(states.clone()));
                            changed.store(true, Ordering::Release);
                        }
                        Ok::<(), String>(())
                    })();
                    if updates.revision() != previous_revision { *notifications.lock().unwrap() = updates.clone(); }
                    if let Err(error) = result { state["error"] = error.into(); manager_changed = true; }
                    // An update applied took the page with it.
                    if manager_changed && state["settings_id"].is_null() { page.turn(&mut state, None, false); }
                    if manager_changed { shared.publish(&state); }
                    shared.finish(action == "updates_tick");
                    continue;
                }
                // A plugin that waits is asked without a word of it: its page changes with the answer.
                if action == "settings_asked" {
                    asked.store(false, Ordering::Release);
                    let id = input["id"].as_str().unwrap_or("").to_string();
                    let native = plugins.lock().ok().and_then(|host| host.natives.is_native(&id).then(|| host.natives.clone()));
                    if let (Some(natives), Some(sender)) = (native, completions.upgrade()) {
                        if let Some(turn) = page.ask(&mut state, &id, std::time::Instant::now()) {
                            std::thread::spawn(move || { let _ = sender.send(("settings_answered".into(), ask(&natives, &id, "settings", json!({}), turn))); });
                        }
                    }
                    shared.publish(&state);
                    continue;
                }
                if action == "settings_closed" {
                    page.turn(&mut state, None, false);
                    shared.publish(&state);
                    continue;
                }
                if matches!(action.as_str(), "native_settings_result" | "settings_answered") {
                    // A sign-in window that cannot open stays off until the next start: the
                    // link then opens the browser, as without one.
                    if input["web_sign_in_failed"] == true { state["web_sign_in"] = false.into(); }
                    let quiet = action == "settings_answered";
                    let (id, turn, failed) = (input["id"].as_str().unwrap_or(""), input["turn"].as_u64().unwrap_or(0), !input["error"].is_null());
                    if !quiet || failed {
                        crate::plugin_evidence::log_event(&root.join(".repositories"), input["action"].as_str().unwrap_or("settings"),
                            !failed, std::time::Duration::from_millis(input["elapsed_ms"].as_u64().unwrap_or(0)));
                    }
                    // What an action did stands, though its page is gone.
                    let mut completed = input["action"] == "submit" && !failed;
                    if quiet {
                        let answer = if failed { Err(input["error"].as_str().unwrap_or("").to_string()) } else { Ok(input["form"].clone()) };
                        completed = page.answered(&mut state, id, turn, answer);
                    } else if page.counts(turn) {
                        state["settings_loading_id"] = Value::Null;
                        state["error"] = input["error"].clone();
                        if let Some(form) = input.get("form") {
                            state["pages"] = json!([]);
                            state["maintenance_failed"] = false.into();
                            completed |= page.show(&mut state, form.clone());
                        }
                    }
                    if completed { reload.lock().unwrap().push(id.to_string()); }
                    shared.publish(&state);
                    continue;
                }
                if action == "web_sign_in" {
                    let id = input["id"].as_str().unwrap_or("").to_string();
                    let native = plugins.lock().ok().and_then(|host| host.natives.is_native(&id).then(|| (host.natives.clone(),
                        host.list().into_iter().find(|plugin| plugin.id == id).map(|plugin| plugin.name).unwrap_or_default())));
                    let capture = crate::web_sign_in::Capture::from_link(&input["url"], &input["capture"]);
                    let window = crate::web_sign_in::executable();
                    let skipped = if native.is_none() { "not-a-process-plugin" } else if capture.is_none() { "malformed-link" }
                        else if window.is_none() { "no-window" } else { "closing" };
                    if let (Some((natives, name)), Some(capture), Some(window), Some(sender)) =
                        (native, capture, window, completions.upgrade()) {
                        let turn = page.turn(&mut state, Some(&id), true);
                        state["error"] = Value::Null;
                        shared.publish(&state);
                        let revision = input["revision"].clone();
                        std::thread::spawn(move || {
                            let started = std::time::Instant::now();
                            let outcome = crate::web_sign_in::run(&window, &capture, &name);
                            let failed = matches!(outcome, crate::web_sign_in::Outcome::Failed(_));
                            // The reached address goes back as the plugin's own action; a
                            // closed or failed window only refreshes its page.
                            let mut result_input = if let crate::web_sign_in::Outcome::Reached(address) = outcome {
                                let mut values = serde_json::Map::new();
                                values.insert(capture.field.clone(), address.into());
                                ask(&natives, &id, "submit", json!({"revision":revision,"action":capture.action,"values":values}), turn)
                            } else { ask(&natives, &id, "settings", json!({}), turn) };
                            result_input["elapsed_ms"] = (started.elapsed().as_millis() as u64).into();
                            result_input["web_sign_in_failed"] = failed.into();
                            let _ = sender.send(("native_settings_result".into(), result_input));
                        });
                    } else {
                        eprintln!("warning: web-sign-in: step=start skipped={skipped}");
                        state["web_sign_in"] = false.into();
                        shared.publish(&state);
                    }
                    shared.finish(false);
                    continue;
                }
                if matches!(action.as_str(), "settings" | "submit") {
                    let id = input["id"].as_str().unwrap_or("");
                    let native = plugins.lock().ok().and_then(|host| host.natives.is_native(id).then(|| host.natives.clone()));
                    if let Some(natives) = native {
                        let params = if action == "submit" { input["submission"].clone() } else { json!({}) };
                        let turn = page.turn(&mut state, Some(id), false);
                        state["error"] = Value::Null;
                        shared.publish(&state);
                        let id = id.to_string();
                        let completed_action = action.clone();
                        if let Some(sender) = completions.upgrade() {
                            std::thread::spawn(move || { let _ = sender.send(("native_settings_result".into(), ask(&natives, &id, &completed_action, params, turn))); });
                        }
                        shared.finish(false);
                        continue;
                    }
                    page.turn(&mut state, Some(id), action == "submit");
                    state["settings_loading_id"] = Value::Null;
                }
                let started = std::time::Instant::now();
                let result = run(&action, &input, &root, &plugins, &mut pending, &mut state, &mut evidence, &playing);
                if let Ok(Some(id)) = &result { reload.lock().unwrap().push(id.clone()); }
                if result.is_ok() && action == "integration" && matches!(input["field"].as_str(), Some("genres_from_musicbrainz" | "composers_from_musicbrainz")) {
                    teller.tell(&plugins, |states| catalog.set_source_states(states.clone()));
                }
                // Said after a failure too: one that would not start can leave the version before it running.
                if matches!(action.as_str(), "enable" | "disable" | "install" | "install_native" | "install_local" | "restart" | "grant_network") {
                    teller.tell(&plugins, |states| catalog.set_source_states(states.clone()));
                    changed.store(true, Ordering::Release);
                }
                if result.is_ok() && matches!(action.as_str(), "submit" | "integration" | "enable" | "restart" | "grant_network") { if let Some(id) = input["id"].as_str() { reload.lock().unwrap().push(id.to_string()); } }
                if result.is_ok() && action == "uninstall" { if let Some(id) = input["id"].as_str() { catalog.genre_source(id, false); catalog.composer_source(id, false); deleted.lock().unwrap().push(id.to_string()); } }
                if result.is_ok() && matches!(action.as_str(), "library_visibility" | "integration" | "sidebar_position" | "download_access" | "enable" | "disable" | "install" | "install_native" | "install_local" | "restart" | "grant_network" | "uninstall" | "tint" | "icon") { changed.store(true, Ordering::Release); }
                if result.is_ok() && matches!(action.as_str(), "restart" | "enable" | "disable" | "uninstall" | "grant_network" | "export_folder" | "install" | "install_native" | "install_local") {
                    page.turn(&mut state, None, false);
                }
                if action == "prepare" {
                    state["validation"] = json!({"id":input["id"],"repository_id":input["repository"],
                        "state":if result.is_ok() {"passed"} else {"failed"},
                        "light":if result.is_ok() {"green"} else {"red"},
                        "problem":result.as_ref().err()});
                }
                if !matches!(action.as_str(), "tick" | "downloads_tick") || result.is_err() {
                    crate::plugin_evidence::log_event(&root.join(".repositories"), &action, result.is_ok(), started.elapsed());
                }
                if action == "tick" && result.is_err() { state["maintenance_failed"] = true.into(); }
                if matches!(action.as_str(), "settings" | "restart") && result.is_ok() { state["maintenance_failed"] = false.into(); }
                if !matches!(action.as_str(), "tick" | "downloads_tick") || result.is_err() { state["error"] = result.err().unwrap_or_default().into(); }
                if let Ok(host) = plugins.lock() {
                    if let Ok(requests) = host.network_requests.lock() { state["network_requests"] = json!(*requests); }
                }
                shared.publish(&state);
                shared.finish(matches!(action.as_str(), "tick" | "downloads_tick"));
            }
        });
        Self { commands, view, library_dirty, removed, refreshed, inbox, playback, asking }
    }
    fn command(&self, action: &str, input: Value) {
        // Neither shows as activity: a question of a page that waits, and its closing.
        if action == "settings" && input["refresh"] == true {
            if !self.asking.swap(true, Ordering::AcqRel) && self.commands.try_send(("settings_asked".into(), input)).is_err() { self.asking.store(false, Ordering::Release); }
            return;
        }
        if action == "settings_closed" { let _ = self.commands.try_send((action.into(), input)); return; }
        let background = matches!(action, "tick" | "downloads_tick" | "updates_tick");
        if !self.view.begin(background, action) { return; }
        // One foreground action can wait behind maintenance without being lost.
        if self.commands.try_send((action.to_string(), input)).is_err() {
            self.view.reject(background);
        }
    }

    fn snapshot(&self) -> Value {
        self.view.snapshot()
    }
}

impl Chilpa {
    pub fn plugin_notifications(&mut self, revision: u64) -> Option<(u64, String)> {
        // The plugin centre would start the plugins under the startup cover.
        if self.library_upgrading() { return None; }
        self.ensure_plugin_center();
        self.plugin_center.as_ref()?.inbox.lock().ok()?.snapshot(revision)
    }
    pub fn plugin_updates_command(&mut self, action: &str, input: &str) {
        if self.library_upgrading() { return; }
        self.ensure_plugin_center();
        self.plugin_center_command(action, input);
    }
    fn ensure_plugin_center(&mut self) {
        if self.plugin_center.is_none() {
            if self.plugins.is_none() { self.start_plugins(); }
            if let Some(plugins) = &self.plugins {
                let center = PluginCenter::start(plugins.clone(), Self::plugins_dir(), self.catalog.clone(), self.plugin_playback_active());
                center.command("refresh", json!({"initial":true}));
                self.plugin_center = Some(center);
            }
        }
    }
    pub(crate) fn plugin_update_activity(&self, playing: bool) {
        if let Some(center) = &self.plugin_center { center.playback.store(playing, Ordering::Release); }
    }
    pub(crate) fn plugin_playback_active(&self) -> bool {
        // A stopped window can still have a worker using a plugin. A queue
        // that waits paused without a player, restored or released for an
        // update, holds none.
        let local = !self.plays.is_empty() || (self.player.is_none() && self.now.playing && !self.now.paused);
        local || self.listen.pending.is_some() || self.casting.local_start.is_some()
            || self.casting.active() && (self.now.playing || self.now.paused)
    }
    /// A pause is enough to update a plugin. The paused play lets go of its
    /// player and its stream; the queue, the track and its second stay, and
    /// play picks them up the way it does after a restart. Without a queue
    /// to come back to, the paused track is stopped. What sounds is left
    /// alone: the update then asks for a pause.
    pub(crate) fn release_paused_play(&mut self) {
        if self.casting.active() || self.player.is_none() { return; }
        // What it said unread may be the start of the track a Next went to,
        // or how it ended.
        self.catch_up();
        if !(self.now.playing && self.now.paused) { return; }
        if self.queue.is_empty() { self.halt(); return; }
        self.keep_place(true);
        let ahead = self.leave_for_next();
        // It leaves the window before its player closes: nothing it says
        // from here on is about the queue, which goes on after this with its
        // mark to stop and its sleep timer.
        self.reset_channel_consent();
        self.plays.retire(crate::plays::Fate::Stopped);
        self.retire_player(crate::plays::Leaving::Drained);
        if let Some(ahead) = ahead { self.wait_at(ahead); return; }
        self.now.seconds = self.now.seconds.max(0.0);
        self.restored_at = Some(self.now.seconds);
    }
    /// Advances pending plugin work and returns a document only after a visible change.
    /// Keep the returned revision with the receiving view and pass `None` on its first read.
    pub fn plugin_center_snapshot(&mut self, seen: Option<u64>) -> Option<(u64, String)> {
        self.advance_plugins();
        self.ensure_plugin_center();
        self.advance_plugin_changes();
        let center = self.plugin_center.as_ref()?;
        center.view.snapshot_since(seen)
    }
    pub fn plugin_center_json(&mut self) -> String {
        self.advance_plugins();
        self.ensure_plugin_center();
        self.advance_plugin_changes();
        self.plugin_center.as_ref().map(|center| center.snapshot().to_string()).unwrap_or_else(|| "{}".into())
    }
    pub(crate) fn advance_plugin_changes(&mut self) {
        let refreshed = self.plugin_center.as_ref().map(|c| std::mem::take(&mut *c.refreshed.lock().unwrap())).unwrap_or_default();
        let analyzer = refreshed.iter().any(|id| id == ANALYZER);
        for id in refreshed { if self.natives.is_native(&id) {
            for kind in self.natives.library_kinds(&id) { self.catalog.retry(&format!("{id} section:{kind}")); }
            if self.natives.has_pages(&id) {
                for key in crate::discover_genres::warm_keys(&id, |name| self.preference(name)) { self.catalog.retry(&key); }
            }
            self.mark_library_changed();
        } }
        let removed = self.plugin_center.as_ref().map(|c| std::mem::take(&mut *c.removed.lock().unwrap())).unwrap_or_default();
        for id in removed { self.sources.native_actions.remove(&id); self.forget_source_preferences(&id); self.forget_collection_copies(&id); self.sources.choices.forget(&id); self.purge_queue(|path| crate::source_opener::of_plugin(path).is_some_and(|(plugin, _)| plugin == id)); self.catalog.forget_plugin(&id); self.invalidate_source_menus(); }
        if self.plugin_center.as_ref().is_some_and(|center| center.library_dirty.swap(false, Ordering::AcqRel)) { self.mark_library_changed(); self.mark_playlists_changed(); self.moods.plugins_changed(); }
        if analyzer { self.moods.plugin_changed(); }
        self.list_what_is_held();
    }
    /// Moods stops and starts its plugin by itself: the page lists it again,
    /// with what was typed there, once it is done with anything else.
    fn list_what_is_held(&self) {
        if !self.natives.unlisted.load(Ordering::Acquire) { return; }
        let Some(center) = &self.plugin_center else { return };
        let page = center.snapshot();
        if page["working"] == true { return; }
        self.natives.unlisted.store(false, Ordering::Release);
        center.command("filter", json!({"text": page["query"], "category": page["category"], "tab": page["tab"]}));
    }
    pub fn plugin_center_command(&mut self, action: &str, input: &str) {
        let Ok(input) = serde_json::from_str::<Value>(input) else { return };
        if matches!(action, "install" | "install_native" | "install_local" | "updates_apply") { self.release_paused_play(); }
        self.plugin_update_activity(self.plugin_playback_active());
        if matches!(action, "disable" | "uninstall" | "restart") {
            if let Some(id) = input["id"].as_str() { let action = self.sources.native_actions.remove(id).unwrap_or_default(); self.settle_source_move(id, &action["rollback_ref"], false); }
        }
        if matches!(action, "install" | "install_native" | "install_local" | "enable" | "disable" | "uninstall" | "grant_network" | "restart") { self.invalidate_source_menus(); }
        if let Some(center) = &self.plugin_center { center.command(action, input); }
    }
}

/// A process plugin's settings call, as the manager's own mailbox takes its
/// answer. An action refused comes back with the page as it is now.
fn ask(natives: &Arc<crate::natives::Natives>, id: &str, action: &str, params: Value, turn: u64) -> Value {
    use chilpa_plugin::native::NativeError;
    let (started, limit) = (std::time::Instant::now(), std::time::Duration::from_secs(15));
    let method = if action == "submit" { "settings.submit" } else { "settings.open" };
    let pressed = params["action"].clone();
    let mut answer = json!({"id":id,"action":action,"turn":turn});
    match natives.call_raw(id, method, params, limit) {
        Ok(form) => { if action == "submit" { crate::mood::pressed(id, &pressed); } answer["form"] = form }
        Err(error) => {
            if action == "submit" && matches!(error, NativeError::Rpc { .. }) {
                if let Ok(form) = natives.call(id, "settings.open", json!({}), limit) { answer["form"] = form; }
            }
            answer["error"] = match error {
                NativeError::Timeout => chilpa_i18n::t("The plugin did not answer within 15 seconds. Its account status is unknown."),
                NativeError::Closed => chilpa_i18n::t("the plugin is not running"),
                error => error.to_string(),
            }.into();
        }
    }
    answer["elapsed_ms"] = (started.elapsed().as_millis() as u64).into();
    answer
}

fn run(action: &str, input: &Value, root: &std::path::Path, plugins: &Arc<Mutex<Plugins>>,
    pending: &mut Option<PreparedPlugin>, state: &mut Value, evidence: &mut crate::plugin_evidence::Evidence, playing: &AtomicBool) -> Result<Option<String>, String> {
    let mut repositories = crate::plugins::catalogs(&root)?;
    let id = input["id"].as_str().unwrap_or("");
    let mut failure = None;
    let mut activated = None;
    match action {
        "add" => { let source = repositories.add(input["url"].as_str().unwrap_or(""))?; repositories.refresh(&source.id, "EN")?; }
        "remove_repository" => repositories.remove(id)?,
        "refresh_repository" => { repositories.refresh(id, "EN")?; }
        "prepare" => {
            eprintln!("plugin-inspection: started");
            *pending = None;
            state["proposal"] = Value::Null;
            let repo = input["repository"].as_str().unwrap_or("");
            let entry = repositories.cached(repo)?.into_iter().find(|entry| entry.id == id).ok_or("The catalog entry is missing.")?;
            let package = repositories.stage(repo, id)?;
            let launcher = plugins.lock().map_err(|_| "The plugin host is unavailable.")?.compatibility_launcher()
                .ok_or("The compatibility runtime is not installed.")?;
            let inspected = package.inspect(launcher.as_ref(), "EN");
            evidence.record(&root.join(".repositories"), repo, &entry, &inspected)?;
            match inspected {
                Ok(inspection) => {
                    let domains = crate::plugin_domains::candidates(&package);
                    let prepared = PreparedPlugin::from_package(package, repo, &entry, &inspection, domains.clone())?;
                    state["proposal"] = json!({"id":prepared.manifest().id,"catalog_id":entry.id,"repository_id":repo,"name":entry.name,"domains":domains,
                        "permissions":prepared.manifest().permissions(),
                        "inspection":inspection,"light":"green"});
                    *pending = Some(prepared);
                }
                Err(error) => failure = Some(error),
            }
        }
        "install" => {
            let prepared = pending.take().ok_or("Inspect a package before installing it.")?;
            if root.join(&prepared.manifest().id).exists() && playing.load(Ordering::Acquire) { return Err("Pause playback to update a plugin.".into()); }
            let mut host = plugins.lock().map_err(|_| "The plugin host is unavailable.")?;
            let installed_id = prepared.manifest().id.clone();
            crate::plugin_updates::compatible(root, &mut host, prepared, true)?;
            if host.natives.is_native(&installed_id) { activated = Some(installed_id); }
            state["proposal"] = Value::Null;
        }
        "install_native" => activated = crate::plugin_updates::native(root, plugins, &repositories, input, state, false, playing)?,
        "install_local" => {
            let address = input["path"].as_str().unwrap_or("");
            let path = url::Url::parse(address).ok().and_then(|url| url.to_file_path().ok())
                .ok_or_else(|| chilpa_i18n::t("Choose a local ZIP file."))?;
            let package = crate::StagedPackage::local(&root.join(".repositories/staging"), &path)?;
            let (package_root, manifest) = crate::native_install::inspect(&package)?;
            let entry = chilpa_plugin::catalog::CatalogEntry {
                id: manifest.id.clone(), name: manifest.name.clone(), version: manifest.version.clone(),
                description: manifest.description.clone(), category: String::new(), author: String::new(),
                repository: String::new(), package: address.into(),
                digest: chilpa_plugin::catalog::Digest { algorithm: "sha256".into(), value: package.sha256.clone() },
                adapter: "native".into(), problem: String::new(), platform_build: false, ..Default::default()
            };
            let mut host = plugins.lock().map_err(|_| "The plugin host is unavailable.")?;
            let installed = crate::native_install::installed_version(root, &manifest.id);
            if installed.as_ref().is_some_and(|version| !crate::plugin_updates::newer(&manifest.version, version)) {
                return Err("Choose a newer plugin version.".into());
            }
            if installed.is_some() && playing.load(Ordering::Acquire) { return Err("Pause playback to update a plugin.".into()); }
            let needs_review = installed.is_some() && !host.covers_update(&manifest);
            let revision = chilpa_plugin::manifest::revision(&std::fs::read(package_root.join("manifest.json")).map_err(|_| "The manifest could not be read.")?);
            let reviewed = input["permission_revision"].as_str() == Some(revision.as_str());
            if needs_review && !reviewed {
                state["approval"] = json!({"id":manifest.id,"name":manifest.name,"description":manifest.description,"version":manifest.version,
                    "permissions":manifest.permissions(),"revision":revision,
                    "update":true,"local_update":true,"path":address});
            } else {
                let enabled = host.enabled(&manifest.id);
                crate::plugin_updates::activate_native(root, &mut host, &package, &entry, "local", needs_review && reviewed, enabled)?;
                state["approval"] = if installed.is_none() { permission_review(root, &manifest.id)? } else { Value::Null };
                if host.natives.is_native(&manifest.id) { activated = Some(manifest.id.clone()); }
            }
            state["form"] = Value::Null;
        }
        "restart" => {
            plugins.lock().map_err(|_| "The plugin host is unavailable.")?.reactivate(id);
            state["form"] = Value::Null;
        }
        "review_permissions" => state["approval"] = permission_review(root, id)?,
        "cancel_permissions" => state["approval"] = Value::Null,
        "enable" | "disable" => {
            if action == "enable" && input["permission_revision"] != permission_review(root, id)?["revision"] { return Err("Review and accept the plugin permissions before enabling it.".into()); }
            let runtime = if action == "enable" { crate::plugin_runtimes::unavailable(plugins)? } else { None };
            let mut plugins = plugins.lock().map_err(|_| "The plugin host is unavailable.")?;
            // A process plugin that cannot start here is not switched on; switching one off still works.
            let unavailable = crate::plugin_runtimes::ProcessPlugins::of(runtime, &plugins).installed(id);
            if action == "enable" && !unavailable.is_empty() { return Err(unavailable); }
            if action == "enable" { plugins.approve(id)?; state["approval"] = Value::Null; } else { plugins.revoke(id)?; }
            plugins.reload_one(id);
            if action == "enable" && !plugins.update_healthy(id, true) {
                plugins.stop_for_update(id);
                if crate::plugin_replacement::rollback_previous(root, id)? {
                    plugins.restore_update(id);
                    return Err("The plugin could not start. The previous version was restored.".into());
                }
                plugins.revoke(id)?;
                plugins.reload_one(id);
                return Err("The plugin could not start.".into());
            }
            state["form"] = Value::Null;
        }
        "uninstall" => {
            plugins.lock().map_err(|_| "The plugin host is unavailable.")?.remove(id, input["lyrics"] == true)?;
            state["settings_loading_id"] = Value::Null;
            state["form"] = Value::Null;
            state["settings_id"] = Value::Null;
            state["approval"] = Value::Null;
        }
        "grant_network" => {
            plugins.lock().map_err(|_| "The plugin host is unavailable.")?.grant_network(id, input["domain"].as_str().unwrap_or(""))?;
            state["form"] = Value::Null;
        }
        "downloads_open" | "downloads_action" | "downloads_tick" => {
            let plugins = plugins.lock().map_err(|_| "The plugin host is unavailable.")?;
            if !plugins.enabled(id) || !plugins.natives.has_downloads(id) {
                return Err("The plugin's download view is unavailable.".into());
            }
            let natives = plugins.natives.clone();
            drop(plugins);
            let method = if action == "downloads_action" { "downloads.action" } else { "downloads.open" };
            let params = if action == "downloads_action" { input["request"].clone() } else { json!({}) };
            state["downloads"] = natives.call(id, method, params, std::time::Duration::from_secs(30))?;
            state["downloads_id"] = id.into();
            if action == "downloads_tick" { return Ok(None); }
        }
        "settings" | "submit" | "tick" => {
            let mut plugins = plugins.lock().map_err(|_| "The plugin host is unavailable.")?;
            if plugins.natives.is_native(id) {
                if action == "tick" { return Ok(None); }
                if !plugins.enabled(id) { return Err(chilpa_i18n::t("the plugin is not running")); }
                let natives = plugins.natives.clone();
                drop(plugins);
                if action == "settings" { state["form"] = Value::Null; }
                let method = if action == "submit" { "settings.submit" } else { "settings.open" };
                let params = if action == "submit" { input["submission"].clone() } else { json!({}) };
                state["form"] = natives.call(id, method, params, std::time::Duration::from_secs(30))?;
                state["pages"] = json!([]);
                state["settings_id"] = id.into();
            } else if action == "tick" {
                if plugins.enabled(id) && plugins.worker_domains(id).is_some() {
                    plugins.call_waiting(id, "tick", b"{}")?;
                }
                return Ok(None);
            } else {
                if action == "settings" { state["form"] = Value::Null; }
                let operation = if action == "submit" { "settings.submit" } else { "settings.open" };
                let request = if action == "submit" { input["submission"].clone() } else {
                    let inspection: Value = serde_json::from_slice(&plugins.call_waiting(id, "inspect", b"{}")?).map_err(|_| "Invalid inspection.")?;
                    let pages = inspection["settings_pages"].as_array().ok_or("No settings pages.")?;
                    let selected = input["page"].as_str().filter(|page| pages.iter().any(|candidate| candidate.as_str() == Some(page)))
                        .or_else(|| pages.iter().filter_map(Value::as_str).find(|page| page.ends_with("/settings.html")))
                        .or_else(|| pages.first().and_then(Value::as_str)).ok_or("No settings pages.")?;
                    state["pages"] = inspection["settings_pages"].clone();
                    json!({"page":selected})
                };
                let bytes = plugins.call_waiting(id, operation, &serde_json::to_vec(&request).map_err(|_| "Invalid settings request.")?)?;
                state["form"] = serde_json::from_slice(&bytes).map_err(|_| "Invalid settings response.")?;
                state["settings_id"] = id.into();
            }
        }
        "icon" => {
            let path = input["path"].as_str().unwrap_or("");
            let path = if path.is_empty() { None } else {
                Some(url::Url::parse(path).ok().and_then(|url| url.to_file_path().ok()).ok_or("Choose a local image file.")?)
            };
            crate::plugin_icons::set(root, id, path.as_deref())?;
            if let Ok(library) = chilpa_core::open_library() {
                if let Ok(Some(source)) = library.find_source(crate::source_opener::PROVIDER, id) {
                    library.set_source_icon(source, &crate::plugin_icons::image_url(root, id)).map_err(|_| "The source icon could not be saved.")?;
                }
            }
        }
        "export_folder" => {
            let address = input["path"].as_str().ok_or("Choose a folder.")?;
            let path = url::Url::parse(address).ok().and_then(|url| url.to_file_path().ok()).ok_or("Choose a local folder.")?;
            export::set(root, id, &path)?;
            plugins.lock().map_err(|_| "The plugin host is unavailable.")?.reload_one(id);
            state["form"] = Value::Null;
        }
        "sidebar_position" => {
            let active = plugins.lock().map_err(|_| "The plugin host is unavailable.")?.panels().into_iter().map(|p|p.0).collect();
            crate::plugin_sidebar::place(root,id,input["position"].as_u64().ok_or("Invalid sidebar position.")? as usize,active)?;
        },
        "download_access" => {
            let plugins = plugins.lock().map_err(|_| "The plugin host is unavailable.")?;
            if !plugins.natives.has_downloads(id) || !plugins.list().iter().any(|plugin| plugin.id == id) { return Err("This plugin has no download view.".into()); }
            crate::plugin_access::set(root, id, input["value"].as_str().ok_or("Choose a download location.")?)?;
        },
        "integration" => crate::source_integration::save(root, id, input["field"].as_str().unwrap_or_default(), input["enabled"].as_bool().ok_or("Invalid integration preference.")?)?,
        "library_visibility" => {
            let library = chilpa_core::open_library().map_err(|_| "The library could not be opened.")?;
            let source = library.find_source(crate::source_opener::PROVIDER, id).map_err(|_| "The source could not be read.")?.ok_or("Import a collection first.")?;
            library.show_imported_source(source, input["enabled"].as_bool().ok_or("Invalid library preference.")?).map_err(|_| "The library preference could not be saved.")?;
        }
        "tint" => crate::plugin_icons::set_tint(root, id, input["enabled"].as_bool().ok_or("Invalid icon preference.")?)?,
        "filter" => {
            state["query"] = input["text"].as_str().unwrap_or("").to_lowercase().into();
            state["category"] = input["category"].as_str().unwrap_or("").into();
            state["tab"] = input["tab"].as_str().unwrap_or("uninspected").into();
        }
        "refresh" => {
            // A fresh installation has no cache yet. Keep the manager usable
            // offline if the public catalog is temporarily unavailable.
            if input["initial"] != true {
                repositories.refresh("native", "EN")?;
            } else if repositories.cached("native")?.is_empty() {
                let _ = repositories.refresh("native", "EN");
            }
            // The third-party catalog has nothing bundled: it is read the first time.
            let third_party = chilpa_plugin_catalogs::THIRD_PARTY;
            if !repositories.third_party_catalog().is_empty() && repositories.cached(third_party)?.is_empty() {
                let _ = repositories.refresh(third_party, "EN");
            }
        },
        _ => return Err("Unknown plugin operation.".into()),
    }
    state["repositories"] = json!(repositories.compatible());
    state["third_party_repository"] = repositories.third_party_catalog().into();
    state["native_repository"] = repositories.native_catalog().into();
    let mut catalog = Vec::new();
    let mut categories = std::collections::BTreeSet::new();
    let installed_ids = plugins.lock().map_err(|_| "The plugin host is unavailable.")?.list().into_iter()
        .filter_map(|plugin| std::fs::read(root.join(plugin.id).join("origin.json")).ok())
        .filter_map(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).collect::<Vec<_>>();
    let mut counts = json!({"installed":0,"valid":0,"uninspected":0,"incompatible":0});
    let mut native_catalog = Vec::new();
    // Only descriptions of exact installed packages survive this snapshot.
    let mut installed_descriptions = std::collections::HashMap::new();
    let third_party = repositories.third_party_ids();
    let runtime = crate::plugin_runtimes::unavailable(plugins)?;
    let (compatibility_available, compatibility_unavailable, process_plugins) = {
        let host = plugins.lock().map_err(|_| "The plugin host is unavailable.")?;
        (host.compatibility_launcher().is_some(), host.compatibility_unavailable(), crate::plugin_runtimes::ProcessPlugins::of(runtime, &host))
    };
    for entry in repositories.cached("native")? {
        if entry.adapter != "native" { continue; }
        native_catalog.extend(native_offer(root, &entry, "native", &third_party, &process_plugins, &mut installed_descriptions));
    }
    for repository in repositories.sources() {
        for entry in repositories.cached(&repository.id)? {
            // A native plugin is offered in its own section, to install or
            // to update when the repository has a newer version.
            if entry.adapter == "native" {
                native_catalog.extend(native_offer(root, &entry, &repository.id, &third_party, &process_plugins, &mut installed_descriptions));
                continue;
            }
            if !compatibility_available { continue; }
            let category = if entry.category.is_empty() { "uncategorized" } else { &entry.category };
            categories.insert(category.to_owned());
            if installed_ids.iter().any(|origin| origin["repository"] == repository.id && origin["catalog_entry"]["id"] == entry.id
                && !crate::plugin_updates::newer(&entry.version, origin["catalog_entry"]["version"].as_str().unwrap_or(""))) { continue; }
            let inspection = evidence.get(&repository.id, &entry);
            let tab = if !entry.problem.is_empty() || inspection.is_some_and(|record| record["valid"] == false) { "incompatible" }
                else if inspection.is_some_and(|record| record["valid"] == true) { "valid" } else { "uninspected" };
            counts[tab] = (counts[tab].as_u64().unwrap_or(0) + 1).into();
            if tab != state["tab"].as_str().unwrap_or("uninspected") || !matches_filter(&entry.name, &entry.description, category, state) { continue; }
            let mut row = json!(entry);
            row["repository_id"] = repository.id.clone().into();
            row["light"] = match tab { "incompatible" => "red", "valid" => "green", _ => "unknown" }.into();
            if let Some(record) = inspection { if let Some(problem) = record["problem"].as_str() { row["problem"] = problem.into(); } }
            catalog.push(row);
        }
    }
    state["categories"] = json!(categories);
    state["process_plugins"] = process_plugins.state();
    state["compatibility"] = json!({"available": compatibility_available, "reason": compatibility_unavailable.unwrap_or_default()});
    state["native_catalog"] = json!(latest_per_plugin(native_catalog));
    state["catalog"] = json!(catalog);
    let plugins = plugins.lock().map_err(|_| "The plugin host is unavailable.")?;
    state["network_requests"] = json!(*plugins.network_requests.lock().map_err(|_| "Network permissions are unavailable.")?);
    let sidebar_order = crate::plugin_sidebar::ordered(root,plugins.panels().into_iter().map(|p|p.0).collect());
    let mut installed = plugins.list().into_iter().map(|plugin| { let enabled = plugins.enabled(&plugin.id); let limited_network = plugins.worker_domains(&plugin.id).is_some_and(|domains| !domains.iter().any(|domain| domain == "*")); (plugins.natives.is_native(&plugin.id), enabled && plugins.natives.has_settings(&plugin.id), plugins.natives.has_downloads(&plugin.id), plugins.natives.library_kinds(&plugin.id), plugin, enabled, limited_network) }).collect::<Vec<_>>();
    let natives = plugins.natives.clone();
    installed.sort_by_key(|(_, _, _, _, plugin, _, _)| sidebar_order.iter().position(|id| id == &plugin.id).unwrap_or(usize::MAX));
    drop(plugins);
    // A catalog snapshot never migrates or maintains the library, nor holds the guest lock during database queries.
    let library = chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path()).ok();
    state["installed"] = json!(installed.into_iter().map(|(native, native_settings, downloads, library_kinds, plugin, enabled, limited_network)| {
        let origin: Value = std::fs::read(root.join(&plugin.id).join("origin.json")).ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Value::Null);
        let integration = library.as_ref().and_then(|lib| lib.find_source(crate::source_opener::PROVIDER, &plugin.id).ok().flatten()
            .and_then(|source| lib.imported_source_state(source).ok())).unwrap_or_default();
        let description = installed_descriptions.remove(&plugin.id).unwrap_or(plugin.description);
        let held = natives.holds(&plugin.id);
        json!({"held":held,"sidebar_position":sidebar_order.iter().position(|id|id==&plugin.id),"sidebar_count":sidebar_order.len(),"library_kinds":library_kinds,"downloads":downloads,"download_access":crate::plugin_access::read(root,&plugin.id),"integration_available":sidebar_order.contains(&plugin.id) || !library_kinds.is_empty(),"integration":crate::source_integration::read(root, &plugin.id),"native":native,"unavailable":process_plugins.installed(&plugin.id),"limited_network":limited_network,"enabled":enabled,"folder_write":export::enabled(root,&plugin.id),"export_folder":export::read(root,&plugin.id).map(|p|p.display().to_string()),"library_count":integration.0,"library_visible":integration.1,"id":plugin.id,"name":plugin.name,"version":plugin.version,"author":plugin.author,"description":description,"state":plugin.state,
            "problem":if plugin.problem.is_empty() { export::refusal(root, &plugin.id).unwrap_or_default() } else { plugin.problem.clone() },"permissions":plugin.asks,"origin":origin,"third_party":third_party.contains(&plugin.id),"third_party_by":if third_party.contains(&plugin.id) { origin["catalog_entry"]["repository"].as_str().and_then(chilpa_plugin_catalogs::github_owner).unwrap_or_default() } else { String::new() },
            "icon":crate::plugin_icons::image_url(root, &plugin.id),"tint":crate::plugin_icons::tint(root, &plugin.id),
            "settings":native_settings || origin["inspection"]["settings_pages"].as_array().is_some_and(|pages| !pages.is_empty()),
            "light":if held {"native"} else if !plugin.problem.is_empty() {"red"} else if origin.is_null() {"native"} else if plugin.state == "fine" {"green"} else {"yellow"}})
    }).collect::<Vec<_>>());
    state["installed_catalog"] = json!(state["installed"].as_array().into_iter().flatten().filter(|row| {
        let entry = &row["origin"]["catalog_entry"];
        !row["origin"].is_null() && matches_filter(row["name"].as_str().unwrap_or(""),
            row["description"].as_str().unwrap_or(""), entry["category"].as_str().filter(|v| !v.is_empty()).unwrap_or("uncategorized"), state)
    }).cloned().collect::<Vec<_>>());
    counts["installed"] = json!(state["installed"].as_array().into_iter().flatten().filter(|row| !row["origin"].is_null()).count());
    state["counts"] = counts;
    failure.map_or(Ok(activated), Err)
}

/// A native catalog entry as the list offers it, or nothing when the version
/// installed is the same or newer. One that cannot run here stays listed,
/// with the reason in `unavailable`.
fn native_offer(root: &std::path::Path, entry: &chilpa_plugin::catalog::CatalogEntry, repository: &str,
    third_party: &std::collections::HashSet<String>, process: &crate::plugin_runtimes::ProcessPlugins,
    descriptions: &mut std::collections::HashMap<String, String>) -> Option<Value> {
    let installed = crate::native_install::installed_version(root, &entry.id);
    if installed.as_deref() == Some(entry.version.as_str()) && !entry.description.trim().is_empty() && entry.problem.is_empty() {
        let source: Value = std::fs::read(root.join(&entry.id).join("source.json")).ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Value::Null);
        if (source["repository"] == repository || source["repository"] == "local")
            && !entry.digest.value.is_empty() && source["sha256"] == entry.digest.value {
            descriptions.entry(entry.id.clone()).or_insert_with(|| entry.description.clone());
        }
    }
    if installed.as_ref().is_some_and(|version| !crate::plugin_updates::newer(&entry.version, version)) { return None; }
    let mut row = json!(entry);
    row["repository_id"] = repository.into();
    row["update"] = installed.is_some().into();
    row["third_party"] = third_party.contains(&entry.id).into();
    row["third_party_by"] = third_party_by(third_party, entry).into();
    row["unavailable"] = process.offer(entry).into();
    Some(row)
}

/// Who publishes a third-party plugin, as its repository says; empty for
/// Chilpa's own plugins and for repositories that are not on GitHub.
fn third_party_by(third_party: &std::collections::HashSet<String>, entry: &chilpa_plugin::catalog::CatalogEntry) -> String {
    if !third_party.contains(&entry.id) { return String::new(); }
    chilpa_plugin_catalogs::github_owner(&entry.repository).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_plugin::bridge::{BridgeError, WorkerLauncher, WorkerTransport};
    use std::{time::{Duration, Instant}, io::{Cursor, Read, Write}, net::TcpListener};
    use sha2::{Digest, Sha256};
    struct Launcher;
    struct Transport { id: u64, operation: String }
    impl WorkerLauncher for Launcher {
        fn guest_root(&self, _: &std::path::Path) -> String { "/guest".into() }
        fn inspection_revision(&self) -> Option<String> { Some("fixture".into()) }
        fn launch(&self, _: &std::path::Path) -> Result<Box<dyn WorkerTransport>, BridgeError> {
            Ok(Box::new(Transport {id:0, operation:String::new()}))
        }
    }
    impl WorkerTransport for Transport {
        fn send(&mut self, bytes: &[u8], _: Instant) -> Result<(), BridgeError> {
            let request: Value = serde_json::from_slice(bytes).unwrap();
            self.id = request["id"].as_u64().unwrap(); self.operation = request["operation"].as_str().unwrap().into(); Ok(())
        }
        fn receive(&mut self, _: Instant, _: usize) -> Result<Vec<u8>, BridgeError> {
            let result = if self.operation == "settings.open" { json!({"revision":1,"form":{"fields":[],"actions":[],"unsupported":[]},"values":{}}) }
                else { json!({"features":{"browse":true,"resolve":true},"settings_pages":["plugins/Guest/settings.html"],"limitations":[],"diagnostics":{}}) };
            Ok(serde_json::to_vec(&json!({"type":"reply","id":self.id,"result":result})).unwrap())
        }
        fn stop(&mut self) {}
    }
    fn wait(center: &PluginCenter) -> Value {
        let view = wait_finished(center);
        assert_eq!(view["error"], "", "{view}");
        view
    }
    fn wait_finished(center: &PluginCenter) -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        while center.snapshot()["working"] != false {
            assert!(Instant::now() < deadline, "manager operation timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        center.snapshot()
    }
    pub(super) fn quiet_center(playback: bool) -> (PluginCenter, mpsc::Receiver<(String, Value)>) {
        let (commands, received) = mpsc::sync_channel(2);
        let center = PluginCenter {
            commands: Arc::new(commands),
            view: Arc::new(View::default()),
            library_dirty: Arc::new(AtomicBool::new(false)),
            removed: Arc::new(Mutex::new(Vec::new())),
            refreshed: Arc::new(Mutex::new(Vec::new())),
            inbox: Arc::new(Mutex::new(Default::default())),
            playback: Arc::new(AtomicBool::new(playback)),
            asking: Arc::default(),
        };
        (center, received)
    }
    #[test]
    fn one_that_moods_stops_or_starts_is_listed_again_with_what_was_typed() {
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let (center, received) = quiet_center(false);
        center.view.publish(&json!({"query": "mo", "category": "", "tab": "all"}));
        api.plugin_center = Some(center);
        api.advance_plugin_changes();
        assert!(received.try_recv().is_err(), "nothing was stopped");
        api.natives.hold(ANALYZER);
        api.advance_plugin_changes();
        let (action, input) = received.try_recv().unwrap();
        assert_eq!((action.as_str(), &input["text"], &input["tab"]), ("filter", &json!("mo"), &json!("all")));
        api.natives.release(ANALYZER);
        api.advance_plugin_changes();
        assert!(received.try_recv().is_err(), "the page is still at the last one");
        api.plugin_center.as_ref().unwrap().view.finish(false);
        api.advance_plugin_changes();
        assert_eq!(received.try_recv().unwrap().0, "filter", "and it is not forgotten");
        api.plugin_center.as_ref().unwrap().view.finish(false);
        api.natives.release(ANALYZER);
        api.advance_plugin_changes();
        assert!(received.try_recv().is_err(), "it ran already");
    }
    #[test]
    fn a_removed_plugin_takes_what_its_listings_offered_with_it() {
        let key = "fixture section:tracks";
        let mut api = crate::source_catalog::track_listing(key);
        assert!(!api.source_track_entries(key).1.is_empty(), "read, its listing offers its orders");
        let (center, _received) = quiet_center(false);
        center.removed.lock().unwrap().push("fixture".into());
        api.plugin_center = Some(center);
        api.advance_plugin_changes();
        assert!(api.source_track_entries(key).1.is_empty(), "removed, its listing is read from nothing again and offers nothing it read before");
    }
    impl Chilpa {
        /// Something was done in Plugins, and to which of them is not said.
        pub(crate) fn plugins_were_changed(&mut self) {
            if self.plugin_center.is_none() { self.plugin_center = Some(quiet_center(false).0); }
            self.plugin_center.as_ref().unwrap().library_dirty.store(true, Ordering::Release);
            self.advance_plugin_changes();
        }
    }

    #[test]
    fn an_unchanged_manager_still_consumes_library_changes_and_preserves_the_legacy_getter() {
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let (center, _received) = quiet_center(false);
        center.view.publish(&json!({"catalog":[{"id":"fixture"}],"form":{"fields":[]}}));
        api.plugin_center = Some(center);
        let (revision, document) = api.plugin_center_snapshot(None).unwrap();
        assert_eq!(document, api.plugin_center_json());
        api.library_changed();
        api.plugin_center.as_ref().unwrap().library_dirty.store(true, Ordering::Release);
        assert!(api.plugin_center_snapshot(Some(revision)).is_none());
        assert!(api.library_changed(), "global plugin changes advance even without a new manager document");
        assert!(api.plugin_center_snapshot(Some(revision)).is_none());
        assert!(!api.library_changed());
    }

    #[test]
    fn rejected_manager_commands_publish_the_finished_activity() {
        for action in ["install", "downloads_tick"] {
            let (center, received) = quiet_center(false);
            let (revision, _) = center.view.snapshot_since(None).unwrap();
            drop(received);
            center.command(action, json!({}));
            let (next, text) = center.view.snapshot_since(Some(revision)).unwrap();
            let document: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(document["busy"], false);
            assert_eq!(document["working"], false);
            assert_eq!(document["operation"], if action == "install" { "install" } else { "" });
            assert!(center.view.snapshot_since(Some(next)).is_none());
        }
    }

    #[test]
    fn a_full_manager_mailbox_does_not_leave_activity_running() {
        let (center, received) = quiet_center(false);
        center.commands.try_send(("fixture-one".into(), json!({}))).unwrap();
        center.commands.try_send(("fixture-two".into(), json!({}))).unwrap();
        let (before, _) = center.view.snapshot_since(None).unwrap();
        center.command("install", json!({}));
        let (after, text) = center.view.snapshot_since(Some(before)).unwrap();
        let document: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(document["busy"], false);
        assert_eq!(document["working"], false);
        assert_eq!(document["operation"], "install");
        assert_eq!(received.try_recv().unwrap().0, "fixture-one");
        assert_eq!(received.try_recv().unwrap().0, "fixture-two");
        assert!(received.try_recv().is_err());
        assert!(center.view.snapshot_since(Some(after)).is_none());
    }

    fn wait_snapshot(center: &PluginCenter, previous: u64, ready: impl Fn(&Value) -> bool) -> (u64, Value) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some((revision, text)) = center.view.snapshot_since(Some(previous)) {
                let document: Value = serde_json::from_str(&text).unwrap();
                if ready(&document) { return (revision, document); }
            }
            assert!(Instant::now() < deadline, "manager did not publish its completion");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn asynchronous_native_settings_errors_publish_after_the_command_has_finished() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let host = Plugins::new(root.clone()).unwrap();
        let manifest = chilpa_plugin::Manifest::parse_for_runtime(
            r#"{"id":"test.source","name":"Fixture","version":"1.0.0","api_version":1,"kind":"source","runtime":"process"}"#,
            chilpa_plugin::Runtime::Process).unwrap();
        let (client, pipes) = crate::natives::tests::channel();
        crate::natives::tests::started(&host.natives, manifest, &root, &client);
        // The native registry must contain a client to enter the asynchronous path.
        // Closing its synthetic peer makes that RPC complete with a real channel error.
        drop(pipes);
        let center = PluginCenter::start(Arc::new(Mutex::new(host)), root, crate::source_catalog::Catalog::new(), false);
        let (before, _) = center.view.snapshot_since(None).unwrap();
        center.command("settings", json!({"id":"test.source"}));
        let (completed, document) = wait_snapshot(&center, before, |document| {
            document["settings_id"] == "test.source" && document["settings_loading_id"].is_null()
                && document["busy"] == false && document["error"].as_str().is_some_and(|error| !error.is_empty())
        });
        assert_eq!(document["working"], false);
        assert!(center.view.snapshot_since(Some(completed)).is_none());
    }

    #[test]
    fn native_completion_inbox_publishes_forms_and_errors_without_a_foreground_command() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let host = Plugins::new(root.clone()).unwrap();
        let center = PluginCenter::start(Arc::new(Mutex::new(host)), root, crate::source_catalog::Catalog::new(), false);
        let (before, _) = center.view.snapshot_since(None).unwrap();
        // The initial loading identity is null. Inject completions through the same
        // worker inbox used by native RPC threads, without a process or account.
        center.commands.send(("native_settings_result".into(), json!({"id":null,"action":"settings",
            "form":{"fields":[{"key":"fixture","value":"ready"}]}}))).unwrap();
        let (ready, document) = wait_snapshot(&center, before, |document| document["form"]["fields"][0]["value"] == "ready");
        assert_eq!(document["busy"], false);
        assert_eq!(document["working"], false);
        center.commands.send(("native_settings_result".into(), json!({"id":null,"action":"settings","error":"fixture failure"}))).unwrap();
        let (failed, document) = wait_snapshot(&center, ready, |document| document["error"] == "fixture failure");
        assert_eq!(document["form"]["fields"][0]["value"], "ready");
        assert!(center.view.snapshot_since(Some(failed)).is_none());
    }

    #[test]
    fn a_new_manager_starts_with_the_current_playback_activity() {
        for active in [false, true] {
            let temporary = tempfile::tempdir().unwrap();
            let root = temporary.path().join("plugins");
            let host = Arc::new(Mutex::new(Plugins::new(root.clone()).unwrap()));
            let center = PluginCenter::start(host, root, crate::source_catalog::Catalog::new(), active);
            assert_eq!(center.playback.load(Ordering::Acquire), active);
        }
    }
    #[test]
    fn manual_commands_replace_cached_activity_with_the_current_state() {
        for (playing, paused, pending, expected) in [
            (false, false, false, false), (true, false, false, true),
            (false, true, false, false), (false, false, true, true),
            // A restored queue waiting paused, with no player yet.
            (true, true, false, false),
        ] {
            let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
            let (center, _received) = quiet_center(!expected);
            api.plugin_center = Some(center);
            api.now.playing = playing;
            api.now.paused = paused;
            api.listen.pending = pending.then_some((1, 0, 0.0));
            api.plugin_center_command("filter", "{}");
            assert_eq!(api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire), expected);
        }
    }
    #[test]
    fn a_pending_local_handoff_keeps_updates_blocked() {
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let (center, _received) = quiet_center(false);
        api.plugin_center = Some(center);
        api.casting.local_start = Some((0, "file:capture".into(), None));
        api.plugin_center_command("filter", "{}");
        assert!(api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire));
    }
    fn silent_track(directory: &std::path::Path) -> PathBuf {
        let track = directory.join("silence.wav");
        let data_len = 4410u32 * 4;
        let mut wave = b"RIFF".to_vec();
        wave.extend((36 + data_len).to_le_bytes());
        wave.extend(b"WAVEfmt ");
        wave.extend(16u32.to_le_bytes());
        wave.extend(1u16.to_le_bytes());
        wave.extend(2u16.to_le_bytes());
        wave.extend(44_100u32.to_le_bytes());
        wave.extend(176_400u32.to_le_bytes());
        wave.extend(4u16.to_le_bytes());
        wave.extend(16u16.to_le_bytes());
        wave.extend(b"data");
        wave.extend(data_len.to_le_bytes());
        wave.resize(wave.len() + data_len as usize, 0);
        std::fs::write(&track, wave).unwrap();
        track
    }
    #[test]
    fn paused_playback_blocks_until_its_play_has_ended() {
        let temporary = tempfile::tempdir().unwrap();
        let track = silent_track(temporary.path());
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let (center, _received) = quiet_center(true);
        api.plugin_center = Some(center);
        api.player = Some(chilpa_core::spawn_player());
        for _ in 0..64 {
            let spec = chilpa_core::launch::LaunchSpec { paths: vec![track.clone()], device: "file:capture".into(), paused: true, ..Default::default() };
            api.launch(spec, 0, crate::Relaunch::Track);
            assert!(!api.plays.is_empty());
            api.now.paused = true;
            api.plugin_center_command("filter", "{}");
            assert!(api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire));
            api.player.as_ref().unwrap().stop();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !api.plays.is_empty() && Instant::now() < deadline {
                api.read_player_events();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(api.plays.is_empty(), "the stopped play said how it ended");
        }
        api.now.playing = true;
        api.plugin_center_command("filter", "{}");
        assert!(!api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire));
        api.plugin_center.as_ref().unwrap().playback.store(true, Ordering::Release);
        api.poll();
        assert!(!api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire));
    }
    #[test]
    fn a_pause_is_enough_to_update_a_plugin_and_the_queue_stays() {
        let temporary = tempfile::tempdir().unwrap();
        let track = silent_track(temporary.path());
        let path = track.to_string_lossy().into_owned();
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let (center, received) = quiet_center(false);
        api.plugin_center = Some(center);
        api.replace_queue(vec![path.clone(), path.clone()]);
        api.player = Some(chilpa_core::spawn_player());
        let spec = chilpa_core::launch::LaunchSpec { paths: vec![track], device: "file:capture".into(), paused: true, ..Default::default() };
        api.launch(spec, 0, crate::Relaunch::Track);
        api.now.playing = true;
        api.now.paused = true;
        api.now.path = path.clone();
        api.now.seconds = 0.05;
        api.now.title = "Silence".into();
        assert!(api.plugin_playback_active(), "a paused play still holds its player");
        api.plugin_center_command("install_native", r#"{"id":"app.test.native","repository":"native"}"#);
        assert!(!api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire), "the update is not held by a pause");
        assert!(api.plays.is_empty() && api.player.is_none());
        assert!(api.now.playing && api.now.paused, "the bar keeps the paused track");
        assert_eq!((api.now.path.as_str(), api.now.title.as_str(), api.now.seconds), (path.as_str(), "Silence", 0.05));
        assert_eq!(api.restored_at, Some(0.05), "play picks up at the same second");
        assert_eq!(api.queue.len(), 2, "the queue stays");
        assert_eq!(received.try_recv().unwrap().0, "install_native");
        api.poll();
        assert!(!api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire));
    }
    #[test]
    fn a_next_asked_before_an_update_is_the_track_play_starts_after_it() {
        let temporary = tempfile::tempdir().unwrap();
        let path = silent_track(temporary.path()).to_string_lossy().into_owned();
        let second = temporary.path().join("second.wav").to_string_lossy().into_owned();
        std::fs::copy(&path, &second).unwrap();
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let (center, received) = quiet_center(false);
        api.plugin_center = Some(center);
        api.choose_output("file:capture");
        api.replace_queue(vec![path.clone(), second.clone()]);
        api.player = Some(chilpa_core::spawn_player());
        let paths = api.queue.iter().map(PathBuf::from).collect();
        let spec = chilpa_core::launch::LaunchSpec { paths, device: "file:capture".into(), paused: true, ..Default::default() };
        api.launch(spec, 0, crate::Relaunch::Track);
        (api.now.playing, api.now.paused, api.now.path, api.now.seconds) = (true, true, path, 0.05);
        api.next_track();
        api.plugin_center_command("install_native", r#"{"id":"app.test.native","repository":"native"}"#);
        assert_eq!(received.try_recv().unwrap().0, "install_native", "the update went ahead");
        assert!(api.plays.is_empty() && api.player.is_none());
        assert_eq!((api.now.index, api.now.path.as_str(), api.now.seconds), (1, second.as_str(), 0.0));
        assert!(api.now.playing && api.now.paused);
        api.set_paused(false);
        assert_eq!(api.plays.current().expect("Play starts it").from, 1);
        api.stop();
    }
    #[test]
    fn something_that_sounds_still_holds_the_update() {
        let temporary = tempfile::tempdir().unwrap();
        let track = silent_track(temporary.path());
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let (center, _received) = quiet_center(false);
        api.plugin_center = Some(center);
        api.replace_queue(vec![track.to_string_lossy().into_owned()]);
        api.player = Some(chilpa_core::spawn_player());
        // Held at the start so it is still there to be asked about.
        let spec = chilpa_core::launch::LaunchSpec { paths: vec![track], device: "file:capture".into(), paused: true, ..Default::default() };
        api.launch(spec, 0, crate::Relaunch::Track);
        api.now.playing = true;
        api.now.paused = false;
        api.plugin_center_command("install_native", r#"{"id":"app.test.native","repository":"native"}"#);
        assert!(api.player.is_some(), "a sounding player is left alone");
        assert!(api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire));
    }
    #[test]
    fn natural_completion_releases_the_update_guard_in_the_same_poll() {
        let temporary = tempfile::tempdir().unwrap();
        let track = silent_track(temporary.path());
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let (center, _received) = quiet_center(true);
        api.plugin_center = Some(center);
        api.replace_queue(vec![track.to_string_lossy().into_owned()]);
        api.now.playing = true;
        api.player = Some(chilpa_core::spawn_player());
        let spec = chilpa_core::launch::LaunchSpec { paths: vec![track], device: "file:capture".into(), ..Default::default() };
        api.launch(spec, 0, crate::Relaunch::Track);
        let deadline = Instant::now() + Duration::from_secs(5);
        while api.now.playing && Instant::now() < deadline {
            api.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!api.now.playing && api.now.error.is_empty(), "{:?}", api.now);
        assert!(!api.plugin_center.as_ref().unwrap().playback.load(Ordering::Acquire));
    }
    #[test]
    fn maintenance_is_invisible_and_does_not_drop_a_foreground_action() {
        let (center, received) = quiet_center(false);
        center.command("tick", json!({"id":"guest"}));
        assert_eq!(center.snapshot()["busy"], false);
        assert_eq!(center.snapshot()["working"], true);
        center.command("settings", json!({"id":"guest"}));
        assert_eq!(center.snapshot()["busy"], true);
        assert_eq!(received.try_recv().unwrap().0, "tick");
        assert_eq!(received.try_recv().unwrap().0, "settings");
        assert!(received.try_recv().is_err());
    }
    #[test]
    fn maintenance_ignores_wasm_plugins_and_requests_left_after_uninstall() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let id = "app.test.wasm";
        let folder = root.join(id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.json"), format!(r#"{{"id":"{id}","name":"WASM","version":"1","api_version":1,"kind":"source","capabilities":[]}}"#)).unwrap();
        let wasm = wat::parse_str(r#"(module (memory (export "memory") 1)
            (func (export "chilpa_alloc") (param i32) (result i32) (i32.const 4096))
            (func (export "chilpa_api_version") (result i32) (i32.const 1)))"#).unwrap();
        std::fs::write(folder.join("plugin.wasm"), wasm).unwrap();
        let mut host = Plugins::new(root.clone()).unwrap();
        host.load_all(); host.approve(id).unwrap(); host.reload_one(id);
        let host = Arc::new(Mutex::new(host));
        let center = PluginCenter::start(host.clone(), root, crate::source_catalog::Catalog::new(), false);
        center.command("tick", json!({"id":id}));
        let view = wait_finished(&center);
        assert_ne!(view["maintenance_failed"], true, "{view}");
        assert!(view["error"].as_str().unwrap_or_default().is_empty(), "{view}");
        assert!(host.lock().unwrap().enabled(id));
        assert_eq!(host.lock().unwrap().list()[0].state, "fine");
        // Turned off here, the library lists nothing of it.
        let library = chilpa_core::open_library().unwrap();
        let source = library.source_id(crate::source_opener::PROVIDER, id).unwrap();
        center.command("disable", json!({"id":id}));
        assert_eq!(wait(&center)["installed"][0]["enabled"], false);
        assert!(library.disabled_sources().unwrap().contains(&source));
        center.command("uninstall", json!({"id":id}));
        assert!(wait(&center)["installed"].as_array().unwrap().is_empty());
        center.command("tick", json!({"id":id}));
        let view = wait(&center);
        assert_ne!(view["maintenance_failed"], true, "{view}");
        assert!(view["installed"].as_array().unwrap().is_empty());
    }
    #[test]
    fn a_catalog_selection_is_inspected_approved_installed_and_opens_settings() {
        let temporary = tempfile::tempdir().unwrap();
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in [("install.xml", "<extension><module>Plugins::Guest::Plugin</module><version>1</version></extension>"), ("Plugin.pm", "original") ] {
            archive.start_file(name, zip::write::SimpleFileOptions::default()).unwrap(); archive.write_all(text.as_bytes()).unwrap();
        }
        let bytes = archive.finish().unwrap().into_inner();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let catalog = format!("<extensions><plugins><plugin name=\"Guest\" version=\"1\" sha=\"{}\" url=\"http://{address}/package.zip\"><title lang=\"EN\">Guest</title></plugin></plugins></extensions>", "0".repeat(40));
        // The legacy catalog uses SHA-1 for archive verification.
        use sha1::Sha1;
        let catalog = catalog.replace(&"0".repeat(40), &format!("{:x}", Sha1::digest(&bytes)));
        let serving = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut socket, _) = server.accept().unwrap(); let mut request = [0; 4096]; let size = socket.read(&mut request).unwrap();
                let body = if String::from_utf8_lossy(&request[..size]).contains("/package.zip") { bytes.as_slice() } else { catalog.as_bytes() };
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap(); socket.write_all(body).unwrap();
            }
        });
        let mut plugins = Plugins::new(temporary.path().join("plugins")).unwrap();
        plugins.set_worker_launcher(Arc::new(Launcher));
        let root = temporary.path().join("plugins");
        let center = PluginCenter::start(Arc::new(Mutex::new(plugins)), root.clone(), crate::source_catalog::Catalog::new(), false);
        center.command("add", json!({"url":format!("http://{address}/catalog.xml")}));
        let view = wait(&center); let repository = view["repositories"][0]["id"].clone();
        assert_eq!(view["catalog"].as_array().unwrap().len(), 1);
        center.command("prepare", json!({"repository":repository,"id":"Guest"}));
        let view = wait(&center); assert_eq!(view["proposal"]["light"], "green");
        assert_eq!(view["validation"]["state"], "passed");
        assert!(view["installed"].as_array().unwrap().is_empty());
        assert_eq!(view["counts"]["valid"], 1);
        assert_eq!(view["counts"]["uninspected"], 0);
        center.command("install", json!({"domains":["example.org"]}));
        let view = wait(&center); let id = view["installed"][0]["id"].as_str().unwrap();
        assert_eq!(view["installed"][0]["state"], "fine");
        assert_eq!(view["installed"][0]["light"], "green");
        assert_eq!(view["installed"][0]["origin"]["package_sha256"], digest);
        assert_eq!(std::fs::read(root.join(id).join("Plugin.pm")).unwrap(), b"original");
        center.command("settings", json!({"id":id})); assert_eq!(wait(&center)["form"]["revision"], 1);
        assert_eq!(view["installed"][0]["enabled"], true);
        center.command("tick", json!({"id":id})); wait(&center);
        center.command("disable", json!({"id":id}));
        assert_eq!(wait(&center)["installed"][0]["enabled"], false);
        center.command("tick", json!({"id":id})); wait(&center);
        center.command("review_permissions", json!({"id":id}));
        let revision = wait(&center)["approval"]["revision"].clone();
        center.command("enable", json!({"id":id,"permission_revision":revision}));
        assert_eq!(wait(&center)["installed"][0]["enabled"], true);
        center.command("uninstall", json!({"id":id}));
        assert!(wait(&center)["installed"].as_array().unwrap().is_empty());
        assert!(!root.join(id).exists());
        center.command("tick", json!({"id":id})); wait(&center);
        serving.join().unwrap();
    }
    #[test]
    fn a_local_zip_installs_without_a_repository_or_execution_and_rejects_bad_replacements() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let host = Arc::new(Mutex::new(Plugins::new(root.clone()).unwrap()));
        let center = PluginCenter::start(host.clone(), root.clone(), crate::source_catalog::Catalog::new(), false);
        let manifest = r#"{"id":"app.test.local","name":"Local","version":"1.0","api_version":1,"kind":"source","runtime":"process","capabilities":[{"type":"register_source"}]}"#;
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in [("wrapper/manifest.json", manifest.as_bytes()), ("wrapper/plugin", b"must not run".as_slice())] {
            archive.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(bytes).unwrap();
        }
        archive.start_file("wrapper/runtime/engine", zip::write::SimpleFileOptions::default().unix_permissions(0o755)).unwrap();
        archive.write_all(b"bundled program").unwrap();
        let path = temporary.path().join("local package.zip");
        std::fs::write(&path, archive.finish().unwrap().into_inner()).unwrap();
        let address = url::Url::from_file_path(&path).unwrap().to_string();
        center.command("install_local", json!({"path":address}));
        let view = wait(&center);
        assert_eq!(view["error"], "", "{view}");
        assert_eq!(view["installed"][0]["id"], "app.test.local");
        assert_eq!(view["installed"][0]["enabled"], false);
        assert!(center.refreshed.lock().unwrap().is_empty(), "unapproved local installs must not read a catalog");
        assert!(view["repositories"].as_array().unwrap().is_empty());
        assert_eq!(std::fs::read(root.join("app.test.local/plugin")).unwrap(), b"must not run");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(root.join("app.test.local/runtime/engine")).unwrap().permissions().mode() & 0o111, 0o111);
        }
        let source: Value = serde_json::from_slice(&std::fs::read(root.join("app.test.local/source.json")).unwrap()).unwrap();
        assert_eq!(source["repository"], "local");
        host.lock().unwrap().approve("app.test.local").unwrap();
        std::fs::write(&path, b"not a zip").unwrap();
        center.command("install_local", json!({"path":address}));
        let view = wait_finished(&center);
        assert_ne!(view["error"], "");
        assert!(center.refreshed.lock().unwrap().is_empty(), "rejected replacements must not read a catalog");
        assert!(host.lock().unwrap().enabled("app.test.local"));
        assert_eq!(std::fs::read(root.join("app.test.local/plugin")).unwrap(), b"must not run");
        center.command("install_local", json!({"path":"https://example.org/package.zip"}));
        assert_ne!(wait_finished(&center)["error"], "");
    }

    /// Where process plugins cannot run, their offers and installations stay
    /// in the list with the reason instead of disappearing.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn process_plugins_that_cannot_run_here_stay_listed_and_marked() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let id = "app.test.process";
        std::fs::create_dir_all(root.join(id)).unwrap();
        std::fs::write(root.join(id).join("manifest.json"), format!(r#"{{"id":"{id}","name":"Process","version":"1.0.0","api_version":1,
            "kind":"source","runtime":"process","capabilities":[]}}"#)).unwrap();
        std::fs::write(root.join(id).join("plugin"), b"never started").unwrap();
        let mut host = Plugins::new(root.clone()).unwrap();
        crate::natives::tests::without_sandbox(&host.natives);
        host.load_all(); host.approve(id).unwrap(); host.reload_one(id);
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let offer = |id: &str| json!({"id":id,"name":id,"repository":"https://example.org/source","package":"https://example.org/package.zip",
            "sha256":"a".repeat(64),"api":{"min":1,"max":1}});
        let mut process = offer("app.test.offer");
        process["packages"] = json!({platform: {"package":"https://example.org/platform.zip","sha256":"b".repeat(64)}});
        let index = temporary.path().join("index.json");
        std::fs::write(&index, json!({"version":1,"plugins":[process, offer("app.test.portable")]}).to_string()).unwrap();
        crate::plugins::catalogs(&root).unwrap().load_native_file(&index, "EN").unwrap();
        let plugins = Arc::new(Mutex::new(host));
        let (mut pending, mut state) = (None, json!({}));
        let mut evidence = crate::plugin_evidence::Evidence::load(&root.join(".repositories"), None);
        let playing = AtomicBool::new(false);
        run("filter", &json!({}), &root, &plugins, &mut pending, &mut state, &mut evidence, &playing).unwrap();
        let reason = chilpa_i18n::t("Process plugins need the Flatpak portal, which is not available.");
        assert_eq!(state["process_plugins"], json!({"available": false, "reason": reason}));
        let rows = state["native_catalog"].as_array().unwrap();
        let process = rows.iter().find(|row| row["id"] == "app.test.offer").expect("a process plugin's offer is kept, not hidden");
        assert_eq!(process["unavailable"], reason);
        let portable = rows.iter().find(|row| row["id"] == "app.test.portable").expect("a portable offer is listed");
        assert_eq!(portable["unavailable"], "", "a portable plugin still installs");
        let installed = state["installed"].as_array().unwrap().iter().find(|row| row["id"] == id).expect("it stays installed");
        assert_eq!((&installed["state"], &installed["problem"], &installed["unavailable"]), (&json!("unavailable"), &json!(reason), &json!(reason)));
        let revision = permission_review(&root, id).unwrap()["revision"].clone();
        assert_eq!(run("enable", &json!({"id":id,"permission_revision":revision}), &root, &plugins, &mut pending, &mut state, &mut evidence, &playing),
            Err(reason.clone()), "it is not switched on");
        run("disable", &json!({"id":id}), &root, &plugins, &mut pending, &mut state, &mut evidence, &playing).unwrap();
        assert!(!plugins.lock().unwrap().enabled(id), "switching it off still works");
    }

    /// The catalogs are of another crate, which does not know who tests it.
    #[test]
    fn no_test_here_would_read_the_public_catalogs() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let plugins = Arc::new(Mutex::new(Plugins::new(root.clone()).unwrap()));
        let mut evidence = crate::plugin_evidence::Evidence::load(&root.join(".repositories"), None);
        let mut state = json!({});
        run("filter", &json!({}), &root, &plugins, &mut None, &mut state, &mut evidence, &AtomicBool::new(false)).unwrap();
        for catalog in ["native_repository", "third_party_repository"] {
            assert!(state[catalog].as_str().unwrap().starts_with("http://127.0.0.1:9/"), "{catalog}: {}", state[catalog]);
        }
    }

    #[test]
    fn installed_descriptions_follow_the_catalog_for_the_exact_package() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let id = "app.test.description";
        let folder = root.join(id);
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = json!({"id":id,"name":"Example","version":"1.0.0","description":"Package description",
            "api_version":1,"kind":"source","runtime":"process","capabilities":[]}).to_string();
        std::fs::write(folder.join("manifest.json"), &manifest).unwrap();
        std::fs::write(folder.join("plugin"), b"never started").unwrap();
        let mut host = Plugins::new(root.clone()).unwrap();
        host.load_all();
        let host = Arc::new(Mutex::new(host));
        let (mut pending, mut state) = (None, json!({}));
        let mut evidence = crate::plugin_evidence::Evidence::load(&root.join(".repositories"), None);
        let playing = AtomicBool::new(false);
        let index = temporary.path().join("index.json");
        let repositories = crate::plugins::catalogs(&root).unwrap();
        let digest = "a".repeat(64);
        for (repository, version, hash, description, expected) in [
            ("native", "1.0.0", digest.as_str(), "(Notice) Catalogue description", "(Notice) Catalogue description"),
            ("local", "1.0.0", digest.as_str(), "Updated notice", "Updated notice"),
            ("another", "1.0.0", digest.as_str(), "Unrelated catalogue", "Package description"),
            ("native", "2.0.0", digest.as_str(), "New release", "Package description"),
            ("native", "1.0.0", "bbbb", "Different package", "Package description"),
            ("native", "1.0.0", digest.as_str(), " ", "Package description"),
        ] {
            let source = json!({"repository":repository,"sha256":hash});
            std::fs::write(folder.join("source.json"), source.to_string()).unwrap();
            let entry = json!({"id":id,"name":"Example","version":version,"description":description,
                "repository":"https://example.org/source","package":"https://example.org/package.zip",
                "sha256":digest,"api":{"min":1,"max":1}});
            std::fs::write(&index, json!({"version":1,"plugins":[entry]}).to_string()).unwrap();
            repositories.load_native_file(&index, "EN").unwrap();
            run("filter", &json!({}), &root, &host, &mut pending, &mut state, &mut evidence, &playing).unwrap();
            let installed = state["installed"].as_array().unwrap().iter().find(|row| row["id"] == id).unwrap();
            assert_eq!(installed["description"], expected, "{source} {version}");
            assert_eq!(installed["enabled"], false);
            assert_eq!(std::fs::read_to_string(folder.join("manifest.json")).unwrap(), manifest);
            let previous = state.clone();
            run("filter", &json!({}), &root, &host, &mut pending, &mut state, &mut evidence, &playing).unwrap();
            assert_eq!(state, previous, "an unchanged catalogue keeps the snapshot unchanged");
        }
    }

    #[test]
    fn the_plugin_center_says_why_compatibility_plugins_cannot_run() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let plugins = Arc::new(Mutex::new(Plugins::new(root.clone()).unwrap()));
        let (mut pending, mut state) = (None, json!({}));
        let mut evidence = crate::plugin_evidence::Evidence::load(&root.join(".repositories"), None);
        let playing = AtomicBool::new(false);
        run("filter", &json!({}), &root, &plugins, &mut pending, &mut state, &mut evidence, &playing).unwrap();
        if cfg!(target_os = "linux") {
            assert_eq!(state["compatibility"]["available"], false, "no runtime is installed in a fresh profile");
            assert!(!state["compatibility"]["reason"].as_str().unwrap().is_empty(), "the reason is said: {}", state["compatibility"]);
        }
        plugins.lock().unwrap().set_worker_launcher(Arc::new(Launcher));
        run("filter", &json!({}), &root, &plugins, &mut pending, &mut state, &mut evidence, &playing).unwrap();
        assert_eq!(state["compatibility"], json!({"available": true, "reason": ""}));
    }

    /// Answers as a Flatpak without its portal, and counts the questions
    /// asked while the host's lock was held.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[derive(Default)]
    struct LockProbe {
        host: std::sync::OnceLock<std::sync::Weak<Mutex<Plugins>>>,
        asked: AtomicUsize,
        while_locked: AtomicUsize,
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    impl chilpa_bwrap::NativeLauncher for LockProbe {
        fn availability(&self) -> Result<(), chilpa_bwrap::Unavailable> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if self.host.get().and_then(std::sync::Weak::upgrade).is_some_and(|host| host.try_lock().is_err()) {
                self.while_locked.fetch_add(1, Ordering::SeqCst);
            }
            Err(chilpa_bwrap::Unavailable::Portal)
        }

        fn launch(&self, _: &chilpa_bwrap::NativePaths, _: &str, _: usize, _: bool, _: chilpa_bwrap::Notice)
            -> Result<chilpa_bwrap::LaunchedNative, BridgeError> {
            panic!("nothing is started")
        }
    }

    /// In Flatpak the first answer opens the portal's connection, which can
    /// take seconds; whoever waits for the host's lock must not wait for it.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn the_plugin_center_asks_whether_process_plugins_can_run_without_the_host_lock() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("plugins");
        let id = "app.test.process";
        std::fs::create_dir_all(root.join(id)).unwrap();
        std::fs::write(root.join(id).join("manifest.json"), format!(r#"{{"id":"{id}","name":"Process","version":"1.0.0","api_version":1,
            "kind":"source","runtime":"process","capabilities":[]}}"#)).unwrap();
        let mut host = Plugins::new(root.clone()).unwrap();
        let probe = Arc::new(LockProbe::default());
        crate::natives::tests::with_launcher(&host.natives, probe.clone());
        host.load_all();
        let plugins = Arc::new(Mutex::new(host));
        let _ = probe.host.set(Arc::downgrade(&plugins));
        let (mut pending, mut state) = (None, json!({}));
        let mut evidence = crate::plugin_evidence::Evidence::load(&root.join(".repositories"), None);
        let playing = AtomicBool::new(false);
        let asked = probe.asked.load(Ordering::SeqCst);
        run("filter", &json!({}), &root, &plugins, &mut pending, &mut state, &mut evidence, &playing).unwrap();
        let revision = permission_review(&root, id).unwrap()["revision"].clone();
        assert!(run("enable", &json!({"id":id,"permission_revision":revision}), &root, &plugins, &mut pending, &mut state, &mut evidence, &playing).is_err());
        assert!(probe.asked.load(Ordering::SeqCst) >= asked + 2, "the list and the switch both asked");
        assert_eq!(probe.while_locked.load(Ordering::SeqCst), 0, "none of them while the host's lock was held");
    }

}

pub(crate) fn permission_review(root: &std::path::Path, id: &str) -> Result<Value, String> {
    if id.is_empty() || id.contains("..") || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-')) { return Err("Invalid plugin id.".into()); }
    let bytes = std::fs::read(root.join(id).join("manifest.json")).map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let runtime = match value["runtime"].as_str() { Some("process") => chilpa_plugin::Runtime::Process, Some("bridge") => chilpa_plugin::Runtime::Bridge, _ => chilpa_plugin::Runtime::Wasm };
    let manifest = chilpa_plugin::Manifest::parse_for_runtime(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?, runtime).map_err(|e| e.to_string())?;
    Ok(json!({"id":id,"name":manifest.name,"description":value["description"],"version":manifest.version,
        "permissions":manifest.permissions(),
        "revision":chilpa_plugin::manifest::revision(&bytes)}))
}
