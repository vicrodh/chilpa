//! I fill only missing source composers, without changing the source's stored metadata.
//! One catalog owns one transient worker and at most 60 queued ISRC/source pairs.
//! The worker exits after each pass, on hide, or on opt-out; an in-flight HTTP read
//! may finish within its six-second timeout. No idle thread or polling I/O remains.
//! I release the cache when every source opts out, once a running pass has
//! written it; each HTTP body is at most 4 MiB, and one ISRC takes at most 16 reads.
//! A write shares the cache snapshot; a concurrent expiry can copy at most one cache.
//! Work credits live only for a pass, capped at 512 works and 2 MiB.
//! At capacity I discard absent ISRCs; the temporary set is bounded by stored tracks.
//! A pass stops and waits 300 s after three consecutive failures of any kind.
//! It writes the cache file once, when it ends or stops (hidden, offline,
//! every source off); closing the app during a pass writes it instead.
//! A malformed answer is kept a day; an ISRC a server error or an unreachable
//! read failed is retried behind the others with growing wait, and kept a day
//! after three failures. Its count of tries and its wait live in the cache
//! file, and the worker reads the file before it builds its queue, so a restart
//! resets neither. A request the guard cancels (hidden window, opt-out,
//! offline) was not asked: it is not cached and counts neither as a failure
//! nor as an answer. A 499 from a server is a failure like any other 4xx.
mod cache;
#[cfg(test)]
mod tests;

use super::{store::{Store, Track}, Catalog};
use cache::Cache;
use chilpa_meta::{musicbrainz, Http, Net, Reply};
use serde_json::{json, Value};
use chilpa_library::classical::Attribution;
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex}, time::Duration};

const PASS: usize = 60;
const RETRY: u64 = 300;
const CONSECUTIVE_FAILURES: usize = 3;
const DEFERRED_TRIES: u8 = 3;
/// The status the guard answers a request it stops with. A proxy or a
/// server may send it too, so the pass reads the guard's own flag instead.
const CANCELLED_STATUS: u16 = 499;

#[derive(Clone)]
pub(super) struct State {
    enabled: HashSet<String>,
    cache: Option<Arc<Cache>>,
    shown: bool,
    running: bool,
    scanned: Option<i32>,
    retry_at: u64,
    expires_at: u64,
    deferred_at: u64,
    /// Where the answers a pass keeps in memory go when it ends or stops.
    unsaved: Option<PathBuf>,
    /// Held while the cache file is written, by a pass or by the app closing.
    writing: Arc<Mutex<()>>,
    pub revision: u64,
}

/// A publication remembers cache identity without keeping its entries alive.
pub(super) struct Hint {
    enabled: HashSet<String>,
    cache: Option<std::sync::Weak<Cache>>,
    revision: u64,
}

impl Hint {
    pub(super) fn matches(&self, state: &State) -> bool {
        self.revision == state.revision && self.enabled == state.enabled && match (&self.cache, &state.cache) {
            (Some(held), Some(current)) => held.ptr_eq(&Arc::downgrade(current)),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            enabled: HashSet::new(),
            cache: None,
            shown: true,
            running: false,
            scanned: None,
            retry_at: 0,
            expires_at: u64::MAX,
            deferred_at: u64::MAX,
            unsaved: None,
            writing: Arc::default(),
            revision: 0,
        }
    }
}

pub(crate) fn own_composers(metadata: &Value) -> Vec<String> {
    let mut names = super::library_index::names(metadata, "composers", "composer");
    if names.is_empty() {
        if let Some(name) = metadata["composer"].as_str().map(str::trim).filter(|s| !s.is_empty()) { names.push(name.to_string()); }
    }
    names
}

impl State {
    #[cfg(test)]
    pub(super) fn fixture(plugin: &str, key: &str, values: Vec<String>, at: u64) -> Self {
        let mut cache = Cache::default();
        cache.insert(key, values, at);
        Self { enabled: [plugin.to_string()].into_iter().collect(), cache: Some(Arc::new(cache)), ..Self::default() }
    }

