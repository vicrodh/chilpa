use super::*;
use crate::model::NewItem;
use crate::store;
use crate::tests::{library, plugin, NOW};

fn with(reference: &str, cover: &str) -> NewItem { NewItem { cover: cover.into(), ..plugin(reference) } }

fn ids(lib: &Library, id: i64) -> Vec<i64> { store::items(lib, id).unwrap().iter().map(|item| item.id).collect() }

/// What `release` hands over, each with whether something names it then.
fn released(lib: &Library, items: &[i64]) -> Vec<(String, bool)> {
    let mut covers = Vec::new();
    release(lib, items, |cover| {
        assert!(lib.connection().is_autocommit(), "its row is gone for good");
        covers.push((cover.to_string(), lib.artwork_in_use(cover).unwrap()));
    }).unwrap();
    covers
}

#[test]
fn a_cover_is_kept_until_its_item_comes_back() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[with("a", "/a.png"), with("b", ""), with("c", "/c.png")], NOW).unwrap();
    let all = ids(&lib, id);
    let gone = store::remove(&lib, id, &all, NOW).unwrap();
    assert_eq!(items(&lib).unwrap(), [all[0], all[2]], "one without a cover keeps none");
    assert!(lib.artwork_in_use("/a.png").unwrap() && lib.artwork_in_use("/c.png").unwrap());
    store::restore(&lib, id, &gone[..1], NOW).unwrap();
    assert_eq!(items(&lib).unwrap(), [all[2]]);
    assert!(lib.artwork_in_use("/a.png").unwrap(), "the item names it");
    // Removed again, it is kept again.
    store::remove(&lib, id, &all[..1], NOW).unwrap();
    assert_eq!(items(&lib).unwrap(), [all[0], all[2]]);
}

#[test]
fn a_removal_or_an_undo_that_fails_changes_no_cover() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[with("a", "/a.png")], NOW).unwrap();
    let refuse = |when: &str| lib.connection().execute_batch(&format!("CREATE TRIGGER refused BEFORE {when} BEGIN SELECT RAISE(ABORT, 'no room'); END;")).unwrap();
    refuse("UPDATE ON mixtapes");
    assert!(store::remove(&lib, id, &ids(&lib, id), NOW).is_err());
    assert!(items(&lib).unwrap().is_empty() && ids(&lib, id).len() == 1);
    lib.connection().execute_batch("DROP TRIGGER refused").unwrap();
    let gone = store::remove(&lib, id, &ids(&lib, id), NOW).unwrap();
    refuse("UPDATE ON mixtapes");
    assert!(store::restore(&lib, id, &gone, NOW).is_err());
    assert_eq!(items(&lib).unwrap(), [gone[0].id], "it can still be undone");
}

#[test]
fn two_removed_items_can_share_a_cover() {
    let lib = library();
    let (one, two) = (store::create(&lib, "One", &[with("a", "/a.png")], NOW).unwrap(), store::create(&lib, "Two", &[with("a", "/a.png")], NOW).unwrap());
    let first = store::remove(&lib, one, &ids(&lib, one), NOW).unwrap();
    let second = store::remove(&lib, two, &ids(&lib, two), NOW).unwrap();
    store::restore(&lib, one, &first, NOW).unwrap();
    store::delete(&lib, one).unwrap();
    assert!(lib.artwork_in_use("/a.png").unwrap(), "the other can still come back");
    store::restore(&lib, two, &second, NOW).unwrap();
    store::remove(&lib, two, &ids(&lib, two), NOW).unwrap();
    store::add(&lib, two, &[with("b", "/a.png")], false, NOW).unwrap();
    store::remove(&lib, two, &ids(&lib, two), NOW).unwrap();
    let kept = items(&lib).unwrap();
    assert_eq!(kept.len(), 2);
    assert_eq!(released(&lib, &kept), [("/a.png".into(), false)], "handed over once, when no row names it");
    assert!(items(&lib).unwrap().is_empty());
}

#[test]
fn only_what_was_there_at_the_start_is_released() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[with("a", "/a.png"), with("b", "/b.png"), with("c", "/a.png")], NOW).unwrap();
    let all = ids(&lib, id);
    store::remove(&lib, id, &all[..2], NOW).unwrap();
    let before = items(&lib).unwrap();
    let late = store::remove(&lib, id, &all[2..], NOW).unwrap();
    assert_eq!(released(&lib, &before), [("/a.png".into(), true), ("/b.png".into(), false)]);
    assert_eq!(items(&lib).unwrap(), [all[2]]);
    store::restore(&lib, id, &late, NOW).unwrap();
    assert_eq!(released(&lib, &before), [], "nothing is released twice");
}

#[test]
fn rows_that_cannot_be_forgotten_release_nothing() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[with("a", "/a.png"), with("b", "/b.png")], NOW).unwrap();
    let all = ids(&lib, id);
    store::remove(&lib, id, &all, NOW).unwrap();
    lib.connection().execute_batch(&format!(
        "CREATE TRIGGER refused BEFORE DELETE ON mixtape_removed_covers WHEN OLD.item_id = {} BEGIN SELECT RAISE(ABORT, 'no room'); END;", all[1])).unwrap();
    assert!(release(&lib, &all, |cover| panic!("{cover} was let go")).is_err());
    assert_eq!(items(&lib).unwrap(), all, "all of them wait for the next start");
}
