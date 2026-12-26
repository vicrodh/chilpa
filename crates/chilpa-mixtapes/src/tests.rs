//! The store against a library with two records of one track each.

use crate::model::*;
use crate::store::{self, StoreError, MAX_NAME};
use crate::words;
use chilpa_library::Library;

const NOW: i64 = 1_800_000_000;

/// Records 1 (track 1, `/m/1.flac`) and 2 (track 2, `/m/2.flac`).
fn library() -> Library {
    let lib = Library::in_memory().unwrap();
    let home = lib.source_id("local", "default").unwrap();
    lib.connection().execute_batch(&format!(
        "INSERT INTO albums(id, title, album_artist) VALUES (1, 'First', 'Ana'), (2, 'Second', 'Ana');
         INSERT INTO tracks(id, source_id, external_id, title, album_id, added_at)
            VALUES (1, {home}, '/m/1.flac', 'One', 1, 1), (2, {home}, '/m/2.flac', 'Two', 2, 1);")).unwrap();
    lib
}

fn item(kind: Kind, origin: Origin, reference: &str, title: &str) -> NewItem {
    let (provider, instance) = match origin {
        Origin::Server => ("server", "one:8080"),
        Origin::Plugin => ("plugin", "radio"),
        Origin::Local | Origin::Chilpa => ("", ""),
    };
    NewItem {
        target: ItemRef { kind, origin, provider: provider.into(), instance: instance.into(), reference: reference.into(), track_id: None, album_id: None },
        title: title.into(), artist: String::new(), cover: String::new(), year: None, tracks: None, source_name: String::new(),
    }
}

/// A plugin's record, called by its reference.
fn plugin(reference: &str) -> NewItem { item(Kind::Album, Origin::Plugin, reference, reference) }

fn local_track(id: i64, path: &str) -> NewItem {
    let mut track = item(Kind::Track, Origin::Local, path, "One");
    track.target.track_id = Some(id);
    track
}

fn local_record(id: i64, anchor: i64, title: &str) -> NewItem {
    let mut record = item(Kind::Album, Origin::Local, "", title);
    record.target.album_id = Some(id);
    record.target.track_id = Some(anchor);
    record
}

fn titles(lib: &Library, id: i64) -> Vec<String> {
    let items = store::items(lib, id).unwrap();
    let positions: Vec<i64> = items.iter().map(|item| item.position).collect();
    assert_eq!(positions, (0..items.len() as i64).collect::<Vec<_>>(), "positions have no gap");
    items.into_iter().map(|item| item.item.title).collect()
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
        target: ItemRef { kind: Kind::Playlist, origin: Origin::Server, provider: "server".into(), instance: "one:8080".into(), reference: "pl-7".into(), track_id: Some(1), album_id: Some(2) },
        title: "Title".into(), artist: "Artist".into(), cover: "/c.jpg".into(), year: Some(1999), tracks: Some(12), source_name: "Home".into(),
    };
    let mut given = vec![given, plugin("record")];
    given.push(item(Kind::Track, Origin::Local, "/m/1.flac", "Track"));
    given.push(item(Kind::Smart, Origin::Chilpa, "4", "Rules"));
    let id = store::create(&lib, "  Mine  ", &given, NOW).unwrap();
    let kept = store::items(&lib, id).unwrap();
    assert_eq!(kept.iter().map(|item| item.item.clone()).collect::<Vec<_>>(), given);
    assert!(kept.iter().all(|item| item.added_at == NOW));
    assert_eq!(store::get(&lib, id).unwrap(), Some(Mixtape {
        id, name: "Mine".into(), description: String::new(), cover: String::new(), visible_sidebar: true,
        play_count: 0, last_played_at: None, created_at: NOW, updated_at: NOW, items: 4,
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
    assert_eq!(store::already(&lib, id, &twice).unwrap(), 1);
    assert_eq!(store::add(&lib, id, &twice, false, NOW).unwrap(), Added { added: 1, already: 1 });
    assert_eq!(store::add(&lib, id, &twice, true, NOW).unwrap(), Added { added: 2, already: 0 });
    assert_eq!(titles(&lib, id), ["a", "a", "a"]);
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
fn a_local_item_is_told_by_its_row() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[local_track(1, "/m/1.flac"), local_record(1, 1, "First")], NOW).unwrap();
    let already = |item: NewItem| store::already(&lib, id, &[item]).unwrap();
    assert_eq!(already(local_track(1, "/moved/1.flac")), 1, "a track that moved is the same");
    assert_eq!(already(local_track(2, "/m/1.flac")), 0, "another track at the old path is not");
    assert_eq!(already(local_record(1, 2, "First")), 1);
    assert_eq!(already(local_record(2, 1, "First")), 0);
}

#[test]
fn a_local_item_that_lost_its_row_is_told_by_its_path_or_anchor() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[local_record(1, 2, "First"), local_track(1, "/m/1.flac")], NOW).unwrap();
    lib.connection().execute_batch(
        "DELETE FROM tracks WHERE id = 1; DELETE FROM albums WHERE id = 1;
         INSERT INTO tracks(id, source_id, external_id, title, added_at) SELECT 9, source_id, '/m/1.flac', 'One', 1 FROM tracks WHERE id = 2;").unwrap();
    let already = |item: NewItem| store::already(&lib, id, &[item]).unwrap();
    assert_eq!(already(local_track(9, "/m/1.flac")), 1);
    assert_eq!(already(local_track(9, "/m/other.flac")), 0);
    assert_eq!(already(local_record(2, 2, "Second")), 1, "its anchor is in that record now");
    assert_eq!(already(local_record(2, 9, "Second")), 0);

    // Two that lost everything are not one.
    lib.connection().execute_batch("DELETE FROM tracks; DELETE FROM albums; INSERT INTO albums(id, title) VALUES (3, 'New');").unwrap();
    let mut without_anchor = local_record(3, 1, "New");
    without_anchor.target.track_id = None;
    assert_eq!(already(without_anchor), 0);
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
fn an_item_comes_back_without_the_rows_deleted_meanwhile() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[local_track(1, "/m/1.flac"), local_record(1, 1, "First"), local_record(2, 2, "Second")], NOW).unwrap();
    let before = store::items(&lib, id).unwrap();
    let gone = store::remove(&lib, id, &ids(&lib, id), NOW).unwrap();
    lib.connection().execute_batch("DELETE FROM tracks WHERE id = 1; DELETE FROM albums WHERE id = 1;").unwrap();
    store::restore(&lib, id, &gone, NOW).unwrap();

    let after = store::items(&lib, id).unwrap();
    assert_eq!((after[0].id, after[0].item.target.track_id), (before[0].id, None));
    assert_eq!(after[0].item.target.reference, "/m/1.flac");
    assert_eq!((after[1].id, after[1].item.target.track_id, after[1].item.target.album_id), (before[1].id, None, None));
    assert_eq!(after[2], before[2], "what is still in the library keeps its rows");
}

#[test]
fn an_item_never_takes_the_record_that_got_its_id() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[local_record(2, 2, "Second")], NOW).unwrap();
    let kept = store::create(&lib, "Undone", &[local_record(2, 2, "Second")], NOW).unwrap();
    let gone = store::remove(&lib, kept, &ids(&lib, kept), NOW).unwrap();
    lib.connection().execute_batch(
        "DELETE FROM tracks WHERE id = 2; DELETE FROM albums WHERE id = 2;
         INSERT INTO albums(title, album_artist) VALUES ('Stranger', 'Bo');").unwrap();
    assert_eq!(lib.connection().last_insert_rowid(), 2, "the id is given out again");

    assert_eq!(store::items(&lib, id).unwrap()[0].item.target.album_id, None);
    store::restore(&lib, kept, &gone, NOW).unwrap();
    assert_eq!(store::items(&lib, kept).unwrap()[0].item.target.album_id, None);
}

