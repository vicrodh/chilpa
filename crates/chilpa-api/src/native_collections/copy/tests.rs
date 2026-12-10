use super::store::{CopyMeta, CopyStore, Filters};
use serde_json::{Value, json};

fn store() -> (tempfile::TempDir, CopyStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = CopyStore::open(&dir.path().join("copies.sqlite")).unwrap();
    (dir, store)
}

fn meta(plugin: &str, route: &str) -> CopyMeta {
    CopyMeta {
        id: 0,
        plugin: plugin.into(),
        route: route.into(),
        revision: Some("r1".into()),
        boot: "boot".into(),
        generation: 1,
        epoch: 1,
        rows: 0,
        complete: false,
        limited: false,
        skipped: 0,
    }
}

fn row(kind: &str, title: &str, artist: &str, label: &str) -> Value {
    json!({"kind": kind, "title": title, "artist": artist, "album": "Album", "label": label})
}

fn filters(value: Value) -> Filters {
    value.as_object().unwrap().clone()
}

fn positions(rows: Vec<(usize, Value)>) -> Vec<usize> {
    rows.into_iter().map(|(position, _)| position).collect()
}

#[test]
fn a_page_is_stored_by_position_and_read_back_in_order() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let items: Vec<Value> = (0..4).map(|n| row("track", &format!("T{n}"), "A", "L")).collect();
    assert_eq!(store.put(copy, 0, &items).unwrap(), (4, 0));
    store.finish(copy, 4, false, 0).unwrap();
    let rows = store.rows(copy, &Filters::new(), 0, 100).unwrap();
    assert_eq!(positions(rows.clone()), vec![0, 1, 2, 3]);
    assert_eq!(rows[2].1["title"], "T2");
    assert_eq!(store.rows(copy, &Filters::new(), 1, 2).unwrap().len(), 2);
    assert_eq!(store.count(copy, &Filters::new()).unwrap(), 4);
    assert_eq!(store.item(copy, 3).unwrap().unwrap()["title"], "T3");
    assert!(store.item(copy, 4).unwrap().is_none());
    let stored = store.meta("route").unwrap().unwrap();
    assert!(stored.complete);
    assert_eq!(stored.rows, 4);
    assert_eq!(stored.id, copy);
}

#[test]
fn filters_keep_the_plugin_order() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let items: Vec<Value> = (0..5)
        .map(|n| row("track", "T", if n == 1 || n == 3 { "B" } else { "A" }, "L"))
        .collect();
    store.put(copy, 0, &items).unwrap();
    store.finish(copy, 5, false, 0).unwrap();
    let wanted = filters(json!({"artist": ["B"]}));
    assert_eq!(positions(store.rows(copy, &wanted, 0, 100).unwrap()), vec![1, 3]);
    assert_eq!(store.count(copy, &wanted).unwrap(), 2);
    assert_eq!(positions(store.rows(copy, &wanted, 1, 100).unwrap()), vec![3]);
    let ignored = filters(json!({"bogus": ["x"], "artist": []}));
    assert_eq!(store.count(copy, &ignored).unwrap(), 5);
}

#[test]
fn column_choices_leave_out_their_own_filter() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let items = vec![
        row("track", "1", "A", "L1"),
        row("track", "2", "B", "L1"),
        row("track", "3", "B", "L1"),
        row("track", "4", "C", "L2"),
    ];
    store.put(copy, 0, &items).unwrap();
    store.finish(copy, 4, false, 0).unwrap();
    let wanted = filters(json!({"artist": ["B"], "label": ["L1"]}));
    let column = store.column(copy, &wanted, "artist", "", "").unwrap();
    let counts: Vec<(String, u64)> = column["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["key"].as_str().unwrap().to_string(), i["count"].as_u64().unwrap()))
        .collect();
    assert_eq!(counts, vec![("A".to_string(), 1), ("B".to_string(), 2)]);
    assert_eq!(column["field"], "artist");
    assert_eq!(column["more"], false);
    assert_eq!(column["error"], "");
    let favorite = store.column(copy, &Filters::new(), "favorite", "", "").unwrap();
    assert_eq!(favorite["items"][0]["key"], "false");
    let unknown = store.column(copy, &Filters::new(), "item", "", "").unwrap();
    assert_eq!(unknown["error"], "This column cannot be filtered.");
    assert!(unknown["items"].as_array().unwrap().is_empty());
}

