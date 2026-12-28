//! Process plugins, each reached on its own channel.
//!
//! The sandbox lock (`Mutex<Plugins>`) is held for the whole length of a
//! call into a wasm plugin or a compatibility worker, and everything else
//! waits behind it. A native plugin is not reached through it: its client
//! lives here, behind a lock held only to look it up, and any thread calls
//! it at the same time as any other.

use chilpa_plugin::native::{NativeClient, NativePlugin};
use chilpa_plugin::{Manifest, PluginError, Registry, Runtime, RuntimePlugin};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use crate::source_layout::{Layout, Route, Section};

/// Protocol version the host speaks with native plugins.
pub(crate) const PROTOCOL: u32 = 1;
/// Address space a native plugin may reserve. Its runtime threads reserve
/// stacks up front, so this is well above what it uses.
const MEMORY: usize = 2 << 30;
/// How long a plugin has to answer `initialize`.
const GREETING: Duration = Duration::from_secs(15);
/// Waits between restarts of a plugin that keeps ending: 1, 2, 5, then 30 s.
const RESTART_WAITS: [u64; 4] = [1, 2, 5, 30];

#[derive(Default)]
pub(crate) struct Natives {
    lifecycle: Mutex<()>,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    companions: Mutex<HashMap<String, chilpa_bwrap::desktop::Companion>>,
    pub(crate) broker: crate::plugin_broker::Broker,
    /// Where the engine reads a stream a plugin serves on a loopback port
    /// that its sandbox keeps Chilpa off.
    pub(crate) relay: crate::stream_relay::Relay,
    personal_changed: Mutex<std::collections::HashSet<String>>,
    reports: std::sync::OnceLock<Arc<crate::native_reporting::Reports>>,
    live: RwLock<HashMap<String, Arc<NativeClient>>>,
    /// What each was started from, to start it again.
    known: Mutex<HashMap<String, Known>>,
    /// Those that do not start, whoever asks, until they are let go.
    held: Mutex<std::collections::HashSet<String>>,
    /// Whether that changed since the page of plugins listed it.
    pub(crate) unlisted: std::sync::atomic::AtomicBool,
    /// The last generation given to a start.
    generations: std::sync::atomic::AtomicU64,
    /// The backend that starts the processes, chosen on first use.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    launcher: std::sync::OnceLock<Arc<dyn chilpa_bwrap::NativeLauncher>>,
}

struct Known {
    manifest: Manifest,
    folder: PathBuf,
    /// What the plugin said it can do, in its answer to `initialize`.
    capabilities: Value,
    /// The titles of its home's shelves, as last read.
    discover: Vec<String>,
    restarts: usize,
    restarting: bool,
    last_start: Instant,
    /// Which start this is. A restart scheduled for one generation does
    /// nothing once an update, a stop or a network change replaced it.
    generation: u64,
    /// Only successful settings submissions retire transient article sessions.
    article_epoch: u64,
    /// The channel this start opened. A death seen on another channel, one
    /// already replaced, is not this start's to restart.
    client: std::sync::Weak<NativeClient>,
}

impl Natives {
    /// I replace the processes so existing sockets cannot outlive offline mode.
    pub(crate) fn network_changed(self: &Arc<Self>, catalog: Arc<crate::source_catalog::Catalog>) {
        self.network_changed_with(catalog, |job| std::thread::Builder::new().name("chilpa-native-network".into()).spawn(job).map(drop))
    }

    /// `spawn` hands the work to a thread of its own. Without one the work
    /// runs here, on the caller's: no socket outlives offline mode because a
    /// thread could not be made.
    pub(crate) fn network_changed_with(self: &Arc<Self>, catalog: Arc<crate::source_catalog::Catalog>,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>) {
        let (me, theirs) = (self.clone(), catalog.clone());
        if let Err(error) = spawn(Box::new(move || me.replace_processes(&theirs))) {
            eprintln!("native: no thread to replace the processes on ({error}); they are replaced on this one");
            self.replace_processes(&catalog);
        }
    }

    fn replace_processes(self: &Arc<Self>, catalog: &crate::source_catalog::Catalog) {
        let _guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        let clients: Vec<_> = self.live.write().unwrap_or_else(|e| e.into_inner()).drain().map(|(_, client)| client).collect();
        for client in clients { client.stop(); }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.companions.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let plugins: Vec<_> = {
            let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
            // A restart scheduled before this one is for a process that is gone.
            for k in known.values_mut() { k.generation = self.next_generation(); k.restarting = false; }
            known.values().map(|known| (known.manifest.clone(), known.folder.clone())).collect()
        };
        for (manifest, folder) in plugins { let _ = self.start_locked(&manifest, &folder); }
        catalog.changed();
    }

    fn next_generation(&self) -> u64 {
        self.generations.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
    }

    pub(crate) fn history_changed(&self, plugin: &str) { self.personal_changed.lock().unwrap_or_else(|e| e.into_inner()).insert(plugin.into()); }
    pub(crate) fn take_history_changes(&self) -> Vec<String> { self.personal_changed.lock().unwrap_or_else(|e| e.into_inner()).drain().collect() }

    pub(crate) fn playback(self: &Arc<Self>, plugin: &str, resolution: &str) -> Option<Arc<dyn chilpa_core::playback_events::Observer>> {
        if resolution.is_empty() || resolution.len() > 128 { return None; }
        let supported = self.known.lock().unwrap_or_else(|e| e.into_inner()).get(plugin)
            .is_some_and(|known| known.capabilities["playback_events"] == 1);
        if !supported { return None; }
        Some(self.reports.get_or_init(|| crate::native_reporting::Reports::start(Arc::downgrade(self))).observer(plugin, resolution))
    }

    pub(crate) fn flush_playback(&self) {
        if let Some(reports) = self.reports.get() { reports.flush(); }
    }

    /// The plugin's channel, if it is running. A plugin found ended is
    /// started again on another thread; meanwhile it is not there.
    pub(crate) fn client(self: &Arc<Self>, id: &str) -> Option<Arc<NativeClient>> {
        let client = self.live.read().unwrap_or_else(|e| e.into_inner()).get(id).cloned()?;
        if client.alive() {
            return Some(client);
        }
        let _ = self.restart(id, &client);
        None
    }

