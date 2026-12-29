//! I keep small Home sections in memory and refresh them on a separate reader.
use crate::{Album, Chilpa, QueryWorker, Reader, TrackRow};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FRESH_FOR: Duration = Duration::from_secs(5);
const SECTIONS: usize = 24;
const ROWS: usize = 128;

#[derive(Clone, Debug)]
pub enum HomeRows {
    Albums(Vec<Album>),
    Tracks(Vec<TrackRow>),
    Json(String),
}
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key(String, usize);
type Arrived = Box<dyn FnOnce(HomeRows) + Send>;
struct Entry {
    rows: Option<HomeRows>,
    stamp: (i32, i32),
    fetched: Instant,
    ticket: u64,
    /// The question the rows held answered, or the first one of this entry.
    held: u64,
    pending: bool,
    valid: bool,
}
#[derive(Default)]
struct Cache {
    entries: HashMap<Key, Entry>,
    waiting: HashMap<u64, Vec<Arrived>>,
    next: u64,
}
impl Cache {
    fn ask(&mut self, key: &Key, stamp: (i32, i32), now: Instant) -> (Option<HomeRows>, Option<u64>) {
        if let Some(entry) = self.entries.get(key) {
            if entry.pending && entry.stamp == stamp {
                return (entry.rows.clone(), None);
            }
            if !entry.pending && entry.valid && entry.rows.is_some() && entry.stamp == stamp && now.duration_since(entry.fetched) < FRESH_FOR {
                return (entry.rows.clone(), None);
            }
        }
        if !self.entries.contains_key(key) && self.entries.len() >= SECTIONS {
            let oldest = self.entries.iter().min_by_key(|(_, entry)| entry.fetched).map(|(key, _)| key.clone()).unwrap();
            self.entries.remove(&oldest);
        }
        self.next = self.next.wrapping_add(1);
        let entry = self.entries.entry(key.clone()).or_insert(Entry { rows: None, stamp, fetched: now, ticket: 0, held: self.next, pending: false, valid: false });
        entry.ticket = self.next;
        entry.stamp = stamp;
        entry.pending = true;
        entry.valid = false;
        (entry.rows.clone(), Some(entry.ticket))
    }
    fn finish(&mut self, key: &Key, ticket: u64, rows: HomeRows, now: Instant) -> Vec<Arrived> {
        // Rows a newer question overtook are kept while it is answered: with
        // notices faster than the reading, there would never be any.
        if let Some(entry) = self.entries.get_mut(key).filter(|entry| ticket >= entry.held) {
            entry.rows = Some(rows);
            entry.held = ticket;
            entry.fetched = now;
            if entry.ticket == ticket {
                entry.pending = false;
                entry.valid = true;
            }
        }
        self.waiting.remove(&ticket).unwrap_or_default()
    }
    fn failed(&mut self, key: &Key, ticket: u64) -> (HomeRows, Vec<Arrived>) {
        let entry = self.entries.get_mut(key);
        let rows = entry.as_ref().and_then(|entry| entry.rows.clone()).unwrap_or_else(|| {
            if key.0 == "mostPlayed" { HomeRows::Tracks(Vec::new()) } else { HomeRows::Albums(Vec::new()) }
        });
        if let Some(entry) = entry.filter(|entry| entry.ticket == ticket) {
            entry.pending = false;
        }
        (rows, self.waiting.remove(&ticket).unwrap_or_default())
    }
    /// Whether a newer question of the section waits behind this one, which
    /// then answers whoever asked this.
    fn overtaken(&mut self, key: &Key, ticket: u64) -> bool {
        let Some(newer) = self.entries.get(key).filter(|entry| entry.pending && entry.ticket != ticket).map(|entry| entry.ticket) else { return false };
        let mut asked = self.waiting.remove(&ticket).unwrap_or_default();
        let behind = self.waiting.entry(newer).or_default();
        asked.append(behind);
        *behind = asked;
        true
    }
    fn subscribe(&mut self, key: &Key, arrived: Arrived) {
        if let Some(entry) = self.entries.get(key).filter(|entry| entry.pending) {
            self.waiting.entry(entry.ticket).or_default().push(arrived);
        }
    }
}

