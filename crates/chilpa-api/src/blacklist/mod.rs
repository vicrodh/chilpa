//! The blacklist: artists, albums and genres the listener does not want to
//! see or hear. The list lives in the library. The window keeps a copy of it
//! (the photo in the catalog), changes that copy at once and hands every
//! change to a thread of its own, which writes the changes in the order they
//! were made and then rewrites what the library hides. The window never
//! writes the list and never waits for the library's writer; it reads the
//! list once, when the library opens.

mod change;
mod manager;
mod menus;
mod rules;
#[cfg(test)]
mod tests;
mod worker;

pub(crate) use menus::{block_entry, BLOCK};
pub(crate) use rules::shown_scene;
pub use rules::{Blacklist, TrackFacts};

use change::{Change, Queued};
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

/// How long closing the app waits for the changes not written yet: as long
/// as the library waits once for another writer.
const EXIT_WAIT: Duration = Duration::from_secs(5);

/// What the window takes from a flight whose thread ended without a word.
const ENDED: &str = "the thread that writes the list ended without an answer";

/// One flight: the changes it carries and the rewrite after them, on the
/// worker's thread.
struct Flight {
    news: Receiver<worker::News>,
    /// What it writes, until it says it is written.
    carrying: Vec<Queued>,
}

impl Flight {
    /// Waits, until `deadline` at most, for the flight to say its changes
    /// are written; how many of them were not.
    fn unwritten_by(&mut self, deadline: Instant) -> usize {
        while !self.carrying.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.news.recv_timeout(left) {
                Ok(worker::News::Written(Ok(()))) => self.carrying.clear(),
                Ok(worker::News::Written(Err((at, _)))) => {
                    return self.carrying.len().saturating_sub(at)
                }
                Ok(worker::News::Refreshed(_)) => {}
                Err(_) => return self.carrying.len(),
            }
        }
        0
    }
}

/// What the facade keeps of the list's way to the library.
pub(crate) struct State {
    /// The flight under way: never two at a time.
    flight: Option<Flight>,
    /// Changes made while a flight was under way, in order: the next flight
    /// carries them.
    queued: Vec<Queued>,
    /// A rewrite asked while a flight was under way: one more runs when it
    /// lands.
    again: bool,
    /// The list is active or the last rewrite left something hidden: a
    /// change of the library has to be looked at.
    watching: bool,
    /// The library changed since the last rewrite was asked.
    stale: bool,
    /// When a change of the library last asked for a rewrite.
    asked_at: Option<Instant>,
    /// The least time between two of those (`SETTLE`; tests hold or free it).
    settle: Duration,
    /// A rewrite changed what is hidden, or a change was refused, since the
    /// window last asked: it reads again.
    landed: bool,
    /// The library's file the flights write to, for the last one at exit.
    path: Option<PathBuf>,
    /// How long closing waits for the changes not written yet (`EXIT_WAIT`).
    exit_wait: Duration,
    /// How many flights started, for the tests.
    #[cfg(test)]
    flights: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            flight: None,
            queued: Vec::new(),
            again: false,
            watching: false,
            stale: false,
            asked_at: None,
            settle: SETTLE,
            landed: false,
            path: None,
            exit_wait: EXIT_WAIT,
            #[cfg(test)]
            flights: 0,
        }
    }
}

