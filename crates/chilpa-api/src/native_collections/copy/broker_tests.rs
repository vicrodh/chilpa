//! The broker and its facade against a fake source: filters, rows, actions,
//! whole-list play, leaving a page, and the life of its two threads.
use super::super::worker::{Failure, PageSource};
use super::broker::{FAILED, Shared};
use super::store::CopyStore;
use super::{CopyBroker, NativeCollectionCopy, normalize};
use crate::source_catalog::{Catalog, collection_window::ready_test_catalog};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const ROUTE: &str = "fixture native:base";

/// A collection of fixed items served in pages; one page can be held back.
struct Fixture {
    items: Mutex<Vec<Value>>,
    size: usize,
    revision: Mutex<Option<u64>>,
    generation: AtomicU64,
    calls: AtomicUsize,
    hold: Mutex<Option<usize>>,
    waiting: AtomicBool,
    wake: Condvar,
}

impl Fixture {
    fn new(items: Vec<Value>, size: usize) -> Arc<Self> {
        Arc::new(Self {
            items: Mutex::new(items),
            size,
            revision: Mutex::new(Some(1)),
            generation: AtomicU64::new(1),
            calls: AtomicUsize::new(0),
            hold: Mutex::new(None),
            waiting: AtomicBool::new(false),
            wake: Condvar::new(),
        })
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
    fn hold(&self, page: usize) {
        *self.hold.lock().unwrap() = Some(page);
    }
    fn release(&self) {
        *self.hold.lock().unwrap() = None;
        self.wake.notify_all();
    }
}

impl PageSource for Fixture {
    fn generation(&self, _: &str) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
    fn page(&self, _: &str, params: Value) -> Result<Value, Failure> {
        let reference = params["ref"].as_str().unwrap();
        let page = match reference.strip_prefix("page:") {
            Some(number) => number.parse::<usize>().unwrap(),
            None => 0,
        };
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut hold = self.hold.lock().unwrap();
        while *hold == Some(page) {
            self.waiting.store(true, Ordering::SeqCst);
            hold = self.wake.wait(hold).unwrap();
        }
        self.waiting.store(false, Ordering::SeqCst);
        drop(hold);
        let items = self.items.lock().unwrap();
        let first = page * self.size;
        let last = (first + self.size).min(items.len());
        let more = last < items.len();
        Ok(json!({"layout":"collection","title":"Fixture","items":items[first..last],
            "revision":*self.revision.lock().unwrap(),"next":more.then(|| format!("page:{}", page + 1)),
            "updating":false,"request_pending":false}))
    }
}

fn track(n: usize, artist: &str) -> Value {
    json!({"kind":"track","ref":format!("track:{n}"),"title":format!("Song {n}"),"artist":artist,
        "album":"Album","favorite":n % 3 == 0,"available":true,"duration_ms":1000})
}

fn tracks(artists: &[&str]) -> Vec<Value> {
    artists.iter().enumerate().map(|(n, artist)| track(n, artist)).collect()
}

fn until(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < end, "the collection copy timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A page's view of the copy: every reply it has seen, read in order.
struct View {
    copy: NativeCollectionCopy,
    seen: Vec<Value>,
    read: usize,
}

impl View {
    fn wait(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            while self.read < self.seen.len() {
                let reply = self.seen[self.read].clone();
                self.read += 1;
                if wanted(&reply) {
                    return reply;
                }
            }
            assert!(Instant::now() < end, "no matching reply in {:?}", self.seen);
            self.seen.extend(self.copy.poll());
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    /// Marks every reply so far as read, so a later wait sees only new ones.
    fn skip(&mut self) {
        self.seen.extend(self.copy.poll());
        self.read = self.seen.len();
    }
    fn answer(&mut self, request: u64) -> Value {
        self.wait(|reply| reply["request"] == request)
    }
    fn complete(&mut self) -> Value {
        self.wait(|reply| reply["kind"] == "progress" && reply["complete"] == true)
    }
    fn count(&mut self, filters: Value, request: u64) -> u64 {
        self.copy.select(ROUTE, &filters, request);
        let reply = self.answer(request);
        assert_eq!(reply["kind"], "select", "{reply}");
        reply["count"].as_u64().unwrap()
    }
}

struct Setup {
    dir: tempfile::TempDir,
    source: Arc<Fixture>,
    catalog: Arc<Catalog>,
    broker: Arc<CopyBroker>,
}

fn open(dir: &Path, source: &Arc<Fixture>, catalog: &Arc<Catalog>, boot: &str) -> Arc<CopyBroker> {
    CopyBroker::with_source(source.clone(), catalog.clone(), dir.join("copies.sqlite"), boot.into())
}

fn setup(items: Vec<Value>, size: usize) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let source = Fixture::new(items, size);
    let catalog = ready_test_catalog();
    let broker = open(dir.path(), &source, &catalog, "boot");
    Setup { dir, source, catalog, broker }
}

impl Setup {
    fn view(&self) -> View {
        View { copy: NativeCollectionCopy::new(self.broker.clone()), seen: Vec::new(), read: 0 }
    }
    fn walked(&self) -> View {
        let mut view = self.view();
        view.copy.fill(ROUTE, true);
        view.complete();
        view
    }
    fn idle(&self) {
        until(|| self.broker.idle());
    }
}

/// Holds the reader inside a `select`, between its count and its reply,
/// until opened.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    wake: Condvar,
    entered: AtomicBool,
}

impl Gate {
    fn shut(broker: &CopyBroker) -> Arc<Self> {
        let gate = Arc::new(Self::default());
        let held = gate.clone();
        *broker.shared.hook.lock().unwrap() = Some(Arc::new(move |_: &Shared| {
            held.entered.store(true, Ordering::SeqCst);
            let mut open = held.open.lock().unwrap();
            while !*open {
                open = held.wake.wait(open).unwrap();
            }
        }));
        gate
    }
    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.wake.notify_all();
    }
}