// I release a request even when the worker drops its job before opening a reader.
struct Pending {
    cache: Arc<Mutex<Cache>>,
    key: Key,
    ticket: Option<u64>,
}
impl Pending {
    /// This question when its turn to be read comes, unless it was asked
    /// again meanwhile.
    fn on_turn(mut self) -> Option<Self> {
        if self.cache.lock().unwrap().overtaken(&self.key, self.ticket?) {
            self.ticket = None;
            return None;
        }
        Some(self)
    }
    fn complete(mut self, rows: HomeRows) {
        let ticket = self.ticket.take().unwrap();
        let waiting = self.cache.lock().unwrap().finish(&self.key, ticket, rows.clone(), Instant::now());
        for arrived in waiting { arrived(rows.clone()); }
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(ticket) = self.ticket.take() {
            let (rows, waiting) = self.cache.lock().unwrap().failed(&self.key, ticket);
            for arrived in waiting { arrived(rows.clone()); }
        }
    }
}
#[derive(Default)]
pub(crate) struct Home {
    cache: Arc<Mutex<Cache>>,
    worker: Option<QueryWorker>,
    revision: i32,
}
impl Home {
    pub(crate) fn changed(&mut self) { self.revision = self.revision.wrapping_add(1); }
    pub(crate) fn clear(&mut self) { self.cache.lock().unwrap().entries.clear(); }
}
impl Chilpa {
    pub fn listening_revision(&self) -> i32 { self.home.revision }

    /// I reuse small JSON sections between visits and invalidate them on an explicit revision.
    pub fn cached_home_json(&mut self, kind: &str, limit: usize, revision: i32, load: impl FnOnce(&mut Self) -> String) -> String {
        let key = Key(format!("json:{kind}"), limit.clamp(1, ROWS));
        let (cached, ticket) = self.home.cache.lock().unwrap().ask(&key, (revision, self.home.revision), Instant::now());
        if ticket.is_none() {
            if let Some(HomeRows::Json(rows)) = cached { return rows; }
        }
        let rows = load(self);
        self.home.cache.lock().unwrap().finish(&key, ticket.unwrap(), HomeRows::Json(rows.clone()), Instant::now());
        rows
    }