impl Drop for State {
    /// The app is closing. What the listener changed is written before it
    /// goes, in the order it was made, waiting `exit_wait` at most: the
    /// changes a flight carries, then the ones waiting for it, on one last
    /// thread. What the list hides is not rewritten here; the next start
    /// does it (`refresh_blacklist`). What could not be written by then is
    /// said on stderr.
    fn drop(&mut self) {
        let deadline = Instant::now() + self.exit_wait;
        let mut lost = self
            .flight
            .as_mut()
            .map_or(0, |flight| flight.unwritten_by(deadline));
        let queued = std::mem::take(&mut self.queued);
        if !queued.is_empty() {
            let waiting = queued.len();
            // Behind a flight that did not finish, a later change could
            // overtake an earlier one: it is not written.
            let last = if lost > 0 {
                None
            } else {
                let changes = queued.iter().map(|queued| queued.change.clone()).collect();
                self.path
                    .clone()
                    .and_then(|path| worker::start(path, changes, false))
            };
            lost += match last {
                Some(news) => Flight {
                    news,
                    carrying: queued,
                }
                .unwritten_by(deadline),
                None => waiting,
            };
        }
        if lost > 0 {
            eprintln!(
                "chilpa-blacklist: {lost} changes of the list were not written before the app closed"
            );
        }
    }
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
    /// The list as the window knows it, read from the library the first
    /// time. `None` while the library is not open.
    fn blacklist_photo(&mut self) -> Option<Arc<Blacklist>> {
        if !self.catalog.blacklist().loaded() {
            // Opening the library reads the list.
            self.library()?;
            if !self.catalog.blacklist().loaded() {
                self.refresh_blacklist();
            }
        }
        Some(self.catalog.blacklist()).filter(|list| list.loaded())
    }

    /// Reads the list from the library, the one read of it the window does,
    /// with the changes not written yet laid over it, and asks the library's
    /// half when there is anything to write: the list hides something, or
    /// the hidden tables still hold what an earlier run left. An empty or
    /// switched-off list over empty tables starts nothing.
    pub(crate) fn refresh_blacklist(&mut self) {
        if !self.reload_blacklist() {
            return;
        }
        let active = self.catalog.blacklist().active();
        let left = !active
            && self
                .library()
                .is_some_and(|lib| lib.blacklist_hides_anything().unwrap_or(true));
        if active || left {
            self.blacklist.watching = true;
            self.fly_blacklist();
        }
    }

    /// The window's copy again from the library, with the changes not
    /// written yet laid over it in order. False when it could not be read.
    fn reload_blacklist(&mut self) -> bool {
        let read = match self.library() {
            Some(lib) => Blacklist::read(lib),
            None => return false,
        };
        let mut photo = match read {
            Ok(photo) => photo,
            Err(error) => {
                eprintln!("chilpa-blacklist: the list could not be read: {error}");
                return false;
            }
        };
        let unwritten = self
            .blacklist
            .flight
            .iter()
            .flat_map(|flight| &flight.carrying)
            .chain(&self.blacklist.queued);
        for queued in unwritten {
            if let Some(next) = photo.changed_by(&queued.change) {
                photo = next;
            }
        }
        self.show_blacklist(photo);
        true
    }

    /// Puts a photo of the list where listings read it. When it hides
    /// something else, what was gathered with the last one is gathered again.
    fn show_blacklist(&mut self, photo: Blacklist) {
        self.blacklist.watching |= photo.active();
        if self.catalog.set_blacklist(Arc::new(photo)) {
            self.copies.forget();
            self.home.clear();
            self.invalidate_artist_collections();
        }
    }

    /// Makes a change of the list: the window's copy at once, the library's
    /// on the worker's thread, after every change made before it. `None`
    /// when there is no list to change (the library is not open);
    /// `Some(false)` when the list already said so.
    fn change_blacklist(&mut self, change: Change, failed: String) -> Option<bool> {
        let list = self.blacklist_photo()?;
        let Some(next) = list.changed_by(&change) else {
            return Some(false);
        };
        self.show_blacklist(next);
        self.blacklist.queued.push(Queued { change, failed });
        self.fly_blacklist();
        Some(true)
    }

