//! The store against a library with two records of one track each.

use crate::model::*;
use crate::refs::{self, Found, Why};
use crate::store::{self, StoreError, MAX_NAME};
use crate::words;
use crate::document::{Now, Shown, Sources};
use chilpa_library::Library;
use std::cell::Cell;
use std::collections::HashMap;

pub(crate) const NOW: i64 = 1_800_000_000;

/// Records 1 (track 1, `/m/1.flac`) and 2 (track 2, `/m/2.flac`).
pub(crate) fn library() -> Library {
    let lib = Library::in_memory().unwrap();
    let home = lib.source_id("local", "default").unwrap();
    lib.connection().execute_batch(&format!(
        "INSERT INTO albums(id, title, album_artist) VALUES (1, 'First', 'Ana'), (2, 'Second', 'Ana');
         INSERT INTO tracks(id, source_id, external_id, title, album_id, duration_ms, added_at)
            VALUES (1, {home}, '/m/1.flac', 'One', 1, 1000, 1), (2, {home}, '/m/2.flac', 'Two', 2, 1000, 1);")).unwrap();
    lib
}

pub(crate) fn item(kind: Kind, origin: Origin, reference: &str, title: &str) -> NewItem {
    let (provider, instance) = match origin {
        Origin::Server => ("server", "one:8080"),
        Origin::Plugin => ("plugin", "radio"),
        Origin::Local | Origin::Chilpa => ("", ""),
    };
    NewItem {
        target: ItemRef { kind, origin, provider: provider.into(), instance: instance.into(), reference: reference.into(), members: Vec::new() },
        title: title.into(), artist: String::new(), cover: String::new(), year: None, tracks: None, source_name: String::new(),
    }
}

/// A plugin's record, called by its reference.
pub(crate) fn plugin(reference: &str) -> NewItem { item(Kind::Album, Origin::Plugin, reference, reference) }

fn local_track(id: i64, path: &str) -> NewItem {
    let mut track = item(Kind::Track, Origin::Local, path, "One");
    track.target.members = vec![lasting(id, 1_000)];
    track
}

/// A track whose length is known.
fn lasting(id: i64, duration_ms: i64) -> Member { Member { id, duration_ms, size: 0 } }

/// Makes the library refuse an item with this title, as a full disk would.
pub(crate) fn refuse(lib: &Library, title: &str) {
    lib.connection().execute_batch(&format!(
        "CREATE TRIGGER refused BEFORE INSERT ON mixtape_items WHEN NEW.title = '{title}' BEGIN SELECT RAISE(ABORT, 'no room'); END;")).unwrap();
}

/// A record of Ana's, kept with these tracks.
fn local_record(title: &str, ids: &[i64]) -> NewItem {
    let mut record = item(Kind::Album, Origin::Local, "", title);
    record.artist = "Ana".into();
    record.target.members = ids.iter().map(|id| lasting(*id, 1_000)).collect();
    record
}

/// The plugins' memory. It counts what it is asked for.
#[derive(Default)]
pub(crate) struct Memory {
    pub off: bool,
    pub known: HashMap<String, Now>,
    pub cards: HashMap<String, i64>,
    /// What has each id: a kind and a reference.
    pub shown: HashMap<i64, (Kind, &'static str)>,
    pub looks: Cell<usize>,
}

impl Memory {
    pub fn with(reference: &str, now: Now) -> Self { Self { known: [(reference.to_string(), now)].into(), ..Self::default() } }
}

impl Sources for Memory {
    fn is_off(&self, _: &str) -> bool { self.off }
    fn named(&self, plugin: &str) -> (String, String) { (format!("The {plugin}"), format!("image://{plugin}")) }
    fn now(&self, target: &ItemRef) -> Option<Now> {
        self.looks.set(self.looks.get() + 1);
        self.known.get(&target.reference).cloned()
    }
    fn card(&self, target: &ItemRef) -> i64 { self.cards.get(&target.reference).copied().unwrap_or_default() }
    fn shown(&self, _: Kind, id: i64) -> Option<Shown> {
        let (kind, reference) = *self.shown.get(&id)?;
        Some(Shown { kind, plugin: "radio".into(), reference: reference.into(), now: self.known.get(reference).cloned()? })
    }
}

/// What the window has after reading this JSON and writing it again: its
/// numbers are doubles, and any that one cannot hold exactly is a fault.
#[track_caller]
pub(crate) fn through_the_window(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Number(number) => {
            let kept = number.as_i64().filter(|number| number.unsigned_abs() <= 1 << 53);
            serde_json::json!(kept.unwrap_or_else(|| panic!("{number} is not kept")) as f64 as i64)
        }
        Value::Array(all) => all.iter().map(through_the_window).collect(),
        Value::Object(all) => Value::Object(all.iter().map(|(name, value)| (name.clone(), through_the_window(value))).collect()),
        other => other.clone(),
    }
}

/// Makes the file of track 1 the last of a sheet: of unknown length, and with
/// a size of 64 bits.
pub(crate) fn sized(lib: &Library, size: i64) {
    lib.connection().execute_batch(&format!("UPDATE tracks SET duration_ms = 0 WHERE id = 1;
        INSERT INTO roots(id, source_id, path) SELECT 1, source_id, '/m' FROM tracks WHERE id = 1;
        INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES (1, '/m/1.flac', 1, {size}, 1, 1);")).unwrap();
}

/// The titles in order, once the positions kept are seen to have no gap.
pub(crate) fn titles(lib: &Library, id: i64) -> Vec<String> {
    let mut stmt = lib.connection().prepare("SELECT position FROM mixtape_items WHERE mixtape_id = ?1 ORDER BY position").unwrap();
    let kept: Vec<i64> = stmt.query_map([id], |row| row.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
    assert_eq!(kept, (0..kept.len() as i64).collect::<Vec<_>>(), "positions have no gap");
    store::items(lib, id).unwrap().into_iter().map(|item| item.item.title).collect()
}

fn ids(lib: &Library, id: i64) -> Vec<i64> {
    store::items(lib, id).unwrap().iter().map(|item| item.id).collect()
}

fn five(lib: &Library) -> i64 {
    store::create(lib, "Five", &["a", "b", "c", "d", "e"].map(plugin), NOW).unwrap()
}

#[test]
fn everything_given_is_read_back() {
    let lib = library();
    let given = NewItem {
        target: ItemRef { kind: Kind::Playlist, origin: Origin::Server, provider: "server".into(), instance: "one:8080".into(), reference: "pl-7".into(), members: Vec::new() },
        title: "Title".into(), artist: "Artist".into(), cover: "/c.jpg".into(), year: Some(1999), tracks: Some(12), source_name: "Home".into(),
    };
    let mut given = vec![given, plugin("record"), local_track(1, "/m/1.flac"), local_record("First", &[2, 1])];
    // The size of a track inside another file can be below zero.
    given.push(item(Kind::Album, Origin::Local, "", "Unknown length"));
    given[4].target.members = vec![Member { id: 1, duration_ms: 0, size: -77 }, lasting(2, 1_000)];
    given.push(item(Kind::Smart, Origin::Chilpa, "4", "Rules"));
    let id = store::create(&lib, "  Mine  ", &given, NOW).unwrap();
    let kept = store::items(&lib, id).unwrap();
    assert_eq!(kept.iter().map(|item| item.item.clone()).collect::<Vec<_>>(), given);
    assert!(kept.iter().all(|item| item.added_at == NOW));
    assert_eq!(store::get(&lib, id).unwrap(), Some(Mixtape {
        id, name: "Mine".into(), description: String::new(), cover: String::new(), visible_sidebar: true,
        play_count: 0, last_played_at: None, created_at: NOW, updated_at: NOW, items: 6,
    }));
    assert_eq!(store::get(&lib, id + 1).unwrap(), None);
}

#[test]
fn adding_keeps_the_order_given_and_says_what_was_there() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[], NOW).unwrap();
    let [a, b, c] = ["a", "b", "c"].map(plugin);
    assert_eq!(store::add(&lib, id, &[a, b.clone()], false, NOW).unwrap(), Added { added: 2, already: 0 });
    assert_eq!(store::already(&lib, id, &[b.clone(), c.clone()]).unwrap(), 1);
    assert_eq!(store::add(&lib, id, &[b.clone(), c.clone()], false, NOW).unwrap(), Added { added: 1, already: 1 });
    assert_eq!(titles(&lib, id), ["a", "b", "c"]);

    assert_eq!(store::add(&lib, id, &[b], true, NOW).unwrap(), Added { added: 1, already: 0 });
    assert_eq!(titles(&lib, id), ["a", "b", "c", "b"]);
    let ids = ids(&lib, id);
    assert_ne!(ids[1], ids[3]);
}

#[test]
fn one_given_twice_goes_in_once_unless_repeats_are_wanted() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[], NOW).unwrap();
    let twice = ["a", "a"].map(plugin);
    assert_eq!(store::already(&lib, id, &twice).unwrap(), 0, "neither was there before");
    assert_eq!(store::add(&lib, id, &twice, false, NOW).unwrap(), Added { added: 1, already: 0 });
    assert_eq!(store::already(&lib, id, &twice).unwrap(), 2, "now both are");
    let more = ["b", "a", "b"].map(plugin);
    assert_eq!(store::add(&lib, id, &more, false, NOW).unwrap(), Added { added: 1, already: 1 });
    assert_eq!(store::add(&lib, id, &twice, true, NOW).unwrap(), Added { added: 2, already: 0 });
    assert_eq!(titles(&lib, id), ["a", "b", "a", "a"]);
}

#[test]
fn adding_closes_a_gap_left_by_someone_else() {
    let lib = library();
    let id = five(&lib);
    lib.connection().execute("DELETE FROM mixtape_items WHERE position IN (0, 2)", []).unwrap();
    store::add(&lib, id, &[plugin("f")], false, NOW).unwrap();
    assert_eq!(titles(&lib, id), ["b", "d", "e", "f"]);
}

#[test]
fn positions_read_are_whole_and_undo_follows_them() {
    let lib = library();
    let id = five(&lib);
    lib.connection().execute("DELETE FROM mixtape_items WHERE position IN (0, 2)", []).unwrap();
    let before = store::items(&lib, id).unwrap();
    assert_eq!(before.iter().map(|item| item.position).collect::<Vec<_>>(), [0, 1, 2]);
    let gone = store::remove(&lib, id, &[before[0].id], NOW).unwrap();
    assert_eq!(gone, before[..1]);
    store::restore(&lib, id, &gone, NOW).unwrap();
    assert_eq!(titles(&lib, id), ["b", "d", "e"]);
    assert_eq!(store::items(&lib, id).unwrap(), before);
}

#[test]
fn an_item_is_told_by_where_it_comes_from_too() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[plugin("7")], NOW).unwrap();
    let mut another_plugin = plugin("7");
    another_plugin.target.instance = "podcasts".into();
    let mut another_provider = plugin("7");
    another_provider.target.provider = "other".into();
    let others = [item(Kind::Playlist, Origin::Plugin, "7", "x"), item(Kind::Album, Origin::Server, "7", "x"), another_plugin, another_provider];
    assert_eq!(store::already(&lib, id, &others).unwrap(), 0);
    let mut renamed = plugin("7");
    renamed.title = "Another title".into();
    assert_eq!(store::already(&lib, id, &[renamed]).unwrap(), 1, "what it shows does not make it another");
}