fn paths(catalog: &Catalog, key: &str) -> Vec<String> {
    catalog.shelf_tracks(key).into_iter().map(|(track, _)| track.path).collect()
}

fn entries(numbers: &[usize]) -> Vec<String> {
    numbers.iter().map(|n| crate::source_opener::entry_of("fixture", &format!("track:{n}"))).collect()
}

#[test]
fn select_counts_the_filtered_rows_and_recounts_as_the_walk_adds() {
    let artists: Vec<&str> = (0..250).map(|n| if n % 2 == 1 { "B" } else { "A" }).collect();
    let setup = setup(tracks(&artists), 100);
    let mut view = setup.view();
    assert_eq!(view.count(json!({"artist":["B"]}), 1), 0);
    setup.source.hold(1);
    view.copy.fill(ROUTE, true);
    until(|| setup.source.waiting.load(Ordering::SeqCst));
    let partial = view.wait(|reply| reply["kind"] == "select" && reply["request"] == 0);
    assert_eq!(partial["count"], 50);
    setup.source.release();
    // The last count may come before or after the last progress.
    let full = view.wait(|reply| reply["kind"] == "select" && reply["count"] == 125);
    assert!(full["revision"].as_u64() > partial["revision"].as_u64());
}

#[test]
fn favorite_filters_accept_keys_or_a_boolean() {
    assert_eq!(normalize(&json!({"favorite":["true"]}))["favorite"], true);
    assert_eq!(normalize(&json!({"favorite":["false"]}))["favorite"], false);
    assert!(normalize(&json!({"favorite":["true","false"]})).get("favorite").is_none());
    assert!(normalize(&json!({"source":["x"],"artist":[1,"B"]})).get("source").is_none());
    let setup = setup(tracks(&["A", "B", "A", "B", "A", "B"]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"favorite":["true"]}), 1), 2);
    assert_eq!(view.count(json!({"favorite":true}), 2), 2);
    assert_eq!(view.count(json!({"favorite":["false"]}), 3), 4);
    assert_eq!(view.count(json!({"favorite":["true","false"]}), 4), 6);
}

#[test]
fn rows_carry_their_copy_token_and_position() {
    let setup = setup(tracks(&["A", "B", "A", "B", "A", "B"]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"artist":["B"]}), 1), 3);
    view.copy.rows(1, 2, 2);
    let reply = view.answer(2);
    assert_eq!(reply["kind"], "rows");
    assert_eq!(reply["first"], 1);
    let rows = reply["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["position"], 3);
    assert_eq!(rows[0]["rowToken"], "copy:3");
    assert_eq!(rows[0]["title"], "Song 3");
    assert_eq!(rows[1]["rowToken"], "copy:5");
    view.copy.column("artist", "", "", 3);
    let column = view.answer(3);
    assert_eq!(column["kind"], "column");
    assert_eq!(column["items"][0]["key"], "A");
    assert_eq!(column["items"][0]["count"], 3);
}