    /// Starts a flight with every change waiting, then the rewrite. One at a
    /// time: asked while one is under way, it runs when that one lands.
    fn fly_blacklist(&mut self) {
        if self.blacklist.flight.is_some() {
            self.blacklist.again = true;
            return;
        }
        self.blacklist.again = false;
        let Some(path) = self.library().map(|lib| {
            lib.connection()
                .path()
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
        }) else {
            return;
        };
        let carrying = std::mem::take(&mut self.blacklist.queued);
        let changes: Vec<Change> = carrying
            .iter()
            .map(|queued| queued.change.clone())
            .collect();
        #[cfg(test)]
        {
            self.blacklist.flights += 1;
        }
        let Some(path) = path else {
            self.fly_blacklist_here(carrying, &changes);
            return;
        };
        self.blacklist.path = Some(path.clone());
        match worker::start(path, changes, true) {
            Some(news) => self.blacklist.flight = Some(Flight { news, carrying }),
            None => {
                eprintln!("chilpa-blacklist: the thread that writes the list could not start");
                if !carrying.is_empty() {
                    self.blacklist_written(carrying, Err((0, "no thread".into())));
                }
                self.blacklist.watching = true;
            }
        }
    }

    /// A library without a file (tests) has no other writer: its flight
    /// runs in place.
    fn fly_blacklist_here(&mut self, carrying: Vec<Queued>, changes: &[Change]) {
        let mut heard = Vec::new();
        if let Some(lib) = self.library() {
            worker::run(lib, changes, true, &mut |said| heard.push(said));
        }
        let mut carrying = Some(carrying);
        for said in heard {
            match said {
                worker::News::Written(written) => {
                    self.blacklist_written(carrying.take().unwrap_or_default(), written)
                }
                worker::News::Refreshed(refreshed) => self.blacklist_refreshed(refreshed),
            }
        }
    }

    /// A flight's changes are written, or one was refused: the toast says
    /// which, and the copy is again what the library stores, with the
    /// changes made since laid over it. The rest of that flight is not
    /// written.
    fn blacklist_written(&mut self, carried: Vec<Queued>, written: worker::Written) {
        let Err((at, why)) = written else {
            return;
        };
        eprintln!("chilpa-blacklist: a change of the list could not be written: {why}");
        if let Some(refused) = carried.get(at) {
            self.now.error = refused.failed.clone();
        }
        self.reload_blacklist();
        self.blacklist.landed = true;
    }

    /// A flight's rewrite landed: what to watch, and, when what is hidden
    /// changed, every library listing reads again. Then the next flight.
    fn blacklist_refreshed(&mut self, refreshed: Result<worker::Refreshed, String>) {
        match refreshed {
            Ok(refreshed) => {
                self.blacklist.watching = refreshed.watching || self.catalog.blacklist().active();
                if refreshed.changed {
                    self.copies.forget();
                    self.home.clear();
                    self.invalidate_artist_collections();
                    self.blacklist.landed = true;
                }
            }
            Err(error) => {
                eprintln!("chilpa-blacklist: what the list hides could not be written: {error}");
                self.blacklist.watching = true;
            }
        }
        if !self.blacklist.queued.is_empty() || std::mem::take(&mut self.blacklist.again) {
            self.fly_blacklist();
        }
    }

