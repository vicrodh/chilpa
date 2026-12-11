use super::*;
use std::{
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

pub(super) struct Source {
    pub(super) calls: Mutex<Vec<Value>>,
    pub(super) revision: AtomicU64,
    pub(super) generation: AtomicU64,
    pub(super) offline: AtomicBool,
    pub(super) updating: AtomicBool,
    pub(super) personal: AtomicBool,
    pub(super) repeat: AtomicBool,
    /// Pages after the first carry no items but still a `next`.
    pub(super) empty: AtomicBool,
    /// The page at this position reads with other titles; `usize::MAX` leaves every page as it was.
    pub(super) edited: AtomicUsize,
    /// The source's generation moves during this call, counted from 1; 0 never.
    pub(super) moved_at: AtomicUsize,
    /// The source's revision moves during this call, counted from 1; 0 never.
    pub(super) revised_at: AtomicUsize,
    pub(super) blocked: Mutex<bool>,
    pub(super) wake: Condvar,
    pub(super) active: AtomicUsize,
    pub(super) maximum: AtomicUsize,
    pub(super) pages: usize,
}
impl Source {
    pub(super) fn new(pages: usize) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            revision: AtomicU64::new(1),
            generation: AtomicU64::new(1),
            offline: AtomicBool::new(false),
            updating: AtomicBool::new(false),
            personal: AtomicBool::new(false),
            repeat: AtomicBool::new(false),
            empty: AtomicBool::new(false),
            edited: AtomicUsize::new(usize::MAX),
            moved_at: AtomicUsize::new(0),
            revised_at: AtomicUsize::new(0),
            blocked: Mutex::new(false),
            wake: Condvar::new(),
            active: AtomicUsize::new(0),
            maximum: AtomicUsize::new(0),
            pages,
        })
    }
    pub(super) fn release(&self) {
        *self.blocked.lock().unwrap() = false;
        self.wake.notify_all();
    }
}
impl worker::PageSource for Source {
    fn generation(&self, _: &str) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
    fn page(&self, _: &str, params: Value) -> Result<Value, worker::Failure> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.maximum.fetch_max(active, Ordering::SeqCst);
        let call = {
            let mut calls = self.calls.lock().unwrap();
            calls.push(params.clone());
            calls.len()
        };
        if call == self.moved_at.load(Ordering::SeqCst) {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        if call == self.revised_at.load(Ordering::SeqCst) {
            self.revision.fetch_add(1, Ordering::SeqCst);
        }
        let mut blocked = self.blocked.lock().unwrap();
        while *blocked {
            blocked = self.wake.wait(blocked).unwrap();
        }
        self.active.fetch_sub(1, Ordering::SeqCst);
        if self.offline.load(Ordering::SeqCst) {
            return Err(worker::Failure::Offline("offline".into()));
        }
        let reference = params["ref"].as_str().unwrap();
        let page = if reference == "base" {
            0
        } else {
            reference
                .split(':')
                .nth(1)
                .unwrap()
                .parse::<usize>()
                .unwrap()
        };
        if page > 0 {
            assert!(
                params.get("filters").is_none() && params.get("order").is_none(),
                "opaque continuations keep their own query"
            );
        }
        let count = if page == 0 { 37 } else if self.empty.load(Ordering::SeqCst) { 0 } else { 100 };
        let title = if page == self.edited.load(Ordering::SeqCst) { "Edited title" } else { "Same title" };
        let rows = (0..count)
            .map(|row| {
                json!({"kind":"track","ref":format!("track:{page}:{row}"),"title":title,
            "artist":"Fixture","duration_ms":1000,"favorite":false,"available":true})
            })
            .collect::<Vec<_>>();
        Ok(
            json!({"layout":"collection","title":"Fixture","items":rows,"total":37+100*(self.pages-1),
            "personal":self.personal.load(Ordering::SeqCst),"revision":self.revision.load(Ordering::SeqCst),"next":(page+1<self.pages).then(||if self.repeat.load(Ordering::SeqCst) { reference.to_string() } else { cursor(page+1) }),
            "updating":self.updating.load(Ordering::SeqCst),"refresh_after_ms":1000,"request_pending":false}),
        )
    }
}
fn cursor(page: usize) -> String {
    let prefix = format!("cursor:{page:05}:");
    format!("{prefix}{}", "x".repeat(4096 - prefix.len()))
}
fn window(source: Arc<Source>) -> (tempfile::TempDir, NativeCollectionWindow, Arc<Catalog>) {
    let directory = tempfile::tempdir().unwrap();
    let catalog = crate::source_catalog::collection_window::ready_test_catalog();
    let broker = Broker::with_source(
        source,
        catalog.clone(),
        directory.path().join("collections.sqlite"),
    );
    (
        directory,
        NativeCollectionWindow { broker, session: 0 },
        catalog,
    )
}
fn until(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < end, "collection operation timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn answer(window: &mut NativeCollectionWindow, request: u64) -> Value {
    let mut found = None;
    until(|| {
        found = window.poll();
        found.is_some()
    });
    let value = found.unwrap();
    assert_eq!(value["requestId"], request);
    assert!(value.to_string().len() <= CHUNK_BYTES);
    value
}
fn query() -> store::Query {
    store::Query {
        id: 0,
        generation: 1,
        plugin: "fixture".into(),
        params: json!({"ref":"base"}),
        header: json!({}),
        revision: Some("version".into()),
        host: "host".into(),
        personal: false,
        known: 0,
        pages: 0,
        next: None,
        total: None,
        anchor: 0,
        restart: None,
        provisional: false,
    }
}
/// Reads on from the first page until `pages` pages are loaded; requests count from `request`.
fn read_on(window: &mut NativeCollectionWindow, session: u64, pages: usize, request: u64) -> Value {
    let mut known = 37;
    let mut last = Value::Null;
    for at in 0..pages - 1 {
        let request = request + at as u64;
        assert!(window.seek(session, known, 100, request));
        last = answer(window, request);
        assert_eq!(last["page"]["first"], known);
        known = last["knownCount"].as_u64().unwrap() as usize;
    }
    last
}