    /// I return cached rows immediately, then deliver a refreshed section off the UI thread.
    /// A result has at most 128 rows; I retain at most 24 sections and no image pixels.
    pub fn home_section(&mut self, kind: &str, limit: usize, revision: i32,
        arrived: impl FnOnce(HomeRows) + Send + 'static) -> Option<HomeRows> {
        if !matches!(kind, "recentlyPlayed" | "recentlyPlayedEverywhere" | "recentlyAdded" | "mostPlayed") { return None; }
        let key = Key(kind.into(), limit.clamp(1, ROWS));
        let recent = kind.starts_with("recentlyPlayed");
        let current = if recent && self.plays.listening() && self.now.album_id != 0
            && (kind == "recentlyPlayedEverywhere" || self.now.album_id > 0) {
            self.album(self.now.album_id)
        } else { None };
        let stamp = (revision, if kind == "recentlyAdded" { 0 } else { self.home.revision });
        let (cached, ticket) = {
            let mut cache = self.home.cache.lock().unwrap();
            let result = cache.ask(&key, stamp, Instant::now());
            let (current, limit) = (current.clone(), key.1);
            cache.subscribe(&key, Box::new(move |rows| arrived(with_current(rows, current, limit))));
            result
        };
        if let Some(ticket) = ticket {
            let pending = Pending { cache: self.home.cache.clone(), key: key.clone(), ticket: Some(ticket) };
            if self.home.worker.is_none() { self.home.worker = self.query_worker(); }
            if let Some(worker) = &self.home.worker {
                let accepted = worker.submit(move |reader| {
                    let Some(pending) = pending.on_turn() else { return };
                    let rows = reader.home_section(&key.0, key.1);
                    pending.complete(rows);
                });
                if !accepted { self.home.worker = None; }
            }
        }
        cached.or_else(|| current.as_ref().map(|_| HomeRows::Albums(Vec::new())))
            .map(|rows| with_current(rows, current, limit.clamp(1, ROWS)))
    }
}
fn with_current(mut rows: HomeRows, current: Option<Album>, limit: usize) -> HomeRows {
    if let (HomeRows::Albums(albums), Some(current)) = (&mut rows, current) {
        albums.retain(|album| album.id != current.id);
        albums.insert(0, current);
        albums.truncate(limit);
    }
    rows
}
impl Reader {
    fn home_section(&self, kind: &str, limit: usize) -> HomeRows {
        if kind == "mostPlayed" {
            return HomeRows::Tracks(self.lib.browse_tracks(&crate::Filter::default(), crate::TrackOrder::Plays, limit)
                .unwrap_or_default().into_iter().filter(|track| track.plays > 0).map(crate::browse::row_of).collect());
        }
        if kind == "recentlyPlayedEverywhere" {
            let releases = self.lib.recent_releases(limit.saturating_mul(2)).unwrap_or_default();
            let ids: Vec<_> = releases.iter().filter_map(|release| release.album_id).collect();
            let local: HashMap<_, _> = self.lib.albums_by_ids(&ids).unwrap_or_default().into_iter()
                .map(crate::browse::album_of).map(|album| (album.id, album)).collect();
            let blacklist = self.catalog.as_ref().map(|catalog| catalog.blacklist()).unwrap_or_default();
            return HomeRows::Albums(releases.iter().filter_map(|release| match release.album_id {
                Some(id) => local.get(&id).cloned(),
                None if release.provider == crate::source_opener::PROVIDER => self.catalog.as_ref().filter(|catalog| !catalog.turned_off(&release.instance))?
                    .card_by_identity(&release.instance, &release.album_external_id).filter(|card| !blacklist.hides_card(card))
                    .map(|card| crate::source_catalog::view::album_of(&card)),
                None => None,
            }).take(limit).collect());
        }
        let order = if kind == "recentlyAdded" { crate::AlbumSort::Added } else { crate::AlbumSort::LastPlayed };
        let candidates = self.lib.albums_sorted(order, limit.saturating_mul(2), 0).unwrap_or_default();
        let ids: Vec<_> = candidates.iter().filter(|(_, plays)| kind == "recentlyAdded" || *plays > 0).map(|(album, _)| album.id).collect();
        let mut ids = self.lib.grouped_album_ids(&ids).unwrap_or(ids);
        ids.truncate(limit);
        HomeRows::Albums(self.lib.albums_by_ids(&ids).unwrap_or_default().into_iter().map(crate::browse::album_of).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn empty() -> HomeRows { HomeRows::Albums(Vec::new()) }
    #[test]
    fn played_everywhere_leaves_out_a_source_record_the_list_hides() {
        let lib = chilpa_library::Library::in_memory().unwrap();
        let source = lib.source_id(crate::source_opener::PROVIDER, "fixture").unwrap();
        for (event, reference, started) in [(1, "album:1", 20), (2, "album:2", 10)] {
            lib.connection().execute("INSERT INTO play_events (id, source_id, started_at, played_ms) VALUES (?1, ?2, ?3, 1000)",
                rusqlite::params![event, source, started]).unwrap();
            lib.connection().execute("INSERT INTO play_context (event_id, album_external_id) VALUES (?1, ?2)",
                rusqlite::params![event, reference]).unwrap();
        }
        let catalog = crate::source_catalog::Catalog::new();
        for (reference, title, artist) in [("album:1", "Blocked Record", "Blocked Band"), ("album:2", "Kept Record", "Other Band")] {
            catalog.adopt("fixture", None, &crate::source_search::RemoteFound { source: "fixture".into(), id: reference.into(),
                title: title.into(), collection: true, entity: "album".into(),
                item: Some(serde_json::json!({"kind": "album", "ref": reference, "title": title, "artist": artist})),
                ..Default::default() });
        }
        let mut reader = Reader::of(lib);
        reader.catalog = Some(catalog.clone());
        let titles = |reader: &Reader| match reader.home_section("recentlyPlayedEverywhere", 10) {
            HomeRows::Albums(albums) => albums.into_iter().map(|album| album.title).collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        assert_eq!(titles(&reader), ["Blocked Record", "Kept Record"]);
        catalog.set_blacklist(Arc::new(crate::blacklist::Blacklist::of(&["Blocked Band"], &[], &[])));
        assert_eq!(titles(&reader), ["Kept Record"], "a source's record the list hides leaves the row");
        catalog.set_source_states([("fixture".into(), false)]);
        assert!(titles(&reader).is_empty(), "nothing of a plugin that is off");
    }
    #[test]
    fn warm_sections_are_immediate_and_expired_sections_remain_visible_during_refresh() {
        let (mut cache, key, now) = (Cache::default(), Key("recentlyPlayed".into(), 18), Instant::now());
        let (rows, ticket) = cache.ask(&key, (0, 0), now);
        assert!(rows.is_none());
        cache.finish(&key, ticket.unwrap(), empty(), now);
        let (rows, ticket) = cache.ask(&key, (0, 0), now + Duration::from_secs(1));
        assert!(rows.is_some() && ticket.is_none());
        let (rows, ticket) = cache.ask(&key, (0, 0), now + FRESH_FOR);
        assert!(rows.is_some() && ticket.is_some());
    }
    #[test]
    fn a_listen_invalidates_freshness_and_an_older_query_cannot_overwrite_its_result() {
        let (mut cache, key, now) = (Cache::default(), Key("recentlyPlayed".into(), 18), Instant::now());
        let old = cache.ask(&key, (0, 0), now).1.unwrap();
        let new = cache.ask(&key, (0, 1), now).1.unwrap();
        cache.finish(&key, new, HomeRows::Json("new".into()), now);
        cache.finish(&key, old, HomeRows::Json("old".into()), now);
        assert!(matches!(&cache.entries[&key].rows, Some(HomeRows::Json(rows)) if rows == "new"));
        assert!(cache.ask(&key, (0, 1), now).1.is_none());
        assert!(cache.ask(&key, (0, 2), now).1.is_some());
    }
    /// Notices that come faster than a section is read: covers arriving and
    /// sources answering while the window opens.
    #[test]
    fn a_section_asked_again_while_it_is_read_shows_what_was_read() {
        let (mut cache, key, now) = (Cache::default(), Key("recentlyPlayedEverywhere".into(), 24), Instant::now());
        let read = cache.ask(&key, (0, 0), now).1.unwrap();
        cache.ask(&key, (0, 1), now).1.unwrap();
        cache.finish(&key, read, empty(), now);
        let (rows, ticket) = cache.ask(&key, (0, 2), now);
        assert!(rows.is_some(), "what was read is shown while it is read again");
        assert!(ticket.is_some(), "and it is not taken for the newest");
    }
    #[test]
    fn a_question_asked_again_before_its_turn_is_read_once() {
        let (cache, key) = (Arc::new(Mutex::new(Cache::default())), Key("recentlyPlayedEverywhere".into(), 24));
        let (sent, received) = std::sync::mpsc::channel();
        let mut waiting: Vec<_> = (0..5).map(|n| {
            let request = pending(&cache, &key, (0, n));
            let sent = sent.clone();
            cache.lock().unwrap().subscribe(&key, Box::new(move |_| sent.send(n).unwrap()));
            request
        }).collect();
        let last = waiting.pop().unwrap();
        for request in waiting { assert!(request.on_turn().is_none(), "a newer question stands for it"); }
        assert!(received.try_recv().is_err(), "nobody is answered with nothing");
        last.on_turn().unwrap().complete(empty());
        let mut answered: Vec<_> = received.try_iter().collect();
        assert_eq!(answered.last(), Some(&4), "the newest question is answered last, and stays");
        answered.sort_unstable();
        assert_eq!(answered, [0, 1, 2, 3, 4], "everyone who asked is answered");
    }
    #[test]
    fn rows_read_before_a_section_was_cleared_do_not_come_back() {
        let (mut cache, key, now) = (Cache::default(), Key("recentlyPlayed".into(), 18), Instant::now());
        let before = cache.ask(&key, (0, 0), now).1.unwrap();
        cache.entries.clear();
        cache.ask(&key, (0, 1), now).1.unwrap();
        cache.finish(&key, before, empty(), now);
        assert!(cache.entries[&key].rows.is_none());
    }
    #[test]
    fn section_count_stays_bounded() {
        let (mut cache, now) = (Cache::default(), Instant::now());
        for limit in 1..100 { cache.ask(&Key("recentlyAdded".into(), limit), (0, 0), now); }
        assert_eq!(cache.entries.len(), SECTIONS);
    }
    fn pending(cache: &Arc<Mutex<Cache>>, key: &Key, stamp: (i32, i32)) -> Pending {
        let ticket = cache.lock().unwrap().ask(key, stamp, Instant::now()).1.unwrap();
        Pending { cache: cache.clone(), key: key.clone(), ticket: Some(ticket) }
    }
    #[test]
    fn pending_sections_share_one_query_and_deliver_each_subscriber_outside_the_lock() {
        let (cache, key, now) = (Arc::new(Mutex::new(Cache::default())), Key("recentlyAdded".into(), 18), Instant::now());
        let request = pending(&cache, &key, (1, 0));
        let (sent, received) = std::sync::mpsc::channel();
        for n in 0..4 {
            let mut inner = cache.lock().unwrap();
            assert!(inner.ask(&key, (1, 0), now).1.is_none(), "one query serves this revision");
            let (cache, sent) = (cache.clone(), sent.clone());
            inner.subscribe(&key, Box::new(move |_| {
                assert!(cache.try_lock().is_ok(), "callbacks can query the cache again");
                sent.send(n).unwrap();
            }));
        }
        request.complete(empty());
        assert_eq!(received.try_iter().collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert!(cache.lock().unwrap().waiting.is_empty());
    }
    #[test]
    fn evicted_and_cleared_requests_still_deliver_without_restoring_old_entries() {
        for clear in [false, true] {
            let (cache, key) = (Arc::new(Mutex::new(Cache::default())), Key("recentlyAdded".into(), 18));
            let request = pending(&cache, &key, (1, 0));
            let (sent, received) = std::sync::mpsc::channel();
            cache.lock().unwrap().subscribe(&key, Box::new(move |_| sent.send(()).unwrap()));
            {
                let mut inner = cache.lock().unwrap();
                if clear { inner.entries.clear(); } else {
                    for n in 0..SECTIONS {
                        inner.ask(&Key(format!("other-{n}"), 18), (1, 0), Instant::now());
                    }
                }
                assert!(!inner.entries.contains_key(&key));
            }
            request.complete(empty());
            received.try_recv().unwrap();
            let inner = cache.lock().unwrap();
            assert!(!inner.entries.contains_key(&key));
            assert!(inner.waiting.is_empty());
        }
    }
    #[test]
    fn dropped_jobs_notify_subscribers_and_leave_the_revision_retryable() {
        let (cache, key, now) = (Arc::new(Mutex::new(Cache::default())), Key("mostPlayed".into(), 18), Instant::now());
        let first = pending(&cache, &key, (1, 0));
        first.complete(HomeRows::Tracks(Vec::new()));
        let request = pending(&cache, &key, (2, 0));
        let (sent, received) = std::sync::mpsc::channel();
        cache.lock().unwrap().subscribe(&key, Box::new(move |rows| sent.send(matches!(rows, HomeRows::Tracks(_))).unwrap()));
        drop(request);
        assert!(received.try_recv().unwrap());
        let mut inner = cache.lock().unwrap();
        assert!(inner.waiting.is_empty());
        assert!(inner.ask(&key, (2, 0), now).1.is_some(), "failed refreshes are never marked fresh");
    }
    #[test]
    fn superseded_queries_deliver_their_subscribers_without_overwriting_the_new_revision() {
        let (cache, key) = (Arc::new(Mutex::new(Cache::default())), Key("recentlyAdded".into(), 18));
        let first = pending(&cache, &key, (1, 0));
        let (sent, received) = std::sync::mpsc::channel();
        let old_sent = sent.clone();
        cache.lock().unwrap().subscribe(&key, Box::new(move |_| old_sent.send(1).unwrap()));
        let second = pending(&cache, &key, (2, 0));
        cache.lock().unwrap().subscribe(&key, Box::new(move |_| sent.send(2).unwrap()));
        second.complete(HomeRows::Json("new".into()));
        first.complete(HomeRows::Json("old".into()));
        assert_eq!(received.try_iter().collect::<Vec<_>>(), [2, 1]);
        let inner = cache.lock().unwrap();
        assert!(matches!(&inner.entries[&key].rows, Some(HomeRows::Json(value)) if value == "new"));
        assert!(inner.waiting.is_empty());
    }
    #[test]
    fn the_current_album_moves_to_the_front_without_duplicate_entries() {
        let album = |id| crate::browse::album_of((chilpa_library::StoredAlbum {
            id, title: format!("Album {id}"), album_artist: "Artist".into(), year: None, artwork_path: None, track_count: 1, explicit: None,
        }, 1));
        let HomeRows::Albums(rows) = with_current(HomeRows::Albums(vec![album(1), album(2), album(3)]), Some(album(2)), 2) else { panic!() };
        assert_eq!(rows.iter().map(|album| album.id).collect::<Vec<_>>(), [2, 1]);
    }
}