    /// Collects what the flight said, from the tick that collects every
    /// other worker's.
    pub(crate) fn poll_blacklist(&mut self) {
        loop {
            let Some(flight) = self.blacklist.flight.as_mut() else {
                return;
            };
            let said = match flight.news.try_recv() {
                Ok(said) => said,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) if !flight.carrying.is_empty() => {
                    worker::News::Written(Err((0, ENDED.into())))
                }
                Err(TryRecvError::Disconnected) => worker::News::Refreshed(Err(ENDED.into())),
            };
            match said {
                worker::News::Written(written) => {
                    let carried = std::mem::take(&mut flight.carrying);
                    self.blacklist_written(carried, written);
                }
                worker::News::Refreshed(refreshed) => {
                    self.blacklist.flight = None;
                    self.blacklist_refreshed(refreshed);
                }
            }
        }
    }

    /// Whether a rewrite changed what is hidden since the last time this was
    /// asked.
    pub(crate) fn blacklist_landed(&mut self) -> bool {
        std::mem::take(&mut self.blacklist.landed)
    }

    /// Asks a rewrite when the library changed under a list that hides
    /// something. One asked soon after the last waits for a later tick, so a
    /// scan pays one rewrite every couple of seconds; with nothing changed,
    /// nothing runs. It only asks: the rewrite runs off the window.
    pub(crate) fn refresh_blacklist_if_stale(&mut self, changed: bool) {
        self.blacklist.stale |= changed;
        if !self.blacklist.stale {
            return;
        }
        if !self.blacklist.watching {
            self.blacklist.stale = false;
            return;
        }
        let settle = self.blacklist.settle;
        if self
            .blacklist
            .asked_at
            .is_some_and(|at| at.elapsed() < settle)
        {
            return;
        }
        self.blacklist.stale = false;
        self.blacklist.asked_at = Some(Instant::now());
        self.fly_blacklist();
    }

    /// The list's switch and counts, for the Settings row and the window:
    /// `{"enabled","artists","albums","genres"}`.
    pub fn blacklist_summary_json(&mut self) -> String {
        let (enabled, (artists, albums, genres)) = match self.blacklist_photo() {
            Some(list) => (list.enabled(), list.counts()),
            None => (true, (0, 0, 0)),
        };
        serde_json::json!({
            "enabled": enabled,
            "artists": artists,
            "albums": albums,
            "genres": genres,
        })
        .to_string()
    }

    /// Turns the whole list on or off. Off, nothing is hidden and the list
    /// stays as it is.
    pub fn blacklist_set_enabled(&mut self, on: bool) -> bool {
        let failed = chilpa_i18n::t("Failed to toggle blacklist");
        if self
            .change_blacklist(Change::Enable(on), failed.clone())
            .is_none()
        {
            self.now.error = failed;
            return false;
        }
        self.now.error = if on {
            chilpa_i18n::t("Blacklist enabled")
        } else {
            chilpa_i18n::t("Blacklist disabled")
        };
        true
    }

    /// Whether the list holds this artist, switched on or not.
    pub fn blacklist_artist_blocked(&mut self, name: &str) -> bool {
        let key = name_key(name);
        !key.is_empty()
            && self
                .blacklist_photo()
                .is_some_and(|list| list.lists(BlacklistKind::Artist, &key))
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
        let failed = chilpa_i18n::t("Failed to update artist visibility");
        let Some(list) = self.blacklist_photo() else {
            self.now.error = failed;
            return None;
        };
        let blocked = list.lists(BlacklistKind::Artist, &key);
        let change = if blocked {
            Change::remove(BlacklistKind::Artist, &key)
        } else {
            Change::add(BlacklistEntry {
                kind: BlacklistKind::Artist,
                key,
                name: name.to_string(),
                artist: String::new(),
                artwork: String::new(),
                origin: origin.trim().to_string(),
                added_at: crate::now_unix(),
            })
        };
        if self.change_blacklist(change, failed.clone()).is_none() {
            self.now.error = failed;
            return None;
        }
        self.now.error = if blocked {
            chilpa_i18n::t_args("{} is now visible", &[name])
        } else {
            chilpa_i18n::t_args("{} is now hidden", &[name])
        };
        Some(!blocked)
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
        let (enabled, (artist_count, album_count, genre_count)) = match self.blacklist_photo() {
            Some(list) => (list.enabled(), list.counts()),
            None => (true, (0, 0, 0)),
        };
        let (artist_number, album_number, genre_number) = (
            artist_count.to_string(),
            album_count.to_string(),
            genre_count.to_string(),
        );
        let artists = chilpa_i18n::tf(
            "{} artist",
            "{} artists",
            artist_count as i64,
            &[&artist_number],
        );
        let albums = chilpa_i18n::tf(
            "{} album",
            "{} albums",
            album_count as i64,
            &[&album_number],
        );
        let genres = chilpa_i18n::tf(
            "{} genre",
            "{} genres",
            genre_count as i64,
            &[&genre_number],
        );
        let args = [artists.as_str(), albums.as_str(), genres.as_str()];
        row.description = if enabled {
            chilpa_i18n::t_args("{}, {}, {} blocked", &args)
        } else {
            chilpa_i18n::t_args("{}, {}, {} blocked (disabled)", &args)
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