#[test]
fn byte_short_chunks_keep_absolute_offsets_and_every_row() {
    let query = query();
    let job = Job {
        session: 1,
        epoch: 1,
        request: 1,
        command: Command::Seek(0, 100),
    };
    let rows=(0..100).map(|at|json!({"kind":"track","ref":format!("track:{at:03}:{}","x".repeat(4086)),"title":"界".repeat(256),
        "artist":"界".repeat(256),"subtitle":"界".repeat(256),"label":"界".repeat(256),"image":"x".repeat(4096),"private":"x".repeat(10000)})).collect::<Vec<_>>();
    let wire = json!({"layout":"collection","items":rows});
    let page = store::Page {
        ordinal: 4,
        first: 237,
        count: 100,
        reference: None,
        hash: projection::content(&wire),
        next_hash: None,
    };
    let mut first = 237;
    let mut tokens = std::collections::HashSet::new();
    while first < 337 {
        let value = projection::chunk(&query, &job, &page, &wire, first, 100).unwrap();
        let count = value["page"]["count"].as_u64().unwrap() as usize;
        assert!(count > 0 && count < 100);
        assert_eq!(value["page"]["first"], first);
        assert_eq!(value["page"]["nextOffset"], first + count);
        assert!(value.to_string().len() <= CHUNK_BYTES);
        for row in value["page"]["rows"].as_array().unwrap() {
            // Artwork identity is bounded display metadata; actions still require the fingerprint token.
            assert!(row.get("private").is_none());
            assert!(row["ref"].as_str().is_some_and(crate::native_page_request::valid_reference));
            let token = row["rowToken"].as_str().unwrap();
            assert!(token.len() <= 512 && tokens.insert(token.to_string()));
        }
        first += count;
    }
    assert_eq!(tokens.len(), 100);
}

#[test]
fn eviction_replay_and_actions_keep_the_original_page_and_close_releases_it() {
    let source = Source::new(12);
    let (_directory, mut window, catalog) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert_eq!(initial["knownCount"], 37);
    let original = initial["page"]["rows"][0]["rowToken"]
        .as_str()
        .unwrap()
        .to_string();
    let mut known = 37;
    for request in 2..=12 {
        assert!(window.seek(session, known, 100, request));
        let value = answer(&mut window, request);
        assert_eq!(value["page"]["first"], known);
        known += 100;
        assert_eq!(value["knownCount"], known);
    }
    let before = source.calls.lock().unwrap().len();
    assert!(window.seek(session, 0, 100, 13));
    let first = answer(&mut window, 13);
    assert_eq!(first["page"]["rows"][0]["rowToken"], original);
    assert_eq!(
        source.calls.lock().unwrap().len(),
        before + 1,
        "evicted first page is fetched from its checkpoint"
    );
    assert!(window.prepare_action(session, &original, 14));
    let action = answer(&mut window, 14);
    assert_eq!(action["action"]["trackRow"], 0);
    assert_eq!(action["action"]["ref"], "track:0:0");
    let key = action["action"]["key"].as_str().unwrap();
    assert_eq!(
        catalog.shelf_tracks(key)[0].0.path,
        crate::source_opener::entry_of("fixture", "track:0:0")
    );
    assert!(window.broker.shared.lock().action.is_some());
    window.close(session);
    assert!(catalog.stored_shelf(key).is_none());
    assert!(window.broker.shared.lock().action.is_none());
    until(|| {
        catalog
            .track_by_path(&crate::source_opener::entry_of("fixture", "track:0:0"))
            .is_none()
    });
    assert!(!window.busy());
    assert_eq!(source.maximum.load(Ordering::SeqCst), 1);
}

#[test]
fn reopen_offline_and_heartbeat_keep_rows_but_changed_revisions_retire_tokens() {
    let source = Source::new(3);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert!(window.seek(session, 37, 100, 2));
    answer(&mut window, 2);
    source.updating.store(true, Ordering::SeqCst);
    assert!(window.refresh(session, false, 3));
    let heartbeat = answer(&mut window, 3);
    assert_eq!(heartbeat["generation"], initial["generation"]);
    assert_eq!(heartbeat["knownCount"], 137);
    assert_eq!(heartbeat["header"]["updating"], true);
    assert_eq!(heartbeat["anchorIndex"], 37);
    window.close(session);
    source.offline.store(true, Ordering::SeqCst);
    let reopened = window.open("fixture native:base", 4);
    let offline = answer(&mut window, 4);
    assert_eq!(offline["offline"], true);
    assert_eq!(offline["knownCount"], 137);
    assert_eq!(offline["page"]["first"], 37);
    assert!(!offline["page"]["rows"].as_array().unwrap().is_empty());
    source.offline.store(false, Ordering::SeqCst);
    source.revision.store(2, Ordering::SeqCst);
    assert!(window.refresh(reopened, true, 5));
    let changed = answer(&mut window, 5);
    assert_ne!(changed["generation"], initial["generation"]);
    assert_eq!(changed["knownCount"], 37);
    assert!(window.prepare_action(
        reopened,
        initial["page"]["rows"][0]["rowToken"].as_str().unwrap(),
        6
    ));
    assert!(
        answer(&mut window, 6)["error"]
            .as_str()
            .unwrap()
            .contains("earlier")
    );
}

