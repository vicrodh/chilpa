//! What the window writes, on a library in memory.

use super::*;
use crate::model::{Kind, Member};
use crate::refs::{self, Found};
use crate::tests::{library, plugin, refuse, sized, through_the_window, titles, Memory, NOW};
use serde_json::{json, Value};
use std::sync::{Mutex, MutexGuard};

/// The library, and the covers that were kept and let go.
struct Window {
    lib: Option<Library>,
    held: &'static Mutex<()>,
    kept: Vec<String>,
    released: Vec<String>,
}

impl Host for Window {
    fn library(&mut self) -> Option<&Library> { self.lib.as_ref() }

    fn hold_covers(&self) -> MutexGuard<'static, ()> { self.held.lock().unwrap() }

    fn keep_cover(&mut self, picked: &Path) -> Result<String, String> {
        assert!(self.held.try_lock().is_err(), "another could let it go before it is named");
        if picked.extension().is_none() { return Err("That is no image".into()); }
        let kept = format!("/art/{}", picked.file_name().unwrap().to_string_lossy());
        self.kept.push(kept.clone());
        Ok(kept)
    }

    fn release_cover(&mut self, path: &str) {
        assert!(self.held.try_lock().is_ok(), "it would wait for itself");
        self.released.push(path.into());
    }
}

impl Window {
    fn new() -> Self { Self { lib: Some(library()), held: Box::leak(Default::default()), kept: Vec::new(), released: Vec::new() } }
    fn lib(&self) -> &Library { self.lib.as_ref().unwrap() }

    fn tell(&mut self, command: Value) -> Value { serde_json::from_str(&run(self, &Memory::default(), &command.to_string(), NOW)).unwrap() }

    /// One that has to work. Answers its collection.
    #[track_caller]
    fn done(&mut self, command: Value) -> i64 {
        let answer = self.tell(command);
        assert_eq!(answer["error"], "", "{answer}");
        answer["id"].as_i64().unwrap()
    }
}

fn answer(id: i64, added: usize, already: usize, left_out: usize) -> Value {
    json!({ "id": id, "added": added, "already": already, "left_out": left_out, "removed": [], "error": "" })
}

#[test]
fn each_command_once() {
    let mut window = Window::new();
    let id = window.done(json!({ "do": "create", "name": "Road" }));
    assert_eq!(window.tell(json!({ "do": "add", "id": id, "kind": "tracks", "ids": [1, 2] })), answer(id, 2, 0, 0));
    assert_eq!(window.tell(json!({ "do": "add", "id": id, "kind": "tracks", "ids": [2] })), answer(id, 0, 1, 0));
    assert_eq!(window.tell(json!({ "do": "add", "id": id, "kind": "tracks", "ids": [2], "repeats": true })), answer(id, 1, 0, 0));
    assert_eq!(window.tell(json!({ "do": "add", "id": id, "items": [plugin("album:1")] })), answer(id, 1, 0, 0), "a row of a search has no id");
    assert_eq!(titles(window.lib(), id), ["One", "Two", "Two", "album:1"]);

    let last = store::items(window.lib(), id).unwrap()[3].id;
    window.done(json!({ "do": "move_item", "id": id, "item": last, "to": 0 }));
    assert_eq!(titles(window.lib(), id), ["album:1", "One", "Two", "Two"]);
    let removed = window.tell(json!({ "do": "remove", "id": id, "items": [last] }));
    assert_eq!((&removed["removed"][0]["id"], &removed["removed"][0]["item"]["title"]), (&json!(last), &json!("album:1")));
    assert_eq!(titles(window.lib(), id), ["One", "Two", "Two"]);

    window.done(json!({ "do": "edit", "id": id, "name": "Long road", "description": "For the car" }));
    window.done(json!({ "do": "visible", "id": id, "visible": false }));
    window.done(json!({ "do": "cover", "id": id, "path": "/home/a.png" }));
    let kept = store::get(window.lib(), id).unwrap().unwrap();
    assert_eq!((kept.name.as_str(), kept.description.as_str(), kept.visible_sidebar, kept.cover.as_str()), ("Long road", "For the car", false, "/art/a.png"));

    let second = window.done(json!({ "do": "create", "name": "Second", "kind": "album", "ids": [2] }));
    assert_eq!(titles(window.lib(), second), ["Second"]);
    window.done(json!({ "do": "move", "id": second, "step": -1 }));
    assert_eq!(store::list(window.lib()).unwrap().iter().map(|one| one.id).collect::<Vec<_>>(), [second, id]);
    assert_eq!(window.done(json!({ "do": "delete", "id": id })), id);
    assert_eq!(store::list(window.lib()).unwrap().len(), 1);
}