#[test]
fn an_action_on_a_copy_row_adopts_that_item() {
    let mut items = tracks(&["A", "B", "A", "B"]);
    items[2] = json!({"kind":"album","ref":"album:2","title":"Album 2","artist":"A"});
    let setup = setup(items, 100);
    let mut view = setup.walked();
    view.copy.action(2, "album:2", 7, 1);
    let reply = view.answer(1);
    assert_eq!(reply["kind"], "action", "{reply}");
    let reply = &reply["action"];
    assert_eq!(reply["key"], "fixture _collection-action:7");
    assert_eq!(reply["ref"], "album:2");
    assert_ne!(reply["cardId"], 0);
    assert!(setup.catalog.stored_shelf("fixture _collection-action:7").is_some());
    view.copy.action(1, "track:1", 8, 2);
    let track = view.answer(2)["action"].clone();
    assert_eq!(track["trackRow"], 0);
    assert_eq!(track["ref"], "track:1");
    assert!(setup.catalog.stored_shelf("fixture _collection-action:7").is_none(), "the next action ends the last lease");
    view.copy.release_action();
    assert!(setup.catalog.stored_shelf("fixture _collection-action:8").is_none());
}

#[test]
fn a_list_play_queues_the_filtered_tracks_from_the_chosen_one() {
    let setup = setup(tracks(&["A", "B", "A", "B", "B", "B"]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"artist":["B"]}), 1), 4);
    view.copy.list_play(4, "track:4", 9, 2);
    let reply = view.answer(2);
    assert_eq!(reply["kind"], "play", "{reply}");
    let reply = &reply["action"];
    assert_eq!(reply["listed"], true);
    assert_eq!(reply["trackRow"], 2);
    assert_eq!(reply["ref"], "track:4");
    assert_eq!(reply["title"], "Song 4");
    let key = "fixture _collection-action:9";
    assert_eq!(reply["key"], key);
    assert_eq!(paths(&setup.catalog, key), entries(&[1, 3, 4, 5]));
    view.copy.close();
    assert!(setup.catalog.stored_shelf(key).is_none(), "closing the page ends its lease");
}

#[test]
fn a_list_play_with_a_half_walked_copy_queues_what_is_loaded() {
    let setup = setup(tracks(&["B"; 250]), 100);
    let mut view = setup.view();
    setup.source.hold(1);
    view.copy.fill(ROUTE, true);
    until(|| setup.source.waiting.load(Ordering::SeqCst));
    view.wait(|reply| reply["kind"] == "progress" && reply["loaded"] == 100);
    assert_eq!(view.count(json!({}), 1), 100);
    view.copy.list_play(50, "track:50", 3, 2);
    let reply = view.answer(2);
    assert_eq!(reply["kind"], "play", "{reply}");
    assert_eq!(reply["action"]["trackRow"], 50);
    assert_eq!(paths(&setup.catalog, "fixture _collection-action:3").len(), 100);
    setup.source.release();
}

#[test]
fn a_list_play_on_a_stale_position_answers_stale() {
    let setup = setup(tracks(&["A", "B", "A", "B", "B", "B"]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"artist":["B"]}), 1), 4);
    for (request, position, reference) in [(2, 4, "track:9"), (3, 99, "track:99"), (4, 0, "track:0")] {
        view.copy.list_play(position, reference, request, request);
        let reply = view.answer(request);
        assert_eq!(reply["kind"], "error", "{reply}");
        assert_eq!(reply["message"], "stale");
        assert!(setup.catalog.stored_shelf(&format!("fixture _collection-action:{request}")).is_none());
    }
}

#[test]
fn leaving_stops_the_walk_after_the_page_in_flight() {
    for leave in ["close", "fill"] {
        let setup = setup(tracks(&["A"; 500]), 100);
        let mut view = setup.view();
        setup.source.hold(1);
        view.copy.fill(ROUTE, true);
        until(|| setup.source.waiting.load(Ordering::SeqCst));
        if leave == "close" {
            view.copy.close();
        } else {
            view.copy.fill(ROUTE, false);
        }
        setup.source.release();
        setup.idle();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(setup.source.calls(), 2, "{leave} asked for no page past the one in flight");
    }
}

