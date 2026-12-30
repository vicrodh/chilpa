//! My servers: OpenSubsonic, Jellyfin, Plex and DLNA media servers, as
//! sources of the library (ADR-017).
//!
//! The protocols are `chilpa-servers`; the mirror, the availability and the
//! purge are `chilpa-library`. What is here is what ties them to the
//! window: adding a server, syncing it and its playlists, knowing whether it
//! answers, playing its tracks and removing it. Everything that goes to the network runs on
//! a thread; `poll`, which the window calls four times a second, picks up
//! what came back.

pub(crate) mod background;
pub(crate) mod convert;
pub(crate) mod cover_file;
pub(crate) mod keys;
mod lan;
pub(crate) mod net;
pub(crate) mod opener;
pub(crate) mod report;
pub(crate) mod favorites;
pub(crate) mod playlists;
pub(crate) mod ratings;
mod reading;
mod rescan;
mod media;
mod setup;
mod sync;
mod untagged;
mod offer;
pub(crate) use sync::covers_dir;
mod watch;
pub(crate) mod writing;
pub(crate) mod session;
pub(crate) mod offline;
mod play_queue;

use crate::Chilpa;
use chilpa_models::RemoteEntry;
use keys::Keys;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub use chilpa_library::Removal as ServerRemoval;
pub(crate) use offline::LIMIT as OFFLINE_LIMIT;
pub use offline::OfflineMarks;
pub use setup::ServerSetup;

/// A server as Settings shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRow {
    /// Its source's id.
    pub id: i64,
    /// `subsonic`, `jellyfin`, `plex`.
    pub provider: String,
    pub name: String,
    /// What it says it is: "Navidrome 0.64.2".
    pub product: String,
    pub address: String,
    pub icon: String,
    pub reachable: bool,
    pub enabled: bool,
    pub syncing: bool,
    pub tracks: usize,
    pub albums: usize,
    /// Records and tracks edited here that the server no longer lists.
    /// Their edits are kept, in case it lists them again.
    pub orphans: usize,
    /// The line under its name: syncing, when it was, why not.
    pub state: String,
    /// Reached over plain http from outside this machine and the LAN it is
    /// on: the window says so.
    pub unencrypted: bool,
}

#[derive(Default)]
pub(crate) struct Servers {
    pub(crate) keys: Option<Arc<Keys>>,
    /// The player's opener, which also answers for the servers' lyrics.
    pub(crate) opener: Option<Arc<opener::Opener>>,
    setup: setup::Setup,
    syncer: Option<sync::Syncer>,
    watcher: Option<watch::Watcher>,
    failures: Arc<Mutex<Vec<i64>>>,
    invalid_copies:offline::InvalidCopies,
    /// Why the last sync of each server did not finish.
    errors: HashMap<i64, String>,
    /// The servers that refused their credential at the last look.
    refused: std::collections::HashSet<i64>,
    /// Why the last reading of each server's playlists did not finish.
    playlist_errors: HashMap<i64, String>,
    /// Held while a server's playlists are read or one of them is changed.
    gate: Arc<Mutex<()>>,
    writer: Option<writing::Writer>,
    media: media::State,
    offline: offline::State,
    /// The Offline music page: the selection a menu sent and its listing.
    offline_page: offline::Page,
    /// The playlists with a change on its way to their server, and, as the
    /// negative of its source, a server with a playlist being created.
    pending: std::collections::HashSet<i64>,
    /// How the last change the window waits on went, by server, as the
    /// playlist picker reads a source's write: its request, and whether it
    /// is pending or why it failed.
    answers: HashMap<i64, serde_json::Value>,
    /// The library changed underneath the window.
    pub(crate) changed: bool,
    /// A run of covers changed the cover of a server's playlist
    /// (`server_playlist_covers_changed`).
    playlist_covers: bool,
    /// When a running sync last had the window read the library again.
    shown_at: Option<std::time::Instant>,
    /// A server being added or edited: the library is written on a thread.
    adding: Option<Adding>,
    /// Sends what plays to its server, off the window's thread.
    pub(crate) reporter: Option<report::Reporter>,
    /// The server track in front of the window, as its server was told.
    pub(crate) shown: Option<report::Shown>,
    /// A server being removed, or how its removal went until the window
    /// has read it (`background`).
    removing: Option<background::Removing>,
    /// Removals a closed app left unfinished, to go on one at a time.
    resumed: Vec<(i64, String, String, String)>,
    /// A server being turned off or on.
    toggling: Option<background::Toggling>,
    /// What the window says once, as a notice: a number that moves with each
    /// one, and the words.
    notice: (u64, String),
    /// The listener's rating changes on their way to servers and plugins
    /// (`crate::ratings::sync`).
    pub(crate) ratings: crate::ratings::sync::State,
    /// A queue being kept on a server or taken from it (`play_queue`).
    queue_job: Option<play_queue::Job>,
}

/// A server being written into the library, away from the window: the
/// write waits its turn behind a sync's, and an edit marks every track of
/// the server.
struct Adding {
    instance: String,
    label: String,
    edit: Option<i64>,
    done: std::sync::mpsc::Receiver<Result<i64, String>>,
}

/// A sync is due when the last one finished more than this long ago.
const STALE: i64 = 60 * 60;

/// While a sync runs, the window reads the library again at most this
/// often: each time rebuilds what every card shows.
const SHOW_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

impl Chilpa {
    pub(crate) fn server_network_changed(&self) {
        if let Some(watcher)=&self.servers.watcher {watcher.ask();}
    }
    /// Starts what the servers need: their credentials, the player's opener,
    /// the sync, the watcher. The window calls it once, at startup, like
    /// `start_scrobbling`; a test never does.
    pub fn start_servers(&mut self) {
        // Not before the library is current: `start_services` starts it then.
        if self.library_upgrading() { return; }
        if self.servers.keys.is_some() {
            return;
        }
        let keys = Arc::new(Keys::new(chilpa_dirs::data().join("servers")));
        let opener = Arc::new(opener::Opener::new(Arc::clone(&keys), Arc::clone(&self.servers.failures),self.servers.invalid_copies.clone()));
        opener.converter.set(convert::Conversion::read_all(&chilpa_core::settings::load().window));
        self.servers.opener = Some(Arc::clone(&opener));
        self.sources.servers_opener = Some(opener);
        self.install_openers();
        self.servers.syncer = Some(sync::Syncer::start(Arc::clone(&keys), Arc::clone(&self.servers.gate)));
        self.servers.watcher = Some(watch::Watcher::start(Arc::clone(&keys), Arc::clone(&self.servers.gate),self.servers.invalid_copies.clone()));
        self.servers.writer = Some(writing::Writer::start(Arc::clone(&keys), Arc::clone(&self.servers.gate)));
        self.servers.reporter = Some(report::Reporter::start(Arc::clone(&keys)));
        self.servers.keys = Some(keys);
        self.servers.resumed = background::unfinished();
        // A queue restored before the opener existed could not name a
        // server's track; now it can.
        if on_a_server(&self.now.path) {
            self.now.title = crate::title_of(std::path::Path::new(&self.now.path));
        }
        let now = crate::now_unix();
        let stored = self.library().and_then(|lib| lib.servers().ok()).unwrap_or_default();
        self.start_offline_recovery();
        // A server added before its kind had a glyph of its own takes it now.
        if let Some(lib) = self.library() {
            for s in &stored {
                if let Some(kind) = chilpa_servers::Kind::from_provider(&s.provider) {
                    let _ = lib.set_source_icon(s.source_id, kind.icon(&s.product));
                }
            }
        }
        let due: Vec<i64> = stored
            .into_iter()
            .filter(|s| s.enabled && s.synced_at.is_none_or(|at| now - at > STALE))
            .map(|s| s.source_id)
            .collect();
        for id in due {
            self.sync_server(id);
        }
    }