    pub(super) fn signature(&self, now: u64) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        let mut enabled: Vec<_> = self.enabled.iter().collect();
        enabled.sort_unstable();
        enabled.hash(&mut hash);
        if let Some(cache) = &self.cache { cache.live_signature(now, &mut hash); }
        hash.finish()
    }

    pub(super) fn next_change(&self, now: u64) -> u64 {
        self.cache.as_ref().map_or(u64::MAX, |cache| cache.next_change(now))
    }

    pub(super) fn hint(&self) -> Hint {
        Hint { enabled: self.enabled.clone(), cache: self.cache.as_ref().map(Arc::downgrade), revision: self.revision }
    }

    pub fn of_track(&self, track: &Track, now: u64) -> Vec<String> {
        let own = own_composers(&track.metadata);
        if !own.is_empty() || !self.enabled.contains(&track.plugin) { return own; }
        track.metadata["isrc"].as_str().and_then(|isrc| self.cache.as_ref()?.get(isrc, now)).unwrap_or_default().to_vec()
    }

    pub fn track(&self, mut track: Track, now: u64) -> Track {
        if !self.enabled.contains(&track.plugin) { return track; }
        if own_composers(&track.metadata).is_empty() {
            let composers = self.of_track(&track, now);
            if !composers.is_empty() {
                if !track.metadata.is_object() { track.metadata = json!({}); }
                track.metadata["composer"] = json!(composers.join(", "));
                track.metadata["composers"] = json!(composers);
            }
        }
        track
    }

    /// Up to a pass of ISRCs to ask for, on the window thread: tracks of
    /// albums shared by several composers whose title names none first, then
    /// those whose title names one, tracks of albums without composers, and
    /// the rest; by track within each, and ISRCs a server error failed after
    /// all of them. An album's composers are read once; a title only while
    /// the pass is not full.
    #[cfg(test)]
    fn pending(&self, store: &Store, now: u64) -> Vec<(String, String)> {
        self.pending_with_wake(store, now).0
    }

    fn pending_with_wake(&self, store: &Store, now: u64) -> (Vec<(String, String)>, u64) {
        if !self.shown || self.enabled.is_empty() || self.cache.as_ref().is_some_and(|cache| cache.full()) {
            return (Vec::new(), u64::MAX);
        }
        const SHARED: u8 = 0;
        const DEFERRED: u8 = 4;
        let mut albums: HashMap<i64, Attribution> = HashMap::new();
        let mut ranked: Vec<(u8, i64, &Track, String)> = Vec::new();
        let mut next_deferred = u64::MAX;
        for track in store.tracks.values().filter(|track| self.enabled.contains(&track.plugin)) {
            let Some(key) = track.metadata["isrc"].as_str().and_then(musicbrainz::isrc_key) else { continue };
            if self.cache.as_ref().is_some_and(|cache| cache.get(&key, now).is_some()) || !own_composers(&track.metadata).is_empty() { continue; }
            let retry = self.cache.as_ref().and_then(|cache| cache.retry(&key, now));
            if let Some((_, due)) = retry.filter(|(_, due)| now < *due) {
                next_deferred = next_deferred.min(due);
                continue;
            }
            let deferred = retry.is_some();
            let album = albums.entry(track.album_id).or_insert_with(|| store.cards.get(&track.album_id)
                .map(|card| Attribution::new(&card.title, &super::library_index::names(&card.metadata, "composers", "composer")))
                .unwrap_or_default());
            let rank = if album.is_shared() { SHARED } else if album.is_empty() { 2 } else { 3 };
            // A server error is asked again behind everything else.
            let rank = rank + if deferred { DEFERRED } else { 0 };
            ranked.push((rank, track.id, track, key));
        }
        ranked.sort_unstable_by_key(|(rank, id, _, _)| (*rank, *id));
        let mut chosen = Vec::new();
        let mut seen = HashSet::new();
        let mut take = |plugin: &str, key: &str, chosen: &mut Vec<(String, String)>| {
            if chosen.len() < PASS && seen.insert(key.to_string()) { chosen.push((plugin.to_string(), key.to_string())); }
        };
        // Tracks whose title names a composer of their shared album wait for
        // the end of their group.
        let mut named: Vec<(&str, &str)> = Vec::new();
        let mut group = None;
        for (rank, _, track, key) in &ranked {
            if chosen.len() >= PASS { break; }
            if group != Some(*rank) {
                for (plugin, key) in named.drain(..) { take(plugin, key, &mut chosen); }
                group = Some(*rank);
            }
            if rank % DEFERRED == SHARED && albums[&track.album_id].named(&track.title).is_some() {
                named.push((track.plugin.as_str(), key.as_str()));
                continue;
            }
            take(track.plugin.as_str(), key.as_str(), &mut chosen);
        }
        for (plugin, key) in named.drain(..) { take(plugin, key, &mut chosen); }
        (chosen, next_deferred)
    }

    /// Every source went off: the cache leaves memory; its file stays.
    fn release(&mut self) {
        self.cache = None;
        self.expires_at = u64::MAX;
        self.deferred_at = u64::MAX;
    }
}

