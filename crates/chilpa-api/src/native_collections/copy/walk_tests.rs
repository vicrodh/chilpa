//! The walk from a plugin's pages into the copy, against the fake source.
use super::super::tests::Source;
use super::store::CopyStore;
use super::walk::{Ended, Walk, walk, walk_within};
use crate::source_catalog::{Catalog, collection_window::ready_test_catalog};
use serde_json::json;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const ROUTE: &str = "fixture native:base";

fn setup(pages: usize) -> (tempfile::TempDir, CopyStore, Arc<Source>, Arc<Catalog>, Walk) {
    let dir = tempfile::tempdir().unwrap();
    let store = CopyStore::open(&dir.path().join("copies.sqlite")).unwrap();
    let plan = Walk { route: ROUTE.into(), plugin: "fixture".into(), params: json!({"ref": "base", "limit": 100}) };
    (dir, store, Source::new(pages), ready_test_catalog(), plan)
}

fn calls(source: &Source) -> usize {
    source.calls.lock().unwrap().len()
}

fn run(plan: &Walk, store: &CopyStore, source: &Source, catalog: &Arc<Catalog>) -> Ended {
    walk(plan, store, source, catalog, "boot", &|| true, &mut |_| {})
}

fn until(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < end, "the walk timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_walk_follows_next_to_the_end() {
    let (_dir, store, source, catalog, plan) = setup(3);
    let mut seen = Vec::new();
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |stored| seen.push(stored));
    assert!(matches!(ended, Ended::Complete), "{ended:?}");
    assert_eq!(calls(&source), 3);
    assert_eq!(seen, vec![37, 137, 237]);
    let meta = store.meta(ROUTE).unwrap().unwrap();
    assert!(meta.complete && !meta.limited);
    assert_eq!(store.stored_rows(ROUTE), 237);
    assert_eq!(store.count(meta.id, &Default::default()).unwrap(), 237);
    assert_eq!(store.item(meta.id, 137).unwrap().unwrap()["ref"], "track:2:0");
    let sent = source.calls.lock().unwrap().clone();
    let (first, second) = (&sent[0], &sent[1]);
    assert_eq!(first["refresh"], false);
    assert_eq!(first["limit"], 100);
    assert_eq!(second["refresh"], false);
    assert!(second["ref"].as_str().unwrap().starts_with("cursor:00001:"));
}

#[test]
fn a_walk_reuses_a_complete_copy_with_the_same_revision() {
    let (_dir, store, source, catalog, plan) = setup(3);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    let before = calls(&source);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    assert_eq!(calls(&source) - before, 1);
    assert_eq!(store.stored_rows(ROUTE), 237);
}

#[test]
fn a_new_revision_walks_again() {
    let (_dir, store, source, catalog, plan) = setup(3);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    let old = store.meta(ROUTE).unwrap().unwrap();
    source.revision.store(2, Ordering::SeqCst);
    let before = calls(&source);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    assert_eq!(calls(&source) - before, 3);
    let new = store.meta(ROUTE).unwrap().unwrap();
    assert_ne!(new.revision, old.revision);
    assert!(new.complete);
    assert_eq!(store.stored_rows(ROUTE), 237);
}

#[test]
fn a_new_source_epoch_walks_again() {
    let (_dir, store, source, catalog, plan) = setup(2);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    catalog.expire_native_pages("fixture");
    let before = calls(&source);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    assert_eq!(calls(&source) - before, 2);
}

#[test]
fn an_updating_collection_is_not_walked() {
    let (_dir, store, source, catalog, plan) = setup(3);
    source.updating.store(true, Ordering::SeqCst);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Updating));
    assert_eq!(calls(&source), 1);
    assert!(store.meta(ROUTE).unwrap().is_none());
}

#[test]
fn a_changed_revision_mid_walk_stops_it() {
    let (_dir, store, source, catalog, plan) = setup(3);
    let changed = source.clone();
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |_| {
        changed.revision.store(2, Ordering::SeqCst);
    });
    match ended {
        Ended::Failed(message) => assert_eq!(message, "The collection changed while it was being read."),
        other => panic!("expected a failure, got {other:?}"),
    }
    assert_eq!(calls(&source), 2);
    assert!(!store.meta(ROUTE).unwrap().unwrap().complete);
}