    /// The domains a plugin's manifest names, which its covers are fetched within.
    pub(crate) fn domains(&self, id: &str) -> Vec<String> {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id)
            .map(|k| k.manifest.allowed_domains().into_iter().map(str::to_string).collect()).unwrap_or_default()
    }

    /// The loopback port and key of a plugin's running desktop companion,
    /// which on Windows Chilpa calls for it.
    #[cfg(target_os = "windows")]
    pub(crate) fn companion_endpoint(&self, id: &str) -> Option<(u16, String)> {
        self.companions.lock().unwrap_or_else(|e| e.into_inner()).get(id)
            .map(|companion| { let (port, key) = companion.endpoint(); (port, key.to_owned()) })
    }

    pub(crate) fn is_native(&self, id: &str) -> bool {
        self.live.read().unwrap_or_else(|e| e.into_inner()).contains_key(id)
    }

    /// Whether the plugin tells a resolve asked to play now from one read
    /// ahead, and so wants to hear again of a track read ahead that the
    /// listener skipped to.
    pub(crate) fn tells_purposes(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|error| error.into_inner()).get(id)
            .is_some_and(|known| known.capabilities["resolve_purpose"] == 1)
    }

    /// Whether the plugin answers `stream.read` for the loopback and
    /// `stream:` addresses its `track.resolve` returns.
    pub(crate) fn reads_streams(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|error| error.into_inner()).get(id)
            .is_some_and(|known| known.capabilities["stream_read"] == 1)
    }

    /// The loopback port of a plugin's running desktop companion, which runs
    /// outside the sandbox: the engine reaches it on any system.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(crate) fn companion_port(&self, id: &str) -> Option<u16> {
        self.companions.lock().unwrap_or_else(|e| e.into_inner()).get(id).map(|companion| companion.endpoint().0)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    pub(crate) fn companion_port(&self, _: &str) -> Option<u16> {
        None
    }

    pub(crate) fn delivers_audio(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|error| error.into_inner()).get(id)
            .is_some_and(|known| known.manifest.delivers_audio)
    }

    pub(crate) fn has_settings(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|known| {
            known.capabilities["settings"] == true || known.capabilities["auth"] == "browser"
        })
    }

    pub(crate) fn has_downloads(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id)
            .is_some_and(|known| known.capabilities["downloads"] == true)
    }

    pub(crate) fn library_kinds(&self, id: &str) -> Vec<String> {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).map(|p| p.capabilities["library"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default()
    }

    pub(crate) fn has_track_quality(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|p| p.capabilities["track_quality"] == true)
    }
    pub(crate) fn has_favorites(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|p| p.capabilities["favorites"] == true)
    }
    /// What the plugin said of one capability in its answer to `initialize`.
    pub(crate) fn capability(&self, id: &str, name: &str) -> Value {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).map(|p| p.capabilities[name].clone()).unwrap_or(Value::Null)
    }
    pub(crate) fn has_pages(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|p| p.capabilities["pages"] == true)
    }
    pub(crate) fn edits_playlists(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|p| p.capabilities["playlist_edit"] == true)
    }
    /// Whether the plugin takes a saved playlist away when asked to delete
    /// it, though the playlist is not the listener's to edit: one that keeps
    /// saved playlists in a library, not behind a heart.
    pub(crate) fn removes_playlists(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|p| p.capabilities["playlist_remove"] == true)
    }
    pub(crate) fn edits_folders(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|p|
            p.capabilities["folder_edit"].as_bool().unwrap_or(p.capabilities["playlist_edit"] == true))
    }
    /// The plugins whose answer to `initialize` names that capability.
    pub(crate) fn with_capability(&self, name: &str) -> Vec<String> {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(_, k)| !k.capabilities[name].is_null()).map(|(id, _)| id.clone()).collect()
    }
    pub(crate) fn ids(&self) -> Vec<String> {
        self.live.read().unwrap_or_else(|e| e.into_inner()).keys().cloned().collect()
    }
    pub(crate) fn searches(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|k| k.capabilities["search"] == true)
    }
    /// A source may declare a per-scene search budget. An undeclared source
    /// gets five candidate lookups; zero opts it out entirely.
    pub(crate) fn scene_search_limit(&self, id: &str) -> usize {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id)
            .and_then(|k| k.capabilities["scene_search_limit"].as_u64())
            .unwrap_or(5).min(1000) as usize
    }

    pub(crate) fn permits(&self, id: &str, capability: &chilpa_plugin::Capability) -> bool {
        self.is_native(id) && self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|k| k.manifest.has(capability))
    }
    pub(crate) fn imports_playlists(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|k| k.capabilities["playlist_import"] == 1)
    }
    /// Whether the plugin makes AI Lists (`slop_lists` 1 at initialize).
    pub(crate) fn makes_slop_lists(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|k| k.capabilities["slop_lists"] == 1)
    }
    pub(crate) fn display_name(&self, id: &str) -> String {
        self.source_name(id).unwrap_or_else(|| id.into())
    }
    /// A known process source may name its music separately from its package.
    /// The optional initialize capability is plain text, at most 128 UTF-8 bytes.
    pub(crate) fn source_name(&self, id: &str) -> Option<String> {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).map(|known| {
            known.capabilities["source_name"].as_str()
                .filter(|name| name.len() <= 128 && !name.chars().any(char::is_control))
                .map(str::trim).filter(|name| !name.is_empty())
                .unwrap_or(&known.manifest.name).to_owned()
        })
    }
    pub(crate) fn playlist_limit(&self, id: &str) -> usize {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).and_then(|k| k.capabilities["playlist_limit"].as_u64()).unwrap_or(2000).clamp(1, 10000) as usize
    }
    /// Calls a plugin, or says it is not running.
    pub(crate) fn call(self: &Arc<Self>, id: &str, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let client = self.client(id).ok_or_else(|| chilpa_i18n::t("the plugin is not running"))?;
        let result = chilpa_diagnostics::failures::asked(id, method, || client.call(method, params, timeout));
        self.article_settings_result(id, &client, method, result.is_ok());
        result.map_err(|e| e.to_string())
    }

    /// A collection cursor is valid only for the process that produced it.
    pub(crate) fn collection_generation(&self, id: &str) -> u64 {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).map_or(0, |known| known.generation)
    }

    pub(crate) fn article_stamp(&self, id: &str) -> (u64, u64) {
        self.known.lock().unwrap_or_else(|error| error.into_inner()).get(id)
            .map_or((0, 0), |known| (known.generation, known.article_epoch))
    }

    fn article_settings_result(&self, id: &str, client: &Arc<NativeClient>, method: &str, succeeded: bool) {
        if method != "settings.submit" || !succeeded { return; }
        let mut known = self.known.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(known) = known.get_mut(id).filter(|known| known.client.upgrade().is_some_and(|current| Arc::ptr_eq(&current, client))) {
            known.article_epoch = known.article_epoch.checked_add(1).expect("article settings revisions exhausted");
        }
    }

    /// Calls a plugin and keeps its error whole, with what it added to it.
    pub(crate) fn call_raw(self: &Arc<Self>, id: &str, method: &str, params: Value, timeout: Duration) -> Result<Value, chilpa_plugin::native::NativeError> {
        let client = self.client(id).ok_or(chilpa_plugin::native::NativeError::Closed)?;
        let result = chilpa_diagnostics::failures::asked(id, method, || client.call(method, params, timeout));
        self.article_settings_result(id, &client, method, result.is_ok());
        result
    }
    /// A source that has lyrics for its own tracks.
    pub(crate) fn has_track_lyrics(&self, id: &str) -> bool {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|k| k.capabilities["track_lyrics"] == 1)
    }

    /// Remembers the titles of the plugin's home shelves, which are the
    /// routes of its Discover page.
    pub(crate) fn set_discover(&self, id: &str, titles: Vec<String>) {
        if let Some(known) = self.known.lock().unwrap_or_else(|e| e.into_inner()).get_mut(id) {
            known.discover = titles;
        }
    }

    /// The pages a plugin's music is drawn in, the same way a layout file
    /// maps a compatibility source onto them: Discover, its home's shelves;
    /// Library, with a tab for each kind of favorite it lists.
    pub(crate) fn layout(&self, id: &str) -> Option<Layout> {
        let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        let known = known.get(id)?;
        let section = |title: &str, icon: &str, entity: &str, order: i32, under: &str, paths: Vec<Route>| Section {
            title: chilpa_i18n::t(title), icon: icon.into(), entity: entity.into(), paths, order, under: under.into() };
        let navigation = &known.capabilities["navigation"];
        let title = |key: &str, fallback: &str| navigation[key].as_str()
            .filter(|value| !value.trim().is_empty()).unwrap_or(fallback).to_string();
        let mut sections = std::collections::BTreeMap::new();
        if known.capabilities.get("home").and_then(Value::as_bool).unwrap_or(false) {
            let routes = known.discover.iter().map(|title| Route { path: vec![title.clone()], membership: String::new() }).collect();
            sections.insert("discover".to_string(), section(&title("discover", chilpa_i18n::mark("Discover")), "home", "album", 0, "", routes));
        }
        let kinds: Vec<String> = known.capabilities.get("library").and_then(Value::as_array).into_iter().flatten()
            .filter_map(Value::as_str).map(str::to_string).collect();
        if !kinds.is_empty() {
            sections.insert("library".to_string(), section(&title("library", chilpa_i18n::mark("Library")), "columns3", "album", 1, "", Vec::new()));
            let tabs = [("albums", chilpa_i18n::mark("Releases"), "album"), ("tracks", chilpa_i18n::mark("Tracks"), "track"),
                ("artists", chilpa_i18n::mark("Artists"), "artist"), ("labels", chilpa_i18n::mark("Labels"), "label"), ("playlists", chilpa_i18n::mark("Playlists"), "playlist")];
            for (order, (kind, fallback, entity)) in tabs.into_iter().enumerate() {
                if kinds.iter().any(|k| k == kind) {
                    sections.insert(kind.to_string(), section(&title(kind, fallback), "", entity, order as i32 + 2, "library",
                        vec![Route { path: vec![kind.to_string()], membership: String::new() }]));
                }
            }
        }
        Some(Layout { sections })
    }

    pub(crate) fn navigation(&self, id: &str, fallback: Vec<crate::sources::PanelChild>) -> Vec<crate::sources::PanelChild> {
        let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        let Some(known) = known.get(id) else { return fallback };
        crate::native_navigation::apply(id, &known.capabilities["source_navigation"], fallback)
    }

    /// Keeps a plugin from starting, by any way there is. One that runs goes
    /// on until `stop`. Answers whether it was held already.
    pub(crate) fn hold(&self, id: &str) -> bool {
        let new = self.held.lock().unwrap_or_else(|e| e.into_inner()).insert(id.into());
        self.unlisted.fetch_or(new, std::sync::atomic::Ordering::AcqRel);
        !new
    }
    /// Lets it start again. Answers whether it was held.
    pub(crate) fn release(&self, id: &str) -> bool {
        let was = self.held.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.unlisted.fetch_or(was, std::sync::atomic::Ordering::AcqRel);
        was
    }
    pub(crate) fn holds(&self, id: &str) -> bool { self.held.lock().unwrap_or_else(|e| e.into_inner()).contains(id) }

    /// Chilpa is closing: the process ends now and nothing starts it again. It
    /// waits for no start under way, which finds the plugin held.
    pub(crate) fn leave(&self, id: &str) {
        self.hold(id);
        let client = self.live.read().unwrap_or_else(|e| e.into_inner()).get(id).cloned();
        if let Some(client) = client { client.stop(); }
    }

    pub(crate) fn stop(&self, id: &str) {
        let _guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        self.broker.revoke(id);
        self.relay.forget(id);
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.companions.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.known.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Some(client) = self.live.write().unwrap_or_else(|e| e.into_inner()).remove(id) { client.stop(); }
    }
    pub(crate) fn forget_reports(&self, id: &str) {
        if let Some(reports) = self.reports.get() { reports.forget(id); }
    }
    /// Starts a plugin and greets it. It runs on the caller's thread, which
    /// is never the window's: plugins load on their own thread.
    fn start(self: &Arc<Self>, manifest: &Manifest, folder: &Path) -> Result<Arc<NativeClient>, PluginError> {
        let _guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        self.start_locked(manifest, folder)
    }
    fn start_locked(self: &Arc<Self>, manifest: &Manifest, folder: &Path) -> Result<Arc<NativeClient>, PluginError> {
        if self.holds(&manifest.id) { return Err(PluginError::RuntimeUnavailable(chilpa_i18n::t("Off in Settings › Moods"))); }
        // A stream the process before this one served is gone with it.
        self.relay.forget(&manifest.id);
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.companions.lock().unwrap_or_else(|e| e.into_inner()).remove(&manifest.id);
        // Said before any folder is made or any process spawned: first for
        // every process plugin, then for this one's program.
        self.availability().map_err(PluginError::RuntimeUnavailable)?;
        self.preflight(folder).map_err(PluginError::RuntimeUnavailable)?;
        let network = process_network(chilpa_core::network::current().offline, manifest);
        let launched = launch(self, manifest, folder, network)?;
        let client = launched.client.clone();
        // Only the desktop companion adds to it.
        let mut params = greeting(&launched, network);
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        let mut desktop = None;
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            if let Some(chilpa_plugin::Capability::DesktopCompanion { entry }) = manifest.capabilities.iter()
                .find(|capability| matches!(capability, chilpa_plugin::Capability::DesktopCompanion { .. })) {
                params["features"]["desktop_companion"] = json!(1);
                params["desktop_companion"] = if network {
                    match chilpa_bwrap::desktop::start(&manifest.id, folder, entry,
                        &chilpa_dirs::data().join("plugin-desktop").join(&manifest.id),
                        &chilpa_dirs::cache().join("plugin-desktop").join(&manifest.id)) {
                        Ok((owned, reply)) => {
                            chilpa_diagnostics::secrets::remember(owned.endpoint().1);
                            desktop = Some(owned);
                            // Windows keeps an AppContainer off the loopback:
                            // the plugin reaches its helper through Chilpa.
                            #[cfg(target_os = "windows")]
                            let reply = { let mut reply = reply; reply["relay"] = json!(true); reply };
                            reply
                        }
                        Err(refused) => {
                            chilpa_diagnostics::failures::told(&manifest.id, "desktop.start", refused.told["error"].as_str().unwrap_or(""), &refused.why);
                            refused.told
                        }
                    }
                } else { json!({"error":"network_disabled"}) };
            }
        }
        // On Windows the plugin calls its companion through Chilpa, and its
        // first calls come while it answers the greeting.
        #[cfg(target_os = "windows")]
        if let Some(owned) = desktop.take() { self.companions.lock().unwrap_or_else(|e| e.into_inner()).insert(manifest.id.clone(), owned); }
        let greeting = match chilpa_diagnostics::failures::asked(&manifest.id, "initialize", || client.call("initialize", params, GREETING)) {
            Ok(greeting) => greeting,
            Err(error) => {
                #[cfg(target_os = "windows")]
                self.companions.lock().unwrap_or_else(|e| e.into_inner()).remove(&manifest.id);
                return Err(PluginError::Crashed(error.to_string()));
            }
        };
        if greeting.get("protocol").and_then(Value::as_u64) != Some(PROTOCOL as u64) {
            client.stop();
            #[cfg(target_os = "windows")]
            self.companions.lock().unwrap_or_else(|e| e.into_inner()).remove(&manifest.id);
            return Err(PluginError::Crashed(format!("it speaks another protocol than {PROTOCOL}")));
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if let Some(owned) = desktop { self.companions.lock().unwrap_or_else(|e| e.into_inner()).insert(manifest.id.clone(), owned); }
        let id = manifest.id.clone();
        // The channel is live before its generation is published: until then
        // the start before it is what a restart is scheduled for, and the
        // new generation makes that restart drop.
        self.live.write().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), client.clone());
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        let restarts = known.get(&id).map(|k| k.restarts).unwrap_or(0);
        let discover = known.get(&id).map(|k| k.discover.clone()).unwrap_or_default();
        known.insert(id, Known { manifest: manifest.clone(), folder: folder.to_path_buf(),
            capabilities: greeting.get("capabilities").cloned().unwrap_or(Value::Null),
            discover, restarts, restarting: false, last_start: Instant::now(), generation: self.next_generation(), article_epoch: 0,
            client: Arc::downgrade(&client) });
        drop(known);
        self.reports.get_or_init(|| crate::native_reporting::Reports::start(Arc::downgrade(self)));
        Ok(client)
    }

    /// Restarts the plugin whose channel `observed` was found ended. The
    /// restart belongs to the start that opened that channel: one already
    /// replaced by a newer start schedules nothing.
    fn restart(self: &Arc<Self>, id: &str, observed: &Arc<NativeClient>) -> Option<std::thread::JoinHandle<()>> {
        let (generation, wait) = {
            let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
            let k = known.get_mut(id)?;
            if k.restarting || !std::sync::Weak::ptr_eq(&k.client, &Arc::downgrade(observed)) {
                return None;
            }
            // A plugin that ran a good while before ending starts over.
            if k.last_start.elapsed() > Duration::from_secs(300) {
                k.restarts = 0;
            }
            k.restarting = true;
            let wait = RESTART_WAITS[k.restarts.min(RESTART_WAITS.len() - 1)];
            k.restarts += 1;
            (k.generation, wait)
        };
        let me = self.clone();
        let named = id.to_string();
        let spawned = std::thread::Builder::new().name("chilpa-native-restart".into()).spawn(move || {
            std::thread::sleep(Duration::from_secs(wait));
            let id = named;
            let _guard = me.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            let Some((manifest, folder)) = me.still_due(&id, generation) else { return };
            me.broker.revoke(&id);
            let previous = me.live.read().unwrap_or_else(|e| e.into_inner()).get(&id).cloned();
            // A closed protocol pipe can leave its worker alive. I reap it
            // before granting the replacement access to the same folders.
            if let Some(client) = previous { client.stop(); }
            let started = me.start_locked(&manifest, &folder);
            eprintln!("native: plugin={id} restarted ok={}", started.is_ok());
            me.restarted(&id, generation);
        });
        match spawned {
            Ok(handle) => Some(handle),
            Err(error) => {
                eprintln!("native: no thread to restart plugin={id} on ({error}); it is tried again on its next call");
                self.restarted(id, generation);
                None
            }
        }
    }

    /// What to start again, if the plugin is still the start the restart was
    /// scheduled for, its manifest on disk is still that one and it is still
    /// approved. Called under the lifecycle lock.
    fn still_due(&self, id: &str, generation: u64) -> Option<(Manifest, PathBuf)> {
        let (manifest, folder) = {
            let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
            // Replaced since: what replaced it schedules its own restarts.
            let k = known.get(id).filter(|k| k.generation == generation)?;
            (k.manifest.clone(), k.folder.clone())
        };
        let current = std::fs::read_to_string(folder.join("manifest.json")).ok()
            .and_then(|text| Manifest::parse_for_runtime(&text, Runtime::Process).ok());
        let root = folder.parent().unwrap_or(&folder);
        let due = current.is_some_and(|current| current == manifest && crate::approvals::Approvals::load(root).covers(&current));
        if !due {
            eprintln!("native: plugin={id} changed or is no longer approved since it ended; it is not started again");
            self.restarted(id, generation);
            return None;
        }
        Some((manifest, folder))
    }

    /// The restart scheduled for `generation` is over, whatever came of it.
    fn restarted(&self, id: &str, generation: u64) {
        if let Some(k) = self.known.lock().unwrap_or_else(|e| e.into_inner()).get_mut(id) {
            if k.generation == generation { k.restarting = false; }
        }
    }
}