impl Catalog {
    pub(crate) fn composer_source(&self, plugin: &str, enabled: bool) {
        let mut inner = self.lock();
        let state = &mut inner.composers;
        let changed = if enabled { state.enabled.insert(plugin.to_string()) } else { state.enabled.remove(plugin) };
        if !changed { return; }
        // A running pass writes what it found first, and lets it go as it ends.
        if state.enabled.is_empty() && !state.running { state.release(); }
        state.scanned = None;
        state.retry_at = 0;
        state.revision = state.revision.wrapping_add(1);
        drop(inner);
        self.changed();
    }

    pub(crate) fn composer_window(&self, shown: bool) {
        let mut inner = self.lock();
        if inner.composers.shown != shown {
            inner.composers.shown = shown;
            inner.composers.scanned = None;
        }
    }

    pub(crate) fn advance_composers(self: &Arc<Self>) {
        let mut inner = self.lock();
        let state = &mut inner.composers;
        let now = super::now();
        if !state.shown || state.enabled.is_empty() || state.running { return; }
        let revision = self.revisions().0;
        if state.scanned == Some(revision) && now < state.expires_at && now < state.deferred_at { return; }
        if now >= state.expires_at {
            if state.cache.as_mut().is_some_and(|cache| Arc::make_mut(cache).expire(now)) {
                state.revision = state.revision.wrapping_add(1);
                self.changed();
            }
            state.expires_at = state.cache.as_ref().map_or(u64::MAX, |cache| cache.expiry());
        }
        if inner.composers.cache.as_ref().is_some_and(|cache| cache.full()) {
            let retained = inner.store.tracks.values().filter_map(|track| track.metadata["isrc"].as_str().and_then(musicbrainz::isrc_key)).collect();
            if let Some(cache) = inner.composers.cache.as_mut() { Arc::make_mut(cache).retain(&retained); }
            inner.composers.expires_at = inner.composers.cache.as_ref().map_or(u64::MAX, |cache| cache.expiry());
        }
        let policy = chilpa_core::network::current();
        if now < inner.composers.retry_at || (inner.composers.cache.is_some() && (policy.offline || !policy.musicbrainz)) { return; }
        let (pending, next_deferred) = inner.composers.pending_with_wake(&inner.store, now);
        inner.composers.deferred_at = next_deferred;
        inner.composers.scanned = Some(self.revisions().0);
        if pending.is_empty() { return; }
        inner.composers.running = true;
        drop(inner);
        let catalog = self.clone();
        if std::thread::Builder::new().name("chilpa-source-composers".into()).spawn(move || {
            let http = crate::metadata::worker::Network::new();
            catalog.composer_worker(pending, &http, &chilpa_dirs::cache().join("source-composers.json"), true);
        }).is_err() {
            let mut inner = self.lock();
            inner.composers.running = false;
            inner.composers.scanned = None;
            inner.composers.retry_at = now + RETRY;
        }
    }