#[test]
fn an_undo_through_the_command_brings_them_back() {
    let mut window = Window::new();
    let id = window.done(json!({ "do": "create", "name": "Road", "kind": "tracks", "ids": [1, 2] }));
    window.done(json!({ "do": "add", "id": id, "items": [plugin("album:1")] }));
    let before = store::items(window.lib(), id).unwrap();
    let removed = window.tell(json!({ "do": "remove", "id": id, "items": [before[0].id, before[2].id] }));
    assert_eq!(titles(window.lib(), id), ["Two"]);
    window.done(json!({ "do": "undo", "id": id, "removed": removed["removed"] }));
    assert_eq!(store::items(window.lib(), id).unwrap(), before, "as the items they were, tracks and all");

    let mut forged = removed["removed"].clone();
    window.done(json!({ "do": "remove", "id": id, "items": [before[2].id] }));
    forged[1]["item"]["target"]["reference"] = json!("-7");
    let refused = window.tell(json!({ "do": "undo", "id": id, "removed": forged }));
    assert_eq!(refused["error"], words::store_error(&StoreError::NoLastingReference), "no id of this run comes in by undoing");
    assert_eq!(titles(window.lib(), id), ["One", "Two"]);
}

/// The sizes a double would round: both ways of 64 bits, and the first one.
const ROUNDED: [i64; 4] = [(1 << 53) + 1, -(1 << 53) - 1, i64::MAX, i64::MIN + 1];

#[test]
fn an_undo_that_went_through_the_window_still_plays() {
    for size in ROUNDED {
        let mut window = Window::new();
        sized(window.lib(), size);
        let id = window.done(json!({ "do": "create", "name": "Road", "kind": "tracks", "ids": [1, 2] }));
        window.done(json!({ "do": "add", "id": id, "kind": "album", "ids": [1] }));
        let before = store::items(window.lib(), id).unwrap();
        assert_eq!(before[0].item.target.members, [Member { id: 1, duration_ms: 0, size }]);
        let removed = window.tell(json!({ "do": "remove", "id": id, "items": before.iter().map(|item| item.id).collect::<Vec<_>>() }));
        window.done(json!({ "do": "undo", "id": id, "removed": through_the_window(&removed)["removed"] }));
        assert_eq!(store::items(window.lib(), id).unwrap(), before);
        for item in before { assert!(matches!(refs::find(window.lib(), &item.item).unwrap(), Found::Tracks(_)), "{size}"); }
    }
}

#[test]
fn one_given_to_the_window_is_added_as_it_was() {
    for size in ROUNDED {
        let mut window = Window::new();
        sized(window.lib(), size);
        let given = [refs::of(window.lib(), Kind::Track, 1).unwrap().unwrap(), refs::of(window.lib(), Kind::Album, 1).unwrap().unwrap()];
        let id = window.done(json!({ "do": "create", "name": "Road" }));
        window.done(json!({ "do": "add", "id": id, "items": through_the_window(&json!(given)) }));
        assert_eq!(store::items(window.lib(), id).unwrap().into_iter().map(|item| item.item).collect::<Vec<_>>(), given);
    }
}