#[test]
fn a_second_page_on_the_same_route_keeps_the_walk() {
    let setup = setup(tracks(&["A"; 500]), 100);
    let (mut first, mut second) = (setup.view(), setup.view());
    setup.source.hold(1);
    first.copy.fill(ROUTE, true);
    until(|| setup.source.waiting.load(Ordering::SeqCst));
    second.copy.fill(ROUTE, true);
    first.copy.close();
    setup.source.release();
    let done = second.complete();
    assert_eq!(done["loaded"], 500);
    assert_eq!(setup.source.calls(), 5);
}

#[test]
fn walking_again_keeps_the_old_rows_until_each_is_replaced() {
    let setup = setup(tracks(&["B"; 300]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"artist":["B"]}), 1), 300);
    view.skip();
    setup.catalog.expire_native_pages("fixture");
    setup.source.hold(1);
    assert!(view.copy.walking(), "the page's poll path walks the changed collection again");
    until(|| setup.source.waiting.load(Ordering::SeqCst));
    assert_eq!(setup.source.calls(), 3 + 2);
    assert!(view.count(json!({"artist":["B"]}), 2) >= 300);
    setup.source.release();
    view.complete();
    assert_eq!(setup.source.calls(), 3 + 3);
    assert_eq!(view.count(json!({"artist":["B"]}), 3), 300);
    for reply in view.seen.iter().filter(|reply| reply["kind"] == "select") {
        if reply["request"] != 1 {
            assert!(reply["count"].as_u64().unwrap() >= 300, "{reply}");
        }
    }
}

#[test]
fn a_copy_without_revision_is_walked_again_after_a_restart() {
    let setup = setup(tracks(&["A"; 250]), 100);
    *setup.source.revision.lock().unwrap() = None;
    let mut view = setup.walked();
    assert_eq!(setup.source.calls(), 3);
    view.copy.fill(ROUTE, false);
    view.copy.fill(ROUTE, true);
    view.complete();
    assert_eq!(setup.source.calls(), 4, "the same process reuses the copy");
    drop(view);
    let Setup { dir, source, catalog, broker } = setup;
    drop(broker);
    let restarted = open(dir.path(), &source, &catalog, "restarted");
    let mut view = View { copy: NativeCollectionCopy::new(restarted), seen: Vec::new(), read: 0 };
    view.copy.fill(ROUTE, true);
    let done = view.complete();
    assert_eq!(done["loaded"], 250);
    assert_eq!(source.calls(), 4 + 3, "a new boot walks again");
}

#[test]
fn removing_a_plugin_forgets_its_copies() {
    let setup = setup(tracks(&["A"; 5]), 100);
    let mut view = setup.walked();
    let mut other = setup.view();
    other.copy.fill("other native:base", true);
    other.complete();
    assert_eq!(view.count(json!({}), 1), 5);
    setup.broker.forget("fixture");
    assert_eq!(view.count(json!({}), 2), 0);
    let progress = view.wait(|reply| reply["kind"] == "progress" && reply["request"] == 0 && reply["complete"] == false);
    assert_eq!(progress["loaded"], 0);
    other.copy.select("other native:base", &json!({}), 3);
    assert_eq!(other.answer(3)["count"], 5);
}

#[test]
fn removing_a_plugin_never_opens_copies_that_were_never_made() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = crate::Chilpa::new();
    api.forget_collection_copies_at("fixture", &dir.path().join("copies.sqlite"));
    assert!(api.native_copies.is_none());
    assert!(!dir.path().join("copies.sqlite").exists(), "no copy file is made for it");
}

#[test]
fn an_idle_broker_starts_no_thread_until_asked() {
    let setup = setup(tracks(&["A"; 5]), 100);
    let mut view = setup.view();
    assert!(view.copy.poll().is_empty());
    view.copy.close();
    assert_eq!(setup.broker.threads(), 0);
    let mut view = setup.view();
    view.copy.select(ROUTE, &json!({}), 1);
    view.answer(1);
    assert_eq!(setup.broker.threads(), 1, "a select starts only the reader");
    view.copy.fill(ROUTE, true);
    view.complete();
    assert_eq!(setup.broker.threads(), 2);
}

#[test]
fn dropping_the_broker_ends_both_threads() {
    let setup = setup(tracks(&["A"; 500]), 100);
    let mut view = setup.view();
    setup.source.hold(1);
    view.copy.fill(ROUTE, true);
    view.copy.select(ROUTE, &json!({}), 1);
    view.answer(1);
    until(|| setup.source.waiting.load(Ordering::SeqCst));
    let live = setup.broker.live();
    assert_eq!(live.load(Ordering::SeqCst), 2);
    drop(view);
    let Setup { source, broker, .. } = setup;
    drop(broker);
    source.release();
    until(|| live.load(Ordering::SeqCst) == 0);
    assert_eq!(source.calls(), 2);
}