#[test]
fn music_of_this_computer_is_told_by_its_tracks_and_what_proves_them() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[local_record("First", &[1, 2]), local_track(1, "/m/1.flac")], NOW).unwrap();
    let already = |item: NewItem| store::already(&lib, id, &[item]).unwrap();
    let with = |mut item: NewItem, members: &[Member]| { item.target.members = members.to_vec(); item };
    let (record, song) = (local_record("First", &[1, 2]), local_track(1, "/m/1.flac"));

    assert_eq!(already(local_record("First", &[2, 1])), 1, "in another order");
    assert_eq!(already(local_record("Retagged", &[1, 2])), 1, "under another title");
    assert_eq!(already(local_track(1, "/moved/1.flac")), 1, "at another path");

    assert_eq!(already(with(record.clone(), &[lasting(1, 1_000), lasting(2, 2_000)])), 0, "another file at the path of one of them");
    assert_eq!(already(with(song.clone(), &[lasting(1, 2_000)])), 0);
    assert_eq!(already(with(song, &[Member { id: 1, duration_ms: 0, size: 5 }])), 0);
    assert_eq!(already(local_record("First", &[1])), 0, "a part of it");
    assert_eq!(already(local_record("First", &[1, 2, 3])), 0);
    assert_eq!(already(local_track(2, "/m/1.flac")), 0, "another track, whatever path it gives");

    let single = store::create(&lib, "Single", &[local_record("One", &[1])], NOW).unwrap();
    assert_eq!(store::already(&lib, single, &[local_track(1, "/m/1.flac")]).unwrap(), 0, "a record of one track is not the track");
}

