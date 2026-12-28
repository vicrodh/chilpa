//! A source's music as the library's own: records, playlists and artists
//! on the same grids, record pages, quick views and track lists as the
//! records on disk.
//!
//! The screens name a source's record by a negative id and ask the same
//! facade functions they ask for a local one; those functions come here
//! for a negative id. What the screens need is answered from memory at
//! once, and what is missing or stale is asked of the plugin on one thread
//! of the catalog's own, in order of who is waiting: a listing or record
//! someone opened goes before one read ahead of time. Covers come on a few
//! threads of their own, since they do not go through the plugin.
//!
//! A listing is kept for a few minutes and every page a worker answered is
//! reused for as long as its handles are good, so walking back and forth
//! does not ask again. What was read is written to disk, and the next run
//! draws it before asking.
//!
//! Where a listing is, is an address: `root`, `section:<name>` (a section
//! of the source's layout, every route of it merged), `route:<name>:<n>`
//! (one route of it), `card:<id>` (what a card opens to, as an artist) or
//! `at:<handle>` (a folder of the tree, good while its worker runs). A
//! listing's key is the plugin's id and its address, with a space.

mod fetch;
mod shared_map;
mod revisions;
mod revalidation;
pub(crate) mod native;
mod library_index;
mod genre_anchor;
pub(crate) mod genre_discovery;
pub(crate) mod integrated_index;
pub(crate) mod genres;
mod composers;
mod hidden;
pub(crate) use library_index::SourceRecord;
mod pages;
mod collection_page;
pub(crate) mod collection_window;
mod collection_cleanup;
pub(crate) mod collection_list;
pub(crate) mod store;
pub(crate) mod view;
mod sorting;
mod selection;
mod navigation;
mod technical;
#[cfg(test)]
mod advisories;
mod track_quality;
mod residency;
mod remembered;
pub(crate) use remembered::Remembered;
pub use selection::SelectionHold;
pub(crate) use sorting::KeptChoices;
#[cfg(test)]
pub(crate) use sorting::track_listing;
#[cfg(test)]
mod queue_retention_tests;
#[cfg(test)]
mod retention_tests;

use crate::plugins::Plugins;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};
use store::Store;

/// A listing younger than this when the page last changed is not asked
/// for again.
const SHELF_FRESH: u64 = 300;
/// The least gap between two checks of the listener's own libraries in the
/// sources, which happen when the page changes.
const PERSONAL_REFRESH: Duration = Duration::from_secs(300);
/// A record's tracks younger than this when the page last changed are not
/// read again.
const TRACKS_FRESH: u64 = 6 * 3600;
const BACKGROUND_JOBS: usize = 8;
/// How many of a listing's loose tracks have their covers fetched.
const TRACK_COVERS: usize = 200;
/// How many covers are fetched at once.
const COVER_THREADS: usize = 6;
/// An action waiting for a record's tracks is dropped after this.
const ACTION_PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Job {
    Shelf(String),
    Append(String),
    Tracks(i64),
    /// One track by its queue entry: a list holds it, but no page of its
    /// source was ever read, so the catalog knows nothing of it.
    Track(String),
}

impl Job {
    /// What it reads, for the log: which kind, never whose or which one.
    fn label(&self) -> &'static str {
        match self {
            Job::Append(_) => "page.next",
            Job::Tracks(_) => "tracks",
            Job::Track(_) => "track",
            Job::Shelf(key) => ["home", "discover", "library", "section", "card", "native", "route", "search"].into_iter()
                .find(|kind| key.split([':', '/', '|', '\u{1f}']).any(|part| part == *kind)).unwrap_or("shelf"),
        }
    }
}

pub(crate) type AlbumPaths = HashMap<i64, Vec<String>>;
type AlbumPathsReady = Box<dyn FnOnce(AlbumPaths) + Send>;

/// Something asked of records whose tracks were not read yet.
pub(crate) struct Deferred {
    pub albums: Vec<i64>,
    pub act: String,
    pub shuffled: bool,
    pub origin: Option<crate::queue_origin::QueueOrigin>,
    asked: Instant,
    pub paths_ready: Option<AlbumPathsReady>,
    unresolved: usize,
    /// Dead once whoever asked no longer wants it.
    wanted: Option<Weak<()>>,
}

impl Deferred {
    fn given_up(&self) -> bool { self.wanted.as_ref().is_some_and(|wanted| wanted.strong_count() == 0) }
}

#[derive(Default)]
struct Queue {
    urgent: VecDeque<Job>,
    later: VecDeque<Job>,
    queued: HashSet<Job>,
    covers: VecDeque<String>,
    covers_queued: HashSet<String>,
    /// Failed downloads cool down before another visible row can retry.
    covers_failed: HashMap<String, Instant>,
}

#[derive(Default)]
struct Inner {
    integrated_index: Option<integrated_index::Publication>,
    index_serial: u64,
    index_epoch: u64,
    genres: genres::State,
    composers: composers::State,
    quality_requested: HashMap<i64, Instant>,
    quality_blocked: HashMap<String, Instant>,
    quality_running: usize,
    store: Store,
    published: Store,
    entity_revisions: HashMap<i64, revisions::EntityRevision>,
    entity_revision_clock: i32,
    art_received: HashSet<String>,
    /// Queue entries stay readable even when no source listing owns them.
    protected_tracks: HashSet<String>,
    selections: HashMap<u64, selection::SelectionRoots>,
    collection_ephemeral: collection_cleanup::Candidates,
    collection_epochs: collection_window::Epochs,
    selection_serial: u64,
    navigation: navigation::NavigationRoots,
    residency: residency::State,
    loaded: bool,
    queue: Queue,
    /// Why the last attempt failed, by listing key or by card.
    shelf_errors: HashMap<String, String>,
    card_errors: HashMap<i64, String>,
    card_retry_at: HashMap<i64, Instant>,
    /// When a track asked for by its entry could not be read.
    track_failed_at: HashMap<String, Instant>,
    /// What is being read right now, so it is not queued twice.
    running: HashSet<Job>,
    /// Complete cached personal shelves checked without foreground loading.
    revalidating: HashSet<Job>,
    native_running: HashMap<Job, String>,
    /// Explicit retries waiting for native reads: at most one per running job.
    retry_after_running: HashSet<Job>,
    deferred: Vec<Deferred>,
    /// A source playlist's order before a move its source has not answered
    /// yet, and the order the move left. One per card, dropped when the
    /// answer settles it or the card leaves the catalog.
    reorders: HashMap<i64, (Vec<i64>, Vec<i64>)>,
    /// Each plugin's approved domains, which its covers are fetched within.
    domains: HashMap<String, Vec<String>>,
    dirty: bool,
    /// The queue entry whose cover was last asked for, to ask once.
    cover_asked: String,
    /// Each plugin's load as last seen, for what is taken in from outside.
    epochs: HashMap<String, u64>,
    /// Covers asked for that belong to no card or track (a search result),
    /// by address, with the plugin whose domains they are fetched within.
    images: HashMap<String, String>,
}

pub(crate) struct Catalog {
    inner: Mutex<Inner>,
    index_builder: Mutex<()>,
    #[cfg(test)]
    index_captures: AtomicU64,
    wake: Condvar,
    covers_wake: Condvar,
    plugins: Mutex<Option<Arc<Mutex<Plugins>>>>,
    /// Process plugins, read without the sandbox lock and in parallel.
    natives: Mutex<Option<Arc<crate::natives::Natives>>>,
    /// What the window polls to read again: what is listed, and the covers.
    revisions: chilpa_revisions::Revisions,
    started: Mutex<bool>,
    page_reads: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    last_personal_refresh: Mutex<Instant>,
    /// When the listener last changed page, in Unix seconds. What is read
    /// again is judged old against it, so an open page reads nothing again
    /// while it stays open (ADR-018).
    paged_at: AtomicU64,
    /// The blacklist's photo listings filter with; the facade replaces it
    /// after every change of the list.
    blacklist: std::sync::RwLock<Arc<crate::blacklist::Blacklist>>,
}

impl Inner {
    /// A track as every list shows it. One of a plugin that is off stays
    /// where it is, greyed out, and is passed over when the list plays.
    fn listed(&self, track: store::Track) -> store::Track {
        let mut track = self.composers.track(self.genres.track(self.store.with_album_quality(track), &self.store, now()), now());
        track.playable &= !residency::switched_off(self, &track.plugin);
        track
    }
}

fn now() -> u64 {
    crate::now_unix().max(0) as u64
}