/// Installs a process plugin through the same approval and watchdog as the
/// rest. A plugin nobody approved is never started.
pub(crate) fn install(
    registry: &mut Registry,
    manifest_json: &str,
    folder: &Path,
    natives: &Arc<Natives>,
    approved: impl FnOnce(&Manifest) -> bool,
) -> bool {
    registry.install_adapter(Runtime::Process, manifest_json, approved, |manifest| {
        let client = natives.start(&manifest, folder)?;
        Ok(Box::new(NativePlugin::new(manifest, client)) as Box<dyn RuntimePlugin>)
    })
}

/// A started plugin and its folders as it sees them.
#[cfg_attr(not(any(target_os = "linux", target_os = "macos", target_os = "windows")), allow(dead_code))]
struct Launched {
    client: Arc<NativeClient>,
    data: PathBuf,
    cache: PathBuf,
    /// Its approved export folder; none when there is none to hand over.
    export: Option<PathBuf>,
}

/// What `initialize` tells a plugin. `export_dir` is there only when an
/// export folder was approved and handed over, and names it as the plugin
/// reaches it.
fn greeting(launched: &Launched, network: bool) -> Value {
    let mut params = json!({
        "protocol": PROTOCOL,
        "playback_events": 1,
        "host": {"name": "chilpa", "version": env!("CARGO_PKG_VERSION")},
        "features": {"source_navigation": 1, "collection_pages": 1, "article_pages": 1, "page_subtabs": 1, "settings_path_picker": 1, "settings_refresh": 1, "resolve_purpose": 1, "stream_read": 1, "channel_streams": 1},
        "data_dir": launched.data,
        "cache_dir": launched.cache,
        "locale": chilpa_i18n::current_language(),
        "network": {"enabled": network},
    });
    if let Some(export) = &launched.export { params["export_dir"] = json!(export); }
    params
}