#[test]
fn a_replaced_request_is_answered_replaced() {
    let setup = setup(tracks(&["A", "B", "A", "B", "B", "B"]), 100);
    let mut view = setup.walked();
    let gate = Gate::shut(&setup.broker);
    view.copy.select(ROUTE, &json!({}), 1);
    until(|| gate.entered.load(Ordering::SeqCst));
    view.copy.action(1, "track:1", 21, 2);
    view.copy.list_play(3, "track:3", 22, 3);
    view.copy.action(4, "track:4", 23, 4);
    view.copy.rows(0, 1, 5);
    view.copy.rows(10, 1, 6);
    view.copy.rows(0, 1, 7);
    for (request, first) in [(8, 20), (9, 30), (10, 40)] {
        view.copy.rows(first, 1, request);
    }
    for request in [2, 5, 6] {
        let reply = view.answer(request);
        assert_eq!((reply["kind"].as_str(), reply["message"].as_str()), (Some("error"), Some("replaced")), "{reply}");
    }
    gate.open();
    assert_eq!(view.answer(1)["kind"], "select");
    assert_eq!(view.answer(3)["kind"], "play", "a play does not replace an action");
    assert_eq!(view.answer(4)["kind"], "action");
    for (request, first) in [(7, 0), (8, 20), (9, 30), (10, 40)] {
        let reply = view.answer(request);
        assert_eq!((reply["kind"].as_str(), reply["first"].as_u64()), (Some("rows"), Some(first)), "{reply}");
    }
}

#[test]
fn a_count_for_a_route_left_meanwhile_is_not_sent() {
    let setup = setup(tracks(&["A", "B"]), 100);
    let mut view = setup.walked();
    *setup.broker.shared.hook.lock().unwrap() = Some(Arc::new(|shared: &Shared| {
        for open in shared.lock().sessions.values_mut() {
            open.route = "fixture native:other".into();
        }
    }));
    view.copy.select(ROUTE, &json!({}), 1);
    let reply = view.answer(1);
    assert_eq!((reply["kind"].as_str(), reply["message"].as_str()), (Some("error"), Some("replaced")), "{reply}");
    assert!(setup.broker.shared.lock().sessions.values().all(|open| open.count.is_none()));
}

#[test]
fn a_list_play_stopped_half_way_leaves_no_tracks() {
    let setup = setup(tracks(&["A", "B", "A", "B", "B", "B"]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"artist":["B"]}), 1), 4);
    // Position 0 is a track but not in the filtered list: the play answers stale.
    view.copy.list_play(0, "track:0", 5, 2);
    assert_eq!(view.answer(2)["message"], "stale");
    assert!(setup.catalog.stored_shelf("fixture _collection-action:5").is_none());
    for path in entries(&[1, 3, 4, 5]) {
        assert!(setup.catalog.track_by_path(&path).is_none(), "{path} was reclaimed");
    }
}

#[test]
fn a_panicked_thread_is_started_again() {
    let setup = setup(tracks(&["A", "B"]), 100);
    let mut view = setup.view();
    setup.broker.shared.panic_read.store(true, Ordering::SeqCst);
    view.copy.select(ROUTE, &json!({}), 1);
    let reply = view.answer(1);
    assert_eq!((reply["kind"].as_str(), reply["message"].as_str()), (Some("error"), Some(FAILED)), "{reply}");
    until(|| setup.broker.threads() == 0);
    assert_eq!(view.count(json!({}), 2), 0, "the next request starts a new reader");
    setup.broker.shared.panic_walk.store(true, Ordering::SeqCst);
    view.copy.fill(ROUTE, true);
    let failed = view.wait(|reply| reply["kind"] == "progress" && reply["error"] != "");
    assert_eq!(failed["error"], FAILED);
    until(|| setup.broker.threads() == 1);
    view.copy.fill(ROUTE, true);
    assert_eq!(view.complete()["loaded"], 2, "the next fill starts a new walker");
}