#[test]
fn what_was_removed_comes_back_where_it_was() {
    let lib = library();
    let id = five(&lib);
    let before = store::items(&lib, id).unwrap();
    let gone = store::remove(&lib, id, &[before[3].id, before[1].id, 999], NOW + 1).unwrap();
    assert_eq!(gone, [before[1].clone(), before[3].clone()]);
    assert_eq!(titles(&lib, id), ["a", "c", "e"]);

    store::restore(&lib, id, &gone, NOW + 2).unwrap();
    assert_eq!(store::items(&lib, id).unwrap(), before);
    store::restore(&lib, id, &gone, NOW + 3).unwrap();
    assert_eq!(store::items(&lib, id).unwrap(), before, "undone twice is undone once");
    assert_eq!(store::get(&lib, id).unwrap().unwrap().updated_at, NOW + 2);
}

#[test]
fn what_comes_back_to_a_shorter_mixtape_goes_last() {
    let lib = library();
    let id = five(&lib);
    let all = ids(&lib, id);
    let gone = store::remove(&lib, id, &all[4..], NOW).unwrap();
    store::remove(&lib, id, &all[..3], NOW).unwrap();
    store::restore(&lib, id, &gone, NOW).unwrap();
    assert_eq!(titles(&lib, id), ["d", "e"]);
}