    fn composer_active(&self, plugin: &str) -> bool {
        let inner = self.lock();
        inner.composers.shown && inner.composers.enabled.contains(plugin)
    }

    fn composer_allowed(&self, plugin: &str) -> bool {
        let policy = chilpa_core::network::current();
        self.composer_active(plugin) && !policy.offline && policy.musicbrainz
    }

    /// Hidden, offline, or every source off: a pass asks nothing more.
    fn composer_stopped(&self) -> bool {
        let policy = chilpa_core::network::current();
        let inner = self.lock();
        !inner.composers.shown || inner.composers.enabled.is_empty() || policy.offline || !policy.musicbrainz
    }

    /// A queue the window thread built before the cache file was read knows
    /// neither its answers nor its waits: the worker reads the file first and
    /// builds the queue again from it.
    fn composer_worker(&self, pending: Vec<(String, String)>, http: &dyn Http, path: &Path, paced: bool) {
        let pending = if self.load_composers(path) {
            let mut inner = self.lock();
            let (pending, next_deferred) = inner.composers.pending_with_wake(&inner.store, super::now());
            inner.composers.deferred_at = next_deferred;
            pending
        } else {
            pending
        };
        self.composer_pass(&pending, http, path, paced);
    }

    /// Reads the cache file while the window shows a source that wants it.
    /// Returns whether it was read now.
    fn load_composers(&self, path: &Path) -> bool {
        if self.lock().composers.cache.is_some() { return false; }
        let cache = Cache::read(path, super::now());
        let mut inner = self.lock();
        if !inner.composers.shown || inner.composers.enabled.is_empty() || inner.composers.cache.is_some() { return false; }
        if cache.has_composers() {
            inner.composers.revision = inner.composers.revision.wrapping_add(1);
            self.changed();
        }
        inner.composers.expires_at = cache.expiry();
        inner.composers.cache = Some(Arc::new(cache));
        true
    }

    fn composer_pass(&self, pending: &[(String, String)], http: &dyn Http, path: &Path, paced: bool) {
        if !pending.iter().any(|(plugin, _)| self.composer_active(plugin)) {
            self.end_composer_pass(false);
            return;
        }
        self.load_composers(path);
        let mut works = musicbrainz::WorkCache::default();
        let mut failed = false;
        let mut consecutive_failures = 0usize;
        for (plugin, isrc) in pending.iter().take(PASS) {
            if self.composer_stopped() { break; }
            if !self.composer_allowed(plugin) { continue; }
            if self.lock().composers.cache.as_ref().is_some_and(|cache| cache.get(isrc, super::now()).is_some() || cache.full()) { continue; }
            let guarded = Guarded { catalog: self, plugin, http, cancelled: AtomicBool::new(false) };
            let net = if paced { Net::musicbrainz(&guarded) } else { Net::free(&guarded) };
            let answer = match musicbrainz::composers_by_isrc(&net, isrc, &mut works) {
                Ok(composers) => {
                    if !self.composer_allowed(plugin) { continue; }
                    consecutive_failures = 0;
                    Some(composers)
                }
                // The guard stopped it: not asked, whatever the window says by now.
                Err(_) if guarded.cancelled.load(Ordering::Relaxed) => continue,
                Err(failure) if failure.is_transient() => {
                    if self.composer_allowed(plugin) {
                        failed = true;
                        // A wait or a quota fails the next ISRC too.
                        if matches!(failure, chilpa_meta::Failure::Busy(_) | chilpa_meta::Failure::Quota(_)) { break; }
                        consecutive_failures += 1;
                        let now = super::now();
                        let mut inner = self.lock();
                        let state = &mut inner.composers;
                        if let Some(cache) = state.cache.as_mut() {
                            Arc::make_mut(cache).insert_retry(isrc, now);
                            state.expires_at = cache.expiry();
                            state.unsaved = Some(path.to_path_buf());
                        }
                        drop(inner);
                        // The network fails the next ISRC too; this one waits behind the rest.
                        if matches!(failure, chilpa_meta::Failure::Unreachable(_)) || consecutive_failures >= CONSECUTIVE_FAILURES { break; }
                    }
                    continue;
                }
                // The same answer would come back: kept a day, not asked every pass.
                Err(_) => {
                    if !self.composer_allowed(plugin) { continue; }
                    consecutive_failures += 1;
                    None
                }
            };
            let now = super::now();
            let mut inner = self.lock();
            let changed = answer.as_ref().is_some_and(|composers| !composers.is_empty());
            if let Some(cache) = inner.composers.cache.as_mut() {
                match answer {
                    Some(composers) => Arc::make_mut(cache).insert(isrc, composers, now),
                    None => Arc::make_mut(cache).insert_failure(isrc, now),
                }
                inner.composers.expires_at = cache.expiry();
                inner.composers.unsaved = Some(path.to_path_buf());
                if changed {
                    inner.composers.revision = inner.composers.revision.wrapping_add(1);
                    self.changed();
                }
            }
            drop(inner);
            if consecutive_failures >= CONSECUTIVE_FAILURES {
                failed = true;
                break;
            }
        }
        self.end_composer_pass(failed);
    }

