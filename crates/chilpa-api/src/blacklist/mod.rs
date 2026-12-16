//! The blacklist: artists, albums and genres the listener does not want to
//! see or hear. The list and what it hides live in the library; this keeps a
//! photo of the list for what does not come from the library, answers the
//! menus, the manager and Settings, and says what happened.

mod manager;
mod menus;
mod rules;
#[cfg(test)]
mod tests;
mod worker;

pub(crate) use menus::{block_entry, BLOCK};
pub(crate) use rules::shown_scene;
pub use rules::{Blacklist, TrackFacts};

use chilpa_library::store::blacklist::{name_key, BlacklistEntry, BlacklistKind};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The Settings button that opens the manager.
pub const MANAGE: &str = "blacklist.manage";

/// The least time between two refreshes a changing library asks for: a scan
/// writes for minutes, and each refresh rewrites the hidden tables.
const SETTLE: Duration = Duration::from_secs(2);

/// What the facade remembers of the list's refreshes.
#[derive(Default)]
pub(crate) struct State {
    /// The library's half of a refresh, running on its thread: its answer
    /// arrives once. Never two at a time.
    flight: Option<Receiver<worker::Landed>>,
    /// Asked while one was running: it runs once more when that one lands.
    again: bool,
    /// The list is active or the last refresh left something hidden: a
    /// change of the library has to be looked at.
    watching: bool,
    /// The library changed since the last refresh was asked.
    stale: bool,
    /// When a change of the library last asked for a refresh.
    asked_at: Option<Instant>,
    /// A refresh landed since the window last asked: it reads again.
    landed: bool,
    /// How many refreshes started, for the tests.
    #[cfg(test)]
    flights: usize,
}

/// A kind as the window names it.
pub(crate) fn kind_of(kind: &str) -> Option<BlacklistKind> {
    match kind {
        "artist" => Some(BlacklistKind::Artist),
        "album" => Some(BlacklistKind::Album),
        "genre" => Some(BlacklistKind::Genre),
        _ => None,
    }
}

impl crate::Chilpa {
    /// Reads the list again. The photo listings of sources filter with
    /// changes at once, on this thread; what the library hides is rewritten
    /// off it, and the window reads the library again when that lands.
    /// Every change of the list ends here.
    pub(crate) fn refresh_blacklist(&mut self) {
        let Some(read) = self.library().map(Blacklist::read) else {
            return;
        };
        let photo = match read {
            Ok(photo) => photo,
            Err(error) => {
                eprintln!("chilpa-blacklist: the list could not be read: {error}");
                return;
            }
        };
        self.blacklist.watching |= photo.active();
        self.catalog.set_blacklist(Arc::new(photo));
        self.copies.forget();
        self.refresh_blacklist_library();
    }

    /// Asks the library's half of a refresh: on a thread of its own, one at
    /// a time; one asked while another runs runs once when that one lands.
    /// A library without a file (tests) has no other writer: it is done in
    /// place.
    fn refresh_blacklist_library(&mut self) {
        if self.blacklist.flight.is_some() {
            self.blacklist.again = true;
            return;
        }
        let Some(lib) = self.library() else { return };
        let Some(path) = lib
            .connection()
            .path()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
        else {
            let landed = worker::refresh(lib);
            self.land_blacklist(landed);
            return;
        };
        #[cfg(test)]
        {
            self.blacklist.flights += 1;
        }
        self.blacklist.flight = worker::start(path);
        if self.blacklist.flight.is_none() {
            eprintln!("chilpa-blacklist: the refresh thread could not start");
        }
    }

    /// What the window learns when a refresh lands: what to watch, and that
    /// every library listing reads again.
    fn land_blacklist(&mut self, landed: worker::Landed) {
        self.blacklist.watching = landed.unwrap_or_else(|error| {
            eprintln!("chilpa-blacklist: what the list hides could not be written: {error}");
            true
        });
        self.copies.forget();
        self.home.clear();
        self.invalidate_artist_collections();
        self.blacklist.landed = true;
    }