    /// The servers, in the order they were added.
    pub fn servers(&mut self) -> Vec<ServerRow> {
        let running = self.servers.syncer.as_ref().map(|s| s.running.clone()).unwrap_or_default();
        let errors = self.servers.errors.clone();
        let refused = self.servers.refused.clone();
        // Read before the library is: it holds `self` from there on.
        let removing = self.servers.removing.as_ref().filter(|r| r.running()).map(|r| r.id);
        let Some(lib) = self.library() else { return Vec::new() };
        lib.servers()
            .unwrap_or_default()
            .into_iter()
            .map(|s| {
                let kind = chilpa_servers::Kind::from_provider(&s.provider);
                let name = if s.label.is_empty() { kind.map(|k| k.name().to_string()).unwrap_or_default() } else { s.label.clone() };
                let state = if !s.enabled && kind.is_some_and(|k| !k.signs_in()) {
                    chilpa_i18n::t("Disabled. Its records stay in the library.")
                } else if !s.enabled {
                    chilpa_i18n::t("Disabled. Its records stay in the library and its sign-in is saved.")
                } else if removing == Some(s.source_id) {
                    chilpa_i18n::t("Being removed…")
                } else if let Some(run) = running.get(&s.source_id) {
                    sync_state(run, &name)
                } else if refused.contains(&s.source_id) {
                    chilpa_i18n::t("Sign-in was refused. Its records stay in the library.")
                } else if !s.reachable {
                    chilpa_i18n::t("Does not answer. Its records stay in the library.")
                } else if let Some(why) = errors.get(&s.source_id) {
                    why.clone()
                } else {
                    let (tracks, albums) = (s.tracks.to_string(), s.albums.to_string());
                    chilpa_i18n::t_args("{} tracks in {} records", &[&tracks, &albums])
                };
                ServerRow {
                    id: s.source_id,
                    provider: s.provider.clone(),
                    name,
                    product: s.product.clone(),
                    unencrypted: chilpa_servers::plain_and_outside(&s.address),
                    address: s.address.clone(),
                    icon: kind.map(|k| k.icon(&s.product)).unwrap_or("server").to_string(),
                    reachable: s.reachable,
                    enabled: s.enabled,
                    syncing: running.contains_key(&s.source_id),
                    tracks: s.tracks,
                    albums: s.albums,
                    orphans: lib.orphan_overlays(s.source_id).unwrap_or(0),
                    state,
                }
            })
            .collect()
    }

    /// The servers as Settings › Music servers lists them, and the row that adds
    /// one.
    pub(crate) fn server_rows(&mut self, notes: &crate::settings_rows::RowNotes) -> Vec<crate::SettingsRow> {
        let mut rows = Vec::new();
        for server in self.servers() {
            let key = format!("sources.server/{}", server.id);
            let mut description = format!("{} · {}. {}", server.product, server.address, server.state);
            if server.unencrypted {
                description.push(' ');
                description.push_str(&chilpa_i18n::t("The connection is not encrypted."));
            }
            if server.orphans > 0 {
                let n = server.orphans.to_string();
                description.push(' ');
                description.push_str(&chilpa_i18n::tf(
                    "{} record or track edited here is one the server no longer lists; its edits are kept.",
                    "{} records or tracks edited here are ones the server no longer lists; their edits are kept.",
                    server.orphans as i64,
                    &[&n],
                ));
            }
            let left_out = self.library().and_then(|lib| lib.server_playlists_left_out(server.id).ok()).unwrap_or(0);
            if left_out > 0 {
                let n = left_out.to_string();
                description.push(' ');
                description.push_str(&chilpa_i18n::tf(
                    "{} track of its playlists is not in your library and was left out.",
                    "{} tracks of its playlists are not in your library and were left out.",
                    left_out as i64,
                    &[&n],
                ));
            }
            if let Some(why) = self.servers.playlist_errors.get(&server.id) {
                description.push(' ');
                description.push_str(why);
            }
            if let Some((said_key, said)) = notes.said {
                if said_key == &key {
                    description = said.clone();
                }
            }
            let action = if self.removing_server(server.id) {
                chilpa_i18n::t("Removing…")
            } else if !server.enabled {
                chilpa_i18n::t("Disabled")
            } else if server.syncing {
                chilpa_i18n::t("Syncing")
            } else if self.servers.refused.contains(&server.id) {
                chilpa_i18n::t("Signed out")
            } else if !server.reachable {
                chilpa_i18n::t("Not answering")
            } else {
                chilpa_i18n::t("Connected")
            };
            let mut values: Vec<String> = if server.enabled { vec!["edit".into(), "disable".into(), "sync".into(), "remove".into()] }
                else { vec!["edit".into(), "enable".into(), "remove".into()] };
            let mut options = if server.enabled { vec![chilpa_i18n::t("Edit…"), chilpa_i18n::t("Disable"), chilpa_i18n::t("Sync now"), chilpa_i18n::t("Remove…")] }
                else { vec![chilpa_i18n::t("Edit…"), chilpa_i18n::t("Enable"), chilpa_i18n::t("Remove…")] };
            // Asking the server to read its library again waits while a sync of it runs.
            if server.enabled && !server.syncing && chilpa_servers::Kind::from_provider(&server.provider).is_some_and(chilpa_servers::rescan::offered) {
                values.insert(3, "rescan".into());
                options.insert(3, chilpa_i18n::t("Rescan the server's library"));
            }
            self.server_rating_row(server.id, &mut description, &mut values, &mut options);
            self.server_favorite_row(server.id, &mut description, &mut values, &mut options);
            if server.enabled {
                self.server_playback_row(server.id, &mut description, &mut values, &mut options);
                self.server_queue_row(&server.provider, &mut values, &mut options);
            }
            rows.push(crate::SettingsRow {
                kind: 1,
                key,
                title: server.name,
                description,
                control: "status".into(),
                value: serde_json::json!({
                    "icon": server.icon, "product": server.product, "tracks": server.tracks,
                    "enabled": server.enabled, "syncing": server.syncing,
                }).to_string(),
                action,
                values,
                options,
                ..Default::default()
            });
        }
        rows.push(crate::SettingsRow {
            kind: 1,
            key: "sources.addServer".into(),
            title: chilpa_i18n::t("Add a new server"),
            description: chilpa_i18n::t("OpenSubsonic (Navidrome, gonic…), Jellyfin, Plex or DLNA / UPnP. Its music joins the library."),
            control: "button".into(),
            action: chilpa_i18n::t("Add…"),
            ..Default::default()
        });
        rows
    }

    /// Where adding a server stands.
    pub fn server_setup(&self) -> &ServerSetup {
        &self.servers.setup.view
    }