#[test]
fn a_pinned_action_survives_the_next_action_until_its_preview_is_released() {
    let mut items = tracks(&["A", "B", "A", "B"]);
    items[2] = json!({"kind":"album","ref":"album:2","title":"Album 2","artist":"A"});
    let setup = setup(items, 100);
    let mut view = setup.walked();
    view.copy.action(2, "album:2", 7, 1);
    view.answer(1);
    assert!(!view.copy.pin_action(8), "only the lease the page holds is pinned");
    assert!(view.copy.pin_action(7));
    view.copy.action(1, "track:1", 8, 2);
    view.answer(2);
    let pinned = "fixture _collection-action:7";
    assert!(setup.catalog.stored_shelf(pinned).is_some(), "the next action leaves the pinned lease alone");
    view.copy.release_action();
    assert!(setup.catalog.stored_shelf(pinned).is_some(), "releasing the action leaves the preview");
    view.copy.release_preview();
    setup.idle();
    assert!(setup.catalog.stored_shelf(pinned).is_none(), "releasing the preview ends it");
    view.copy.action(1, "track:1", 9, 3);
    view.answer(3);
    assert!(view.copy.pin_action(9));
    view.copy.close();
    assert!(setup.catalog.stored_shelf("fixture _collection-action:9").is_none(), "closing the page ends its preview");
}

#[test]
fn a_page_that_stops_walking_already_holds_the_last_progress() {
    let setup = setup(tracks(&["A"; 250]), 100);
    let mut view = setup.view();
    assert!(!view.copy.walking());
    setup.source.hold(1);
    view.copy.fill(ROUTE, true);
    until(|| setup.source.waiting.load(Ordering::SeqCst));
    assert!(view.copy.walking());
    setup.source.release();
    until(|| !view.copy.walking());
    let replies = view.copy.poll();
    assert!(
        replies.iter().any(|reply| reply["kind"] == "progress" && reply["complete"] == true),
        "the last progress is queued before the walk stops counting as running: {replies:?}"
    );
    view.copy.fill(ROUTE, true);
    view.copy.fill(ROUTE, false);
    assert!(!view.copy.walking(), "leaving the walk stops it for this page at once");
}

#[test]
fn copy_leases_never_meet_the_window_leases() {
    let first = NativeCollectionCopy::lease_id();
    let second = NativeCollectionCopy::lease_id();
    assert!(first >= 1 << 62, "window leases count up from 1 in their own broker");
    assert!(second > first);
}

#[test]
fn an_action_reply_keeps_the_item_kind_apart_from_the_reply_kind() {
    let mut items = tracks(&["A", "B"]);
    items[0] = json!({"kind":"album","ref":"album:0","title":"Album 0","artist":"A"});
    let setup = setup(items, 100);
    let mut view = setup.walked();
    view.copy.action(0, "album:0", 31, 1);
    let album = view.answer(1);
    assert_eq!(album["kind"], "action", "{album}");
    let fields = |reply: &Value| ["lease", "key", "kind", "ref", "trackRow", "cardId", "navigationKey", "title", "artist", "available"]
        .iter()
        .all(|key| reply.get(*key).is_some());
    assert_eq!(album["action"]["kind"], "album");
    assert_eq!(album["action"]["title"], "Album 0");
    assert!(fields(&album["action"]), "the window model's action keys: {album}");
    view.copy.action(1, "track:1", 32, 2);
    let track = view.answer(2);
    assert_eq!(track["action"]["kind"], "track", "{track}");
    assert_eq!(track["action"]["available"], true);
    assert!(fields(&track["action"]), "{track}");
    view.copy.select(ROUTE, &json!({}), 3);
    view.answer(3);
    view.copy.list_play(1, "track:1", 33, 4);
    let play = view.answer(4);
    assert_eq!((play["kind"].as_str(), play["action"]["kind"].as_str()), (Some("play"), Some("track")), "{play}");
    assert!(fields(&play["action"]), "{play}");
}

#[test]
fn an_action_on_a_row_that_moved_answers_stale() {
    let setup = setup(tracks(&["A", "B"]), 100);
    let mut view = setup.walked();
    view.copy.action(1, "track:9", 41, 1);
    let moved = view.answer(1);
    assert_eq!((moved["kind"].as_str(), moved["message"].as_str()), (Some("error"), Some("stale")), "{moved}");
    view.copy.action(7, "track:7", 42, 2);
    let missing = view.answer(2);
    assert_eq!((missing["kind"].as_str(), missing["message"].as_str()), (Some("error"), Some("stale")), "{missing}");
    assert!(setup.catalog.stored_shelf("fixture _collection-action:41").is_none(), "nothing is adopted for a stale row");
}