/// A quiet read (the page's heartbeat, a catalog change) never starts the collection over
/// under the rows it shows. With the first page as it was, a new revision and a moved stamp
/// are adopted, and the rows past the loaded ones are read on.
#[test]
fn a_quiet_read_under_shown_rows_adopts_the_new_revision_and_stamp() {
    let source = Source::new(4);
    let (_directory, mut window, catalog) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert!(window.seek(session, 37, 100, 2));
    assert_eq!(answer(&mut window, 2)["knownCount"], 137);
    source.revision.store(2, Ordering::SeqCst);
    source.updating.store(true, Ordering::SeqCst);
    catalog.expire_native_pages("fixture");
    assert!(window.revalidate(session, 3));
    let quiet = answer(&mut window, 3);
    for field in ["generation", "dataRevision"] {
        assert_eq!(quiet[field], initial[field], "a quiet read keeps {field}");
    }
    assert_eq!(quiet["knownCount"], 137);
    assert_eq!(quiet["anchorIndex"], 37);
    assert_eq!(quiet["header"]["updating"], true);
    assert_eq!(quiet["stale"], false);
    assert!(window.seek(session, 137, 100, 4));
    let next = answer(&mut window, 4);
    assert_eq!(next["error"], "");
    assert_eq!(next["page"]["first"], 137);
    assert_eq!(next["knownCount"], 237);
    assert_eq!(next["generation"], initial["generation"]);
    let token = initial["page"]["rows"][0]["rowToken"].as_str().unwrap();
    assert!(window.prepare_action(session, token, 5));
    assert_eq!(answer(&mut window, 5)["action"]["ref"], "track:0:0");
}

/// A quiet read whose first page changed keeps the rows shown and says the collection
/// changed: the rows read stay readable, the next ones are refused, and a reload starts over.
#[test]
fn a_quiet_read_of_a_changed_first_page_keeps_the_rows_and_says_so() {
    let source = Source::new(4);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert!(window.seek(session, 37, 100, 2));
    answer(&mut window, 2);
    source.edited.store(0, Ordering::SeqCst);
    source.updating.store(true, Ordering::SeqCst);
    assert!(window.revalidate(session, 3));
    let quiet = answer(&mut window, 3);
    assert_eq!(quiet["generation"], initial["generation"]);
    assert_eq!(quiet["knownCount"], 137);
    assert_eq!(quiet["header"]["updating"], true);
    assert_eq!(quiet["stale"], true);
    assert!(window.seek(session, 37, 100, 4));
    let read = answer(&mut window, 4);
    assert_eq!(read["page"]["first"], 37);
    assert_eq!(read["page"]["rows"][0]["title"], "Same title");
    assert_eq!(read["stale"], true);
    assert!(window.seek(session, 137, 100, 5));
    let refused = answer(&mut window, 5);
    assert!(refused["error"].as_str().unwrap().contains("Reload"));
    assert!(refused.get("page").is_none());
    assert_eq!(refused["knownCount"], 137);
    assert_eq!(refused["stale"], true);
    assert!(window.refresh(session, true, 6));
    let reloaded = answer(&mut window, 6);
    assert_ne!(reloaded["generation"], initial["generation"]);
    assert_eq!(reloaded["knownCount"], 37);
    assert_eq!(reloaded["page"]["rows"][0]["title"], "Edited title");
    assert_eq!(reloaded["stale"], false);
}

/// A changed collection offers no rows past those read, so the page never asks for them and
/// gets no refusal between two quiet reads: its error line does not come and go.
#[test]
fn a_changed_collection_offers_no_rows_past_those_read() {
    let source = Source::new(4);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    answer(&mut window, 1);
    assert!(window.seek(session, 37, 100, 2));
    assert_eq!(answer(&mut window, 2)["hasMore"], true);
    source.edited.store(0, Ordering::SeqCst);
    source.updating.store(true, Ordering::SeqCst);
    for request in [3, 5] {
        assert!(window.revalidate(session, request));
        let quiet = answer(&mut window, request);
        assert_eq!(quiet["stale"], true);
        assert_eq!(quiet["hasMore"], false, "a changed collection offers nothing past its rows");
        assert_eq!(quiet["error"], "");
        assert!(window.seek(session, 37, 100, request + 1));
        let read = answer(&mut window, request + 1);
        assert_eq!(read["hasMore"], false);
        assert_eq!(read["error"], "");
    }
}

/// The rows past the loaded ones follow the cursor of the last loaded page: under a new
/// revision that page must still read the same, or the collection says it changed.
#[test]
fn a_new_revision_that_moved_the_last_loaded_page_reads_no_further() {
    let source = Source::new(4);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert!(window.seek(session, 37, 100, 2));
    answer(&mut window, 2);
    source.revision.store(2, Ordering::SeqCst);
    source.edited.store(1, Ordering::SeqCst);
    assert!(window.revalidate(session, 3));
    let quiet = answer(&mut window, 3);
    assert_eq!(quiet["generation"], initial["generation"]);
    assert_eq!(quiet["knownCount"], 137);
    assert_eq!(quiet["stale"], true);
    assert!(window.seek(session, 137, 100, 4));
    assert!(answer(&mut window, 4)["error"].as_str().unwrap().contains("Reload"));
}

/// A read that is not quiet starts the collection over as before: a page change, Refresh or
/// Reload, and the read after a heart given from the page. A quiet read that adopted the
/// heart's stamp first, without reading every loaded page again, does not make it skip that.
#[test]
fn a_read_that_is_not_quiet_still_starts_over() {
    let source = Source::new(12);
    let (_directory, mut window, catalog) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    read_on(&mut window, session, 10, 2);
    catalog.mark_native_favorite("fixture", "track:0:0", true);
    assert!(window.revalidate(session, 20));
    assert_eq!(answer(&mut window, 20)["generation"], initial["generation"]);
    assert!(window.refresh(session, false, 21));
    let restarted = answer(&mut window, 21);
    assert_ne!(restarted["generation"], initial["generation"]);
    assert_eq!(restarted["knownCount"], 37);
    assert_eq!(restarted["anchorIndex"], 0);
}