#[test]
fn a_cancelled_walk_keeps_what_it_stored_and_is_not_complete() {
    let (_dir, store, source, catalog, plan) = setup(3);
    let alive = AtomicBool::new(true);
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| alive.load(Ordering::SeqCst), &mut |_| {
        alive.store(false, Ordering::SeqCst);
    });
    assert!(matches!(ended, Ended::Cancelled), "{ended:?}");
    assert_eq!(calls(&source), 1);
    let meta = store.meta(ROUTE).unwrap().unwrap();
    assert!(!meta.complete);
    assert_eq!(store.count(meta.id, &Default::default()).unwrap(), 37);
}

#[test]
fn a_walk_past_its_time_limit_ends_limited() {
    let (_dir, store, source, catalog, plan) = setup(3);
    let ended = walk_within(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |_| {}, Duration::ZERO);
    assert!(matches!(ended, Ended::Limited), "{ended:?}");
    assert_eq!(calls(&source), 1);
    let meta = store.meta(ROUTE).unwrap().unwrap();
    assert!(meta.complete && meta.limited);
    assert_eq!(store.stored_rows(ROUTE), 37);
}

#[test]
fn a_walk_stops_at_the_row_limit() {
    let (_dir, store, source, catalog, plan) = setup(250);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Limited));
    assert_eq!(calls(&source), 201);
    let meta = store.meta(ROUTE).unwrap().unwrap();
    assert!(meta.complete && meta.limited);
    assert_eq!(store.stored_rows(ROUTE), 20_000);
    assert_eq!(store.count(meta.id, &Default::default()).unwrap(), 20_000);
}

#[test]
fn a_page_error_fails_the_walk() {
    let (_dir, store, source, catalog, plan) = setup(3);
    let failing = source.clone();
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |_| {
        failing.offline.store(true, Ordering::SeqCst);
    });
    match ended {
        Ended::Failed(message) => assert_eq!(message, "offline"),
        other => panic!("expected a failure, got {other:?}"),
    }
    assert!(!store.meta(ROUTE).unwrap().unwrap().complete);
}

#[test]
fn a_forgotten_copy_fails_the_walk() {
    let (_dir, store, source, catalog, plan) = setup(3);
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |_| {
        store.forget("fixture").unwrap();
    });
    assert!(matches!(ended, Ended::Failed(_)), "{ended:?}");
    assert!(store.meta(ROUTE).unwrap().is_none());
}

#[test]
fn the_walk_uses_its_own_permit_slot() {
    let (_dir, store, source, catalog, plan) = setup(2);
    let held = catalog.collection_permit("fixture", "rpc", || true).unwrap();
    *source.blocked.lock().unwrap() = true;
    let waiting = AtomicBool::new(true);
    std::thread::scope(|scope| {
        let (walker, list) = (source.clone(), catalog.clone());
        let walking = scope.spawn(move || run(&plan, &store, &walker, &list));
        until(|| source.active.load(Ordering::SeqCst) == 1);
        let mut jobs = catalog.native_jobs();
        jobs.sort();
        assert_eq!(jobs, vec!["fixture _collection-rpc", "fixture _collection-walk"]);
        let third = scope.spawn(|| catalog.collection_permit("fixture", "other", || waiting.load(Ordering::SeqCst)).is_some());
        std::thread::sleep(Duration::from_millis(300));
        assert!(!third.is_finished(), "a third request for the plugin waits");
        waiting.store(false, Ordering::SeqCst);
        assert!(!third.join().unwrap(), "a request whose caller has gone gets no permit");
        source.release();
        assert!(matches!(walking.join().unwrap(), Ended::Complete));
    });
    assert_eq!(catalog.native_jobs(), vec!["fixture _collection-rpc"]);
    drop(held);
    assert!(catalog.native_jobs().is_empty());
}

#[test]
fn an_empty_page_that_points_further_fails_the_walk() {
    let (_dir, store, source, catalog, plan) = setup(50);
    source.empty.store(true, Ordering::SeqCst);
    let ended = run(&plan, &store, &source, &catalog);
    assert!(matches!(ended, Ended::Failed(_)), "{ended:?}");
    assert_eq!(calls(&source), 2);
    assert!(!store.meta(ROUTE).unwrap().unwrap().complete);
}