#[test]
fn column_search_folds_case_and_accents() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let items = vec![
        row("track", "1", "Beyoncé", "L"),
        row("track", "2", "BEYOND", "L"),
        row("track", "3", "Zed", "L"),
        row("track", "4", "", "L"),
    ];
    store.put(copy, 0, &items).unwrap();
    store.finish(copy, 4, false, 0).unwrap();
    let found = store.column(copy, &Filters::new(), "artist", "beyonc", "").unwrap();
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    assert_eq!(found["items"][0]["label"], "Beyoncé");
    let found = store.column(copy, &Filters::new(), "artist", "BEYO", "").unwrap();
    assert_eq!(found["items"].as_array().unwrap().len(), 2);
    let all = store.column(copy, &Filters::new(), "artist", "", "").unwrap();
    let keys: Vec<&str> = all["items"].as_array().unwrap().iter().map(|i| i["key"].as_str().unwrap()).collect();
    assert_eq!(keys, vec!["Beyoncé", "BEYOND", "Zed", ""]);
}

#[test]
fn column_pages_by_cursor() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let items: Vec<Value> = (0..150).map(|n| row("track", "T", &format!("A{n:03}"), "L")).collect();
    store.put(copy, 0, &items).unwrap();
    let first = store.column(copy, &Filters::new(), "artist", "", "").unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 100);
    assert_eq!(first["more"], true);
    assert_eq!(first["next"], "100");
    let second = store.column(copy, &Filters::new(), "artist", "", "100").unwrap();
    assert_eq!(second["items"].as_array().unwrap().len(), 50);
    assert_eq!(second["more"], false);
}

#[test]
fn quality_and_year_come_from_the_item() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let mut hires = row("track", "1", "A", "L");
    hires["quality"] = json!({"codec": "flac", "bits": 24, "rate": 96000});
    hires["release_date"] = json!("1999-05-01");
    let mut lossy = row("track", "2", "A", "L");
    lossy["quality"] = json!({"codec": "mp3"});
    lossy["year"] = json!(2004);
    let plain = row("track", "3", "A", "L");
    store.put(copy, 0, &[hires, lossy, plain]).unwrap();
    let by = |value: Value| positions(store.rows(copy, &filters(value), 0, 100).unwrap());
    assert_eq!(by(json!({"quality": ["hires"]})), vec![0]);
    assert_eq!(by(json!({"quality": ["lossy"]})), vec![1]);
    assert_eq!(by(json!({"quality": [""]})), vec![2]);
    assert_eq!(by(json!({"year": ["1999"]})), vec![0]);
    assert_eq!(by(json!({"year": ["2004"]})), vec![1]);
}

#[test]
fn favorites_and_tracks_are_filterable() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let mut loved = row("track", "1", "A", "L");
    loved["favorite"] = json!(true);
    store.put(copy, 0, &[loved, row("album", "2", "A", "L"), row("track", "3", "A", "L")]).unwrap();
    assert_eq!(positions(store.rows(copy, &filters(json!({"favorite": true})), 0, 10).unwrap()), vec![0]);
    assert_eq!(positions(store.rows(copy, &filters(json!({"favorite": false})), 0, 10).unwrap()), vec![1, 2]);
    assert_eq!(positions(store.tracks(copy, &Filters::new(), 10).unwrap()), vec![0, 2]);
    assert_eq!(positions(store.tracks(copy, &Filters::new(), 1).unwrap()), vec![0]);
}

#[test]
fn a_copy_stops_at_twenty_thousand_rows() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let items: Vec<Value> = (0..100).map(|n| row("track", &format!("T{n}"), "A", "L")).collect();
    assert_eq!(store.put(copy, 19_950, &items).unwrap(), (50, 0), "rows past the cap count in neither");
    assert_eq!(store.count(copy, &Filters::new()).unwrap(), 50);
    assert_eq!(store.put(copy, 20_000, &items).unwrap(), (0, 0));
}

#[test]
fn an_oversized_item_loses_its_image_and_description_or_is_left_out() {
    let (_dir, store) = store();
    let copy = store.begin(&meta("p", "route")).unwrap();
    let big = "x".repeat(70_000);
    let mut trimmed = row("track", "trimmed", "A", "L");
    trimmed["image"] = json!(big.clone());
    trimmed["description"] = json!(big.clone());
    let mut hopeless = row("track", &big, "A", "L");
    hopeless["image"] = json!("i");
    let fine = row("track", "fine", "A", "L");
    let items = [trimmed, hopeless, fine];
    assert_eq!(store.put(copy, 0, &items).unwrap(), (2, 1));
    let kept = store.item(copy, 0).unwrap().unwrap();
    assert_eq!(kept["title"], "trimmed");
    assert!(kept.get("image").is_none() && kept.get("description").is_none());
    assert!(store.item(copy, 1).unwrap().is_none());
    assert_eq!(store.item(copy, 2).unwrap().unwrap()["title"], "fine");
}