/// A quiet read checks the first page and the last loaded ones, not every page between: what
/// it adopts is provisional, and the next full read starts over and shows an edit in place.
#[test]
fn a_full_read_after_a_quiet_adoption_starts_over_and_shows_an_edit_in_place() {
    let source = Source::new(12);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert_eq!(read_on(&mut window, session, 10, 2)["knownCount"], 937);
    source.revision.store(2, Ordering::SeqCst);
    source.edited.store(3, Ordering::SeqCst);
    assert!(window.revalidate(session, 20));
    let quiet = answer(&mut window, 20);
    assert_eq!(quiet["generation"], initial["generation"]);
    assert_eq!(quiet["stale"], false);
    assert!(window.refresh(session, false, 21));
    let full = answer(&mut window, 21);
    assert_ne!(full["generation"], initial["generation"]);
    assert_eq!(full["knownCount"], 37);
    let edited = read_on(&mut window, session, 4, 22);
    assert_eq!(edited["page"]["rows"][0]["title"], "Edited title");
}

/// Reopening the page after a quiet adoption reads the collection anew instead of serving
/// the rows it kept.
#[test]
fn reopening_after_a_quiet_adoption_reads_the_collection_anew() {
    let source = Source::new(12);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    read_on(&mut window, session, 10, 2);
    source.revision.store(2, Ordering::SeqCst);
    source.edited.store(3, Ordering::SeqCst);
    assert!(window.revalidate(session, 20));
    assert_eq!(answer(&mut window, 20)["generation"], initial["generation"]);
    window.close(session);
    let reopened = window.open("fixture native:base", 30);
    let fresh = answer(&mut window, 30);
    assert_ne!(fresh["generation"], initial["generation"]);
    assert_eq!(fresh["knownCount"], 37);
    let edited = read_on(&mut window, reopened, 4, 31);
    assert_eq!(edited["page"]["rows"][0]["title"], "Edited title");
}

/// The source moving while a quiet read checks the loaded pages is not a change: nothing says
/// so, and nothing is adopted. The rows read stay readable as read; paging past them waits,
/// asking the source nothing, until the next quiet read adopts where the source went.
fn a_move_during_the_check_pauses_paging_until_adopted(moving: fn(&Source) -> &AtomicUsize) {
    let source = Source::new(4);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert!(window.seek(session, 37, 100, 2));
    answer(&mut window, 2);
    source.revision.store(2, Ordering::SeqCst);
    // The quiet read's first page is the next call; its check of the loaded pages follows.
    let calls = source.calls.lock().unwrap().len();
    moving(&source).store(calls + 2, Ordering::SeqCst);
    assert!(window.revalidate(session, 3));
    let moved = answer(&mut window, 3);
    assert_eq!(moved["generation"], initial["generation"]);
    assert_eq!(moved["stale"], false, "a move is no change");
    assert_eq!(moved["error"], "");
    assert_eq!(moved["hasMore"], false);
    assert_eq!(moved["paused"], true);
    assert!(window.seek(session, 37, 100, 4));
    let read = answer(&mut window, 4);
    assert_eq!(read["page"]["first"], 37);
    assert_eq!(read["error"], "");
    assert_eq!(read["stale"], false);
    let calls = source.calls.lock().unwrap().len();
    assert!(window.seek(session, 137, 100, 5));
    let waiting = answer(&mut window, 5);
    assert_eq!(source.calls.lock().unwrap().len(), calls, "paging waits for the quiet read");
    assert_eq!(waiting["error"], "");
    assert_eq!(waiting["stale"], false);
    assert_eq!(waiting["knownCount"], 137);
    assert!(waiting.get("page").is_none());
    assert!(window.revalidate(session, 6));
    let adopted = answer(&mut window, 6);
    assert_eq!(adopted["generation"], initial["generation"]);
    assert_eq!(adopted["stale"], false);
    assert_eq!(adopted["hasMore"], true);
    assert!(adopted.get("paused").is_none());
    assert!(window.seek(session, 137, 100, 7));
    let next = answer(&mut window, 7);
    assert_eq!(next["error"], "");
    assert_eq!(next["knownCount"], 237);
}
#[test]
fn a_source_that_moves_while_a_quiet_read_checks_it_is_checked_again() {
    a_move_during_the_check_pauses_paging_until_adopted(|source| &source.moved_at);
}
#[test]
fn a_revision_that_moves_while_a_quiet_read_checks_it_is_checked_again() {
    a_move_during_the_check_pauses_paging_until_adopted(|source| &source.revised_at);
}

/// While the collection is changed, a loaded row read again after the source moved waits,
/// saying nothing, for the next quiet read, and is read once that read adopted the move.
#[test]
fn a_changed_collection_reads_its_rows_again_once_a_move_is_adopted() {
    let source = Source::new(12);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    answer(&mut window, 1);
    // Ten chunks: the first two leave the cache.
    read_on(&mut window, session, 10, 2);
    source.revision.store(2, Ordering::SeqCst);
    source.edited.store(9, Ordering::SeqCst);
    assert!(window.revalidate(session, 20));
    assert_eq!(answer(&mut window, 20)["stale"], true);
    source.revision.store(3, Ordering::SeqCst);
    assert!(window.seek(session, 37, 100, 21));
    let moved = answer(&mut window, 21);
    assert_eq!(moved["error"], "");
    assert_eq!(moved["paused"], true);
    let calls = source.calls.lock().unwrap().len();
    assert!(window.seek(session, 37, 100, 22));
    let waiting = answer(&mut window, 22);
    assert_eq!(source.calls.lock().unwrap().len(), calls, "a waiting collection reads nothing again");
    assert_eq!(waiting["error"], "");
    assert!(window.revalidate(session, 23));
    let adopted = answer(&mut window, 23);
    assert_eq!(adopted["stale"], true);
    assert!(adopted.get("paused").is_none());
    assert!(window.seek(session, 37, 100, 24));
    let read = answer(&mut window, 24);
    assert_eq!(read["error"], "");
    assert_eq!(read["page"]["first"], 37);
}