#[test]
fn a_cursor_seen_before_fails_the_walk() {
    let (_dir, store, source, catalog, plan) = setup(5);
    let looping = source.clone();
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |_| {
        looping.repeat.store(true, Ordering::SeqCst);
    });
    assert!(matches!(ended, Ended::Failed(_)), "{ended:?}");
    assert_eq!(calls(&source), 2);
    assert!(!store.meta(ROUTE).unwrap().unwrap().complete);
}

#[test]
fn a_copy_forgotten_before_it_is_finished_fails_the_walk() {
    let (_dir, store, source, catalog, plan) = setup(1);
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |_| {
        store.forget("fixture").unwrap();
    });
    assert!(matches!(ended, Ended::Failed(_)), "{ended:?}");
    assert_eq!(calls(&source), 1);
    assert!(store.meta(ROUTE).unwrap().is_none());
}

#[test]
fn a_later_page_that_is_updating_ends_the_walk_unfinished() {
    let (_dir, store, source, catalog, plan) = setup(3);
    let updating = source.clone();
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |_| {
        updating.updating.store(true, Ordering::SeqCst);
    });
    assert!(matches!(ended, Ended::Updating), "{ended:?}");
    assert_eq!(calls(&source), 2);
    let meta = store.meta(ROUTE).unwrap().unwrap();
    assert!(!meta.complete);
    assert_eq!(store.count(meta.id, &Default::default()).unwrap(), 37);
}

#[test]
fn a_full_file_with_nothing_to_evict_keeps_a_limited_copy() {
    let (dir, _store, source, catalog, plan) = setup(250);
    let store = CopyStore::open_with_pages(&dir.path().join("small.sqlite"), 64).unwrap();
    let ended = run(&plan, &store, &source, &catalog);
    assert!(matches!(ended, Ended::Limited), "{ended:?}");
    let meta = store.meta(ROUTE).unwrap().unwrap();
    assert!(meta.complete && meta.limited);
    let kept = store.count(meta.id, &Default::default()).unwrap();
    assert!(kept > 0 && kept < 20_000, "{kept} rows kept");
    assert_eq!(store.stored_rows(ROUTE), kept);
    let before = calls(&source);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Limited));
    assert_eq!(calls(&source) - before, 1, "the limited copy is reused, not walked again");
}

#[test]
fn a_copy_with_the_same_revision_is_reused_after_a_restart() {
    let (_dir, store, source, catalog, plan) = setup(3);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    // Another process: its own epochs, counted from scratch.
    let restarted = ready_test_catalog();
    for _ in 0..3 {
        restarted.collection_epochs("other");
    }
    let before = calls(&source);
    let ended = walk(&plan, &store, &*source, &restarted, "restarted", &|| true, &mut |_| {});
    assert!(matches!(ended, Ended::Complete), "{ended:?}");
    assert_eq!(calls(&source) - before, 1, "the revision still matches: one page call");
}

#[test]
fn a_stale_mark_walks_again_and_the_walk_after_it_clears_it() {
    let (_dir, store, source, catalog, plan) = setup(3);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    store.mark_stale("fixture").unwrap();
    let before = calls(&source);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    assert_eq!(calls(&source) - before, 3, "a marked copy is walked again");
    let before = calls(&source);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    assert_eq!(calls(&source) - before, 1, "the walk after the mark cleared it");
}

#[test]
fn a_mark_set_during_a_walk_survives_that_walk() {
    let (_dir, store, source, catalog, plan) = setup(3);
    let mut marked = false;
    let ended = walk(&plan, &store, &*source, &catalog, "boot", &|| true, &mut |_| {
        if !marked {
            store.mark_stale("fixture").unwrap();
            marked = true;
        }
    });
    assert!(matches!(ended, Ended::Complete), "{ended:?}");
    let before = calls(&source);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Complete));
    assert_eq!(calls(&source) - before, 3, "the mark set while the walk ran outlives it");
}

#[test]
fn a_last_page_that_ends_on_the_row_limit_with_more_to_come_is_limited() {
    // 37 + 199 pages of 100 ends at 19,937; the 201st page passes 20,000.
    let (_dir, store, source, catalog, plan) = setup(201);
    assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Limited));
    assert!(store.meta(ROUTE).unwrap().unwrap().limited);
}