#[test]
fn a_full_file_evicts_the_oldest_other_copy() {
    let dir = tempfile::tempdir().unwrap();
    let store = CopyStore::open_with_pages(&dir.path().join("copies.sqlite"), 64).unwrap();
    let old = store.begin(&meta("p", "old")).unwrap();
    let big = "t".repeat(3000);
    let items: Vec<Value> = (0..20).map(|n| row("track", &format!("{n}{big}"), "A", "L")).collect();
    assert_eq!(store.put(old, 0, &items).unwrap(), (20, 0));
    store.finish(old, 20, false, 0).unwrap();
    let fresh = store.begin(&meta("p", "fresh")).unwrap();
    assert_eq!(store.put(fresh, 0, &items).unwrap(), (20, 0));
    store.finish(fresh, 20, false, 0).unwrap();
    assert!(store.meta("old").unwrap().is_none(), "the oldest copy is evicted");
    assert!(store.meta("fresh").unwrap().is_some());
    assert_eq!(store.count(fresh, &Filters::new()).unwrap(), 20);
}

#[test]
fn a_second_walk_overwrites_rows_in_place_and_finish_drops_the_tail() {
    let (_dir, store) = store();
    let first = store.begin(&meta("p", "route")).unwrap();
    let items: Vec<Value> = (0..5).map(|n| row("track", &format!("old{n}"), "A", "L")).collect();
    store.put(first, 0, &items).unwrap();
    store.finish(first, 5, false, 0).unwrap();
    let mut again = meta("p", "route");
    again.generation = 2;
    let second = store.begin(&again).unwrap();
    assert_eq!(first, second);
    let stored = store.meta("route").unwrap().unwrap();
    assert!(!stored.complete);
    assert_eq!(stored.generation, 2);
    assert_eq!(store.count(second, &Filters::new()).unwrap(), 5, "rows stay while the walk runs");
    let items: Vec<Value> = (0..3).map(|n| row("track", &format!("new{n}"), "A", "L")).collect();
    store.put(second, 0, &items).unwrap();
    store.finish(second, 3, true, 1).unwrap();
    let rows = store.rows(second, &Filters::new(), 0, 100).unwrap();
    assert_eq!(positions(rows.clone()), vec![0, 1, 2]);
    assert_eq!(rows[0].1["title"], "new0");
    let stored = store.meta("route").unwrap().unwrap();
    assert!(stored.complete && stored.limited);
    assert_eq!((stored.rows, stored.skipped), (3, 1));
}

#[test]
fn forget_removes_every_copy_of_a_plugin() {
    let (_dir, store) = store();
    let a = store.begin(&meta("p", "a")).unwrap();
    let b = store.begin(&meta("p", "b")).unwrap();
    let c = store.begin(&meta("q", "c")).unwrap();
    for copy in [a, b, c] {
        store.put(copy, 0, &[row("track", "T", "A", "L")]).unwrap();
    }
    store.forget("p").unwrap();
    assert!(store.meta("a").unwrap().is_none() && store.meta("b").unwrap().is_none());
    assert_eq!(store.count(a, &Filters::new()).unwrap(), 0, "its rows go with it");
    assert!(store.meta("c").unwrap().is_some());
    assert_eq!(store.count(c, &Filters::new()).unwrap(), 1);
}

fn big_items(count: usize) -> Vec<Value> {
    let big = "t".repeat(3000);
    (0..count).map(|n| row("track", &format!("{n}{big}"), "A", "L")).collect()
}

#[test]
fn a_forgotten_copy_does_not_hand_its_id_to_the_next_one() {
    let (_dir, store) = store();
    let old = store.begin(&meta("p", "a")).unwrap();
    store.put(old, 0, &[row("track", "old", "A", "L")]).unwrap();
    store.forget("p").unwrap();
    let next = store.begin(&meta("q", "b")).unwrap();
    assert_ne!(old, next);
    store.put(next, 0, &[row("track", "new", "A", "L")]).unwrap();
    assert_eq!(store.count(old, &Filters::new()).unwrap(), 0);
    assert!(store.rows(old, &Filters::new(), 0, 10).unwrap().is_empty());
    assert!(store.item(old, 0).unwrap().is_none());
    assert!(store.tracks(old, &Filters::new(), 10).unwrap().is_empty());
}