/// Whether a card's tracks can be asked for now: a compatibility source's
/// needs a live handle, a process plugin's only its identity.
fn readable(card: &store::Card, natives: Option<&crate::natives::Natives>) -> bool {
    card.handle.is_some() || natives.is_some_and(|natives| natives.is_native(&card.plugin))
}

/// The plugin and the address of a listing key.
pub(crate) fn split(key: &str) -> (&str, &str) {
    key.split_once(' ').unwrap_or((key, ""))
}

/// The song a track reference names, without the context it was listed in
/// (a playlist occurrence, the record or mix it was opened from). Favorites
/// and ratings belong to the song, so every listing of it agrees.
pub(crate) fn song_of(reference: &str) -> &str {
    reference.split_once('@').map_or(reference, |(song, _)| song)
}

impl Catalog {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner::default()),
            index_builder: Mutex::new(()),
            #[cfg(test)]
            index_captures: AtomicU64::new(0),
            wake: Condvar::new(),
            covers_wake: Condvar::new(),
            plugins: Mutex::new(None),
            natives: Mutex::new(None),
            revisions: Default::default(),
            started: Mutex::new(false),
            page_reads: Mutex::new(HashMap::new()),
            last_personal_refresh: Mutex::new(Instant::now()),
            paged_at: AtomicU64::new(now()),
            blacklist: Default::default(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the catalog thread `attach` starts has read the disk, which
    /// replaces what the store held until then.
    #[cfg(test)]
    pub(crate) fn loaded(&self) -> bool {
        self.lock().loaded
    }

    #[cfg(test)]
    pub(crate) fn seed_playlist_card(&self, plugin: &str, reference: &str, editable: bool, items: &[serde_json::Value]) -> (i64, Vec<i64>) {
        let mut inner = self.lock();
        let ids: Vec<i64> = items.iter().map(|item| inner.store.take_item_track(plugin, item, None, 1).unwrap()).collect();
        let card_id = inner.store.take_item(plugin, &serde_json::json!({
            "kind": "playlist", "ref": reference, "title": "Mix", "editable": editable
        }), 1).unwrap();
        inner.store.cards.get_mut(&card_id).unwrap().tracks = Some(ids.clone());
        (card_id, ids)
    }

    /// The card's track order in the snapshot a save would write now, or
    /// `None` when there is nothing to write.
    #[cfg(test)]
    pub(crate) fn saved_card_tracks(&self, id: i64) -> Option<Vec<i64>> {
        let mut saved = None;
        fetch::persist(self, |snapshot| {
            saved = snapshot.cards.get(&id).and_then(|card| card.tracks.clone());
            Ok(())
        });
        saved
    }

    /// Hands the catalog the plugin host, and starts its threads the first
    /// time: one that reads the disk and then asks plugins, and the cover
    /// fetchers.
    pub fn attach(self: &Arc<Self>, plugins: Option<Arc<Mutex<Plugins>>>, natives: Arc<crate::natives::Natives>) {
        if let Some(host) = &plugins {
            let states = host.lock().unwrap_or_else(|e| e.into_inner()).catalog_states();
            self.set_source_states(states);
        }
        *self.plugins.lock().unwrap_or_else(|e| e.into_inner()) = plugins;
        *self.natives.lock().unwrap_or_else(|e| e.into_inner()) = Some(natives);
        self.wake.notify_all();
        self.prefetch_homes();
        let mut started = self.started.lock().unwrap_or_else(|e| e.into_inner());
        if std::mem::replace(&mut *started, true) {
            return;
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().name("chilpa-catalog".into()).spawn(move || fetch::run(&me));
        for n in 0..COVER_THREADS {
            let me = self.clone();
            let _ = std::thread::Builder::new().name(format!("chilpa-covers-{n}")).spawn(move || fetch::covers(&me));
        }
    }

    /// The process plugins, once the plugins have started.
    pub(crate) fn natives(&self) -> Option<Arc<crate::natives::Natives>> {
        self.natives.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn revisions(&self) -> (i32, i32) {
        self.revisions.read()
    }

    /// Queue edits replace this set; progress ticks never rebuild it.
    pub(crate) fn protect_tracks(&self, paths: HashSet<String>) {
        let mut inner = self.lock();
        if inner.protected_tracks != paths {
            inner.protected_tracks = paths;
            inner.residency.changed();
            self.wake.notify_one();
        }
    }

    pub(crate) fn changed(&self) {
        self.revisions.content();
    }

    /// Says that what the lists show of a source changed, from outside.
    pub(crate) fn touch(&self) {
        self.changed();
    }

    /// The listener changed page: what the new page asks for is judged old
    /// against now, and the libraries opened in this session are checked.
    pub(crate) fn page_changed(&self) {
        self.paged_at.store(now(), Ordering::Relaxed);
        self.refresh_personal_libraries();
    }

    /// Whether something read at `read_at` was older than `fresh` seconds
    /// when the page last changed.
    fn old_at_page_change(&self, read_at: u64, fresh: u64) -> bool {
        self.paged_at.load(Ordering::Relaxed).saturating_sub(read_at) > fresh
    }

    /// Recheck personal library shelves already opened in this session, at
    /// most every five minutes. This also discovers edits made in another
    /// client without a local action.
    fn refresh_personal_libraries(&self) {
        let mut last = self.last_personal_refresh.lock().unwrap_or_else(|e| e.into_inner());
        if last.elapsed() < PERSONAL_REFRESH { return; }
        *last = Instant::now();
        drop(last);
        let Some(natives) = self.natives() else { return; };
        let mut inner = self.lock();
        if !inner.loaded { return; }
        let keys: Vec<String> = inner.store.shelves.keys().filter(|key| {
            let (plugin, section) = split(key);
            natives.is_native(plugin) && matches!(section, "section:albums" | "section:tracks" | "section:playlists")
        }).cloned().collect();
        for key in keys { revalidation::queue(self, &mut inner, key, false); }
    }

    /// Explicit hearts in a library listing, independent of its saved membership.
    pub(crate) fn favorite_identities_of(&self,key:&str)->Vec<String>{
        let inner=self.lock();
        let Some(shelf)=inner.store.shelves.get(key) else{return Vec::new()};
        shelf.tracks.iter().filter_map(|id|inner.store.tracks.get(id))
            .filter(|track|track.metadata["favorite"]==true)
            .filter_map(|track|track.metadata["ref"].as_str())
            .map(|reference|song_of(reference).to_string()).collect()
    }

    /// Whether a listing still waits to be read again.
    pub(crate) fn unread(&self, key: &str) -> bool { self.lock().store.shelves.get(key).is_none_or(|shelf| shelf.read_at == 0) }

    /// What the source calls each track of a listing.
    pub(crate) fn rating_identities_of(&self, key: &str) -> Vec<String> {
        let inner = self.lock();
        let Some(shelf) = inner.store.shelves.get(key) else { return Vec::new() };
        shelf.tracks.iter().filter_map(|id| inner.store.tracks.get(id))
            .filter_map(|track| track.metadata["ref"].as_str().filter(|_| track.metadata["kind"] == "track"))
            .map(|reference| song_of(reference).to_string())
            .collect()
    }

    fn queue(&self, inner: &mut Inner, job: Job, urgent: bool) {
        if urgent { inner.revalidating.remove(&job); }
        if residency::blocked(inner, &job) { return; }
        if matches!(&job, Job::Tracks(id) if inner.card_errors.contains_key(id) && inner.card_retry_at.get(id).is_none_or(|at| at.elapsed() < std::time::Duration::from_secs(30))) || inner.running.contains(&job) {
            return;
        }
        if inner.queue.queued.contains(&job) {
            if urgent {
                // Something read ahead that someone now waits for goes first.
                inner.queue.later.retain(|j| *j != job);
                if !inner.queue.urgent.contains(&job) {
                    inner.queue.urgent.push_front(job);
                }
            }
            return;
        }
        inner.revalidating.remove(&job);
        inner.queue.queued.insert(job.clone());
        if urgent {
            inner.queue.urgent.push_back(job);
        } else {
            // What is read ahead is for what was opened last: the oldest
            // guesses go, so someone who opens something waits behind few.
            inner.queue.later.push_back(job);
            while inner.queue.later.len() > BACKGROUND_JOBS {
                if let Some(old) = inner.queue.later.pop_front() {
                    inner.queue.queued.remove(&old);
                    inner.revalidating.remove(&old);
                }
            }
        }
        self.wake.notify_all();
    }

    fn want_cover(&self, inner: &mut Inner, image: &str) {
        if image.is_empty() || inner.queue.covers_queued.contains(image)
            || inner.queue.covers_failed.get(image).is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        if inner.art_received.contains(image) {
            if crate::pictures::kept(image).is_some() { return; }
            // I retry a received picture when cache maintenance removed its file.
            inner.art_received.remove(image);
        }
        inner.queue.covers_failed.remove(image);
        inner.queue.covers_queued.insert(image.to_string());
        inner.queue.covers.push_back(image.to_string());
        self.covers_wake.notify_one();
    }

    /// I warm homes after either startup dependency becomes ready: plugins
    /// may finish before or after the disk catalog, including a later attach.
    pub(crate) fn prefetch_homes(&self) {
        if let Some(natives) = self.natives() {
            // Warm the page the sidebar will open, Discover with its kept
            // genres, and the plain home Chilpa's Home reads.
            let window = chilpa_core::settings::load().window;
            for plugin in natives.ids().into_iter().filter(|id| natives.has_pages(id)) {
                for key in crate::discover_genres::warm_keys(&plugin, |name| window.get(name).cloned()) {
                    self.prefetch_shelf(&key);
                }
            }
        }
    }

    /// I warm homes behind pages the listener has already opened.
    pub(super) fn prefetch_shelf(&self, key: &str) {
        let mut inner = self.lock();
        self.ask_if_old(&mut inner, key, false);
    }

    /// A listing is asked for when it is missing, came from an earlier run,
    /// or was already old when the page last changed. Rows read in this run
    /// stay drawn while they are checked, and only a change reaches the
    /// window (ADR-018).
    fn ask_if_old(&self, inner: &mut Inner, key: &str, urgent: bool) {
        let shelf = inner.store.shelves.get(key);
        let cached = shelf.is_some_and(|s| s.epoch > 0);
        let old = shelf.is_none_or(|s| s.epoch == 0 || self.old_at_page_change(s.read_at, SHELF_FRESH));
        if !old || !inner.loaded || inner.shelf_errors.contains_key(key) { return; }
        if cached { revalidation::queue(self, inner, key.to_string(), urgent); }
        else { self.queue(inner, Job::Shelf(key.to_string()), urgent); }
    }

    /// A listing as it is known now, asking for it when it is missing or stale.
    pub fn shelf(&self, key: &str) -> Option<store::Shelf> {
        if key.trim().is_empty() { return None; }
        if split(key).1.starts_with("_collection-action:") { return self.stored_shelf(key); }
        let mut inner = self.lock();
        let shelf = inner.store.shelves.get(key).cloned();
        // What an earlier run read is drawn at once and asked for again once.
        self.ask_if_old(&mut inner, key, true);
        if let Some(shelf) = &shelf {
            let images: Vec<String> = shelf.cards.iter().filter_map(|id| inner.store.cards.get(id))
                .filter(|c| c.art.is_empty() || !std::path::Path::new(&c.art).is_file()).map(|c| c.image.clone())
                .chain(shelf.tracks.iter().take(TRACK_COVERS).filter_map(|id| inner.store.tracks.get(id)).map(|t| t.image.clone()))
                .collect();
            for image in images {
                self.want_cover(&mut inner, &image);
            }

        }
        shelf
    }

    /// I read a shelf's rows and completion state from one catalog revision.
    fn shelf_snapshot(&self, key: &str, membership: &str) -> (Vec<store::Card>, usize, bool, String) {
        self.shelf(key);
        let blacklist = self.blacklist();
        let inner = self.lock();
        let shelf = inner.store.shelves.get(key);
        let cards = shelf.into_iter().flat_map(|s| &s.cards)
            .filter(|id| membership.is_empty() || shelf.is_some_and(|s| s.membership.get(*id).is_some_and(|m| m.split(',').any(|m| m == membership))))
            .filter_map(|id| inner.store.cards.get(id)).cloned()
            .map(|card| { let mut card = inner.genres.card(card, now()); card.art = inner.store.shown_art(&card); card })
            .filter(|card| !blacklist.hides_card(card)).collect();
        // A record or a playlist opened by itself counts every track it shows.
        let tracks = shelf.map_or(0, |s| if !blacklist.active() || hidden::opened_record(&inner.store, key) { s.tracks.len() } else {
            s.tracks.iter().filter_map(|id| inner.store.tracks.get(id))
                .filter(|track| !blacklist.hides_source_track(track, inner.store.cards.get(&track.album_id))).count()
        });
        let loading = revalidation::loading(&inner, key);
        let error = inner.shelf_errors.get(key).cloned().unwrap_or_default();
        (cards, tracks, loading, error)
    }

    /// How many of the records and tracks these listings hold pass `keep`,
    /// read in place; a listing missing or stale is asked for, as `shelf` does.
    pub(crate) fn count_kept(&self, keys: &[String], keep: impl Fn(&serde_json::Value) -> bool) -> usize {
        let mut inner = self.lock();
        let mut count = 0;
        for key in keys {
            let shelf = inner.store.shelves.get(key);
            count += shelf.map_or(0, |shelf| {
                shelf.cards.iter().filter_map(|id| inner.store.cards.get(id)).filter(|c| keep(&c.metadata)).count()
                    + shelf.tracks.iter().filter_map(|id| inner.store.tracks.get(id)).filter(|t| keep(&t.metadata)).count()
            });
            self.ask_if_old(&mut inner, key, true);
        }
        count
    }

    /// Asks again for a listing that failed, or that the listener wants
    /// fresh.
    pub fn expire_personal_pages(&self, plugin: &str) {
        let mut inner = self.lock();
        inner.collection_epochs.invalidate(plugin, true);
        for (_, shelf) in inner.store.shelves.iter_mut_where(|key, shelf| key.starts_with(&format!("{plugin} native:")) && shelf.document["personal"] == true) { shelf.read_at = 1; }
        inner.dirty = true;
        self.changed();
    }

    pub fn expire_native_pages(&self, plugin: &str) {
        let mut inner = self.lock();
        inner.collection_epochs.invalidate(plugin, false);
        for (_, shelf) in inner.store.shelves.iter_mut_where(|key, _| key.starts_with(&format!("{plugin} native:"))) { shelf.read_at = 0; }
        inner.dirty = true;
        self.changed();
    }

    /// A heart given or taken on a source's record, artist or list: its
    /// cards and the header of its own page say so at once, and no page is
    /// read again for it (the page around the card stays as it is).
    pub fn mark_native_favorite(&self, plugin: &str, reference: &str, on: bool) {
        let mut inner = self.lock();
        inner.collection_epochs.invalidate(plugin, false);
        for card in inner.store.cards.values_mut_where(|c| c.plugin == plugin && c.identity == reference && !c.metadata.is_array()) {
            card.metadata["favorite"] = serde_json::json!(on);
        }
        let pages = format!("{plugin} native:");
        for (_, shelf) in inner.store.shelves.iter_mut_where(|key, _| key.starts_with(&pages)) {
            if shelf.document["header"]["ref"] == reference { shelf.document["header"]["favorite"] = serde_json::json!(on); }
            if collection_page::collection(&shelf.document) {
                for item in shelf.document["items"].as_array_mut().into_iter().flatten().filter(|item| item["ref"] == reference) {
                    item["favorite"] = serde_json::json!(on);
                }
                // The next visible read reconciles membership without forcing a remote refresh.
                shelf.read_at = 1;
            }
        }
        inner.dirty = true;
        self.changed();
    }

    pub fn invalidate_native_cards(&self, plugin: &str, references: &[serde_json::Value]) {
        let mut inner = self.lock();
        let mut changed = Vec::new();
        for card in inner.store.cards.values_mut_where(|c| c.plugin == plugin && references.iter().any(|r| r.as_str() == Some(c.identity.as_str()))) {
            card.read_at = 0;
            changed.push(card.id);
        }
        for id in changed {
            inner.card_errors.remove(&id); inner.card_retry_at.remove(&id);
            self.queue(&mut inner, Job::Tracks(id), true);
        }
        inner.dirty = true;
        self.changed();
    }

    /// Forgets why the tracks of these could not be read, for whoever wants
    /// them now. It asks for nothing.
    pub(crate) fn forget_failures(&self, ids: &[i64]) {
        let mut inner = self.lock();
        for id in ids {
            if inner.store.cards.get(id).is_some_and(|card| card.tracks.is_none()) {
                inner.card_errors.remove(id); inner.card_retry_at.remove(id);
            }
        }
    }

    /// Reorders a source playlist's cached tracks before a 0-based slot in the
    /// list as it stood before the move, and keeps the order it replaced for
    /// `settle_card_reorder`. Returns false when nothing moves.
    pub(crate) fn reorder_card_tracks(&self, id: i64, rows: &[usize], before: usize) -> bool {
        let mut inner = self.lock();
        let Some(card) = inner.store.cards.get_mut(&id) else { return false };
        let Some(tracks) = card.tracks.as_mut() else { return false };
        let count = tracks.len();
        if rows.is_empty() || before > count || rows.iter().any(|&row| row >= count) {
            return false;
        }
        let mut picked = rows.to_vec();
        picked.sort_unstable();
        picked.dedup();
        let selected: HashSet<usize> = picked.iter().copied().collect();
        let moved: Vec<i64> = picked.iter().map(|&row| tracks[row]).collect();
        let mut kept: Vec<i64> = tracks.iter().enumerate().filter(|(row, _)| !selected.contains(row)).map(|(_, &track)| track).collect();
        let removed_before = picked.iter().filter(|&&row| row < before).count();
        let insert_at = before.saturating_sub(removed_before).min(kept.len());
        kept.splice(insert_at..insert_at, moved);
        if *tracks == kept {
            return false;
        }
        let replaced = std::mem::replace(tracks, kept.clone());
        let Inner { reorders, store, .. } = &mut *inner;
        reorders.retain(|card, _| store.cards.contains_key(card));
        reorders.insert(id, (replaced, kept));
        inner.dirty = true;
        drop(inner);
        self.changed();
        true
    }

    /// Settles the move waiting on the card `reference` of `plugin`. Unless
    /// the source confirmed it, the order it replaced comes back, provided no
    /// read of the list has replaced the order the move left.
    pub(crate) fn settle_card_reorder(&self, plugin: &str, reference: &str, confirmed: bool) {
        let mut inner = self.lock();
        let Inner { reorders, store, .. } = &mut *inner;
        let Some(id) = reorders.keys().copied().find(|id| store.cards.get(id).is_some_and(|card| card.plugin == plugin && card.identity == reference)) else { return };
        let Some((before, after)) = reorders.remove(&id).filter(|_| !confirmed) else { return };
        if store.cards.get(&id).and_then(|card| card.tracks.as_ref()) != Some(&after) { return; }
        if let Some(card) = store.cards.get_mut(&id) { card.tracks = Some(before); }
        inner.dirty = true;
        drop(inner);
        self.changed();
    }

    pub fn retry(&self, key: &str) {
        let mut inner = self.lock();
        inner.shelf_errors.remove(key);
        let cards = inner.store.shelves.get(key).map(|s| s.cards.clone()).unwrap_or_default();
        for id in cards {
            inner.card_errors.remove(&id);
            inner.card_retry_at.remove(&id);
            if let Some(card) = inner.store.cards.get_mut(&id).filter(|c| c.metadata["available"] == false) { card.tracks = None; }
        }
        if let Some(shelf) = inner.store.shelves.get_mut(key) {
            shelf.read_at = 0;
        }
        let job = Job::Shelf(key.to_string());
        if inner.native_running.contains_key(&job) && !residency::blocked(&inner, &job) {
            inner.retry_after_running.insert(job.clone());
        }
        self.queue(&mut inner, job, true);
    }

    pub(crate) fn manual_page(&self, key: &str) {
        {
            let mut inner = self.lock();
            if !inner.store.shelves.contains_key(key) { inner.store.shelves.insert(key.into(), store::Shelf::default()); }
        }
        self.retry(key);
    }

    /// A visible page may continue provider synchronization without a manual refresh.
    pub(crate) fn poll_page(&self, key: &str) {
        let mut inner = self.lock();
        let job = Job::Shelf(key.to_string());
        if inner.running.contains(&job) || inner.native_running.contains_key(&job) { return; }
        if let Some(shelf) = inner.store.shelves.get_mut(key) { shelf.read_at = now().saturating_sub(31).max(1); }
        self.queue(&mut inner, job, true);
    }

    pub fn shelf_title(&self, key: &str) -> Option<String> {
        self.lock().store.shelves.get(key).map(|s| s.title.clone())
    }

    pub fn shelf_error(&self, key: &str) -> Option<String> {
        self.lock().shelf_errors.get(key).cloned()
    }

    /// A listing as it is kept, without asking for it again.
    pub fn stored_shelf(&self, key: &str) -> Option<store::Shelf> {
        self.lock().store.shelves.get(key).cloned()
    }

    /// Whether a listing still holds what an earlier run read of it whole:
    /// this run's reads mark theirs with an epoch.
    pub(crate) fn read_before(&self, key: &str) -> bool {
        self.lock().store.shelves.get(key).is_some_and(|shelf| shelf.epoch == 0 && shelf.read_at > 0)
    }

    pub fn loading(&self, key: &str) -> bool {
        let inner = self.lock();
        revalidation::loading(&inner, key)
            || inner.running.contains(&Job::Append(key.into())) || inner.queue.queued.contains(&Job::Append(key.into()))
    }

    /// The ratings the sources' own lists carry, raw on each source's scale:
    /// (kind, source, identity, value). A playlist row is its song.
    pub(crate) fn source_ratings(&self) -> Vec<(String, String, String, f64)> {
        let inner = self.lock();
        let rated = |metadata: &serde_json::Value| metadata.get("rating").and_then(serde_json::Value::as_f64);
        let cards = inner.store.cards.values().filter(|card| card.kind == store::CardKind::Album)
            .filter_map(|card| Some(("album".to_string(), card.plugin.clone(), card.identity.clone(), rated(&card.metadata)?)));
        let tracks = inner.store.tracks.values().filter(|track| track.metadata["kind"] == "track").filter_map(|track| {
            let reference = track.metadata["ref"].as_str()?;
            let song = song_of(reference);
            Some(("track".to_string(), track.plugin.clone(), song.to_string(), rated(&track.metadata)?))
        });
        cards.chain(tracks).collect()
    }

    /// What a source holds now for one item, after Chilpa wrote it there:
    /// its lists say so until they are read again.
    pub(crate) fn set_source_rating(&self, plugin: &str, kind: &str, identity: &str, value: f64) {
        let mut inner = self.lock();
        let value = serde_json::json!(value);
        let song = |track: &store::Track| track.metadata["ref"].as_str().is_some_and(|r| song_of(r) == identity);
        for card in inner.store.cards.values_mut_where(|card| kind == "album" && card.kind == store::CardKind::Album && card.plugin == plugin && card.identity == identity && card.metadata.is_object()) {
            card.metadata["rating"] = value.clone();
        }
        for track in inner.store.tracks.values_mut_where(|track| kind == "track" && track.plugin == plugin && track.metadata["kind"] == "track" && song(track)) {
            track.metadata["rating"] = value.clone();
        }
        inner.dirty = true;
        drop(inner);
        self.changed();
    }

    /// I map transient display ids to stable identities without requesting the network.
    pub(crate) fn rating_identities(&self) -> Vec<(String, i64, String, String)> {
        let inner = self.lock();
        let cards = inner.store.cards.values().filter_map(|card| {
            let kind = match card.kind { store::CardKind::Album => "album", store::CardKind::Playlist => "playlist", _ => return None };
            Some((kind.into(), card.id, card.plugin.clone(), card.identity.clone()))
        });
        cards.chain(inner.store.tracks.values().map(|track| {
            // A playlist occurrence identifies an editable row; personal stars identify its song.
            let identity = track.metadata["ref"].as_str().filter(|_| track.metadata["kind"] == "track")
                .map(|reference| song_of(reference).to_string())
                .unwrap_or_else(|| track.path.clone());
            ("track".into(), track.id, track.plugin.clone(), identity)
        })).collect()
    }

    /// A card as every accessor hands it out: with its filled genres and the
    /// cover on disk, its own or, for a record known only through its tracks,
    /// theirs; with `ask`, the cover is fetched when it is not there yet. No
    /// card leaves the catalog with its stored `art` as it is: a path whose
    /// file is gone, or none, drew an empty card (Home, 2026-10-20).
    fn shown(&self, inner: &mut Inner, card: store::Card, ask: bool) -> store::Card {
        let mut card = inner.genres.card(card, now());
        card.art = inner.store.shown_art(&card);
        if card.art.is_empty() {
            let image = inner.store.card_image(&card);
            match crate::pictures::kept(image) {
                Some(kept) => card.art = kept,
                None if ask => {
                    let image = image.to_owned();
                    self.want_cover(inner, &image);
                }
                None => {}
            }
        }
        card
    }

    /// A card by what its source calls it, as `card` gives it: with the cover
    /// on disk, asked for when it is not there yet.
    pub(crate) fn card_by_identity(&self, plugin: &str, reference: &str) -> Option<store::Card> {
        let id = self.lock().store.cards.values().find(|card| card.plugin == plugin && card.identity == reference)?.id;
        self.card(id)
    }

    pub fn card(&self, id: i64) -> Option<store::Card> {
        let mut inner = self.lock();
        let card = inner.store.cards.get(&id).cloned()?;
        let card = self.shown(&mut inner, card, true);
        drop(inner);
        if card.kind == store::CardKind::Label && card.image.is_empty() && self.natives().is_some_and(|natives| natives.has_pages(&card.plugin)) {
            self.shelf(&format!("{} native:{}", card.plugin, card.identity));
        }
        Some(card)
    }

    /// A record's tracks as rows, asking for them when they were never
    /// read or are old. `None` while they are not known.
    pub fn tracks(&self, id: i64) -> Option<Vec<store::Track>> {
        let mut inner = self.lock();
        let card = inner.store.cards.get(&id)?.clone();
        let old = card.tracks.is_none() || self.old_at_page_change(card.read_at, TRACKS_FRESH);
        if old && readable(&card, self.natives().as_deref()) {
            self.queue(&mut inner, Job::Tracks(id), true);
        }
        let ids = card.tracks?;
        Some(ids.iter().filter_map(|t| inner.store.tracks.get(t).cloned()).map(|track| inner.listed(track)).collect())
    }

    pub fn card_error(&self, id: i64) -> Option<String> {
        self.lock().card_errors.get(&id).cloned()
    }

    pub fn track_by_path(&self, path: &str) -> Option<(store::Track, String)> {
        let inner = self.lock();
        let track = inner.listed(inner.store.track_by_path(path)?.clone());
        let art = inner.store.art_of(&track);
        Some((track, art))
    }

    pub fn tracks_by_ids(&self, ids: &[i64]) -> Vec<(store::Track, String)> {
        let inner = self.lock();
        ids.iter().filter_map(|id| inner.store.tracks.get(id)).map(|t| (inner.listed(t.clone()), inner.store.art_of(t))).collect()
    }

    pub fn art_of_card(&self, id: i64) -> String { self.card_art(id, false) }

    pub(super) fn visible_art_of_card(&self, id: i64) -> String { self.card_art(id, true) }

    fn card_art(&self, id: i64, visible: bool) -> String {
        let mut inner = self.lock();
        let Some(card) = inner.store.cards.get(&id) else { return String::new() };
        let art = inner.store.shown_art(card);
        if !art.is_empty() { return art; }
        let image = inner.store.card_image(card);
        if let Some(kept) = crate::pictures::kept(image) { return kept; }
        let image = image.to_owned();
        self.want_cover(&mut inner, &image);
        if visible {
            // A visible card goes ahead of shelf read-ahead. Running requests
            // are absent from the deque and keep their existing deduplication.
            if let Some(at) = inner.queue.covers.iter().position(|queued| queued == &image) {
                if at > 0 {
                    let queued = inner.queue.covers.remove(at).unwrap();
                    inner.queue.covers.push_front(queued);
                }
            }
        }
        String::new()
    }

    /// A cover already on disk. Read-only discovery must not queue image or
    /// metadata work while it groups the saved library's tags.
    pub(crate) fn cached_art(&self, id: i64) -> String {
        let inner = self.lock();
        inner.store.cards.get(&id).map(|card| inner.store.shown_art(card)).unwrap_or_default()
    }

    /// Takes in a record or a track a search found, which no listing showed:
    /// the search's handle is good for the worker's current load.
    pub fn adopt(&self, plugin: &str, epoch: Option<u64>, found: &crate::source_search::RemoteFound) -> i64 {
        if let Some(item) = &found.item {
            let mut inner = self.lock();
            let id = if found.collection { inner.store.take_item(plugin, item, now()) } else { inner.store.take_item_track(plugin, item, None, now()) }.unwrap_or_default();
            inner.dirty = true;
            drop(inner);
            self.changed();
            return id;
        }
        use chilpa_plugin::messages::{Entry, EntryKind};
        let entry = Entry { id: found.id.clone(), title: found.title.clone(), subtitle: found.detail.clone(),
            image_url: Some(found.art.clone()).filter(|a| !a.is_empty()), duration_ms: found.duration_ms,
            kind: if found.collection { EntryKind::Folder } else { EntryKind::Item }, playable: true, ..Entry::default() };
        let mut document = chilpa_plugin::presentation::SourceDocument::default();
        let entity = match found.entity.as_str() { "artist" => chilpa_plugin::presentation::Entity::Artist, "playlist" => chilpa_plugin::presentation::Entity::Playlist, _ => if found.collection { chilpa_plugin::presentation::Entity::Album } else { chilpa_plugin::presentation::Entity::Track } };
        document.presentation.insert(found.id.clone(), chilpa_plugin::presentation::Presentation { entity, ..Default::default() });
        document.listing.entries.push(entry);
        let mut inner = self.lock();
        let epoch = epoch.unwrap_or_else(|| inner.epochs.get(plugin).copied().unwrap_or_default());
        let read = inner.store.take(plugin, epoch, &document, now());
        let image = found.art.clone();
        self.want_cover(&mut inner, &image);
        inner.dirty = true;
        drop(inner);
        self.changed();
        read.cards.first().or(read.tracks.first()).copied().unwrap_or_default()
    }

    /// Copies just queue paths from the catalog, without revalidating metadata.
    pub(crate) fn playable_track_paths(&self, ids: &[i64]) -> HashMap<i64, String> {
        let inner = self.lock();
        ids.iter().filter_map(|id| inner.store.tracks.get(id))
            .filter(|track| track.playable && !residency::source_inactive(&inner, &track.plugin))
            .map(|track| (track.id, track.path.clone())).collect()
    }

    pub(crate) fn playable_album_paths(&self, ids: &[i64]) -> AlbumPaths {
        let inner = self.lock();
        ids.iter().filter_map(|id| {
            let card = inner.store.cards.get(id)?;
            if residency::source_inactive(&inner, &card.plugin) { return None; }
            let paths = card.tracks.as_ref()?.iter().filter_map(|track| inner.store.tracks.get(track))
                .filter(|track| track.playable).map(|track| track.path.clone()).collect();
            Some((*id, paths))
        }).collect()
    }

    /// The bulk action waits while a card can still supply tracks.
    fn album_unresolved(inner: &Inner, id: i64) -> bool {
        if inner.card_errors.contains_key(&id) { return false; }
        match inner.store.cards.get(&id) {
            Some(card) => card.tracks.is_none() && !residency::source_inactive(inner, &card.plugin),
            None => inner.store.cold_sources.values().any(|source| source.cards.contains_key(&id)),
        }
    }

    /// Waits for records' tracks, then does what was asked with them.
    pub fn defer(&self, albums: Vec<i64>, act: &str, shuffled: bool, origin: Option<crate::queue_origin::QueueOrigin>) {
        self.defer_action(Deferred { albums, act: act.into(), shuffled, origin, asked: Instant::now(), paths_ready: None, unresolved: 0, wanted: None });
    }

    pub(crate) fn with_album_paths(&self, albums: Vec<i64>, ready: AlbumPathsReady) { self.with_album_paths_while(None, albums, ready); }

    /// The same, for as long as somebody holds what `wanted` points to. After
    /// that no more is asked for, and `ready` is dropped without a call.
    pub(crate) fn with_album_paths_while(&self, wanted: Option<Weak<()>>, albums: Vec<i64>, ready: AlbumPathsReady) {
        let pending = {
            let inner = self.lock();
            albums.iter().any(|id| Self::album_unresolved(&inner, *id))
        };
        if pending {
            self.defer_action(Deferred {
                unresolved: albums.len(), albums, act: String::new(), shuffled: false,
                origin: None, asked: Instant::now(), paths_ready: Some(ready), wanted,
            });
        } else {
            ready(self.playable_album_paths(&albums));
        }
    }

    fn defer_action(&self, deferred: Deferred) {
        let mut inner = self.lock();
        for id in &deferred.albums {
            let missing = inner.store.cards.get(id).is_some_and(|card| card.tracks.is_none());
            if missing || inner.store.cold_sources.values().any(|source| source.cards.contains_key(id)) {
                inner.card_errors.remove(id);
            }
            if missing && deferred.paths_ready.is_none() { self.queue(&mut inner, Job::Tracks(*id), true); }
        }
        if deferred.paths_ready.is_some() { self.request_album_tracks(&mut inner, &deferred.albums); }
        // An action asked for twice is done once. Who asked for the tracks
        // while they are wanted is answered each time, whoever else asked for
        // the same.
        inner.deferred.retain(|d| d.wanted.is_some() || deferred.wanted.is_some() || d.act != deferred.act || d.albums != deferred.albums);
        inner.deferred.push(deferred);
        inner.residency.changed();
        self.wake.notify_one();
    }

    fn request_album_tracks(&self, inner: &mut Inner, albums: &[i64]) {
        // One window of 16 missing albums per bulk action, owned by the
        // catalog until it resolves or the action's inactivity timeout elapses.
        let missing: Vec<_> = albums.iter().copied()
            .filter(|id| inner.store.cards.contains_key(id) && Self::album_unresolved(inner, *id))
            .take(16).collect();
        for id in missing { self.queue(inner, Job::Tracks(id), true); }
    }

    /// The deferred actions whose records are all read now. Those that
    /// waited too long, or whose records failed, are dropped.
    pub fn ready(self: &Arc<Self>) -> (Vec<Deferred>, Option<SelectionHold>) {
        // Dropped after the lock: one that is dropped may say so elsewhere.
        let mut unwanted = Vec::new();
        let mut inner = self.lock();
        let deferred = std::mem::take(&mut inner.deferred);
        let mut ready = Vec::new();
        for mut d in deferred {
            if d.given_up() { unwanted.push(d); continue; }
            if d.paths_ready.is_some() {
                let unresolved = d.albums.iter().filter(|id| Self::album_unresolved(&inner, **id)).count();
                if unresolved < d.unresolved {
                    d.unresolved = unresolved;
                    d.asked = Instant::now();
                }
                if unresolved == 0 || d.asked.elapsed() >= ACTION_PATIENCE {
                    ready.push(d);
                } else {
                    self.request_album_tracks(&mut inner, &d.albums);
                    inner.deferred.push(d);
                }
                continue;
            }
            let read = d.albums.iter().all(|id| *id >= 0 || inner.store.cards.get(id).is_some_and(|c| c.tracks.is_some()));
            let failed = d.albums.iter().any(|id| inner.card_errors.contains_key(id)
                || (*id < 0 && !inner.store.cards.contains_key(id) && !inner.store.cold_sources.values().any(|source| source.cards.contains_key(id))));
            if read {
                ready.push(d);
            } else if !failed && d.asked.elapsed() < ACTION_PATIENCE {
                inner.deferred.push(d);
            }
        }
        let hold = if ready.is_empty() { None } else {
            let cards: Vec<_> = ready.iter().flat_map(|action| action.albums.iter())
                .filter_map(|id| inner.store.cards.get(id)).map(|card| (card.plugin.clone(), card.identity.clone())).collect();
            Some(self.hold_locked(&mut inner, cards, []))
        };
        (ready, hold)
    }

    pub fn actions_pending(&self) -> bool { self.lock().deferred.iter().any(|d| !d.given_up()) }

    /// The track ids of a listing, for its track list.
    pub fn shelf_tracks(&self, key: &str) -> Vec<(store::Track, String)> {
        let ids = self.lock().store.shelves.get(key).map(|s| s.tracks.clone()).unwrap_or_default();
        let tracks = self.tracks_by_ids(&ids);
        let blacklist = self.blacklist();
        if !blacklist.active() { return tracks; }
        let inner = self.lock();
        // A record or a playlist opened by itself shows every track; playing
        // it skips the blocked ones (`Chilpa::playable`).
        if hidden::opened_record(&inner.store, key) { return tracks; }
        tracks.into_iter().filter(|(track, _)| !blacklist.hides_source_track(track, inner.store.cards.get(&track.album_id))).collect()
    }

    pub(crate) fn saved_playlist_summaries(&self) -> Vec<store::PlaylistSummary> {
        let inner = self.lock();
        let live = inner.store.playlist_summaries();
        let mut rows = Vec::new();
        for archived in inner.store.cold_sources.values().flat_map(|source| &source.playlists) {
            if rows.iter().any(|row: &store::PlaylistSummary| row.plugin == archived.plugin && row.identity == archived.identity) { continue; }
            rows.push(live.iter().find(|row| row.plugin == archived.plugin && row.identity == archived.identity).unwrap_or(archived).clone());
        }
        for row in live {
            if !rows.iter().any(|previous| previous.plugin == row.plugin && previous.identity == row.identity) { rows.push(row); }
        }
        rows
    }

    pub(crate) fn record_playlist_play(&self, id: i64) {
        let mut inner = self.lock();
        if let Some(card) = inner.store.cards.get_mut(&id).filter(|card| card.kind == store::CardKind::Playlist) {
            card.last_played_at = Some(crate::now_unix());
            card.seen_at = now();
            inner.dirty = true;
            drop(inner);
            self.changed();
        }
    }

    pub(crate) fn played_playlist_cards(&self) -> Vec<store::Card> {
        let ids: Vec<_> = self.lock().store.cards.values()
            .filter(|card| card.kind == store::CardKind::Playlist && card.last_played_at.is_some())
            .map(|card| card.id).collect();
        ids.into_iter().filter_map(|id| self.card(id)).collect()
    }

    pub fn cards(&self, ids: &[i64]) -> Vec<store::Card> {
        let mut inner = self.lock();
        let found: Vec<_> = ids.iter().filter_map(|id| inner.store.cards.get(id).cloned()).collect();
        found.into_iter().map(|card| self.shown(&mut inner, card, false)).collect()
    }

    /// Shows these covers the listener chose over the fetched ones, by
    /// plugin and identity.
    pub(crate) fn choose_art(&self, chosen: HashMap<(String, String), String>) {
        self.lock().store.chosen = chosen;
        self.revisions.art();
    }

    /// The plugin and identity of a record, which a chosen cover is kept by.
    pub(crate) fn identity_of(&self, id: i64) -> Option<(String, String)> {
        self.lock().store.cards.get(&id).map(|c| (c.plugin.clone(), c.identity.clone()))
    }

    /// The cover chosen for a record of a plugin, if one was.
    pub(crate) fn chosen_art(&self, id: i64) -> Option<String> {
        let inner = self.lock();
        let card = inner.store.cards.get(&id)?;
        inner.store.chosen.get(&(card.plugin.clone(), card.identity.clone())).cloned()
    }

    /// Identity lookup does not adopt cards or decode an integrated index.
    pub(crate) fn chosen_art_reference(&self, plugin: &str, reference: &str) -> Option<String> {
        self.lock().store.chosen.get(&(plugin.to_string(), reference.to_string())).cloned()
    }

    /// The address a record's cover came from, for opening it in a browser.
    pub(crate) fn image_of(&self, id: i64) -> String {
        self.lock().store.cards.get(&id).map(|c| c.image.clone()).filter(|i| i.starts_with("http")).unwrap_or_default()
    }

    pub fn forget_plugin(&self, plugin: &str) {
        let mut inner = self.lock();
        let retired = inner.retire_integrated_index();
        inner.collection_epochs.invalidate(plugin, false);
        inner.residency.forget(plugin);
        inner.store.forget_plugin(plugin);
        let cards: HashSet<_> = inner.store.cards.keys().copied().collect();
        let belongs = |job: &Job| match job {
            Job::Shelf(key) | Job::Append(key) => key.starts_with(&format!("{plugin} ")),
            Job::Tracks(id) => !cards.contains(id),
            Job::Track(path) => crate::source_opener::of_plugin(path).is_some_and(|(p, _)| p == plugin),
        };
        inner.queue.urgent.retain(|job| !belongs(job));
        inner.queue.later.retain(|job| !belongs(job));
        inner.queue.queued.retain(|job| !belongs(job));
        inner.revalidating.retain(|job| !belongs(job));
        inner.retry_after_running.retain(|job| !belongs(job));
        inner.deferred.retain(|d| d.albums.iter().all(|id| cards.contains(id)));
        inner.domains.remove(plugin);
        inner.epochs.remove(plugin);
        inner.dirty = true;
        drop(inner);
        drop(retired);
        self.wake.notify_one();
        self.changed();
    }
    /// Forgets the handles a plugin gave out, as when its worker restarts.
    /// What was read stays; it is only asked again.
    pub fn forget_handles(&self, plugin: &str) {
        let mut inner = self.lock();
        for card in inner.store.cards.values_mut_where(|c| c.plugin == plugin) {
            card.handle = None;
        }
        let prefix = format!("{plugin} ");
        for (_, shelf) in inner.store.shelves.iter_mut_where(|key, _| key.starts_with(&prefix)) {
            shelf.folders.clear();
            shelf.read_at = 0;
        }
        inner.shelf_errors.retain(|k, _| !k.starts_with(&prefix));
        drop(inner);
        self.changed();
    }

    pub fn drawn(&self, plugin: &str) -> bool {
        self.lock().store.drawn.get(plugin).copied().unwrap_or(false)
    }

    pub fn remember_drawn(&self, plugin: &str, drawn: bool) {
        let mut inner = self.lock();
        if inner.loaded && inner.store.drawn.insert(plugin.to_string(), drawn) != Some(drawn) {
            inner.dirty = true;
        }
    }

    /// Read technical metadata for a displayed row without opening audio.
    pub fn want_quality(self: &Arc<Self>, id: i64) {
        let Some(natives) = self.natives() else { return };
        let mut inner = self.lock();
        let Some(track) = inner.store.tracks.get(&id) else { return };
        if track.format.as_ref().is_some_and(|f| f.rate.is_some() && (f.bits.is_some() || matches!(f.codec.as_str(),"aac"|"mp3"|"m4a"))) { return; }
        let (plugin, reference) = (track.plugin.clone(), track.metadata["ref"].as_str().unwrap_or_default().to_string());
        if reference.is_empty() || !natives.has_track_quality(&plugin) || !natives.is_native(&plugin) || inner.quality_running >= 2 { return; }
        if inner.quality_blocked.get(&plugin).is_some_and(|at| at.elapsed().as_secs()<60) || inner.quality_requested.get(&id).is_some_and(|at| at.elapsed().as_secs()<300) { return; }
        inner.quality_requested.retain(|_,at| at.elapsed().as_secs()<300);
        inner.quality_requested.insert(id,Instant::now()); inner.quality_running += 1;
        drop(inner);
        let catalog = self.clone();
        std::thread::spawn(move || {
            let result = natives.call(&plugin,"track.quality",serde_json::json!({"ref":reference}),std::time::Duration::from_secs(20));
            let mut inner = catalog.lock(); inner.quality_running = inner.quality_running.saturating_sub(1);
            if natives.is_native(&plugin) {
                match result {
                    Ok(answer) => if let Some(format) = native::format(&answer) {
                        if let Some(track) = inner.store.tracks.get_mut(&id) { track.format = Some(format); inner.dirty = true; }
                    },
                    Err(_) => { inner.quality_blocked.insert(plugin,Instant::now()); }
                }
            }
            drop(inner); catalog.changed();
        });
    }

    /// Keep the format actually decoded instead of a generic catalog label.
    /// Plain PCM is how the source sent it: the codec it declared stays
    /// (`Quality::source_codec`), and the bits and the rate are measured.
    pub fn measured(&self, path: &str, codec: Option<&str>, bits: Option<u8>, rate: u32) {
        let mut inner = self.lock();
        let Some(track) = inner.store.track_by_path(path) else { return };
        let id = track.id;
        let codec = crate::Quality::source_codec(codec, || inner.store.declared_codec(track)).unwrap_or_default();
        let Some(track) = inner.store.tracks.get_mut(&id) else { return };
        let format = track.format.get_or_insert_with(store::Format::default);
        if format.bits == bits && format.rate == Some(rate) && format.codec == codec {
            return;
        }
        format.codec = codec;
        format.bits = bits;
        format.advertised_hires = false;
        format.rate = Some(rate).filter(|r| *r > 0);
        inner.dirty = true;
        drop(inner);
        self.changed();
    }

    /// What a plugin is called, kept so a restored tab has its name before
    /// the plugins start.
    pub fn name(&self, plugin: &str) -> Option<String> {
        self.lock().store.names.get(plugin).cloned()
    }

    pub fn remember_name(&self, plugin: &str, name: &str) {
        let mut inner = self.lock();
        if inner.loaded && !name.is_empty() && inner.store.names.get(plugin).map(String::as_str) != Some(name) {
            inner.store.names.insert(plugin.to_string(), name.to_string());
            inner.dirty = true;
        }
    }

    /// Fetches a picture a plugin gave outside any listing, as a search
    /// result's, within that plugin's domains.
    pub fn want_image(&self, plugin: &str, image: &str) {
        if image.is_empty() || !(image.starts_with("https://") || image.starts_with("http://")) {
            return;
        }
        let mut inner = self.lock();
        if inner.images.len() < 4096 {
            inner.images.insert(image.to_string(), plugin.to_string());
        }
        self.want_cover(&mut inner, image);
    }

    /// Asks for a source's track a list shows and the catalog does not know
    /// (it came into a list of mine without any page of its source being
    /// read): its title, record and artist arrive with the next change.
    pub fn want_track(&self, path: &str) {
        let Some((plugin, _)) = crate::source_opener::of_plugin(path) else { return };
        let mut inner = self.lock();
        if inner.store.track_by_path(path).is_some() || !self.natives().is_some_and(|n| n.is_native(&plugin)) {
            return;
        }
        if inner.track_failed_at.get(path).is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        self.queue(&mut inner, Job::Track(path.to_string()), true);
    }

    pub(super) fn visible_art_of_track(&self, id: i64) -> String {
        let mut inner = self.lock();
        let Some(track) = inner.store.tracks.get(&id) else { return String::new(); };
        let art = inner.store.art_of(track);
        if art.is_empty() {
            let image = inner.store.cards.get(&track.album_id).map(|card| card.image.as_str())
                .filter(|image| !image.is_empty()).unwrap_or(&track.image).to_owned();
            self.want_cover(&mut inner, &image);
        }
        art
    }

    /// Asks for a track's cover when a list shows it without one: a track
    /// that came by search or radio, or into a list, was never on a shelf
    /// that asked for its record's cover.
    pub fn want_art_of(&self, path: &str) {
        let mut inner = self.lock();
        let Some(track) = inner.store.track_by_path(path).cloned() else { return };
        let image = inner.store.cards.get(&track.album_id).map(|c| c.image.clone()).filter(|i| !i.is_empty()).unwrap_or(track.image);
        self.want_cover(&mut inner, &image);
    }

    /// Asks for the cover of what started playing, once per entry.
    pub fn want_track_cover(&self, path: &str) {
        let mut inner = self.lock();
        if inner.cover_asked == path {
            return;
        }
        inner.cover_asked = path.to_string();
        let Some(track) = inner.store.track_by_path(path).cloned() else { return };
        let image = inner.store.cards.get(&track.album_id).map(|c| c.image.clone()).filter(|i| !i.is_empty()).unwrap_or(track.image);
        self.want_cover(&mut inner, &image);
    }
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    #[test]
    fn a_source_playlist_started_from_its_page_is_recently_played_and_a_record_is_not() {
        let mut api = crate::Chilpa::new();
        let playlist = api.catalog.lock().store.take_item("fixture", &serde_json::json!({"kind":"playlist","ref":"playlist:1","title":"Mix"}), 1).unwrap();
        let record = api.catalog.lock().store.take_item("fixture", &serde_json::json!({"kind":"album","ref":"album:1","title":"Record"}), 1).unwrap();
        api.playlist_started(record);
        assert!(api.catalog.played_playlist_cards().is_empty(), "a record's page is no playlist");
        api.playlist_started(playlist);
        let played = api.catalog.played_playlist_cards();
        assert_eq!(played.len(), 1);
        assert_eq!(played[0].id, playlist);
    }

    #[test]
    fn a_card_found_by_its_identity_shows_its_cover_as_one_found_by_id() {
        let catalog = Catalog::new();
        let dir = tempfile::tempdir().unwrap();
        let cover = dir.path().join("cover.jpg");
        std::fs::write(&cover, b"jpeg").unwrap();
        let id = catalog.lock().store.take_item("fixture", &serde_json::json!({"kind":"album","ref":"album:1","title":"Record"}), 1).unwrap();
        catalog.lock().store.cards.get_mut(&id).unwrap().art = cover.display().to_string();
        let found = catalog.card_by_identity("fixture", "album:1").unwrap();
        assert_eq!(found.art, catalog.card(id).unwrap().art);
        assert_eq!(found.art, cover.display().to_string(), "the cover on disk, not an empty card");
        assert_eq!(catalog.cards(&[id])[0].art, found.art, "every accessor hands the same cover");
        std::fs::remove_file(&cover).unwrap();
        for card in [catalog.card(id).unwrap(), catalog.card_by_identity("fixture", "album:1").unwrap(), catalog.cards(&[id]).remove(0)] {
            assert_eq!(card.art, "", "a stored path whose file is gone is no cover, in no accessor");
        }
    }

    #[test]
    fn an_open_page_reads_nothing_again_until_the_page_changes() {
        let catalog = Catalog::new();
        let (key, job) = ("fixture section:albums", Job::Shelf("fixture section:albums".into()));
        catalog.lock().loaded = true;
        catalog.lock().store.shelves.insert(key.into(), store::Shelf { read_at: 1_000, epoch: 1, ..Default::default() });
        // The page opened a minute after the listing was read, long ago.
        catalog.paged_at.store(1_060, Ordering::Relaxed);
        for _ in 0..3 { catalog.shelf(key); catalog.count_kept(&[key.into()], |_| true); }
        assert!(catalog.lock().queue.queued.is_empty(), "the page that stays open asks for nothing");
        catalog.page_changed();
        catalog.shelf(key);
        assert!(catalog.lock().queue.urgent.contains(&job), "the next page asks first");
        assert!(catalog.lock().revalidating.contains(&job), "and the rows it has stay drawn");
        assert!(!catalog.loading(key));
    }

    #[test]
    fn the_listeners_libraries_are_checked_on_a_page_change_at_most_every_five_minutes() {
        let catalog = Catalog::new();
        let long_ago = Instant::now() - PERSONAL_REFRESH;
        *catalog.last_personal_refresh.lock().unwrap() = long_ago;
        catalog.page_changed();
        let checked = *catalog.last_personal_refresh.lock().unwrap();
        assert!(checked > long_ago, "a page change five minutes later checks them");
        catalog.page_changed();
        assert_eq!(*catalog.last_personal_refresh.lock().unwrap(), checked, "the next page does not");
    }

    #[test]
    fn opening_a_prefetched_home_promotes_one_job_and_keeps_cached_content() {
        let catalog = Catalog::new();
        let key = "fixture native:discover:home";
        catalog.lock().loaded = true;
        catalog.lock().store.shelves.insert(key.into(), store::Shelf {
            title: "Home".into(), read_at: now().saturating_sub(SHELF_FRESH + 1), epoch: 1, ..Default::default()
        });
        catalog.prefetch_shelf(key);
        catalog.prefetch_shelf(key);
        assert_eq!(catalog.lock().queue.later.len(), 1);
        assert_eq!(catalog.shelf(key).unwrap().title, "Home");
        assert!(catalog.lock().queue.later.is_empty());
        assert_eq!(catalog.lock().queue.urgent.len(), 1);
        assert_eq!(catalog.lock().queue.queued.len(), 1);
        let fresh = "fixture native:discover:fresh";
        catalog.lock().store.shelves.insert(fresh.into(), store::Shelf { read_at: now(), epoch: 1, ..Default::default() });
        catalog.prefetch_shelf(fresh);
        assert_eq!(catalog.lock().queue.queued.len(), 1);
    }

    #[test]
    fn a_failed_search_cover_can_retry_without_restarting_the_application() {
        let catalog = Catalog::new();
        let image = "https://images.example.org/cover.jpg";
        catalog.lock().queue.covers_failed.insert(image.into(), Instant::now());
        catalog.want_image("example.source", image);
        assert!(catalog.lock().queue.covers.is_empty());
        catalog.lock().queue.covers_failed.insert(image.into(), Instant::now() - Duration::from_secs(31));
        catalog.want_image("example.source", image);
        assert_eq!(catalog.lock().queue.covers.pop_front().as_deref(), Some(image));
    }
    #[test]
    fn redraws_do_not_repeat_failed_preloads_but_explicit_play_retries() {
        let catalog = Catalog::new();
        let key = "app.example.music root";
        {
            let mut inner = catalog.lock();
            inner.loaded = true;
            inner.store.cards.insert(-1, store::Card { id: -1, handle: Some(store::Handle { epoch: 1, id: "record".into() }), ..Default::default() });
            inner.store.shelves.insert(key.into(), store::Shelf { cards: vec![-1], read_at: now(), epoch: 1, ..Default::default() });
            inner.card_errors.insert(-1, "Not found".into());
        }
        for _ in 0..20 { catalog.shelf(key); catalog.tracks(-1); }
        assert!(catalog.lock().queue.queued.is_empty());
        catalog.defer(vec![-1], "play", false, None);
        assert!(catalog.lock().queue.queued.contains(&Job::Tracks(-1)));
        assert!(catalog.card_error(-1).is_none());
        catalog.lock().card_errors.insert(-1, "Not found".into());
        catalog.retry(key);
        assert!(catalog.card_error(-1).is_none());
    }

    #[test]
    fn queue_activity_ends_on_delivery_failure_or_timeout() {
        let catalog = Catalog::new();
        catalog.lock().store.cards.insert(-1, store::Card { id:-1, ..Default::default() });
        catalog.defer(vec![-1], "queue", false, None);
        assert!(catalog.actions_pending());
        assert!(catalog.ready().0.is_empty());
        assert!(catalog.actions_pending());
        catalog.lock().store.cards.get_mut(&-1).unwrap().tracks = Some(Vec::new());
        assert_eq!(catalog.ready().0.len(), 1);
        assert!(!catalog.actions_pending());
        catalog.lock().store.cards.get_mut(&-1).unwrap().tracks = None;
        catalog.defer(vec![-1], "queue", false, None);
        catalog.lock().card_errors.insert(-1, "Unavailable".into());
        assert!(catalog.ready().0.is_empty());
        assert!(!catalog.actions_pending());
        catalog.defer(vec![-1], "queue", false, None);
        catalog.lock().deferred[0].asked = Instant::now() - ACTION_PATIENCE;
        assert!(catalog.ready().0.is_empty());
        assert!(!catalog.actions_pending());
        catalog.defer(vec![-99], "queue", false, None);
        assert!(catalog.ready().0.is_empty());
        assert!(!catalog.actions_pending(), "a disabled source cannot perpetually defer its missing card");
    }

    /// Two that wait for the same records, and one of them is given up.
    #[test]
    fn what_nobody_wants_any_more_is_not_asked_for() {
        let catalog = Catalog::new();
        for id in 1..=20 { catalog.lock().store.cards.insert(-id, store::Card { id: -id, ..Default::default() }); }
        let queued = || { let inner = catalog.lock(); (1..=20i64).filter(|id| inner.queue.queued.contains(&Job::Tracks(-*id))).count() };
        let (given_up, wanted) = (Arc::new(()), Arc::new(()));
        let waits = |held: &Arc<()>, albums: Vec<i64>| {
            let (said, heard) = std::sync::mpsc::channel();
            catalog.with_album_paths_while(Some(Arc::downgrade(held)), albums, Box::new(move |paths| said.send(paths.len()).unwrap()));
            heard
        };
        let dropped = waits(&given_up, (1..=20).map(|id| -id).collect());
        let answered = waits(&wanted, vec![-1]);
        assert!(catalog.ready().0.is_empty());
        assert_eq!(queued(), 16);
        drop(given_up);
        // The first record comes, which makes room to ask for another.
        catalog.lock().store.cards.get_mut(&-1).unwrap().tracks = Some(Vec::new());
        let (mut ready, _) = catalog.ready();
        assert_eq!((ready.len(), queued()), (1, 16), "only the other goes on, and no more is asked for");
        assert_eq!(dropped.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected), "it is dropped without a call");
        (ready.pop().unwrap().paths_ready.unwrap())(catalog.playable_album_paths(&[-1]));
        assert_eq!(answered.try_recv(), Ok(1));
        assert!(!catalog.actions_pending());
    }

    /// The same records asked for twice are one action done once. A collection
    /// is answered each time, and neither takes the place of the other.
    #[test]
    fn a_bulk_action_pressed_twice_is_done_once() {
        let catalog = Catalog::new();
        catalog.lock().store.cards.insert(-1, store::Card { id: -1, ..Default::default() });
        let wanted = Arc::new(());
        let press = |held: Option<&Arc<()>>| {
            let (said, heard) = std::sync::mpsc::channel();
            catalog.with_album_paths_while(held.map(Arc::downgrade), vec![-1], Box::new(move |_| said.send(()).unwrap()));
            heard
        };
        let presses = [press(None), press(Some(&wanted)), press(Some(&wanted)), press(None)];
        catalog.lock().store.cards.get_mut(&-1).unwrap().tracks = Some(Vec::new());
        for deferred in catalog.ready().0 { (deferred.paths_ready.unwrap())(AlbumPaths::new()); }
        assert_eq!(presses.map(|heard| heard.try_recv().is_ok()), [false, true, true, true]);
    }

    #[test]
    fn what_nobody_wants_any_more_is_not_pending() {
        let catalog = Catalog::new();
        catalog.lock().store.cards.insert(-1, store::Card { id: -1, ..Default::default() });
        let wanted = Arc::new(());
        catalog.with_album_paths_while(Some(Arc::downgrade(&wanted)), vec![-1], Box::new(|_| ()));
        assert!(catalog.ready().0.is_empty() && catalog.actions_pending());
        drop(wanted);
        assert!(!catalog.actions_pending(), "before anything else is read");
    }
}

#[cfg(test)]
mod artwork_tests;