/// Whether a process is given the network: all of it, or none. Its domains
/// are not enforced one by one, so naming none is what keeps it offline.
fn process_network(offline: bool, manifest: &Manifest) -> bool {
    !offline && !manifest.allowed_domains().is_empty()
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn launch(natives: &Arc<Natives>, manifest: &Manifest, folder: &Path, network: bool) -> Result<Launched, PluginError> {
    let id = manifest.id.clone();
    let paths = chilpa_bwrap::NativePaths {
        folder: folder.to_path_buf(),
        data: chilpa_dirs::data().join("plugin-data").join(&id),
        cache: chilpa_dirs::cache().join("plugins").join(&id),
        export: if manifest.has(&chilpa_plugin::Capability::FolderWrite) {
            crate::plugin_center::export::read(folder.parent().unwrap_or(folder), &id)
        } else { None },
        private: crate::plugin_center::export::private(),
    };
    let name = id.clone();
    let weak = Arc::downgrade(natives);
    let notice = Box::new(move |method: &str, params: &Value| {
        if method == "host.request" {
            if let Some(natives) = weak.upgrade() { crate::plugin_broker::dispatch(&natives, &name, params.clone()); }
        } else if method == "log" {
            chilpa_diagnostics::plugins::say(&name, params.get("message").and_then(Value::as_str).unwrap_or(""));
        }
    });
    let launched = natives.launcher().launch(&paths, &id, MEMORY, network, notice).map_err(|_| {
        eprintln!("warning: plugin-launch: plugin={id:?} network={network} sandbox=failed");
        PluginError::Crashed("the plugin's sandbox could not start".into())
    })?;
    eprintln!("plugin-launch: plugin={id:?} network={network}");
    let (data, cache) = launched.guest_directories;
    Ok(Launched { client: launched.client, data, cache, export: launched.export })
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl Natives {
    fn launcher(&self) -> &Arc<dyn chilpa_bwrap::NativeLauncher> {
        self.launcher.get_or_init(|| {
            chilpa_bwrap::heard_by(|id, part| Box::new(chilpa_diagnostics::plugins::listen(id, part)));
            chilpa_bwrap::launcher()
        })
    }

    /// Whether the engine can connect to a port a plugin listens on at the
    /// loopback. `CHILPA_STREAM_RELAY=1` answers no on any system, to read
    /// such streams through the relay where the sandbox would allow them.
    pub(crate) fn reaches_loopback(&self) -> bool {
        self.launcher().reaches_loopback() && !crate::stream_relay::forced()
    }

    /// Whether process plugins can start here. The reason is for the user,
    /// in their language, and is found without starting anything.
    pub(crate) fn availability(&self) -> Result<(), String> {
        self.launcher().availability().map_err(|reason| match reason {
            chilpa_bwrap::Unavailable::Portal => chilpa_i18n::t("Process plugins need the Flatpak portal, which is not available."),
            chilpa_bwrap::Unavailable::MissingProgram(program) => chilpa_i18n::t_args(
                "Process plugins need {}, which is not installed.", &[&program.display().to_string()]),
            chilpa_bwrap::Unavailable::Privileged if cfg!(windows) =>
                chilpa_i18n::t("Process plugins do not run while Chilpa runs as administrator."),
            chilpa_bwrap::Unavailable::Privileged => chilpa_i18n::t("Process plugins do not run while Chilpa runs as root."),
        })
    }

    /// Why this plugin's program cannot run here, in the user's language,
    /// read from its file without starting it.
    fn preflight(&self, folder: &Path) -> Result<(), String> {
        self.launcher().preflight(folder).map_err(|reason| {
            // The folder has the plugin's id for a name.
            eprintln!("native: plugin={} cannot load here: {reason:?}", folder.file_name().unwrap_or_default().to_string_lossy());
            incompatible(reason)
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn incompatible(reason: chilpa_bwrap::Incompatible) -> String {
    use chilpa_bwrap::Incompatible;
    match reason {
        Incompatible::Format => chilpa_i18n::t("This plugin's program is not built for this system."),
        Incompatible::Interpreter(program) => chilpa_i18n::t_args(
            "This plugin needs the program {}, which this system does not have.", &[&program.display().to_string()]),
        Incompatible::Library(library) => chilpa_i18n::t_args(
            "This plugin needs the library {}, which this system does not have.", &[&library]),
        Incompatible::Version { library, needed, newest: Some(newest) } => chilpa_i18n::t_args(
            "This plugin needs {} from {}, and this system has {} at most.", &[&needed, &library, &newest]),
        Incompatible::Version { library, needed, newest: None } => chilpa_i18n::t_args(
            "This plugin needs {} from {}, which this system does not have.", &[&needed, &library]),
    }
}

/// Platforms without process isolation list a reason and never start a worker.
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn unsupported() -> String {
    chilpa_i18n::t("Process plugins cannot run on this system yet.")
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
impl Natives {
    pub(crate) fn availability(&self) -> Result<(), String> {
        Err(unsupported())
    }

    /// No process plugin runs here, so none serves anything.
    pub(crate) fn reaches_loopback(&self) -> bool {
        true
    }

    fn preflight(&self, _: &Path) -> Result<(), String> {
        Err(unsupported())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn launch(_: &Arc<Natives>, _: &Manifest, _: &Path, _: bool) -> Result<Launched, PluginError> {
    Err(PluginError::RuntimeUnavailable(unsupported()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn remember_source(natives: &Natives, manifest: Manifest, capabilities: Value) {
        let generation = natives.next_generation();
        natives.known.lock().unwrap().insert(manifest.id.clone(), Known {
            manifest, folder: PathBuf::new(), capabilities, discover: Vec::new(),
            restarts: 0, restarting: false, last_start: Instant::now(), generation, article_epoch: 0, client: std::sync::Weak::new(),
        });
    }

    /// A backend that never has a sandbox, and fails the test if asked to start one.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    struct NoSandbox;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    impl chilpa_bwrap::NativeLauncher for NoSandbox {
        fn availability(&self) -> Result<(), chilpa_bwrap::Unavailable> { Err(chilpa_bwrap::Unavailable::Portal) }
        fn launch(&self, _: &chilpa_bwrap::NativePaths, _: &str, _: usize, _: bool, _: chilpa_bwrap::Notice)
            -> Result<chilpa_bwrap::LaunchedNative, chilpa_plugin::bridge::BridgeError> {
            panic!("an unavailable backend is never asked to start a plugin")
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) fn with_launcher(natives: &Natives, launcher: Arc<dyn chilpa_bwrap::NativeLauncher>) {
        let _ = natives.launcher.set(launcher);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) fn without_sandbox(natives: &Natives) {
        with_launcher(natives, Arc::new(NoSandbox));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_process_plugin_that_cannot_start_here_is_listed_with_the_reason() {
        let natives = Arc::new(Natives::default());
        without_sandbox(&natives);
        let reason = chilpa_i18n::t("Process plugins need the Flatpak portal, which is not available.");
        assert_eq!(natives.availability(), Err(reason.clone()));
        let folder = tempfile::tempdir().unwrap();
        let manifest = r#"{"id":"test.source","name":"Fixture","version":"1.0.0","api_version":1,"kind":"source","runtime":"process"}"#;
        let mut registry = Registry::new();
        assert!(!install(&mut registry, manifest, folder.path(), &natives, |_| true));
        assert_eq!(registry.state("test.source"), chilpa_plugin::State::Unavailable { reason });
        assert!(registry.quarantined().is_empty());
        assert!(!natives.is_native("test.source"), "nothing was started");
    }

    /// A backend with a sandbox, whose runtime lacks a library the plugin links.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    struct MissingLibrary;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    impl chilpa_bwrap::NativeLauncher for MissingLibrary {
        fn availability(&self) -> Result<(), chilpa_bwrap::Unavailable> { Ok(()) }
        fn preflight(&self, _: &Path) -> Result<(), chilpa_bwrap::Incompatible> {
            Err(chilpa_bwrap::Incompatible::Library("libmissing.so.1".into()))
        }
        fn launch(&self, _: &chilpa_bwrap::NativePaths, _: &str, _: usize, _: bool, _: chilpa_bwrap::Notice)
            -> Result<chilpa_bwrap::LaunchedNative, chilpa_plugin::bridge::BridgeError> {
            panic!("a program that cannot load here is never started")
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_plugin_whose_program_cannot_load_here_is_marked_with_its_own_reason() {
        let natives = Arc::new(Natives::default());
        with_launcher(&natives, Arc::new(MissingLibrary));
        assert_eq!(natives.availability(), Ok(()), "other process plugins still can run");
        let folder = tempfile::tempdir().unwrap();
        let manifest = r#"{"id":"test.source","name":"Fixture","version":"1.0.0","api_version":1,"kind":"source","runtime":"process"}"#;
        let mut registry = Registry::new();
        assert!(!install(&mut registry, manifest, folder.path(), &natives, |_| true));
        let reason = chilpa_i18n::t_args("This plugin needs the library {}, which this system does not have.", &[&"libmissing.so.1"]);
        assert_eq!(registry.state("test.source"), chilpa_plugin::State::Unavailable { reason });
        assert!(registry.quarantined().is_empty());
        assert!(!natives.is_native("test.source"));
    }

    #[test]
    fn initialize_reports_the_network_the_process_was_given() {
        let manifest = |capabilities: Value| -> Manifest { serde_json::from_value(json!({"id":"test.source","name":"Fixture",
            "version":"1.0.0","api_version":1,"kind":"source","runtime":"process","capabilities":capabilities})).unwrap() };
        let named = manifest(json!([{"type":"network","domains":["api.example.org"]}]));
        let unnamed = manifest(json!([]));
        assert!(process_network(false, &named));
        assert!(!process_network(true, &named), "offline mode takes it away");
        assert!(!process_network(false, &unnamed), "online, but a process that names no domain has no network");
    }

    #[test]
    fn initialize_says_this_host_reads_a_stream_through_the_channel() {
        let (client, _ends) = channel();
        let launched = Launched { client, data: "/guest/data".into(), cache: "/guest/cache".into(), export: None };
        assert_eq!(greeting(&launched, true)["features"]["stream_read"], 1);
        assert_eq!(greeting(&launched, true)["features"]["channel_streams"], 1, "and a stream served through the channel alone");
    }

    #[test]
    fn source_name_accepts_bounded_text_without_changing_the_package_name() {
        let natives = Natives::default();
        let manifest: Manifest = serde_json::from_value(json!({"id":"test.source","name":"Fixture package","version":"1.0.0","api_version":1,"kind":"source","runtime":"process"})).unwrap();
        for (value, expected) in [("  Fixture music  ".to_string(), "Fixture music".to_string()),
                                  ("x".repeat(128), "x".repeat(128)),
                                  ("\u{00e9}".repeat(64), "\u{00e9}".repeat(64))] {
            remember_source(&natives, manifest.clone(), json!({"source_name":value}));
            assert_eq!(natives.display_name("test.source"), expected);
            assert_eq!(natives.known.lock().unwrap()["test.source"].manifest.name, "Fixture package");
        }
    }

    #[test]
    fn source_name_falls_back_for_missing_or_invalid_text() {
        let natives = Natives::default();
        let manifest: Manifest = serde_json::from_value(json!({"id":"test.source","name":"Fixture package","version":"1.0.0","api_version":1,"kind":"source","runtime":"process"})).unwrap();
        for capabilities in [json!({}), json!({"source_name":null}), json!({"source_name":42}),
            json!({"source_name":[]}), json!({"source_name":""}), json!({"source_name":" \u{2003} "}),
            json!({"source_name":"Fixture\nMusic"}), json!({"source_name":"\tFixture"}),
            json!({"source_name":"Fixture\u{007f}"}), json!({"source_name":"Fixture\u{0085}"}),
            json!({"source_name":"x".repeat(129)}), json!({"source_name":"\u{00e9}".repeat(65)})] {
            remember_source(&natives, manifest.clone(), capabilities);
            assert_eq!(natives.display_name("test.source"), "Fixture package");
        }
        assert_eq!(natives.display_name("unknown.source"), "unknown.source");
        assert_eq!(natives.source_name("unknown.source"), None);
    }

    #[test]
    fn search_uses_the_pinned_manifest_audio_capability() {
        let natives = Arc::new(Natives::default());
        for audio in [false, true] {
            let manifest: Manifest = serde_json::from_value(json!({"id":"test.source","name":"Fixture","version":"1.0.0","api_version":1,"kind":"source","delivers_audio":audio})).unwrap();
            natives.known.lock().unwrap().insert("test.source".into(), Known { manifest, folder:PathBuf::new(), capabilities:json!({}), discover:Vec::new(), restarts:0, restarting:false, last_start:Instant::now(), generation: 1, article_epoch: 0, client: std::sync::Weak::new() });
            assert_eq!(natives.delivers_audio("test.source"), audio);
            let reply = crate::source_search::native_reply(&natives, "test.source", "Fixture", "Song", 1, "");
            assert_eq!(reply.delivers_audio, audio, "even a failed search retains its declared capability");
        }
        assert!(!natives.delivers_audio("unknown"));
    }

    #[test]
    fn a_plugin_says_it_removes_saved_playlists_apart_from_editing_them() {
        let natives = Natives::default();
        let manifest: Manifest = serde_json::from_value(json!({"id":"test.source","name":"Fixture","version":"1.0.0","api_version":1,"kind":"source"})).unwrap();
        for (capabilities, edits, removes) in [(json!({}), false, false), (json!({"playlist_remove":true}), false, true), (json!({"playlist_edit":true}), true, false)] {
            natives.known.lock().unwrap().insert("test.source".into(), Known { manifest: manifest.clone(), folder:PathBuf::new(), capabilities, discover:Vec::new(), restarts:0, restarting:false, last_start:Instant::now(), generation: 1, article_epoch: 0, client: std::sync::Weak::new() });
            assert_eq!((natives.edits_playlists("test.source"), natives.removes_playlists("test.source")), (edits, removes));
        }
    }
    /// A backend with a sandbox that counts the plugins it is asked to start, and starts none.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[derive(Default)]
    struct Counting(std::sync::atomic::AtomicUsize);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    impl chilpa_bwrap::NativeLauncher for Counting {
        fn availability(&self) -> Result<(), chilpa_bwrap::Unavailable> { Ok(()) }
        fn launch(&self, _: &chilpa_bwrap::NativePaths, _: &str, _: usize, _: bool, _: chilpa_bwrap::Notice)
            -> Result<chilpa_bwrap::LaunchedNative, chilpa_plugin::bridge::BridgeError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(chilpa_plugin::bridge::BridgeError::Denied)
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn counting(natives: &Natives) -> Arc<Counting> {
        let launches = Arc::new(Counting::default());
        with_launcher(natives, launches.clone());
        launches
    }

    const PROCESS: &str = r#"{"id":"test.source","name":"Fixture","version":"1.0.0","api_version":1,"kind":"source","runtime":"process","capabilities":[{"type":"network","domains":["api.example.org"]}]}"#;

    /// A plugin folder under a plugins root, its manifest approved or not.
    fn installed(root: &Path, manifest: &str, approved: bool) -> (PathBuf, Manifest) {
        let folder = root.join("test.source");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.json"), manifest).unwrap();
        let parsed = Manifest::parse_for_runtime(manifest, Runtime::Process).unwrap();
        if approved { crate::approvals::Approvals::load(root).approve(&parsed).unwrap(); }
        (folder, parsed)
    }

    /// What a start of `client` leaves known of a plugin, and live.
    pub(crate) fn started(natives: &Natives, manifest: Manifest, folder: &Path, client: &Arc<NativeClient>) {
        let generation = natives.next_generation();
        natives.live.write().unwrap().insert(manifest.id.clone(), client.clone());
        natives.known.lock().unwrap().insert(manifest.id.clone(), Known { manifest, folder: folder.to_path_buf(),
            capabilities: Value::Null, discover: Vec::new(), restarts: 0, restarting: false, last_start: Instant::now(), generation, article_epoch: 0,
            client: Arc::downgrade(client) });
    }

    /// A channel to no process, and the far ends of its pipes.
    pub(crate) fn channel() -> (Arc<NativeClient>, (std::io::PipeReader, std::io::PipeWriter)) {
        let (plugin_reads, input) = std::io::pipe().unwrap();
        let (output, plugin_writes) = std::io::pipe().unwrap();
        (NativeClient::start(input, output, || {}, |_, _| {}), (plugin_reads, plugin_writes))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_death_seen_on_a_client_already_replaced_restarts_nothing() {
        let natives = Arc::new(Natives::default());
        let launches = counting(&natives);
        let root = tempfile::tempdir().unwrap();
        let (folder, manifest) = installed(root.path(), PROCESS, true);
        let ((old, _old_ends), (new, _new_ends)) = (channel(), channel());
        // A caller read `old` from the live map; before it asked for a
        // restart, an update put `new` in its place.
        started(&natives, manifest, &folder, &new);
        assert!(natives.restart("test.source", &old).is_none(), "the death seen was the replaced client's");
        natives.restart("test.source", &new).expect("the current client's death is restarted").join().unwrap();
        assert_eq!(launches.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_restart_due_from_before_an_update_does_not_bring_the_old_one_back() {
        let natives = Arc::new(Natives::default());
        let launches = counting(&natives);
        let root = tempfile::tempdir().unwrap();
        let (folder, before) = installed(root.path(), PROCESS, true);
        let ((first, _first_ends), (second, _second_ends)) = (channel(), channel());
        started(&natives, before, &folder, &first);
        let pending = natives.restart("test.source", &first).unwrap();
        // Within the wait, the update stops it and starts the new version,
        // which asks for no network.
        let updated = PROCESS.replace("1.0.0", "1.1.0").replace(r#"{"type":"network","domains":["api.example.org"]}"#, "");
        let (folder, after) = installed(root.path(), &updated, true);
        started(&natives, after, &folder, &second);
        pending.join().unwrap();
        assert_eq!(launches.0.load(std::sync::atomic::Ordering::SeqCst), 0, "the old manifest was not started again");
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_restart_starts_only_what_is_still_approved() {
        let natives = Arc::new(Natives::default());
        let launches = counting(&natives);
        let root = tempfile::tempdir().unwrap();
        let (folder, manifest) = installed(root.path(), PROCESS, true);
        let (client, _ends) = channel();
        started(&natives, manifest.clone(), &folder, &client);
        natives.restart("test.source", &client).unwrap().join().unwrap();
        assert_eq!(launches.0.load(std::sync::atomic::Ordering::SeqCst), 1, "an approved plugin is started again");
        std::fs::remove_file(root.path().join("approvals.json")).unwrap();
        started(&natives, manifest, &folder, &client);
        natives.restart("test.source", &client).unwrap().join().unwrap();
        assert_eq!(launches.0.load(std::sync::atomic::Ordering::SeqCst), 1, "one no longer approved is not");
    }

    /// A backend whose plugin answers `initialize` and keeps what it was
    /// told, and that shows any export folder at `/guest/export`.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[derive(Default)]
    struct Greeted {
        handed: Mutex<Vec<Option<PathBuf>>>,
        told: Arc<Mutex<Vec<Value>>>,
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    impl chilpa_bwrap::NativeLauncher for Greeted {
        fn availability(&self) -> Result<(), chilpa_bwrap::Unavailable> { Ok(()) }
        fn launch(&self, paths: &chilpa_bwrap::NativePaths, _: &str, _: usize, _: bool, _: chilpa_bwrap::Notice)
            -> Result<chilpa_bwrap::LaunchedNative, chilpa_plugin::bridge::BridgeError> {
            use std::io::{BufRead, Write};
            self.handed.lock().unwrap().push(paths.export.clone());
            let (plugin_reads, input) = std::io::pipe().unwrap();
            let (output, mut plugin_writes) = std::io::pipe().unwrap();
            let told = self.told.clone();
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(plugin_reads).lines().map_while(Result::ok) {
                    let message: Value = serde_json::from_str(&line).unwrap();
                    told.lock().unwrap().push(message["params"].clone());
                    let reply = json!({"jsonrpc": "2.0", "id": message["id"], "result": {"protocol": PROTOCOL}});
                    if writeln!(plugin_writes, "{reply}").is_err() { break; }
                }
            });
            let client = NativeClient::start(input, output, || {}, |_, _| {});
            Ok(chilpa_bwrap::LaunchedNative { client, guest_directories: ("/guest/data".into(), "/guest/cache".into()),
                export: paths.export.as_ref().map(|_| PathBuf::from("/guest/export")), process: Arc::new(Gone) })
        }
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    struct Gone;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    impl chilpa_bwrap::NativeProcess for Gone {
        fn alive(&self) -> bool { false }
        fn terminate(&self) {}
        fn wait(&self) {}
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn initialize_names_the_export_folder_where_the_plugin_reaches_it_and_only_once_approved() {
        let natives = Arc::new(Natives::default());
        let launcher = Arc::new(Greeted::default());
        with_launcher(&natives, launcher.clone());
        let root = tempfile::tempdir().unwrap();
        let writes = PROCESS.replace(r#"{"type":"network","domains":["api.example.org"]}"#, r#"{"type":"folder_write"}"#);
        let (folder, manifest) = installed(root.path(), &writes, true);
        natives.start(&manifest, &folder).unwrap().stop();
        let chosen = root.path().join("music");
        std::fs::create_dir(&chosen).unwrap();
        crate::plugin_center::export::set(root.path(), "test.source", &chosen).unwrap();
        natives.start(&manifest, &folder).unwrap().stop();
        assert_eq!(*launcher.handed.lock().unwrap(), vec![None, Some(chosen.canonicalize().unwrap())],
            "the backend is handed the approved folder");
        let told = launcher.told.lock().unwrap().clone();
        assert_eq!(told[0].get("export_dir"), None, "no export_dir before a folder is approved");
        assert_eq!(told[1]["export_dir"], json!("/guest/export"), "the path the backend says the plugin reaches it at");
        assert_eq!(told[1]["data_dir"], json!("/guest/data"));
    }

    #[test]
    fn a_network_change_without_a_thread_to_run_on_still_ends_every_process() {
        let natives = Arc::new(Natives::default());
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (plugin_reads, input) = std::io::pipe().unwrap();
        let (output, plugin_writes) = std::io::pipe().unwrap();
        let flag = ended.clone();
        let client = NativeClient::start(input, output, move || flag.store(true, std::sync::atomic::Ordering::SeqCst), |_, _| {});
        natives.live.write().unwrap().insert("test.source".into(), client);
        natives.network_changed_with(crate::source_catalog::Catalog::new(), |_| Err(std::io::Error::other("no thread left")));
        assert!(ended.load(std::sync::atomic::Ordering::SeqCst), "its process was ended on the caller's thread");
        assert!(!natives.is_native("test.source"));
        drop((plugin_reads, plugin_writes));
    }

    #[test]
    fn a_plugin_left_as_chilpa_closes_ends_and_is_held() {
        let natives = Arc::new(Natives::default());
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (_plugin_reads, input) = std::io::pipe().unwrap();
        let (output, _plugin_writes) = std::io::pipe().unwrap();
        let flag = ended.clone();
        let client = NativeClient::start(input, output, move || flag.store(true, std::sync::atomic::Ordering::SeqCst), |_, _| {});
        natives.live.write().unwrap().insert("test.source".into(), client);
        // A start or a restart under way has the lifecycle, for as long as a greeting takes.
        let _starting = natives.lifecycle.lock().unwrap();
        natives.leave("test.source");
        assert!(ended.load(std::sync::atomic::Ordering::SeqCst) && natives.holds("test.source"));
        assert!(natives.client("test.source").is_none());
        natives.leave("not.there");
    }
}

#[cfg(test)]
#[path = "natives/article_tests.rs"]
mod article_tests;