    /// Collects a refresh that landed, from the tick that collects every
    /// other worker's; starts the one asked meanwhile.
    pub(crate) fn poll_blacklist(&mut self) {
        let Some(flight) = &self.blacklist.flight else {
            return;
        };
        let landed = match flight.try_recv() {
            Ok(landed) => landed,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err("the refresh thread ended without an answer".into())
            }
        };
        self.blacklist.flight = None;
        self.land_blacklist(landed);
        if std::mem::take(&mut self.blacklist.again) {
            self.refresh_blacklist_library();
        }
    }

    /// Whether a refresh landed since the last time this was asked.
    pub(crate) fn blacklist_landed(&mut self) -> bool {
        std::mem::take(&mut self.blacklist.landed)
    }

    /// Asks a refresh when the library changed under a list that hides
    /// something. One asked soon after the last waits for a later tick, so a
    /// scan pays one refresh every couple of seconds; with nothing changed,
    /// nothing runs. It only asks: the refresh runs off the window.
    pub(crate) fn refresh_blacklist_if_stale(&mut self, changed: bool) {
        self.blacklist.stale |= changed;
        if !self.blacklist.stale {
            return;
        }
        if !self.blacklist.watching {
            self.blacklist.stale = false;
            return;
        }
        if self
            .blacklist
            .asked_at
            .is_some_and(|at| at.elapsed() < SETTLE)
        {
            return;
        }
        self.blacklist.stale = false;
        self.blacklist.asked_at = Some(Instant::now());
        self.refresh_blacklist_library();
    }

    /// After a change of the list: the photo and the toast now, the
    /// library's listings when its refresh lands. Turning the list on or
    /// off goes through here too: the library does not refresh by itself.
    fn after_blacklist_change(&mut self, said: String) {
        self.refresh_blacklist();
        self.now.error = said;
    }

    /// Whether the library's list holds this key, switched on or not.
    fn blacklist_listed(&mut self, kind: BlacklistKind, key: &str) -> bool {
        self.library()
            .and_then(|lib| lib.blacklist_entries().ok())
            .is_some_and(|entries| {
                entries
                    .iter()
                    .any(|entry| entry.kind == kind && entry.key == key)
            })
    }

    /// The list's switch and counts, for the Settings row and the window:
    /// `{"enabled","artists","albums","genres"}`.
    pub fn blacklist_summary_json(&mut self) -> String {
        let (enabled, entries) = match self.library() {
            Some(lib) => (
                lib.blacklist_enabled().unwrap_or(true),
                lib.blacklist_entries().unwrap_or_default(),
            ),
            None => (true, Vec::new()),
        };
        let count = |kind: BlacklistKind| entries.iter().filter(|entry| entry.kind == kind).count();
        serde_json::json!({
            "enabled": enabled,
            "artists": count(BlacklistKind::Artist),
            "albums": count(BlacklistKind::Album),
            "genres": count(BlacklistKind::Genre),
        })
        .to_string()
    }

    /// Turns the whole list on or off. Off, nothing is hidden and the list
    /// stays as it is.
    pub fn blacklist_set_enabled(&mut self, on: bool) -> bool {
        match self.library().map(|lib| lib.set_blacklist_enabled(on)) {
            Some(Ok(())) => {
                let said = if on {
                    chilpa_i18n::t("Blacklist enabled")
                } else {
                    chilpa_i18n::t("Blacklist disabled")
                };
                self.after_blacklist_change(said);
                true
            }
            _ => {
                self.now.error = chilpa_i18n::t("Failed to toggle blacklist");
                false
            }
        }
    }

    /// Whether the list holds this artist, switched on or not.
    pub fn blacklist_artist_blocked(&mut self, name: &str) -> bool {
        let key = name_key(name);
        !key.is_empty() && self.blacklist_listed(BlacklistKind::Artist, &key)
    }

    /// Blocks an artist, or shows it again. `origin` is the source page it
    /// was blocked on (`"<plugin> native:<ref>"`), to open it from the
    /// manager; empty on the library's artist page. `None` when the list
    /// could not be changed.
    pub fn blacklist_toggle_artist(&mut self, name: &str, origin: &str) -> Option<bool> {
        let name = name.trim();
        let key = name_key(name);
        if key.is_empty() {
            return None;
        }
        let blocked = self.blacklist_listed(BlacklistKind::Artist, &key);
        let written = self.library().map(|lib| {
            if blocked {
                lib.blacklist_remove(BlacklistKind::Artist, &key)
            } else {
                lib.blacklist_add(&BlacklistEntry {
                    kind: BlacklistKind::Artist,
                    key: key.clone(),
                    name: name.to_string(),
                    artist: String::new(),
                    artwork: String::new(),
                    origin: origin.trim().to_string(),
                    added_at: crate::now_unix(),
                })
            }
        });
        match written {
            Some(Ok(_)) => {
                let said = if blocked {
                    chilpa_i18n::t_args("{} is now visible", &[name])
                } else {
                    chilpa_i18n::t_args("{} is now hidden", &[name])
                };
                self.after_blacklist_change(said);
                Some(!blocked)
            }
            _ => {
                self.now.error = chilpa_i18n::t("Failed to update artist visibility");
                None
            }
        }
    }

    /// Settings > Blacklist: "Manage" opens the manager.
    pub(crate) fn blacklist_maintenance(&mut self, key: &str) -> Option<String> {
        if key != MANAGE {
            return None;
        }
        self.request_route(crate::navigation::Screen::Blacklist);
        Some(String::new())
    }

    /// The Settings row says how much the list holds, and whether it is off.
    pub(crate) fn blacklist_row(&mut self, row: &mut crate::SettingsRow) -> bool {
        if row.key != MANAGE {
            return false;
        }
        let summary: serde_json::Value =
            serde_json::from_str(&self.blacklist_summary_json()).unwrap_or_default();
        let count = |kind: &str| summary[kind].as_u64().unwrap_or(0).to_string();
        let (artists, albums, genres) = (count("artists"), count("albums"), count("genres"));
        let args = [artists.as_str(), albums.as_str(), genres.as_str()];
        row.description = if summary["enabled"] == false {
            chilpa_i18n::t_args("{} artists, {} albums, {} genres blocked (disabled)", &args)
        } else {
            chilpa_i18n::t_args("{} artists, {} albums, {} genres blocked", &args)
        };
        true
    }

    /// Which of those queue entries the list hides: a library or server
    /// track by its id, a source's track by what the catalog knows of it.
    /// What neither knows stays. Nothing when the list is off or empty.
    pub(crate) fn blacklisted_entries(&mut self, paths: &[String]) -> HashSet<String> {
        let photo = self.catalog.blacklist();
        if !photo.active() {
            return HashSet::new();
        }
        let mut hidden = HashSet::new();
        let (sources, own): (Vec<&String>, Vec<&String>) = paths
            .iter()
            .partition(|path| crate::source_opener::of_plugin(path).is_some());
        for path in sources {
            let Some((track, _)) = self.catalog.track_by_path(path) else {
                continue;
            };
            let card = self.catalog.card(track.album_id);
            if photo.hides_source_track(&track, card.as_ref()) {
                hidden.insert(path.clone());
            }
        }
        let own: Vec<String> = own.into_iter().cloned().collect();
        if let Some(lib) = self.library().filter(|_| !own.is_empty()) {
            let rows = lib.tracks_by_paths(&own).unwrap_or_default();
            let ids: Vec<i64> = rows.iter().flatten().map(|track| track.id).collect();
            let blocked = lib.blacklist_hidden_tracks(&ids).unwrap_or_default();
            hidden.extend(
                own.iter()
                    .zip(&rows)
                    .filter(|(_, row)| {
                        row.as_ref()
                            .is_some_and(|track| blocked.contains(&track.id))
                    })
                    .map(|(path, _)| path.clone()),
            );
        }
        hidden
    }
}