#[test]
fn an_evicted_copy_does_not_hand_its_id_to_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = CopyStore::open_with_pages(&dir.path().join("copies.sqlite"), 64).unwrap();
    let keep = store.begin(&meta("p", "keep")).unwrap();
    let newest = store.begin(&meta("p", "newest")).unwrap();
    store.set_touched("newest", 0);
    store.put(newest, 0, &big_items(20)).unwrap();
    assert_eq!(store.put(keep, 0, &big_items(20)).unwrap(), (20, 0));
    assert!(store.meta("newest").unwrap().is_none(), "the newest copy was the least recently used");
    let next = store.begin(&meta("p", "next")).unwrap();
    assert_ne!(newest, next);
    store.put(next, 0, &big_items(1)).unwrap();
    assert_eq!(store.count(newest, &Filters::new()).unwrap(), 0);
    assert!(store.item(newest, 0).unwrap().is_none());
}

#[test]
fn writing_to_a_deleted_copy_fails_cleanly_and_begin_makes_a_new_one() {
    let (_dir, store) = store();
    let old = store.begin(&meta("p", "route")).unwrap();
    store.forget("p").unwrap();
    assert!(store.put(old, 0, &[row("track", "T", "A", "L")]).is_err());
    assert_eq!(store.count(old, &Filters::new()).unwrap(), 0);
    store.finish(old, 0, false, 0).unwrap();
    assert!(store.meta("route").unwrap().is_none());
    let again = store.begin(&meta("p", "route")).unwrap();
    assert_ne!(old, again);
    assert_eq!(store.put(again, 0, &[row("track", "T", "A", "L")]).unwrap(), (1, 0));
}

#[test]
fn the_journal_is_kept_to_four_mebibytes() {
    let (_dir, store) = store();
    assert_eq!(store.journal_limit(), 4 * 1024 * 1024);
}

#[test]
fn an_unreadable_file_is_replaced_by_an_empty_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copies.sqlite");
    std::fs::write(&path, vec![0x5a_u8; 10_000]).unwrap();
    std::fs::write(dir.path().join("copies.sqlite-wal"), b"stale").unwrap();
    let store = CopyStore::open(&path).unwrap();
    assert!(store.meta("route").unwrap().is_none());
    let copy = store.begin(&meta("p", "route")).unwrap();
    assert_eq!(store.put(copy, 0, &[row("track", "T", "A", "L")]).unwrap(), (1, 0));
}

#[test]
fn a_file_with_another_page_size_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copies.sqlite");
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA page_size=8192; CREATE TABLE other(x); INSERT INTO other VALUES(1);").unwrap();
    }
    let store = CopyStore::open(&path).unwrap();
    let copy = store.begin(&meta("p", "route")).unwrap();
    assert_eq!(store.put(copy, 0, &[row("track", "T", "A", "L")]).unwrap(), (1, 0));
}

#[test]
fn a_healthy_file_survives_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copies.sqlite");
    {
        let store = CopyStore::open(&path).unwrap();
        let copy = store.begin(&meta("p", "route")).unwrap();
        store.put(copy, 0, &[row("track", "T", "A", "L")]).unwrap();
        store.finish(copy, 1, false, 0).unwrap();
    }
    let store = CopyStore::open(&path).unwrap();
    assert_eq!(store.meta("route").unwrap().unwrap().rows, 1);
}

mod walking {
    use super::super::super::tests::Source;
    use super::super::store::CopyStore;
    use super::super::walk::{Ended, Walk, walk, walk_within};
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
        assert_eq!(meta.rows, 237);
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
        assert_eq!(store.meta(ROUTE).unwrap().unwrap().rows, 237);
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
        assert_eq!(new.rows, 237);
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
        assert_eq!(meta.rows, 37);
    }

    #[test]
    fn a_walk_stops_at_the_row_limit() {
        let (_dir, store, source, catalog, plan) = setup(250);
        assert!(matches!(run(&plan, &store, &source, &catalog), Ended::Limited));
        assert_eq!(calls(&source), 201);
        let meta = store.meta(ROUTE).unwrap().unwrap();
        assert!(meta.complete && meta.limited);
        assert_eq!(meta.rows, 20_000);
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
}