/// A quiet adoption that read every loaded page again is as sure as a full read: a reopen
/// keeps the collection and the reader's place.
#[test]
fn a_quiet_adoption_that_checked_every_loaded_page_survives_a_reopen() {
    let source = Source::new(4);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert_eq!(read_on(&mut window, session, 3, 2)["knownCount"], 237);
    source.revision.store(2, Ordering::SeqCst);
    assert!(window.revalidate(session, 10));
    assert_eq!(answer(&mut window, 10)["stale"], false);
    window.close(session);
    window.open("fixture native:base", 11);
    let reopened = answer(&mut window, 11);
    assert_eq!(reopened["generation"], initial["generation"]);
    assert_eq!(reopened["knownCount"], 237);
    assert_eq!(reopened["anchorIndex"], 137);
}

/// A mismatch an action found stands: a quiet read neither erases it nor checks the loaded
/// pages again, and its answer keeps saying so until the collection is read anew, which
/// reopening the page does.
#[test]
fn a_mismatch_found_by_an_action_outlives_quiet_reads() {
    let source = Source::new(4);
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window, 1);
    assert!(window.seek(session, 37, 100, 2));
    let second = answer(&mut window, 2);
    source.edited.store(1, Ordering::SeqCst);
    let token = second["page"]["rows"][0]["rowToken"].as_str().unwrap();
    assert!(window.prepare_action(session, token, 3));
    let refused = answer(&mut window, 3);
    assert_eq!(refused["stale"], true);
    assert!(refused.get("action").is_none());
    for request in [4, 5] {
        let calls = source.calls.lock().unwrap().len();
        assert!(window.revalidate(session, request));
        let quiet = answer(&mut window, request);
        assert_eq!(source.calls.lock().unwrap().len(), calls + 1, "only the first page is read");
        assert_eq!(quiet["generation"], initial["generation"]);
        assert_eq!(quiet["knownCount"], 137);
        assert_eq!(quiet["stale"], true);
        assert!(quiet["error"].as_str().unwrap().contains("Reload"));
        assert_eq!(quiet["hasMore"], false);
    }
    window.close(session);
    window.open("fixture native:base", 6);
    let reopened = answer(&mut window, 6);
    assert_ne!(reopened["generation"], initial["generation"]);
    assert_eq!(reopened["stale"], false);
    assert_eq!(reopened["error"], "");
}

/// With no rows shown yet, a quiet read starts the collection as an open does.
#[test]
fn a_quiet_read_with_no_rows_shown_starts_the_collection() {
    let source = Source::new(2);
    source.personal.store(true, Ordering::SeqCst);
    *source.blocked.lock().unwrap() = true;
    let (_directory, mut window, catalog) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    until(|| source.active.load(Ordering::SeqCst) == 1);
    catalog.expire_personal_pages("fixture");
    source.release();
    assert_eq!(answer(&mut window, 1)["knownCount"], 0);
    assert!(window.revalidate(session, 2));
    let first = answer(&mut window, 2);
    assert_eq!(first["knownCount"], 37);
    assert_eq!(first["stale"], false);
}

#[test]
fn source_events_and_public_history_preserve_the_large_visible_window() {
    let source = Source::new(14);
    let (_directory, mut window, catalog) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let mut visible = answer(&mut window, 1);
    for request in 2..=12 {
        let first = visible["knownCount"].as_u64().unwrap() as usize;
        assert!(window.seek(session, first, 100, request));
        visible = answer(&mut window, request);
    }
    assert_eq!(visible["knownCount"], 1137);
    assert_eq!(visible["anchorIndex"], 1037);
    catalog.collection_epochs("other");
    let events: [fn(&Catalog); 6] = [
        |catalog| catalog.expire_personal_pages("other"),
        |catalog| catalog.expire_native_pages("other"),
        |catalog| catalog.mark_native_favorite("other", "track:0:0", true),
        |catalog| catalog.set_source_states([("other".into(), false)]),
        |catalog| catalog.forget_plugin("other"),
        |catalog| catalog.expire_personal_pages("fixture"),
    ];
    for (at, event) in events.into_iter().enumerate() {
        event(&catalog);
        let request = 20 + at as u64;
        assert!(window.refresh(session, false, request));
        let after = answer(&mut window, request);
        for field in [
            "knownCount",
            "anchorIndex",
            "generation",
            "dataRevision",
            "page",
        ] {
            assert_eq!(
                after[field], visible[field],
                "unrelated event {at} preserves {field}"
            );
        }
        assert_eq!(after["stale"], false);
    }
    // The same scope check applies to history arriving during a continuation.
    *source.blocked.lock().unwrap() = true;
    assert!(window.seek(session, 1137, 100, 30));
    until(|| source.active.load(Ordering::SeqCst) == 1);
    catalog.expire_personal_pages("fixture");
    catalog.expire_native_pages("other");
    source.release();
    let continued = answer(&mut window, 30);
    assert_eq!(continued["knownCount"], 1237);
    assert_eq!(continued["anchorIndex"], 1137);
    assert_eq!(continued["generation"], visible["generation"]);
    assert_eq!(continued["stale"], false);
}