#[test]
fn an_item_moves_and_positions_stay_whole() {
    let lib = library();
    let id = five(&lib);
    let first = ids(&lib, id)[0];
    store::move_item(&lib, id, first, 3, NOW).unwrap();
    assert_eq!(titles(&lib, id), ["b", "c", "d", "a", "e"]);
    let last = ids(&lib, id)[4];
    store::move_item(&lib, id, last, 0, NOW).unwrap();
    assert_eq!(titles(&lib, id), ["e", "b", "c", "d", "a"]);
    store::move_item(&lib, id, last, 99, NOW).unwrap();
    assert_eq!(titles(&lib, id), ["b", "c", "d", "a", "e"], "past the end is the end");
    assert!(matches!(store::move_item(&lib, id, 999, 0, NOW), Err(StoreError::ItemGone)));
}

/// Its last track with neither a length nor a size.
fn without_proof(mut item: NewItem) -> NewItem {
    item.target.members.last_mut().unwrap().duration_ms = 0;
    item
}

#[test]
fn a_reference_that_does_not_last_is_refused() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[], NOW).unwrap();
    let refused = [
        plugin("handle:7"), plugin(""), plugin("-7"),
        item(Kind::Track, Origin::Local, "", "x"), item(Kind::Smart, Origin::Chilpa, "-4", "x"),
        local_track(-1, "/m/1.flac"), local_record("x", &[1, -1]), local_record("x", &[]),
        without_proof(local_track(1, "/m/1.flac")), without_proof(local_record("x", &[2, 1])),
    ];
    for bad in refused {
        let batch = [plugin("good"), bad.clone()];
        assert!(matches!(store::add(&lib, id, &batch, false, NOW), Err(StoreError::NoLastingReference)), "{bad:?}");
        assert!(matches!(store::create(&lib, "Another", &batch, NOW), Err(StoreError::NoLastingReference)), "{bad:?}");
    }
    assert_eq!(titles(&lib, id), [""; 0], "none of a refused batch is kept");
    assert_eq!(store::list(&lib).unwrap().len(), 1);
}

