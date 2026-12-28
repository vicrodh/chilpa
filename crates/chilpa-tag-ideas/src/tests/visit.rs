//! What the window is told, and what it answers.

use super::*;
use crate::{cloud, words, words_for, Answer, Shown, Visits};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// A library on the disk with a tag, a copy of one of its tracks and a list,
/// and the visit that shows it.
struct Seen {
    folder: tempfile::TempDir,
    shelf: Shelf,
    tag: i64,
    copy: i64,
    visits: Visits,
}

impl Seen {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut shelf = Shelf::at(&folder.path().join("library.db"));
        let first = shelf.track();
        let copy = shelf.copy(first);
        let tag = shelf.tag("Night", &[first]);
        Self { folder, shelf, tag, copy, visits: Visits::default() }
    }

    fn path(&self) -> PathBuf {
        self.folder.path().join("library.db")
    }

    fn open(&self) -> (i32, Arc<Shown>, Value) {
        let visit = self.visits.open();
        let told = self.visits.ideas(&self.path(), &WITHOUT, visit).unwrap().unwrap();
        (visit, self.visits.shown(visit).unwrap(), told)
    }

    fn key(&self) -> String {
        format!("copy:{}", self.tag)
    }
}

#[test]
fn an_idea_is_answered_by_what_was_shown_and_taken_back() {
    let seen = Seen::new();
    let (_, shown, told) = seen.open();
    let key = seen.key();
    let row = |state: &str, count: usize| json!({"key": key, "state": state, "count": count});
    assert_eq!(told, json!({"tags": true, "moods": false, "mention": true, "sections": [
        {"kind": "copies", "ideas": [{"key": key, "label": "Night", "tag": true, "reason": "copy", "count": 1, "covers": []}]}]}));
    assert_eq!(shown.tracks(&key), [seen.copy]);
    let answer = |what| shown.answer(&seen.path(), &key, what);
    assert_eq!(answer(Answer::Undo), row("offered", 0), "there is nothing to take back");
    assert_eq!(answer(Answer::Take), row("taken", 1));
    assert_eq!(answer(Answer::Take), row("taken", 1), "once");
    assert!(seen.shelf.tagged(seen.tag).contains(&seen.copy));
    assert_eq!(answer(Answer::Undo), row("offered", 0));
    assert!(!seen.shelf.tagged(seen.tag).contains(&seen.copy));
    assert_eq!(answer(Answer::Dismiss)["state"], "refused");
    assert!(seen.shelf.refused() > 0);
    assert_eq!(answer(Answer::Undo), row("offered", 0));
    assert_eq!(seen.shelf.refused(), 0);
}

#[test]
fn an_answer_for_a_tag_that_is_gone_says_so() {
    let seen = Seen::new();
    let (_, shown, _) = seen.open();
    seen.shelf.library.delete_tag(seen.tag).unwrap();
    assert_eq!(shown.answer(&seen.path(), &seen.key(), Answer::Take)["state"], "gone");
    assert_eq!(shown.answer(&seen.path(), "copy:999", Answer::Take)["state"], "gone");
    assert!(seen.shelf.library.tags().unwrap().is_empty());
}

#[test]
fn an_answer_that_cannot_be_written_leaves_the_idea_as_it_was() {
    let seen = Seen::new();
    let (_, shown, _) = seen.open();
    // A folder is no library.
    let left = shown.answer(seen.folder.path(), &seen.key(), Answer::Take);
    assert_eq!((&left["state"], left["error"].is_string()), (&json!("offered"), true));
    assert_eq!(shown.answer(&seen.path(), &seen.key(), Answer::Take)["state"], "taken");
}