#[test]
fn personal_history_and_same_source_mutations_retire_their_own_tokens() {
    let source = Source::new(3);
    source.personal.store(true, Ordering::SeqCst);
    let (_directory, mut window, catalog) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    let mut current = answer(&mut window, 1);
    let events: [fn(&Catalog); 5] = [
        |catalog| catalog.expire_personal_pages("fixture"),
        |catalog| catalog.expire_native_pages("fixture"),
        |catalog| catalog.mark_native_favorite("fixture", "track:0:0", true),
        |catalog| catalog.set_source_states([("fixture".into(), false)]),
        |catalog| catalog.forget_plugin("fixture"),
    ];
    for (at, event) in events.into_iter().enumerate() {
        let request = 10 + at as u64 * 3;
        assert!(window.seek(session, 37, 100, request));
        assert_eq!(answer(&mut window, request)["knownCount"], 137);
        event(&catalog);
        assert!(window.prepare_action(
            session,
            current["page"]["rows"][0]["rowToken"].as_str().unwrap(),
            request + 1
        ));
        let retired = answer(&mut window, request + 1);
        assert_eq!(retired["stale"], true);
        assert!(retired.get("action").is_none());
        catalog.set_source_states([("fixture".into(), true)]);
        assert!(window.refresh(session, false, request + 2));
        let refreshed = answer(&mut window, request + 2);
        assert_ne!(refreshed["generation"], current["generation"]);
        assert_eq!(refreshed["knownCount"], 37);
        current = refreshed;
    }
    // The persisted query still scopes history after reopening its window: its rows are
    // shown as read, paging waits, a row's action is refused, and a full read starts over.
    window.close(session);
    let reopened = window.open("fixture native:base", 40);
    current = answer(&mut window, 40);
    catalog.expire_personal_pages("fixture");
    assert!(window.seek(reopened, 0, 100, 41));
    let shown = answer(&mut window, 41);
    assert_eq!(shown["page"]["first"], 0);
    assert_eq!(shown["paused"], true);
    assert_eq!(shown["error"], "");
    assert!(window.prepare_action(
        reopened,
        current["page"]["rows"][0]["rowToken"].as_str().unwrap(),
        42
    ));
    assert_eq!(answer(&mut window, 42)["stale"], true);
    assert!(window.refresh(reopened, false, 43));
    assert_ne!(answer(&mut window, 43)["generation"], current["generation"]);
}

#[test]
fn initial_personal_response_checks_history_changes_during_its_rpc() {
    let source = Source::new(2);
    source.personal.store(true, Ordering::SeqCst);
    *source.blocked.lock().unwrap() = true;
    let (_directory, mut window, catalog) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    until(|| source.active.load(Ordering::SeqCst) == 1);
    catalog.expire_personal_pages("fixture");
    source.release();
    let stale = answer(&mut window, 1);
    assert_eq!(stale["stale"], true);
    assert_eq!(stale["knownCount"], 0);
    assert!(stale.get("page").is_none());
    assert!(window.refresh(session, false, 2));
    assert_eq!(answer(&mut window, 2)["knownCount"], 37);
}

#[test]
fn close_cancels_two_coalesced_requests_without_polling_or_an_extra_rpc() {
    let source = Source::new(4);
    *source.blocked.lock().unwrap() = true;
    let (_directory, mut window, _) = window(source.clone());
    let session = window.open("fixture native:base", 1);
    until(|| source.active.load(Ordering::SeqCst) == 1);
    for request in 2..100 {
        assert!(window.seek(session, 0, 100, request));
    }
    assert!(window.refresh(session, false, 100));
    assert!(!window.prepare_action(session, "invalid", 101));
    assert_eq!(window.broker.shared.lock().pending.len(), 2);
    window.close(session);
    source.release();
    until(|| !window.broker.shared.lock().working);
    assert!(window.poll().is_none());
    assert_eq!(source.calls.lock().unwrap().len(), 1);
    assert!(window.broker.shared.lock().pending.is_empty());
}

#[test]
fn runtime_changes_during_rpc_and_old_handles_cannot_publish_into_new_sessions() {
    let source = Source::new(2);
    let (_directory, mut old, _) = window(source.clone());
    let first_session = old.open("fixture native:base", 1);
    answer(&mut old, 1);
    *source.blocked.lock().unwrap() = true;
    assert!(old.seek(first_session, 37, 100, 2));
    until(|| source.active.load(Ordering::SeqCst) == 1);
    source.generation.store(2, Ordering::SeqCst);
    source.release();
    // A move is no change: nothing is appended, and paging waits for a quiet read.
    let moved = answer(&mut old, 2);
    assert_eq!(moved["stale"], false);
    assert_eq!(moved["error"], "");
    assert_eq!(moved["paused"], true);
    assert_eq!(moved["knownCount"], 37);
    let mut next = NativeCollectionWindow {
        broker: old.broker.clone(),
        session: 0,
    };
    let new_session = next.open("fixture native:base", 3);
    old.close(first_session);
    let value = answer(&mut next, 3);
    assert_eq!(value["sessionId"], new_session);
    assert!(old.poll().is_none());
}