#[test]
fn an_undo_takes_only_what_could_have_been_removed() {
    let mut window = Window::new();
    let id = window.done(json!({ "do": "create", "name": "Road", "kind": "tracks", "ids": [1] }));
    window.done(json!({ "do": "add", "id": id, "items": [plugin("album:1")] }));
    let kept = store::items(window.lib(), id).unwrap();
    let damaged = |at: usize, change: &dyn Fn(&mut Item)| { let mut item = kept[at].clone(); change(&mut item); item };
    let first = |id| Member { id, duration_ms: 1000, size: 0 };
    let all = [
        damaged(1, &|item| item.item.target.reference.clear()),
        damaged(1, &|item| item.item.target.reference = "  ".into()),
        damaged(0, &|item| item.item.target.members = vec![first(-1)]),
        damaged(0, &|item| item.item.target.members = vec![first(1), first(0)]),
    ];
    window.done(json!({ "do": "remove", "id": id, "items": [kept[0].id, kept[1].id] }));
    for one in all {
        assert_eq!(window.tell(json!({ "do": "undo", "id": id, "removed": [one] }))["error"], words::store_error(&StoreError::NoLastingReference));
    }
    let mut unread = json!([kept[0]]);
    unread[0]["item"]["target"]["members"] = json!("[[1,");
    assert_eq!(window.tell(json!({ "do": "undo", "id": id, "removed": unread }))["error"], words::not_understood());
    assert!(titles(window.lib(), id).is_empty());
    // A row whose tracks could not be read is an item with none, and comes back.
    let empty = damaged(0, &|item| item.item.target.members.clear());
    window.done(json!({ "do": "undo", "id": id, "removed": [empty] }));
    assert_eq!(titles(window.lib(), id), ["One"]);
}

#[test]
fn some_that_cannot_be_kept_are_counted() {
    let mut window = Window::new();
    let id = window.done(json!({ "do": "create", "name": "Road" }));
    assert_eq!(window.tell(json!({ "do": "add", "id": id, "kind": "tracks", "ids": [1, 99, 2] })), answer(id, 2, 0, 1));
    assert_eq!(window.tell(json!({ "do": "create", "name": "Other", "kind": "tracks", "ids": [99, 1] })), answer(id + 1, 1, 0, 1));
}

#[test]
fn a_failed_write_is_an_error() {
    let mut window = Window::new();
    let id = window.done(json!({ "do": "create", "name": "Road" }));
    refuse(window.lib(), "Two");
    let failed = window.tell(json!({ "do": "add", "id": id, "kind": "tracks", "ids": [1, 2] }));
    assert_eq!((&failed["id"], &failed["added"], &failed["already"]), (&json!(0), &json!(0), &json!(0)));
    assert_eq!(failed["error"], "The collection could not be saved: no room");
    assert!(titles(window.lib(), id).is_empty());
    assert_eq!(window.tell(json!({ "do": "create", "name": "  " }))["error"], words::store_error(&StoreError::NoName));
    for gone in [json!({ "do": "add", "id": 99, "kind": "tracks", "ids": [1] }), json!({ "do": "cover", "id": 99, "path": "/a.png" }), json!({ "do": "delete", "id": 99 }),
        json!({ "do": "undo", "id": 99, "removed": [] }), json!({ "do": "remove", "id": 99, "items": [1] })] {
        assert_eq!(window.tell(gone)["error"], words::store_error(&StoreError::Gone));
    }
    assert!(window.kept.is_empty(), "no picture is copied for one that is gone");
    for unread in ["", "{}", r#"{"do":"burn","id":1}"#, r#"{"do":"delete"}"#] {
        let answer: Value = serde_json::from_str(&run(&mut window, &Memory::default(), unread, NOW)).unwrap();
        assert_eq!(answer["error"], words::not_understood());
    }
    window.lib = None;
    assert_eq!(window.tell(json!({ "do": "delete", "id": id }))["error"], "the library is not open");
}