#[test]
fn a_record_that_changed_while_it_was_out_keeps_its_id() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[local_record(1, 1, "First"), local_record(2, 2, "Second")], NOW).unwrap();
    let gone = store::remove(&lib, id, &ids(&lib, id), NOW).unwrap();
    // One has another title; the other lost its anchor to the first.
    lib.connection().execute_batch("UPDATE albums SET title = 'Retitled' WHERE id = 1; UPDATE tracks SET album_id = 1 WHERE id = 2;").unwrap();
    store::restore(&lib, id, &gone, NOW).unwrap();
    let rows: Vec<_> = store::items(&lib, id).unwrap().iter().map(|item| item.item.target.album_id).collect();
    assert_eq!(rows, [Some(1), Some(2)]);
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

#[test]
fn a_reference_that_does_not_last_is_refused() {
    let lib = library();
    let id = store::create(&lib, "Mine", &[], NOW).unwrap();
    let mut without_rows = local_record(1, 1, "First");
    (without_rows.target.album_id, without_rows.target.track_id) = (None, None);
    let refused = [
        plugin("handle:7"), plugin(""), plugin("-7"),
        item(Kind::Track, Origin::Local, "", "x"), item(Kind::Smart, Origin::Chilpa, "-4", "x"),
        local_track(-1, "/m/1.flac"), local_record(-1, 1, "x"), local_record(1, -1, "x"), without_rows,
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
    // The library has no track 77, so its foreign key refuses the second.
    let batch = [plugin("f"), local_track(77, "/m/77.flac")];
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
    let error = store::add(&lib, five(&lib), &[local_track(77, "/m/77.flac")], false, NOW).unwrap_err();
    assert!(words::store_error(&error).contains("FOREIGN KEY"), "{}", words::store_error(&error));
    assert_ne!(words::store_error(&StoreError::Gone), words::store_error(&StoreError::ItemGone));
}