#[test]
fn ten_thousand_four_kib_cursors_stay_on_disk_with_bounded_checkpoints_and_journal() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("collections.sqlite");
    let store = store::Store::open(&path).unwrap();
    // This storage-layout test measures pages and journals, not fsync latency.
    store.db.pragma_update(None, "synchronous", "OFF").unwrap();
    let mut query = store.open_query("large", query()).unwrap();
    for ordinal in 0..10_000 {
        let reference = cursor(ordinal);
        let next = (ordinal + 1 < 10_000).then(|| cursor(ordinal + 1));
        let page = store::Page {
            ordinal,
            first: ordinal * 100,
            count: 100,
            reference: None,
            hash: projection::hash(format!("page {ordinal}").as_bytes()),
            next_hash: next.as_ref().map(|next| projection::hash(next.as_bytes())),
        };
        query.known += 100;
        query.pages += 1;
        query.next = next;
        store.append(&query, &reference, &page).unwrap();
    }
    let (count, bytes): (i64, i64) = store
        .db
        .query_row(
            "SELECT count(request_ref),sum(length(request_ref)) FROM pages",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((count, bytes), (1250, 1250 * 4096));
    assert_eq!(query.known, 1_000_000);
    for ordinal in [0, 1000, 9999] {
        let page = store
            .containing(&query, ordinal * 100 + 99)
            .unwrap()
            .unwrap();
        assert_eq!(page.ordinal, ordinal);
        let checkpoint = store.checkpoint(&query, ordinal).unwrap();
        assert!(ordinal - checkpoint.ordinal < store::CHECKPOINT);
        assert_eq!(checkpoint.reference.unwrap(), cursor(ordinal / 8 * 8));
    }
    assert_eq!(
        store
            .db
            .query_row("PRAGMA cache_size", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        -512
    );
    assert!(std::fs::metadata(&path).unwrap().len() <= 31 * 1024 * 1024);
    let tx = store.db.unchecked_transaction().unwrap();
    tx.execute("UPDATE pages SET content_hash=upper(content_hash)", [])
        .unwrap();
    let journal = path.with_file_name("collections.sqlite-journal");
    let journal_bytes = std::fs::metadata(journal).map_or(0, |meta| meta.len());
    assert!(std::fs::metadata(&path).unwrap().len() + journal_bytes <= 64 * 1024 * 1024);
    tx.rollback().unwrap();
}

#[test]
fn full_cache_evicts_closed_queries_before_rejecting_the_active_window() {
    let directory = tempfile::tempdir().unwrap();
    let store = store::Store::open(&directory.path().join("collections.sqlite")).unwrap();
    store.db.pragma_update(None, "max_page_count", 128).unwrap();
    let old = store.open_query("old", query()).unwrap();
    for first in 0..6 {
        store
            .cache(
                &old,
                &json!({"first":first,"count":1,"rows":[{"title":"x".repeat(60_000)}]}),
            )
            .unwrap();
    }
    let active = store.open_query("active", query()).unwrap();
    store
        .cache(
            &active,
            &json!({"first":0,"count":1,"rows":[{"title":"y".repeat(400_000)}]}),
        )
        .unwrap();
    assert_eq!(
        store
            .db
            .query_row(
                "SELECT count(*) FROM queries WHERE id=?1",
                [old.id],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        store.cached(&active, 0).unwrap().unwrap()["rows"][0]["title"]
            .as_str()
            .unwrap()
            .len(),
        400_000
    );
    let (count, bytes): (i64, i64) = store
        .db
        .query_row("SELECT count(*),sum(bytes) FROM projections", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert!(count <= 8 && bytes <= CACHE_BYTES as i64);
}

#[test]
fn query_filters_have_separate_tokens_and_cursor_cycles_preserve_the_known_prefix() {
    let source = Source::new(3);
    let (_directory, mut window, _) = window(source.clone());
    let key = crate::native_page_request::route(
        "fixture",
        "base",
        json!({"filters":{"genre":"Metal"},"order":"title","limit":37}),
        "collection",
    );
    window.open(&key, 1);
    let first = answer(&mut window, 1);
    assert_eq!(
        first["header"]["base_key"],
        crate::native_page_request::route("fixture", "base", json!({}), "collection")
    );
    assert_eq!(source.calls.lock().unwrap()[0]["filters"]["genre"], "Metal");
    assert_eq!(source.calls.lock().unwrap()[0]["limit"], 37);
    let different = crate::native_page_request::route(
        "fixture",
        "base",
        json!({"filters":{"genre":"Jazz"},"order":"title"}),
        "collection",
    );
    let session = window.open(&different, 2);
    let second = answer(&mut window, 2);
    assert_eq!(second["header"]["base_key"], first["header"]["base_key"]);
    assert_ne!(
        first["page"]["rows"][0]["rowToken"],
        second["page"]["rows"][0]["rowToken"]
    );
    source.repeat.store(true, Ordering::SeqCst);
    assert!(window.seek(session, 37, 100, 3));
    let failed = answer(&mut window, 3);
    assert_eq!(failed["knownCount"], 37);
    assert!(failed["error"].as_str().unwrap().contains("repeated"));
}

#[test]
fn cached_projections_are_lru_and_error_envelopes_keep_the_same_byte_bound() {
    let directory = tempfile::tempdir().unwrap();
    let store = store::Store::open(&directory.path().join("collections.sqlite")).unwrap();
    let query = store.open_query("cache", query()).unwrap();
    for first in 0..8 {
        store
            .cache(
                &query,
                &json!({"first":first,"count":1,"rows":[{"title":"x".repeat(1000)}]}),
            )
            .unwrap();
    }
    assert!(store.cached(&query, 0).unwrap().is_some());
    store
        .cache(&query, &json!({"first":8,"count":1,"rows":[{}]}))
        .unwrap();
    assert!(store.cached(&query, 0).unwrap().is_some());
    assert!(store.cached(&query, 1).unwrap().is_none());
    let count: i64 = store
        .db
        .query_row("SELECT count(*) FROM projections", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 8);
    let chunk = json!({"pageIdentity":"test","first":0,"count":100,"rows":vec![json!({"title":"x".repeat(6000)});100]});
    let document =
        json!({"sessionId":1,"requestId":1,"error":"界".repeat(512),"header":{"title":"Cached"}});
    let projected = projection::cached_document(document, &chunk, 0, 100).unwrap();
    assert!(projected.to_string().len() <= CHUNK_BYTES);
    assert!(projected["page"]["count"].as_u64().unwrap() < 100);
    assert_eq!(projected["page"]["nextOffset"], projected["page"]["count"]);
}

#[test]
fn collection_tabs_use_validated_host_routes_and_keep_queries_opaque() {
    let page = json!({"title":"Library","show_tabs":true,"tabs":[
        {"title":"All","ref":"opaque:all","active":true},
        {"title":"Records","ref":"opaque:records"}]});
    let header = projection::header(&page, &query()).unwrap();
    assert_eq!(header["show_tabs"], true);
    assert_eq!(header["tabs"][0]["active"], true);
    assert_eq!(header["tabs"][1]["key"], crate::native_page_request::route("fixture", "opaque:records", json!({}), "collection"));
    for invalid in [json!(true), json!([{"title":"All","ref":"bad ref"}]),
        json!([{"title":"All","ref":"valid"},{"title":"Again","ref":"valid"}]),
        json!([{"title":"bad\ntitle","ref":"valid"}]),
        json!([{"title":"x".repeat(257),"ref":"valid"}]),
        json!(vec![json!({"title":"All","ref":"valid"});33])] {
        let mut malformed = page.clone(); malformed["tabs"] = invalid;
        assert!(projection::header(&malformed, &query()).is_err());
    }
    let mut hidden = page; hidden["show_tabs"] = json!(false);
    assert_eq!(projection::header(&hidden, &query()).unwrap()["show_tabs"], false);
    hidden["show_tabs"] = json!("true");
    assert_eq!(projection::header(&hidden, &query()).unwrap()["show_tabs"], false);
}

#[test]
fn fallback_metadata_is_finite_and_preserves_real_image_addresses() {
    for glyph in [json!("user-star"), json!("disc"), json!("award"), json!("http://invalid"), json!({"name":"disc"}), json!(null)] {
        let item = json!({"kind":"label","ref":"label:one","image":"https://images.invalid/real.jpg","image_fallback":glyph});
        let row = projection::row(&item,"token".into(),"");
        assert_eq!(row["image"], item["image"]);
        assert_eq!(row["ref"], item["ref"]);
        let expected = glyph.as_str().filter(|glyph| ["user-star","disc","award"].contains(glyph)).unwrap_or_default();
        assert_eq!(row["image_fallback"], expected);
    }
}

#[test]
fn preview_keeps_one_page_while_another_action_runs_and_close_releases_both() {
    let (_directory, mut window, catalog) = window(Source::new(2));
    let session = window.open("fixture native:base", 1);
    let initial = answer(&mut window,1);
    let token = initial["page"]["rows"][0]["rowToken"].as_str().unwrap();
    assert!(window.prepare_action(session,token,2));
    let first = answer(&mut window,2);
    let lease = first["action"]["lease"].as_u64().unwrap();
    let key = first["action"]["key"].as_str().unwrap();
    assert!(!window.pin_action(session+1,lease));
    assert!(!window.pin_action(session,lease+1));
    assert!(window.pin_action(session,lease));
    assert!(window.broker.shared.lock().action.is_none());
    assert!(window.prepare_action(session,token,3));
    let second = answer(&mut window,3);
    assert!(catalog.stored_shelf(key).is_some());
    window.release_action(second["action"]["lease"].as_u64().unwrap());
    assert!(catalog.stored_shelf(key).is_some());
    window.close(session);
    assert!(catalog.stored_shelf(key).is_none());
    assert!(window.broker.shared.lock().preview.is_none());
    assert!(window.broker.shared.lock().action.is_none());
}

#[test]
fn collection_entity_headers_keep_fallback_and_images_with_no_private_payload() {
    let mut page=json!({"header":{"kind":"award","ref":"opaque:award","title":"Award","image_fallback":"award","image":"https://images.invalid/real.jpg","private":"secret","_host":{"card_id":123},"plugin":"untrusted"}});
    let header=projection::header(&page,&query()).unwrap();
    assert_eq!(header["entity"]["image_fallback"],"award");
    assert_eq!(header["entity"]["image"],page["header"]["image"]);
    assert_eq!(header["entity"]["plugin"],"fixture");
    for key in ["private","_host","rowToken"] { assert!(header["entity"].get(key).is_none()); }
    let mut empty=page.clone(); empty["header"]=json!({});
    assert!(projection::header(&empty,&query()).unwrap().get("entity").is_none());
    page["header"]["ref"]=json!("bad ref");
    assert!(projection::header(&page,&query()).is_err());
}

#[test]
fn a_list_row_keeps_the_fields_a_list_shows() {
    let item = json!({"kind":"track","ref":"track:1","title":"Song","album":"Record","album_ref":"album:9",
        "genre":"Jazz","release_date":"1999-01-01","explicit":true,"hires":true,"added_at":1700000000,
        "quality":{"codec":"flac","bits":24,"rate":96000}});
    let row = projection::row(&item, "token".into(), "demo");
    for field in ["album", "album_ref", "genre", "release_date", "explicit", "hires", "added_at"] {
        assert_eq!(row[field], item[field], "{field}");
    }
    let quality = crate::quality::Quality::of_codec("flac", Some(24), Some(96000));
    assert_eq!(row["quality_tier"], 3);
    assert_eq!(row["quality_label"], quality.short());
    let bad = json!({"kind":"track","ref":"track:1","album_ref":"not a ref with spaces"});
    assert!(projection::row(&bad, "token".into(), "demo").get("album_ref").is_none());
    assert!(projection::row(&bad, "token".into(), "demo").get("quality_tier").is_none());
}

#[test]
fn a_track_row_carries_its_queue_entry() {
    let track = json!({"kind":"track","ref":"track:1","title":"Song"});
    assert_eq!(projection::row(&track, "token".into(), "demo")["path"], crate::source_opener::entry_of("demo", "track:1"));
    let album = json!({"kind":"album","ref":"album:1","title":"Record"});
    assert!(projection::row(&album, "token".into(), "demo").get("path").is_none());
    let bad = json!({"kind":"track","ref":"not a ref with spaces","title":"Song"});
    assert!(projection::row(&bad, "token".into(), "demo").get("path").is_none());
    assert!(projection::row(&track, "token".into(), "").get("path").is_none());
}

#[test]
fn a_header_keeps_its_kinds_and_drops_bad_ones() {
    let header = |kinds: Value| projection::header(&json!({"title":"T","kinds":kinds}), &query()).unwrap();
    assert_eq!(header(json!(["track"]))["kinds"], json!(["track"]));
    assert!(header(json!("track")).get("kinds").is_none());
    assert!(header(json!(vec!["track"; 17])).get("kinds").is_none());
}