#[test]
fn a_failed_write_is_an_error_not_a_duplicate() {
    let lib = library();
    let id = five(&lib);
    let item = store::items(&lib, id).unwrap();
    let missing = id + 1;
    let gone = |result: Result<(), StoreError>| assert!(matches!(result, Err(StoreError::Gone)), "{result:?}");
    gone(store::add(&lib, missing, &[plugin("a")], false, NOW).map(drop));
    gone(store::add(&lib, missing, &[plugin("a")], true, NOW).map(drop));
    gone(store::add(&lib, missing, &[], false, NOW).map(drop));
    gone(store::remove(&lib, missing, &[item[0].id], NOW).map(drop));
    gone(store::restore(&lib, missing, &item, NOW));
    gone(store::move_item(&lib, missing, item[0].id, 0, NOW));
    gone(store::edit(&lib, missing, "x", "", NOW));
    gone(store::set_cover(&lib, missing, "/c.jpg", NOW));
    gone(store::set_visible(&lib, missing, false));
    gone(store::move_by(&lib, missing, 1));
    gone(store::record_play(&lib, missing, NOW));
    gone(store::delete(&lib, missing));
    assert_eq!(titles(&lib, id), ["a", "b", "c", "d", "e"]);
}

#[test]
fn a_batch_that_fails_halfway_leaves_nothing() {
    let lib = library();
    let id = five(&lib);
    refuse(&lib, "g");
    let batch = [plugin("f"), plugin("g")];
    assert!(matches!(store::add(&lib, id, &batch, false, NOW + 1), Err(StoreError::Library(_))));
    assert!(matches!(store::create(&lib, "Another", &batch, NOW), Err(StoreError::Library(_))));
    assert_eq!(titles(&lib, id), ["a", "b", "c", "d", "e"]);
    assert_eq!(store::list(&lib).unwrap().len(), 1);
    assert_eq!(store::get(&lib, id).unwrap().unwrap().updated_at, NOW);
}

#[test]
fn a_name_is_trimmed_and_has_a_length() {
    let lib = library();
    for empty in ["", " \t\n"] {
        assert!(matches!(store::create(&lib, empty, &[], NOW), Err(StoreError::NoName)));
    }
    let id = store::create(&lib, &format!(" {} ", "\u{e9}".repeat(MAX_NAME + 5)), &[], NOW).unwrap();
    assert_eq!(store::get(&lib, id).unwrap().unwrap().name, "\u{e9}".repeat(MAX_NAME));
    assert!(matches!(store::edit(&lib, id, "  ", "x", NOW), Err(StoreError::NoName)));
    store::edit(&lib, id, " New ", " About ", NOW + 1).unwrap();
    let kept = store::get(&lib, id).unwrap().unwrap();
    assert_eq!((kept.name.as_str(), kept.description.as_str(), kept.updated_at), ("New", "About", NOW + 1));
}

#[test]
fn only_a_change_to_what_it_is_moves_its_date() {
    let lib = library();
    let id = five(&lib);
    let updated = || store::get(&lib, id).unwrap().unwrap().updated_at;
    let all = ids(&lib, id);
    store::record_play(&lib, id, NOW + 1).unwrap();
    store::set_visible(&lib, id, false).unwrap();
    store::add(&lib, id, &[plugin("a")], false, NOW + 1).unwrap();
    store::remove(&lib, id, &[999], NOW + 1).unwrap();
    store::move_item(&lib, id, all[0], 0, NOW + 1).unwrap();
    assert_eq!(updated(), NOW);
    let kept = store::get(&lib, id).unwrap().unwrap();
    assert_eq!((kept.play_count, kept.last_played_at, kept.visible_sidebar), (1, Some(NOW + 1), false));

    store::set_cover(&lib, id, "/c.jpg", NOW + 2).unwrap();
    assert_eq!((updated(), store::get(&lib, id).unwrap().unwrap().cover.as_str()), (NOW + 2, "/c.jpg"));
    store::add(&lib, id, &[plugin("f")], false, NOW + 3).unwrap();
    assert_eq!(updated(), NOW + 3);
    store::move_item(&lib, id, all[0], 1, NOW + 4).unwrap();
    assert_eq!(updated(), NOW + 4);
    store::remove(&lib, id, &all[..1], NOW + 5).unwrap();
    assert_eq!(updated(), NOW + 5);
}