    fn end_composer_pass(&self, failed: bool) {
        self.save_composers();
        let mut inner = self.lock();
        let state = &mut inner.composers;
        state.running = false;
        state.scanned = None;
        if failed { state.retry_at = super::now() + RETRY; }
        if state.enabled.is_empty() { state.release(); }
    }

    /// Writes the answers the cache file does not have yet: when a pass ends
    /// or stops, and when the app closes during one. A write in progress
    /// finishes first, so the same answers are not written twice.
    pub(crate) fn save_composers(&self) {
        let writing = self.lock().composers.writing.clone();
        let _writing = writing.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (path, snapshot) = {
            let mut inner = self.lock();
            let Some(path) = inner.composers.unsaved.take() else { return };
            (path, inner.composers.cache.clone())
        };
        if let Some(snapshot) = snapshot {
            if let Err(error) = snapshot.write(&path) { eprintln!("source-composers: {error}"); }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Runs once when the guard stops a request, on the pass's thread: a test
    /// shows the window again there, before the pass reads the answer.
    static ON_CANCEL: std::cell::Cell<Option<fn(&Catalog)>> = const { std::cell::Cell::new(None) };
}

/// I recheck after pacing, including retries and each recording or work
/// request, and remember that I stopped one.
struct Guarded<'a> { catalog: &'a Catalog, plugin: &'a str, http: &'a dyn Http, cancelled: AtomicBool }
impl Http for Guarded<'_> {
    fn get(&self, url: &str, accept: &str, timeout: Duration, max_bytes: usize) -> Result<Reply, String> {
        if !self.catalog.composer_allowed(self.plugin) {
            self.cancelled.store(true, Ordering::Relaxed);
            #[cfg(test)]
            if let Some(hook) = ON_CANCEL.take() { hook(self.catalog); }
            return Ok(Reply { status: CANCELLED_STATUS, headers: Default::default(), body: Vec::new() });
        }
        self.http.get(url, accept, timeout, max_bytes)
    }
}

#[cfg(test)]
mod hint_tests {
    use super::*;

    #[test]
    fn weak_hint_detects_cache_mutation_without_a_revision_and_releases_old_entries() {
        let mut state = State::fixture("fixture", "USAAA0100001", vec!["Enriched".into()], 100);
        let hint = state.hint();
        let revision = state.revision;
        assert!(hint.matches(&state));
        Arc::make_mut(state.cache.as_mut().unwrap()).retain(&HashSet::new());
        assert_eq!(state.revision, revision);
        assert!(!hint.matches(&state));
        assert!(hint.cache.as_ref().unwrap().upgrade().is_none());
        let hint = state.hint();
        Arc::make_mut(state.cache.as_mut().unwrap()).insert("USAAA0100002", Vec::new(), 101);
        assert_eq!(state.revision, revision);
        assert!(!hint.matches(&state));
        let hint = state.hint();
        state.cache = None;
        assert!(hint.cache.as_ref().unwrap().upgrade().is_none());
        assert!(!hint.matches(&state));
    }
}