#[test]
fn a_cover_nobody_shows_any_more_is_let_go() {
    let mut window = Window::new();
    let id = window.done(json!({ "do": "create", "name": "Road" }));
    window.done(json!({ "do": "cover", "id": id, "path": "/a.png" }));
    assert!(window.released.is_empty());
    window.done(json!({ "do": "cover", "id": id, "path": "/b.png" }));
    assert_eq!(std::mem::take(&mut window.released), ["/art/a.png"]);
    assert_eq!(window.tell(json!({ "do": "cover", "id": id, "path": "/notes" }))["error"], "That is no image");
    assert_eq!(store::get(window.lib(), id).unwrap().unwrap().cover, "/art/b.png", "the one it had stays");
    window.done(json!({ "do": "cover", "id": id, "path": "" }));
    assert_eq!(std::mem::take(&mut window.released), ["/art/b.png"]);

    window.done(json!({ "do": "cover", "id": id, "path": "/b.png" }));
    let with = |cover: &str| NewItem { cover: cover.into(), ..plugin(cover) };
    window.done(json!({ "do": "add", "id": id, "items": [with("/art/one.jpg"), with("/art/two.jpg")] }));
    let first = store::items(window.lib(), id).unwrap()[0].id;
    window.done(json!({ "do": "remove", "id": id, "items": [first] }));
    assert!(window.released.is_empty(), "an item can come back, with its cover");
    window.done(json!({ "do": "delete", "id": id }));
    assert_eq!(window.released, ["/art/two.jpg", "/art/b.png"]);
}

#[test]
fn a_cover_that_could_not_be_written_leaves_no_file() {
    let mut window = Window::new();
    let id = window.done(json!({ "do": "create", "name": "Road" }));
    window.done(json!({ "do": "cover", "id": id, "path": "/a.png" }));
    window.lib().connection().execute_batch("CREATE TRIGGER refused BEFORE UPDATE OF cover ON mixtapes BEGIN SELECT RAISE(ABORT, 'no room'); END;").unwrap();
    assert_ne!(window.tell(json!({ "do": "cover", "id": id, "path": "/b.png" }))["error"], "");
    assert_eq!(window.released, ["/art/b.png"]);
}

#[test]
fn doing_nothing_is_no_error() {
    assert_eq!(serde_json::from_str::<Value>(&nothing()).unwrap(), answer(0, 0, 0, 0));
}

#[test]
fn what_changed_is_told_with_what_puts_it_back() {
    let mut window = Window::new();
    let mut told = |command: Value| {
        let command = command.to_string();
        let answer = run(&mut window, &Memory::default(), &command, NOW);
        (changed(&command, &answer), serde_json::from_str::<Value>(&answer).unwrap())
    };
    let plain = |id| Change { id, ..Change::default() };
    let (made, _) = told(json!({ "do": "create", "name": "Road", "kind": "tracks", "ids": [1, 2] }));
    let id = made.id;
    assert!(id > 0 && made == plain(id));
    assert_eq!(told(json!({ "do": "edit", "id": id, "name": "Long road", "description": "remove" })).0, plain(id));
    assert_eq!(told(json!({ "do": "remove", "id": id, "items": [99] })).0, plain(id), "nothing came out");
    // Taken out, put back by what is told, and that has nothing to put back.
    let items = |told: &mut dyn FnMut(Value) -> (Change, Value)| told(json!({ "do": "remove", "id": id, "items": (1..9).collect::<Vec<_>>() }));
    let (change, answer) = items(&mut told);
    assert_eq!((change.id, change.deleted, answer["removed"].as_array().unwrap().len()), (id, false, 2));
    let undo: Value = serde_json::from_str(&change.undo).unwrap();
    assert_eq!(undo, json!({ "do": "undo", "id": id, "removed": answer["removed"] }));
    assert_eq!(told(undo).0, plain(id));
    assert_eq!(items(&mut told).1["removed"], answer["removed"], "they were back as they had been");
    // What failed changed nothing.
    assert_eq!(told(json!({ "do": "edit", "id": id, "name": " ", "description": "" })).0, Change::default());
    assert_eq!(told(json!({ "do": "delete", "id": 99 })).0, Change::default());
    assert_eq!(told(json!({ "do": "delete", "id": id })).0, Change { id, deleted: true, ..Change::default() });
    let command = json!({ "do": "delete", "id": id }).to_string();
    assert_eq!(changed(&command, &nothing()), Change::default(), "nor what was not done, with Collections off");
}