#[test]
fn walking_again_counts_again_with_the_same_count() {
    let setup = setup(tracks(&["B"; 150]), 100);
    let mut view = setup.walked();
    view.copy.select(ROUTE, &json!({}), 1);
    let first = view.answer(1);
    assert_eq!(first["count"], 150);
    view.skip();
    setup.catalog.expire_native_pages("fixture");
    assert!(view.copy.walking());
    let again = view.wait(|reply| reply["kind"] == "select" && reply["request"] == 0);
    assert_eq!(again["count"], 150, "same count, rows written again: {again}");
    assert!(again["revision"].as_u64() > first["revision"].as_u64());
}

#[test]
fn a_changed_collection_is_walked_again_while_the_page_fills() {
    let setup = setup(tracks(&["A"; 6]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"favorite":true}), 1), 2);
    view.skip();
    let calls = setup.source.calls();
    assert!(!view.copy.walking(), "an unchanged collection is not walked again");
    assert_eq!(setup.source.calls(), calls);
    setup.source.items.lock().unwrap()[3]["favorite"] = json!(false);
    setup.catalog.mark_native_favorite("fixture", "track:3", false);
    assert!(view.copy.walking(), "the page's poll path walks the changed collection again");
    let again = view.wait(|reply| reply["kind"] == "select" && reply["request"] == 0 && reply["count"] == 1);
    assert_eq!(again["count"], 1, "the un-hearted row leaves the filtered count");
    until(|| !view.copy.walking());
    let calls = setup.source.calls();
    assert!(!view.copy.walking(), "one walk per change");
    assert_eq!(setup.source.calls(), calls);
    view.copy.fill(ROUTE, false);
    setup.catalog.expire_native_pages("fixture");
    assert!(!view.copy.walking(), "a page that left the walk is not walked again");
}

#[test]
fn a_select_carries_the_first_window_of_its_rows() {
    let setup = setup(tracks(&["A", "B", "A", "B", "B", "B"]), 100);
    let mut view = setup.walked();
    view.copy.select_at(ROUTE, &json!({"artist":["B"]}), 0, 1);
    let reply = view.answer(1);
    assert_eq!((reply["kind"].as_str(), reply["count"].as_u64(), reply["first"].as_u64()), (Some("select"), Some(4), Some(0)), "{reply}");
    let tokens: Vec<&str> = reply["rows"].as_array().unwrap().iter().map(|row| row["rowToken"].as_str().unwrap()).collect();
    assert_eq!(tokens, ["copy:1", "copy:3", "copy:4", "copy:5"]);
    // A window past the new count reads the last window there is.
    view.copy.select_at(ROUTE, &json!({"artist":["A"]}), 300, 2);
    let reply = view.answer(2);
    assert_eq!((reply["count"].as_u64(), reply["first"].as_u64()), (Some(2), Some(0)), "{reply}");
    assert_eq!(reply["rows"].as_array().unwrap().len(), 2);
}

#[test]
fn exactly_twenty_thousand_rows_are_not_limited() {
    let setup = setup((0..20_000).map(|n| track(n, "A")).collect(), 100);
    let mut view = setup.view();
    view.copy.fill(ROUTE, true);
    let done = view.complete();
    assert_eq!((done["loaded"].as_u64(), done["limited"].as_bool()), (Some(20_000), Some(false)), "{done}");
}

#[test]
fn a_list_play_of_a_row_outside_the_filters_adopts_nothing() {
    let setup = setup(tracks(&["A", "B", "A", "B", "B", "B"]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"artist":["B"]}), 1), 4);
    view.copy.list_play(0, "track:0", 5, 2);
    assert_eq!(view.answer(2)["message"], "stale");
    assert_eq!(setup.broker.shared.lists.load(Ordering::SeqCst), 0, "no list was started for a row the filters leave out");
    view.copy.list_play(1, "track:1", 6, 3);
    assert_eq!(view.answer(3)["kind"], "play");
    assert_eq!(setup.broker.shared.lists.load(Ordering::SeqCst), 1);
}