    /// The same, as JSON for the window's dialog.
    pub fn server_setup_json(&self) -> String {
        let v = &self.servers.setup.view;
        let root = offline::global_directory(self.preference(offline::ROOT_PREFERENCE).as_deref());
        let inherited = root.as_ref().ok().and_then(|root| self.servers.setup.offline_default(root));
        let folder_url = |path: &std::path::Path| url::Url::from_file_path(path).ok().map(String::from).unwrap_or_default();
        let password = self.servers.setup.password_networks();
        serde_json::json!({
            "step": v.step, "kind": v.kind, "address": v.address, "product": v.product, "away": v.away,
            "headers": v.headers.iter().map(|(name, value)| serde_json::json!({"name": name, "value": value})).collect::<Vec<_>>(),
            "label": v.label, "editing": v.editing, "selectedLibraries": v.selected_libraries,
            "offlineFolder":v.offline_folder,
            "offlineRoot":root.as_ref().ok().map(|path| folder_url(path)),
            "offlineDefaultFolder":inherited.as_deref().map(folder_url),
            "offlineError":root.as_ref().err(),
            "apiKey": v.api_key, "quickConnect": v.quick_connect, "code": v.code, "link": v.link,
            "passwordItself": password.is_some(), "passwordThisNetwork": password.is_none_or(|(on, _)| on),
            "passwordNetworks": password.map_or(0, |(_, known)| known),
            "tokenKept": v.token_kept, "networkKnown": v.network_known, "networkUnknown": v.network_unknown,
            "networkReadable": self.servers.setup.network_readable(), "signInMoved": v.sign_in_moved,
            "crumbs": v.crumbs.iter().map(|(id, name)| serde_json::json!({"id": id, "name": name})).collect::<Vec<_>>(),
            "folders": v.folders.iter().map(|(id, name)| serde_json::json!({"id": id, "name": name})).collect::<Vec<_>>(),
            "searching": v.searching, "views": v.views, "viewRoots": v.view_roots,
            "noMusic": v.no_music.iter().map(|(id, why)| serde_json::json!({"id": id, "why": why})).collect::<Vec<_>>(),
            "settings": v.settings.iter().map(|s| serde_json::json!({
                "id": s.id, "title": s.title,
                "values": s.values.iter().map(|(id, title)| serde_json::json!({"id": id, "title": title})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "settingSaid": v.setting_said,
            "choices": v.choices.iter().map(|(id, name, detail)| serde_json::json!({"id": id, "name": name, "detail": detail})).collect::<Vec<_>>(),
            "busy": v.busy, "error": v.error,
            "removing": self.servers.removing.as_ref().map(background::Removing::json),
            "notice": {"seq": self.servers.notice.0, "text": self.servers.notice.1},
        })
        .to_string()
    }

    pub fn setup_server(&mut self, provider: &str) {
        self.servers.setup.begin(provider);
    }

    pub fn setup_edit_server(&mut self, id: i64) {
        self.servers.setup.cancel();
        let Some(stored) = self.library().and_then(|lib| lib.server(id).ok().flatten()) else {
            self.servers.setup.failed(chilpa_i18n::t("This server is no longer available."));
            return;
        };
        let Some(key) = self.servers.keys.as_ref().and_then(|keys| net::key(keys, &stored)) else {
            self.servers.setup.failed(chilpa_i18n::t("The saved sign-in could not be opened."));
            return;
        };
        self.servers.setup.begin_edit(&stored, key);
        // Its proxy's headers are shown as they were kept.
        self.servers.setup.view.headers = self.servers.keys.as_ref().map(|keys| keys.headers(&stored.instance)).unwrap_or_default();
    }

    pub fn setup_reauthenticate(&mut self) { self.servers.setup.reauthenticate(); }

    pub fn setup_label(&mut self, label: &str) { self.servers.setup.label(label); }

    pub fn setup_offline_folder(&mut self, folder: &str) { self.servers.setup.view.offline_folder = folder.to_string(); }

    pub fn setup_address(&mut self, address: &str) {
        self.servers.setup.address(address);
    }

    /// What goes with the address before it is tried (`setup::extras`):
    /// the address away from home and a proxy's headers as JSON. `false`
    /// when either is wrong; the setup says why.
    pub fn setup_extras(&mut self, away: &str, headers: &str) -> bool {
        self.servers.setup.extras(away, headers)
    }

    pub fn setup_sign_in(&mut self, user: &str, secret: &str, as_key: bool) {
        self.servers.setup.sign_in(user, secret, as_key);
    }

    /// The user said the password itself may go to a server that reads no
    /// token: only on this network, or with the switch off on any. A server
    /// the library keeps at the same address and user stays held as it is
    /// kept if this sign-in is not.
    pub fn setup_send_password(&mut self, user: &str, secret: &str, only_here: bool) {
        let kept = self.library().and_then(|lib| lib.servers().ok()).unwrap_or_default();
        self.servers.setup.send_password(user, secret, only_here, &kept);
    }

    pub fn setup_quick_connect(&mut self) {
        self.servers.setup.quick_connect();
    }

    pub fn setup_pick_server(&mut self, identity: &str) {
        self.servers.setup.pick_server(identity);
    }

    /// Plex, without the PIN: for the lab tests only.
    #[doc(hidden)]
    pub fn setup_plex_account(&mut self, token: &str) {
        self.servers.setup.plex_account(token);
    }

    /// Closes the setup, and lets go of how the last removal went: the
    /// window that showed it is closed.
    pub fn setup_cancel(&mut self) {
        self.servers.setup.cancel();
        self.forget_removal();
    }

    /// The libraries chosen: the server is added, or its connection changed,
    /// and its sync starts. The library and the credential are written on a
    /// thread of their own; `poll` picks up how it went and the setup says
    /// it. True when it was sent.
    pub fn setup_finish_json(&mut self, chosen: &str) -> bool {
        let value: serde_json::Value = serde_json::from_str(chosen).unwrap_or_default();
        let libraries: Vec<String> = serde_json::from_value(value.get("libraries").cloned().unwrap_or_else(|| value.clone())).unwrap_or_default();
        if let Some(label) = value.get("label").and_then(serde_json::Value::as_str) { self.setup_label(label); }
        if let Some(folder) = value.get("offlineFolder").and_then(serde_json::Value::as_str) { self.setup_offline_folder(folder); }
        if let Some(on) = value.get("passwordThisNetwork").and_then(serde_json::Value::as_bool) { self.servers.setup.only_this_network(on); }
        self.setup_finish(&libraries)
    }

    pub fn setup_finish(&mut self, libraries: &[String]) -> bool {
        if self.servers.adding.is_some() {
            return false;
        }
        let Some(ready) = self.servers.setup.finish(libraries) else { return false };
        let Some(keys) = self.servers.keys.clone() else {
            self.servers.setup.failed(chilpa_i18n::t("servers are not started"));
            return false;
        };
        let edit = self.servers.setup.edit_id;
        let (instance, label) = (ready.instance.clone(), ready.label.clone());
        let path = chilpa_library::Library::default_path();
        let gate = Arc::clone(&self.servers.gate);
        let (tx, done) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("chilpa-server-add".into()).spawn(move || {
            let _editing = gate.lock().unwrap_or_else(|error| error.into_inner());
            let _ = tx.send(write_server(&path, &keys, edit, &ready));
        });
        if spawned.is_err() {
            self.servers.setup.failed(chilpa_i18n::t("the library could not be written"));
            return false;
        }
        self.servers.setup.writing();
        self.servers.adding = Some(Adding { instance, label, edit, done });
        true
    }

    /// How adding or editing a server went, once its thread says. What
    /// follows is done even when the window closed the setup meanwhile.
    fn poll_adding(&mut self) {
        let Some(adding) = self.servers.adding.as_ref() else { return };
        let written = match adding.done.try_recv() {
            Ok(written) => written,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(chilpa_i18n::t("the library could not be written")),
        };
        let Some(adding) = self.servers.adding.take() else { return };
        let shown = self.servers.setup.is_writing(&adding.instance);
        let id = match written {
            Ok(id) => id,
            Err(why) => {
                if shown { self.servers.setup.failed(why); }
                return;
            }
        };
        self.servers.errors.remove(&id);
        self.servers.changed = true;
        if shown { self.servers.setup.done(&adding.label); }
        if adding.edit.is_none() {
            self.sync_server(id);
            return;
        }
        if let Some(watcher) = &self.servers.watcher { watcher.ask(); }
        self.servers.refused.remove(&id);
        self.servers.playlist_errors.remove(&id);
        // A sync of the old connection stops; one of the new follows it.
        if self.library().and_then(|lib| lib.server(id).ok().flatten()).is_some_and(|s| s.enabled) {
            if let Some(syncer) = self.servers.syncer.as_mut() { syncer.restart(id); }
        }
    }

    /// Whether a server's catalogue is queued or being read now.
    pub(crate) fn server_syncing(&self) -> bool {
        self.servers.syncer.as_ref().is_some_and(|s| !s.running.is_empty())
    }

    /// A server row's choice the window passes on as it came: "rescan" has
    /// the server read its own library first, "queue_save" and "queue_load"
    /// keep the queue there or play the one kept, anything else syncs.
    pub fn server_choice(&mut self, id: i64, choice: &str) {
        match choice {
            "rescan" => self.rescan_server(id),
            "queue_save" => self.save_queue_to_server(id),
            "queue_load" => self.play_queue_from_server(id),
            _ => self.sync_server(id),
        }
    }

    /// Asks the server to read its own library again, then syncs what it
    /// found. Not while a sync of it is queued or runs.
    pub fn rescan_server(&mut self, id: i64) {
        if self.servers.media.affects(id) { return; }
        if self.removing_server(id) || !self.library().and_then(|lib| lib.server(id).ok().flatten()).is_some_and(|s| s.enabled) {
            eprintln!("chilpa-servers: rescan of source {id} not asked: the server is disabled, being removed or no longer in the library");
            return;
        }
        self.servers.errors.remove(&id);
        if let Some(syncer) = self.servers.syncer.as_mut() {
            syncer.ask_rescan(id);
        }
    }

    /// Reads the server's catalogue again.
    pub fn sync_server(&mut self, id: i64) {
        if self.servers.media.affects(id) { return; }
        if self.removing_server(id) || !self.library().and_then(|lib| lib.server(id).ok().flatten()).is_some_and(|s| s.enabled) {
            eprintln!("chilpa-servers: sync of source {id} not asked: the server is disabled, being removed or no longer in the library");
            return;
        }
        self.servers.errors.remove(&id);
        if let Some(syncer) = self.servers.syncer.as_mut() {
            syncer.ask(id);
        }
    }

    /// Sends one change of a server's playlist to its thread. Refused, with
    /// why, when it cannot go out now: the server is in its first sync, the
    /// network is off, the server does not answer, or a change of the same
    /// playlist is still on its way.
    /// Nothing is kept to send later: the server is the source of truth.
    pub(crate) fn ask_server_change(&mut self, write: writing::Write) -> Result<(), String> {
        let blocked = crate::library_protection::Protection::kept().writes_refused();
        if !blocked.is_empty() {
            return Err(blocked);
        }
        if matches!(&write.change, writing::Change::DeleteMedia { .. }) {
            return Err(chilpa_i18n::t("That change is not a playlist edit."));
        }
        let Some(stored) = self.library().and_then(|lib| lib.server(write.source).ok().flatten()) else {
            return Err(chilpa_i18n::t("that server is no longer in the library"));
        };
        if self.first_sync(&stored) {
            return Err(first_sync_said(&stored.label));
        }
        if self.offline() {
            return Err(chilpa_i18n::t("Turn the network on to change a server's playlist."));
        }
        if !stored.enabled {
            return Err(chilpa_i18n::t("that server is disabled"));
        }
        if !stored.reachable {
            return Err(chilpa_i18n::t_args("{} does not answer; change its playlist when it is back.", &[&stored.label]));
        }
        let key = if write.playlist > 0 { write.playlist } else { -write.source };
        if self.servers.pending.contains(&key) {
            return Err(chilpa_i18n::t_args("A change to this playlist is still on its way to {}.", &[&stored.label]));
        }
        let (source, request) = (write.source, write.request.clone());
        if !self.servers.writer.as_ref().is_some_and(|writer| writer.ask(write)) {
            return Err(chilpa_i18n::t("servers are not started"));
        }
        self.servers.pending.insert(key);
        if !request.is_empty() {
            self.servers.answers.insert(source, serde_json::json!({"request_id": request, "pending": true}));
        }
        Ok(())
    }

    /// Whether the server is reading its catalogue for the first time, the
    /// sync Settings shows as running and none before it finished. Until it
    /// ends, its playlists take no change: the sync is writing the library
    /// the change would be read back into.
    pub(crate) fn first_sync(&self, stored: &chilpa_library::StoredServer) -> bool {
        stored.synced_at.is_none() && self.servers.syncer.as_ref().is_some_and(|s| s.running.contains_key(&stored.source_id))
    }

    /// Whether a change of that playlist of the library is on its way to its
    /// server.
    pub(crate) fn server_change_pending(&self, playlist: i64) -> bool {
        self.servers.pending.contains(&playlist)
    }

    /// How the last change the window waits on went at that server.
    pub(crate) fn server_change_answer(&self, source: i64) -> Option<&serde_json::Value> {
        self.servers.answers.get(&source)
    }

    /// What came back from the changes of servers' playlists: the window
    /// is told of a failure nobody waits on, and a playlist that now names
    /// a track the library lacks asks for a sync.
    fn poll_server_changes(&mut self) {
        let done = self.servers.writer.as_ref().map(|writer| writer.poll()).unwrap_or_default();
        for written in done {
            if written.media { self.server_media_finished(written); continue; }
            self.servers.pending.remove(&if written.asked > 0 { written.asked } else { -written.source });
            if !written.request.is_empty() {
                let state = if written.why.is_empty() {
                    serde_json::json!({"request_id": written.request, "pending": false, "result": {"playlist": written.playlist}})
                } else {
                    serde_json::json!({"request_id": written.request, "pending": false, "error": written.why})
                };
                self.servers.answers.insert(written.source, state);
            } else if !written.why.is_empty() {
                self.now.error = written.why.clone();
            }
            if written.missing {
                self.sync_server(written.source);
            } else if self
                .library()
                .and_then(|lib| lib.pending_server_playlist_covers_after(written.source, 0, 1).ok())
                .is_some_and(|pending| !pending.is_empty())
            {
                if let Some(syncer) = self.servers.syncer.as_mut() {
                    syncer.ask_covers(written.source);
                }
            }
            self.servers.changed = true;
        }
    }

    /// Reads every server's playlists again, as the playlists' Refresh asks:
    /// a server whose sync is queued reads them with it. Nothing goes out
    /// with the network off.
    pub fn refresh_server_playlists(&mut self) {
        if self.offline() {
            return;
        }
        // A kind without playlists of its own has none to read again.
        let keeps = |s: &chilpa_library::StoredServer| chilpa_servers::Kind::from_provider(&s.provider).is_some_and(chilpa_servers::Kind::has_playlists);
        let enabled: Vec<i64> = self.library().and_then(|lib| lib.servers().ok()).unwrap_or_default().into_iter().filter(|s| s.enabled && keeps(s)).map(|s| s.source_id).collect();
        if let Some(syncer) = self.servers.syncer.as_mut() {
            for id in enabled {
                if !self.servers.media.affects(id) { syncer.ask_playlists(id); }
            }
        }
    }

    /// What removing a server takes out of the library, for the window to
    /// say: its name and each count, as JSON. The window writes the numbers
    /// in the person's locale. What leaves the collections is counted while
    /// they are on: with them off nothing else speaks of them.
    pub fn server_removal(&mut self, id: i64) -> String {
        let Some(lib) = self.library() else { return String::new() };
        let (Ok(Some(server)), Ok(r)) = (lib.server(id), lib.removal(id)) else { return String::new() };
        serde_json::json!({
            "name": server.label, "tracks": r.tracks, "albums": r.albums, "plays": r.plays,
            "playlists": r.playlists, "entries": r.playlist_entries, "touched": r.playlists_touched, "collected": if chilpa_mixtapes::on() { r.collection_items } else { 0 },
        })
        .to_string()
    }

    /// Whether that record can be opened now: some track of it plays
    /// (ADR-017). The grid dims the ones that cannot.
    pub fn album_available(&mut self, id: i64) -> bool {
        if id < 0 { return self.catalog.card(id).is_none_or(|card| card.metadata["available"] != false); }
        self.library().and_then(|lib| lib.unavailable_albums(&[id]).ok()).is_none_or(|out| out.is_empty())
    }

    /// Says why a record cannot be opened, where the window shows problems.
    pub fn explain_unavailable_album(&mut self, id: i64) {
        self.now.error = self.album_unavailable_reason(id);
    }

    /// Why a record cannot be opened, as a click on it says.
    pub fn album_unavailable_reason(&mut self, id: i64) -> String {
        let disabled = self.library().and_then(|lib| lib.disabled_servers_of(id).ok()).unwrap_or_default();
        if !disabled.is_empty() {
            return chilpa_i18n::t_args("Enable {} in Settings › Music servers to play this record.", &[&disabled.join(", ")]);
        }
        let places = self.library().and_then(|lib| lib.unreachable_sources_of(id).ok()).unwrap_or_default();
        match places.as_slice() {
            [] => chilpa_i18n::t("This record cannot be played now."),
            [one] if one.starts_with('/') || one.contains(":\\") => chilpa_i18n::t_args("{} is not available. The record will open when it is back.", &[one]),
            [one] => chilpa_i18n::t_args("{} does not answer. The record will open when it is back.", &[one]),
            many => chilpa_i18n::t_args("{} are not available. The record will open when they are back.", &[&many.join(", ")]),
        }
    }

    /// The codec that names a server's or a source's track, which its entry
    /// does not show: what the decoder opened.
    pub(crate) fn remote_codec(&mut self, path: &str) -> Option<String> {
        self.remote_codec_of(path, chilpa_core::remote::opened_codec(path))
    }

    /// The same, for a track whose bytes turned out to be `found`: by the
    /// decoder, or by the type a receiver was sent. What was found beats
    /// what anybody said of it, unless it is plain PCM: then what its
    /// source declared names it (`Quality::source_codec`).
    pub(crate) fn remote_codec_of(&mut self, path: &str, found: Option<&str>) -> Option<String> {
        if !RemoteEntry::is_remote(path) {
            return None;
        }
        crate::Quality::source_codec(found, || self.declared_codec(path))
    }

    /// A quality with the bitrate the track's source or file states
    /// (`Quality::with_bitrate_of`).
    pub(crate) fn with_bitrate(&mut self, path: &str, quality: crate::Quality) -> crate::Quality {
        let stated = if crate::source_opener::of_plugin(path).is_some() {
            self.catalog.declared_format(path).map(|format| format.quality())
        } else {
            self.library().and_then(|library| library.tracks_by_paths(&[path.to_string()]).ok())
                .and_then(|mut rows| rows.pop().flatten()).map(|track| crate::browse::row_of(track).quality)
        };
        quality.with_bitrate_of(stated.as_ref())
    }

    /// The codec a track's source declared: a plugin's catalog for its own
    /// tracks, the library for a server's. The library keeps no plugin's.
    fn declared_codec(&mut self, path: &str) -> Option<String> {
        if crate::source_opener::of_plugin(path).is_some() {
            return self.catalog.declared_codec(path);
        }
        let lib = self.library()?;
        let (_, source) = lib.track_by_entry(path).ok()??;
        lib.server_track(source, path).ok()??.0
    }

    /// Whether the library changed underneath the window since this was
    /// last asked: a sync, a server or a folder that came or went.
    pub fn mark_library_changed(&mut self) { self.home.clear(); self.invalidate_artist_collections(); self.servers.changed = true; }

    pub(crate) fn mark_playlists_changed(&mut self) { self.servers.playlist_covers = true; }

    /// Whether the cover of a server's playlist changed since this was last
    /// asked, a mixed one got covers from its sources, or a plugin was turned off or on. The window reads its playlists again for it, once; what moves
    /// the library's content, as each step of a sync, does not.
    pub fn server_playlist_covers_changed(&mut self) -> bool {
        let filled = self.fill_playlist_covers();
        std::mem::take(&mut self.servers.playlist_covers) || filled
    }

    pub fn library_changed(&mut self) -> bool {
        self.take_found_covers();
        let changed = std::mem::take(&mut self.servers.changed);
        // What the blacklist hides follows the library: its refresh is only
        // asked here and runs off the window; when it lands, the window
        // reads again (`poll_blacklist`).
        self.refresh_blacklist_if_stale(changed);
        let landed = self.blacklist_landed();
        let composers = self.metadata.composers_landed();
        changed || landed || composers
    }

    /// What came back from the servers' threads. `poll` calls it.
    pub(crate) fn poll_servers(&mut self) {
        self.poll_ratings();
        self.poll_server_offline();
        self.servers.setup.poll();
        self.poll_adding();
        self.poll_background();
        self.poll_server_changes();
        self.poll_server_queue();
        let events = self.servers.syncer.as_mut().map(|s| s.poll()).unwrap_or_default();
        for event in events {
            match event {
                // Each one is tracks written; the window reads them at most
                // every `SHOW_EVERY`, and all of them when the sync ends.
                sync::Event::Progress { reading, .. } if reading.wrote => {
                    if self.servers.shown_at.is_none_or(|at| at.elapsed() >= SHOW_EVERY) {
                        self.servers.shown_at = Some(std::time::Instant::now());
                        self.servers.changed = true;
                    }
                }
                // Where it is: the row says it, the lists have nothing new.
                sync::Event::Progress { .. } | sync::Event::Started { .. } => {}
                sync::Event::Finished { source, .. } => {
                    self.servers.errors.remove(&source);
                    self.servers.changed = true;
                }
                sync::Event::Covers { .. } => self.servers.changed = true,
                // Nothing came in yet: its run says when something did.
                sync::Event::CoversDue { .. } => {}
                sync::Event::PlaylistCovers { .. } => self.servers.playlist_covers = true,
                sync::Event::Playlists { source, .. } => {
                    self.servers.playlist_errors.remove(&source);
                    self.servers.changed = true;
                }
                sync::Event::PlaylistsFailed { source, why } => {
                    self.servers.playlist_errors.insert(source, why);
                    self.servers.changed = true;
                }
                sync::Event::Failed { source, why, unreachable } => {
                    self.servers.errors.insert(source, why);
                    if unreachable {
                        if let Some(watcher) = &self.servers.watcher {
                            watcher.ask();
                        }
                    }
                    self.servers.changed = true;
                }
            }
        }
        self.poll_server_media();
        let failed = std::mem::take(&mut *self.servers.failures.lock().unwrap_or_else(|e| e.into_inner()));
        if !failed.is_empty() {
            if let Some(watcher) = &self.servers.watcher {
                watcher.ask();
            }
        }
        if let Some(mut look) = self.servers.watcher.as_ref().and_then(|w| w.looked()) {
            look.refused.retain(|source| self.library().and_then(|lib| lib.server(*source).ok().flatten())
                .is_some_and(|stored| look.sessions.get(source).is_some_and(|scope| scope.matches(&stored))));
            if look.refused != self.servers.refused {
                self.servers.refused = look.refused;
                self.servers.changed = true;
            }
            self.servers.changed |= look.changed;
            if look.folders { self.moods.scanned(false); }
        }
    }
}

/// Writes a server the setup made ready into the library, and its credential
/// when its kind signs in, on the thread `setup_finish` starts. The id of
/// its source, or why not.
fn write_server(path: &std::path::Path, keys: &Keys, edit: Option<i64>, ready: &setup::Ready) -> Result<i64, String> {
    let _session = keys.session();
    let unwritten = || chilpa_i18n::t("the library could not be written");
    let unkept = || chilpa_i18n::t("the credential could not be kept safely on this system");
    let lib = chilpa_library::Library::open_existing(path).map_err(|_| unwritten())?;
    let previous = match edit {
        Some(id) => Some(lib.server(id).ok().flatten().ok_or_else(unwritten)?),
        None => None,
    };
    if previous.as_ref().is_some_and(|stored| stored.account != ready.account || stored.instance != ready.instance || stored.provider != ready.kind.provider()) {
        return Err(chilpa_i18n::t("To use a different account, add it as a separate server."));
    }
    if lib.server_with_account_identity(ready.kind.provider(), &ready.identity, &ready.account).ok().flatten().is_some_and(|id| Some(id) != edit) {
        return Err(chilpa_i18n::t("that server is already in the library"));
    }
    let mut details = ready.details.clone();
    if ready.kind == chilpa_servers::Kind::Subsonic
        && !matches!(details.extension_status,chilpa_servers::ExtensionStatus::Known | chilpa_servers::ExtensionStatus::Unsupported) {
        if let Some(known) = previous.as_ref().and_then(|stored| serde_json::from_str::<chilpa_servers::Details>(&stored.details).ok()) {
            details.extensions = known.extensions;
            details.extension_versions = known.extension_versions;
        }
    }
    let new = chilpa_library::NewServer {
        provider: ready.kind.provider().into(), instance: ready.instance.clone(), label: ready.label.clone(),
        icon: ready.kind.icon(&ready.product).into(), address: ready.address.clone(), account: ready.account.clone(),
        identity: ready.identity.clone(), product: ready.product.clone(),
        libraries: serde_json::to_string(&ready.libraries).unwrap_or_else(|_| "[]".into()),
        details: serde_json::to_string(&details).unwrap_or_else(|_| "{}".into()),
        offline_folder: offline::choice(&ready.offline_folder)?,
    };
    // A kind without a sign-in has nothing to seal: the keyring is not
    // even opened for it.
    let sealed = ready.kind.signs_in();
    if let Some(id) = edit {
        let old_key = if sealed { keys.get(&ready.instance) } else { None };
        let old_headers = if sealed { keys.headers(&ready.instance) } else { Vec::new() };
        if sealed && !keys.put(&ready.instance, &ready.key) {
            return Err(unkept());
        }
        if sealed && !keys.put_headers(&ready.instance, &ready.headers) {
            if let Some(key) = old_key { keys.put(&ready.instance, &key); }
            return Err(unkept());
        }
        if lib.edit_server(id, &new).is_err() {
            if let Some(key) = old_key { keys.put(&ready.instance, &key); }
            if sealed { keys.put_headers(&ready.instance, &old_headers); }
            return Err(unwritten());
        }
        // The addresses it no longer has carry nothing; the ones it has,
        // what was kept.
        if let Some(stored) = previous.as_ref() {
            net::carry(net::addresses(stored).iter().map(String::as_str), &[]);
        }
        net::carry(std::iter::once(ready.address.as_str()).chain(details.connections.iter().map(String::as_str)), &ready.headers);
        // A stream of it playing, or paused, follows what was kept.
        for address in previous.iter().map(|stored| stored.address.as_str()).chain([ready.address.as_str()]) {
            chilpa_servers::subsonic::settings_changed(address, &ready.account, &details);
        }
        return Ok(id);
    }
    // The credential first: a server whose key could not be kept would
    // not sign in again after a restart.
    if sealed && !(keys.put(&ready.instance, &ready.key) && keys.put_headers(&ready.instance, &ready.headers)) {
        keys.forget(&ready.instance);
        return Err(unkept());
    }
    let id = lib.add_server(&new).map_err(|_| {
        if sealed { keys.forget(&ready.instance); }
        unwritten()
    })?;
    // Kept: its sign-in's settings are what holds it now.
    chilpa_servers::subsonic::settings_changed(&ready.address, &ready.account, &details);
    Ok(id)
}

/// The line under a server that is syncing: what it read and for how long,
/// or, when its thread has said nothing for a while, that Sync now starts
/// it again.
fn sync_state(run: &sync::Running, name: &str) -> String {
    if run.scanning && !run.stuck() {
        return chilpa_i18n::t_args("{} is reading its library again; the sync follows.", &[name]);
    }
    if run.stuck() {
        let quiet = run.beat.elapsed().as_secs() / 60;
        let n = quiet.to_string();
        return chilpa_i18n::tf(
            "The sync has not moved in {} minute. Sync now starts it again.",
            "The sync has not moved in {} minutes. Sync now starts it again.",
            quiet as i64,
            &[&n],
        );
    }
    if run.waiting {
        let n = run.done.to_string();
        return chilpa_i18n::tf(
            "Waiting for {} to come back… ({} track read)",
            "Waiting for {} to come back… ({} tracks read)",
            run.done as i64,
            &[name, &n],
        );
    }
    let minutes = run.started.map_or(0, |at| at.elapsed().as_secs() / 60);
    if run.done == 0 {
        return chilpa_i18n::t("Syncing…");
    }
    let n = run.done.to_string();
    if minutes == 0 {
        return chilpa_i18n::tf("Syncing: {} track read", "Syncing: {} tracks read", run.done as i64, &[&n]);
    }
    let m = minutes.to_string();
    chilpa_i18n::tf("Syncing: {} track read in {} min", "Syncing: {} tracks read in {} min", run.done as i64, &[&n, &m])
}

/// Why a server in its first sync takes no change of a playlist.
pub(crate) fn first_sync_said(server: &str) -> String {
    chilpa_i18n::t_args("{} is still syncing its library for the first time. Try again when it finishes.", &[server])
}

/// Whether a queue entry, or a track's path, is a track on a server.
pub fn on_a_server(path: &str) -> bool {
    RemoteEntry::is_remote(path)
}

#[cfg(test)]
mod lab_tests;
#[cfg(test)]
mod tests {
    use super::*;

    /// True in the child that runs the test in a profile of its own: the
    /// protection is a preference, and another test must not read it on.
    fn protected_child(name: &str) -> bool {
        const CHILD: &str = "CHILPA_SERVER_PROTECTION_TEST";
        if std::env::var(CHILD).as_deref() == Ok(name) {
            return true;
        }
        let profile = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"]).env(CHILD, name)
            .envs(crate::test_support::profile_environment(profile.path())).output().unwrap();
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"));
        false
    }

    #[test]
    fn a_protected_library_sends_no_playlist_change() {
        if !protected_child("servers::tests::a_protected_library_sends_no_playlist_change") { return; }
        let mut api = crate::Chilpa::new();
        assert!(api.adjust(crate::library_protection::ENABLED, "true"));
        let server = chilpa_library::StoredServer {
            source_id: 1, provider: "fixture".into(), instance: String::new(), label: "Fixture".into(),
            reachable: true, enabled: true, address: String::new(), account: String::new(), identity: String::new(),
            product: String::new(), libraries: String::new(), details: String::new(), offline_folder: String::new(),
            added_at: 0, session_revision: 0, synced_at: None, tracks: 0, albums: 0,
        };
        let write = writing::Write { session: session::Scope::of(&server), source: 1, playlist: 7, request: String::new(), change: writing::Change::Delete };
        assert_eq!(api.ask_server_change(write), Err(crate::library_protection::Protection::kept().writes_refused()));
    }

    #[test]
    fn changing_accounts_preserves_the_old_mirror_and_uses_a_new_instance() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("library.db");
        let lib = chilpa_library::Library::open(&path).unwrap();
        let keys = Keys::derived(root.path().join("servers"));
        let original = setup::Ready { kind:chilpa_servers::Kind::Jellyfin, instance:keys::mint(), label:"Fixture".into(), offline_folder:String::new(),
            address:"http://fixture.invalid".into(), account:"first-user".into(), identity:"fixture-server".into(),
            product:"Fixture".into(), libraries:vec![], details:Default::default(),
            key:chilpa_servers::Credential::Token {token:"first-session".into()}, headers:Vec::new() };
        let first = write_server(&path,&keys,None,&original).unwrap();
        let mut other = original.clone();
        other.account = "second-user".into();
        other.key = chilpa_servers::Credential::Token {token:"second-session".into()};
        assert!(write_server(&path,&keys,Some(first),&other).is_err());
        assert_eq!(lib.server(first).unwrap().unwrap().account,"first-user");
        assert_eq!(keys.get(&original.instance),Some(original.key.clone()));
        other.instance = keys::mint();
        let second = write_server(&path,&keys,None,&other).unwrap();
        assert_ne!(first,second);
        assert_eq!(lib.servers().unwrap().len(),2);
        assert!(write_server(&path,&keys,None,&other).is_err());
    }

    #[test]
    fn a_transient_advertisement_failure_keeps_the_previous_versions() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("library.db");
        let lib = chilpa_library::Library::open(&path).unwrap();
        let keys = Keys::derived(root.path().join("servers"));
        let mut ready = setup::Ready { kind:chilpa_servers::Kind::Subsonic, instance:keys::mint(), label:"Fixture".into(), offline_folder:String::new(),
            address:"http://fixture.invalid".into(), account:"fixture-user".into(), identity:"fixture-server".into(),
            product:"Fixture".into(), libraries:vec![], details:chilpa_servers::Details {
                extensions:vec!["songLyrics".into()],extension_versions:std::collections::BTreeMap::from([("songLyrics".into(),vec![1,2])]),
                extension_status:chilpa_servers::ExtensionStatus::Known,..Default::default() },
            key:chilpa_servers::Credential::Password {user:"fixture-user".into(),password:"fixture-password".into(),legacy:false}, headers:Vec::new() };
        let source = write_server(&path,&keys,None,&ready).unwrap();
        ready.details = chilpa_servers::Details {extension_status:chilpa_servers::ExtensionStatus::Unavailable,..Default::default()};
        write_server(&path,&keys,Some(source),&ready).unwrap();
        let saved = lib.server(source).unwrap().unwrap();
        let details: chilpa_servers::Details = serde_json::from_str(&saved.details).unwrap();
        assert!(details.supports_extension("songLyrics",2));
        assert_eq!(details.extension_status,chilpa_servers::ExtensionStatus::Unavailable);
        ready.details.extension_status = chilpa_servers::ExtensionStatus::Unsupported;
        write_server(&path,&keys,Some(source),&ready).unwrap();
        let saved = lib.server(source).unwrap().unwrap();
        let details: chilpa_servers::Details = serde_json::from_str(&saved.details).unwrap();
        assert!(!details.supports_extension("songLyrics",1));
    }

    const DECODING_SOURCE: &str = "test.decoding.source";

    /// A track a source listed with that quality, as its catalog keeps it:
    /// its queue entry.
    fn listed(api: &crate::Chilpa, reference: &str, quality: serde_json::Value) -> String {
        api.catalog.adopt(DECODING_SOURCE, None, &crate::source_search::RemoteFound {
            source: DECODING_SOURCE.into(), id: reference.into(), title: "Declared".into(), entity: "track".into(),
            item: Some(serde_json::json!({"kind": "track", "ref": reference, "title": "Declared", "quality": quality})),
            ..Default::default()
        });
        crate::source_opener::entry_of(DECODING_SOURCE, reference)
    }

    fn listed_as_flac(api: &crate::Chilpa) -> String {
        listed(api, "track:1", serde_json::json!({"codec": "flac", "bits": 24, "rate": 96000}))
    }

    #[test]
    fn a_source_track_on_a_receiver_reads_as_its_listing_does() {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.now.path = listed_as_flac(&api);
        // As a load on a receiver leaves it: sent as audio/wav, nothing measured.
        api.now.quality = api.sent_quality("audio/wav", None, None);
        api.catalog_context(Some(Some("wav")));
        assert_eq!(api.now.quality.long(), "FLAC · 24-bit / 96 kHz", "the declared resolution fills what was not measured");
        api.now.quality = crate::Quality::of_track(&api.now.path, Some("flac"), Some(16), Some(44_100));
        api.catalog_context(Some(Some("flac")));
        assert_eq!(api.now.quality.long(), "FLAC · 16-bit / 44.1 kHz", "what was measured wins");
        api.now.path = listed(&api, "track:2", serde_json::json!({"codec": "dsd", "bits": 1, "rate": 2822400}));
        api.now.quality = api.sent_quality("audio/wav", None, None);
        api.catalog_context(Some(Some("wav")));
        assert_eq!((api.now.quality.long(), api.now.quality.tier), ("WAV".to_string(), crate::Tier::Lossless),
            "DSD sent as PCM was converted: neither its name nor its rate");
    }

    #[test]
    fn a_source_track_sent_compressed_to_a_receiver_is_named_by_what_was_sent() {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.now.path = listed_as_flac(&api);
        for (mime, shown) in [("audio/mpeg", "MP3"), ("audio/mp4", "AAC"), ("audio/x-flac", "FLAC · 24-bit / 96 kHz")] {
            api.now.quality = api.sent_quality(mime, None, None);
            api.catalog_context(Some(crate::casting::sent_codec(mime).as_deref()));
            assert_eq!(api.now.quality.long(), shown, "{mime}: a declared FLAC does not name what was sent as another codec");
        }
        // A type nobody can name stays unnamed, and the declaration does not take its place.
        api.now.quality = api.sent_quality("application/octet-stream", None, None);
        api.catalog_context(Some(crate::casting::sent_codec("application/octet-stream").as_deref()));
        assert_eq!(api.now.quality.long(), "", "a source's track sent as a type nobody can name reads nothing");
        // An MP4 that holds what the source declared it holds is named by it.
        api.now.path = listed(&api, "track:3", serde_json::json!({"codec": "alac", "bits": 24, "rate": 96000}));
        api.now.quality = api.sent_quality("audio/mp4", None, None);
        api.catalog_context(Some(crate::casting::sent_codec("audio/mp4").as_deref()));
        assert_eq!(api.now.quality.long(), "ALAC · 24-bit / 96 kHz");
    }

    #[test]
    fn a_server_track_on_a_receiver_or_waiting_is_named_by_the_same_rule() {
        let library = chilpa_library::Library::in_memory().unwrap();
        let source = library.add_server(&chilpa_library::NewServer {
            provider: "example-server".into(), instance: "aaaa".into(), libraries: "[]".into(), details: "{}".into(), ..Default::default()
        }).unwrap();
        // A server that stores the probe's codec name for a WAV ("pcm_s24le").
        let declared = |id: &str, codec: &str, bits: u8, rate: u32| chilpa_library::ServerTrack {
            external_id: format!("remote:example-server/aaaa/{id}"), title: "Declared".into(), artist: "Artist".into(), album: "Record".into(),
            album_artist: "Artist".into(), album_key: "al-1".into(), duration_ms: 1_000,
            codec: Some(codec.into()), bit_depth: Some(bits), sample_rate_hz: Some(rate), ..Default::default()
        };
        let generation = library.begin_server_sync(source).unwrap();
        library.save_server_tracks(source, generation, &[declared("1", "flac", 24, 96_000), declared("2", "pcm_s24le", 24, 96_000),
            declared("3", "dsf", 1, 2_822_400), declared("4", "wavpack", 24, 96_000)]).unwrap();
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.library = Some(library);
        // A type nobody can name leaves a server's track to its library row, read from the same file.
        for (id, mime, shown) in [("1", "audio/wav", "FLAC · 24-bit / 96 kHz"), ("1", "audio/mpeg", "MP3"), ("2", "audio/wav", "WAV · 24-bit / 96 kHz"),
            ("3", "audio/x-dsd", "DSD64"), ("4", "application/octet-stream", "WavPack · 24-bit / 96 kHz")] {
            api.now.path = format!("remote:example-server/aaaa/{id}");
            api.now.quality = api.sent_quality(mime, None, None);
            api.catalog_context(Some(crate::casting::sent_codec(mime).as_deref()));
            assert_eq!(api.now.quality.long(), shown, "track {id} sent as {mime}");
        }
        // Waiting to play, before anything was sent or opened.
        for (id, shown) in [("1", "FLAC · 24-bit / 96 kHz"), ("2", "WAV · 24-bit / 96 kHz")] {
            api.now.path = format!("remote:example-server/aaaa/{id}");
            api.now.quality = crate::Quality::default();
            api.catalog_context(None);
            assert_eq!(api.now.quality.long(), shown, "track {id} waiting");
        }
    }

    #[test]
    fn sent_types_are_named_as_the_media_server_names_them() {
        for (mime, codec) in [("audio/mpeg", "mp3"), ("audio/mp4", "m4a"), ("audio/x-m4a", "m4a"), ("audio/x-flac", "flac"),
            ("audio/x-dsf", "dsf"), ("audio/x-dff", "dff"), ("audio/x-ape", "ape"), ("audio/wav", "wav"),
            ("application/x-flac", "flac"), ("audio/x-mp3", "mp3"), ("application/ogg", "ogg"), ("audio/x-wavpack", "wavpack"),
            ("audio/x-monkeys-audio", "ape"), ("audio/x-dsd", "dsd"), ("audio/L16;rate=44100", "pcm"), ("audio/L24", "pcm"), ("audio/lpcm", "pcm")] {
            assert_eq!(crate::casting::sent_codec(mime).as_deref(), Some(codec), "{mime}");
        }
        for mime in ["application/octet-stream", "video/mp4"] {
            assert_eq!(crate::casting::sent_codec(mime), None, "{mime}");
        }
    }

    #[test]
    fn a_source_track_sent_as_plain_pcm_is_named_by_the_codec_it_declared() {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        let path = listed_as_flac(&api);
        let named = api.remote_codec_of(&path, Some("pcm"));
        assert_eq!(named.as_deref(), Some("flac"), "plain PCM is how the source sent it, not what it is");
        assert_eq!(crate::Quality::of_track(&path, named.as_deref(), Some(24), Some(96_000)).long(), "FLAC · 24-bit / 96 kHz");
        assert_eq!(api.remote_codec_of(&path, Some("mp3")).as_deref(), Some("mp3"), "a decoded compressed codec beats the declaration");
        // On a receiver it travels as audio/wav, and nothing measured it.
        api.now.path = path;
        assert_eq!(api.sent_quality("audio/wav", None, None).long(), "FLAC");
    }

    #[test]
    fn a_source_track_that_starts_with_no_codec_opened_shows_the_codec_it_declared() {
        // A start the player reports by hand: nothing was opened, so the
        // decoder's codec is not known. A source track opened as plain PCM
        // is covered with a real player in `source_opener`'s race tests.
        use chilpa_core::output_evidence::{Delivery, Route, SampleFormat, StreamFormat};
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.listen.active = 1;
        let path = listed_as_flac(&api);
        api.launched(821, 0, crate::Relaunch::Track);
        let opened = StreamFormat::new(SampleFormat::S32, 96_000, 2);
        api.apply_player_event(821, chilpa_core::player::PlayerEvent::Started {
            path: path.clone().into(), opened,
            route: Route { revision: 1, device: "file:capture".into(), delivery: Delivery { requested: opened, opened, transforms: Vec::new() },
                planned_processing: Vec::new(), exclusive_requested: false, observation: Default::default() },
            channels: 2, bits: Some(24), bit_perfect: false, total_frames: None, tags: None, artwork: None,
            attempt: 1, index: 0, queue_len: 1, dsd_multiple: None, dsd_passthrough: false,
        }, &mut false);
        assert_eq!(api.now.quality.long(), "FLAC · 24-bit / 96 kHz", "what plays is named as its source listed it");
    }
}