#[test]
fn what_comes_for_a_visit_that_is_over_is_dropped() {
    let seen = Seen::new();
    let (first, shown, _) = seen.open();
    let second = seen.visits.open();
    assert!(seen.visits.shown(first).is_none() && seen.visits.shown(second).is_none());
    assert_eq!(seen.visits.ideas(&seen.path(), &WITHOUT, first).unwrap(), None);
    // An answer already on its way is still written: they pressed it.
    assert_eq!(shown.answer(&seen.path(), &seen.key(), Answer::Take)["state"], "taken");
    seen.visits.leave(first);
    assert!(seen.visits.is_open(second), "the page before this one leaves after it came");
    seen.visits.leave(second);
    assert!(!seen.visits.is_open(second));
}

#[test]
fn the_cloud_weighs_by_use_and_then_by_what_is_shared() {
    let mut shelf = Shelf::new();
    let (tracks, _) = ((0..3).map(|_| shelf.track()).collect::<Vec<_>>(), ());
    let (night, road) = (shelf.tag("Night", &tracks), shelf.tag("Road", &tracks[..1]));
    let weights = |doc: &Value| doc["tags"].as_array().unwrap().iter().map(|tag| (tag["label"].clone(), tag["value"].clone(), tag["picked"].clone())).collect::<Vec<_>>();
    let doc = cloud(&shelf.library, &[]).unwrap();
    assert_eq!(weights(&doc), [(json!("Night"), json!(3), json!(false)), (json!("Road"), json!(1), json!(false))]);
    assert_eq!((&doc["count"], &doc["picked"]), (&json!(0), &json!([])));
    let doc = cloud(&shelf.library, &[night, 999]).unwrap();
    assert_eq!(weights(&doc), [(json!("Night"), json!(3), json!(true)), (json!("Road"), json!(1), json!(false))]);
    assert_eq!((&doc["count"], &doc["ms"], &doc["length"], &doc["picked"]), (&json!(3), &json!(120_000), &json!("2 min"), &json!([night])), "a tag that is gone picks nothing");
    assert_eq!(cloud(&shelf.library, &[road]).unwrap()["count"], 1);
}

#[test]
fn a_list_comes_with_its_rule_its_count_and_its_covers() {
    let mut shelf = Shelf::new();
    let (_, tracks) = shelf.album("Record", 2, 0);
    let tag = shelf.tag("Night", &tracks);
    let rule = chilpa_library::store::tags::TagRule { all_of: vec![tag], ..Default::default() };
    let list = shelf.library.save_tag_list(None, "Late", &rule, None, Some(5)).unwrap();
    let doc = cloud(&shelf.library, &[]).unwrap();
    assert_eq!(doc["lists"], json!([{"playlist": list, "name": "Late", "count": 2, "covers": [format!("/{}.jpg", tracks[0])],
        "all_of": [tag], "any_of": [], "none_of": [], "minutes": null, "per_artist": 5}]));
}

#[test]
fn the_words_for_a_selection_are_its_moods_that_it_lacks() {
    let mut shelf = Shelf::new();
    let (sad, happy) = (shelf.mood("mood.sad", 2), shelf.mood("mood.happy", 1));
    let all: Vec<i64> = sad.iter().chain(&happy).copied().collect();
    let of = |shelf: &Shelf, tracks: &[i64]| words_for(&shelf.library, tracks).unwrap();
    assert_eq!(of(&shelf, &all), ["mood.happy", "mood.sad"], "in the order of the words");
    assert!(of(&shelf, &[]).is_empty());
    // Their own tag of that name is the one that counts.
    let own = shelf.tag("melancholic", &sad[..1]);
    assert_eq!(of(&shelf, &sad), ["mood.sad"], "one of them lacks it");
    assert!(of(&shelf, &sad[..1]).is_empty());
    let keys = |everywhere: &[i64]| words(&shelf.library, everywhere).unwrap().as_array().unwrap().iter().map(|word| word["key"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(keys(&[]), ["mood.relaxed", "mood.happy", "mood.sad", "mood.party", "mood.aggressive"]);
    assert_eq!(keys(&[own]), ["mood.relaxed", "mood.happy", "mood.party", "mood.aggressive"]);
}