#[test]
fn they_are_listed_in_the_listeners_order() {
    let lib = library();
    let made = ["a", "b", "c"].map(|name| store::create(&lib, name, &[plugin(name)], NOW).unwrap());
    let names = || store::list(&lib).unwrap().into_iter().map(|one| one.name).collect::<String>();
    assert_eq!(names(), "abc");
    store::move_by(&lib, made[2], -1).unwrap();
    assert_eq!(names(), "acb");
    store::move_by(&lib, made[0], i64::MAX).unwrap();
    assert_eq!(names(), "cba");
    store::delete(&lib, made[2]).unwrap();
    assert_eq!(names(), "ba");
    assert_eq!(store::items(&lib, made[2]).unwrap(), [], "its items went with it");
    store::create(&lib, "d", &[], NOW).unwrap();
    assert_eq!(names(), "bad", "a new one goes last");
}

#[test]
fn a_name_this_version_does_not_know_is_an_error() {
    let lib = library();
    let id = five(&lib);
    for column in ["kind", "origin"] {
        lib.connection().execute_batch(&format!(
            "PRAGMA ignore_check_constraints = ON;
             UPDATE mixtape_items SET {column} = 'later' WHERE position = 2;
             PRAGMA ignore_check_constraints = OFF;")).unwrap();
        let error = store::items(&lib, id).unwrap_err().to_string();
        assert!(error.contains("later"), "{error}");
        lib.connection().execute(&format!("UPDATE mixtape_items SET {column} = ?1 WHERE position = 2"), [if column == "kind" { "album" } else { "plugin" }]).unwrap();
    }
    assert_eq!(titles(&lib, id).len(), 5);
}

#[test]
fn an_error_says_what_failed() {
    let lib = library();
    refuse(&lib, "g");
    let error = store::add(&lib, five(&lib), &[plugin("g")], false, NOW).unwrap_err();
    assert!(words::store_error(&error).contains("no room"), "{}", words::store_error(&error));
    assert_ne!(words::store_error(&StoreError::Gone), words::store_error(&StoreError::ItemGone));
}

/// One item whose tracks cannot be read harms no other.
#[test]
fn an_item_whose_tracks_cannot_be_read_is_gone_and_the_others_are_not() {
    for broken in ["''", "'[]'", "'[1,2]'", "'{'", "'[[1,null,0]]'", "x'5b5d'"] {
        let lib = library();
        let given = [refs::of_track(&lib, 1), refs::of_album(&lib, 2), refs::of_track(&lib, 2)].map(|item| item.unwrap().unwrap());
        let id = store::create(&lib, "Mine", &given, NOW).unwrap();
        lib.connection().execute_batch(&format!("UPDATE mixtape_items SET members = {broken} WHERE position = 1;")).unwrap();
        let found = || store::items(&lib, id).unwrap().iter().map(|item| refs::find(&lib, &item.item).unwrap()).collect::<Vec<_>>();
        let [one, two] = ["/m/1.flac", "/m/2.flac"].map(|path| Found::Tracks(vec![path.into()]));
        let gone = Found::Missing(Why::Gone);
        assert_eq!(found(), [one.clone(), gone.clone(), two.clone()], "{broken}");
        assert_eq!(titles(&lib, id), ["One", "Second", "Two"], "{broken}");

        let all = ids(&lib, id);
        store::move_item(&lib, id, all[2], 0, NOW).unwrap();
        assert_eq!(found(), [two.clone(), one.clone(), gone.clone()], "{broken}");
        let out = store::remove(&lib, id, &[all[1]], NOW).unwrap();
        assert_eq!(found(), [two.clone(), one.clone()], "{broken}");
        store::restore(&lib, id, &out, NOW).unwrap();
        assert_eq!(found(), [two, one, gone], "{broken}");
    }
}