#[test]
fn a_recount_for_filters_changed_meanwhile_is_not_sent() {
    let setup = setup(tracks(&["A", "B", "A", "B"]), 100);
    let mut view = setup.walked();
    assert_eq!(view.count(json!({"artist":["A"]}), 1), 2);
    setup.idle();
    view.skip();
    let from = view.seen.len();
    *setup.broker.shared.recount_hook.lock().unwrap() = Some(Arc::new(|shared: &Shared| {
        for open in shared.lock().sessions.values_mut() {
            open.filters = normalize(&json!({"artist":["Z"]}));
        }
    }));
    setup.broker.queue(&mut setup.broker.shared.lock(), super::broker::Read::Recount(ROUTE.into()));
    setup.idle();
    view.skip();
    let counts: Vec<&Value> = view.seen[from..].iter().filter(|reply| reply["kind"] == "select" && reply["request"] == 0).collect();
    assert!(counts.is_empty(), "a count for the old filters reached the page: {counts:?}");
}

#[test]
fn a_favorite_toggled_while_no_page_fills_walks_again_after_a_restart() {
    let setup = setup(tracks(&["A"; 250]), 100);
    let view = setup.walked();
    drop(view);
    setup.idle();
    setup.broker.stale("fixture");
    setup.idle();
    let Setup { dir, source, broker, .. } = setup;
    drop(broker);
    let calls = source.calls();
    // A matching revision alone is reused after a restart.
    let restarted = open(dir.path(), &source, &ready_test_catalog(), "restarted");
    let mut view = View { copy: NativeCollectionCopy::new(restarted.clone()), seen: Vec::new(), read: 0 };
    view.copy.fill(ROUTE, true);
    view.complete();
    assert_eq!(source.calls() - calls, 3, "the copy marked stale is walked again");
    drop(view);
    drop(restarted);
    let calls = source.calls();
    let again = open(dir.path(), &source, &ready_test_catalog(), "again");
    let mut view = View { copy: NativeCollectionCopy::new(again), seen: Vec::new(), read: 0 };
    view.copy.fill(ROUTE, true);
    view.complete();
    assert_eq!(source.calls() - calls, 1, "after that walk the copy is reused again");
}

#[test]
fn a_stale_mark_never_makes_a_copy_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = crate::Chilpa::new();
    api.stale_collection_copies_at("fixture", &dir.path().join("copies.sqlite"));
    assert!(api.native_copies.is_none());
    assert!(!dir.path().join("copies.sqlite").exists());
}

fn marks(dir: &Path) -> u64 {
    CopyStore::open(&dir.join("copies.sqlite")).unwrap().meta(ROUTE).unwrap().map_or(0, |meta| meta.stale)
}

#[test]
fn a_re_walk_for_a_heart_answers_for_the_mark_the_heart_made() {
    let setup = setup(tracks(&["A"; 250]), 100);
    let mut view = setup.walked();
    // The reader is kept busy, so the mark is still waiting when the walk starts.
    let gate = Gate::shut(&setup.broker);
    view.copy.select(ROUTE, &json!({}), 1);
    until(|| gate.entered.load(Ordering::SeqCst));
    // As a heart's answer does it: the epoch moves, then the copies are marked.
    setup.catalog.mark_native_favorite("fixture", "track:3", false);
    setup.broker.stale("fixture");
    assert!(view.copy.walking());
    until(|| !view.copy.walking());
    gate.open();
    setup.idle();
    assert_eq!(marks(setup.dir.path()), 0, "the walk the heart started answers for its mark");
    view.skip();
    let calls = setup.source.calls();
    view.copy.fill(ROUTE, false);
    view.copy.fill(ROUTE, true);
    view.complete();
    assert_eq!(setup.source.calls() - calls, 1, "the next visit reuses the copy");
    drop(view);
    let Setup { dir, source, broker, .. } = setup;
    drop(broker);
    let calls = source.calls();
    let restarted = open(dir.path(), &source, &ready_test_catalog(), "restarted");
    let mut view = View { copy: NativeCollectionCopy::new(restarted), seen: Vec::new(), read: 0 };
    view.copy.fill(ROUTE, true);
    view.complete();
    assert_eq!(source.calls() - calls, 1, "and so does the next process");
}

#[test]
fn a_mark_from_a_later_change_outlives_the_walk_in_flight() {
    let setup = setup(tracks(&["A"; 250]), 100);
    let mut view = setup.view();
    setup.source.hold(1);
    view.copy.fill(ROUTE, true);
    until(|| setup.source.waiting.load(Ordering::SeqCst));
    setup.broker.stale("fixture");
    until(|| marks(setup.dir.path()) > 0);
    setup.source.release();
    view.complete();
    setup.idle();
    assert!(marks(setup.dir.path()) > 0, "a change made while the walk ran is still marked");
}
