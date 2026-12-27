//! The cover files of what is removed: there for an undo, and let go at the
//! next start unless something else shows them.

use super::*;
use chilpa_api::Chilpa;
use chilpa_mixtapes::removed;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Gives a record a picture of so many pixels a side. Answers the file kept.
fn choose(world: &mut World, record: i64, side: u32) -> PathBuf {
    let image = world.image(&format!("{side}.png"), side);
    assert!(world.api.choose_album_art(record, Some(&image)));
    PathBuf::from(world.api.album(record).unwrap().artwork_path)
}

fn choose_none(world: &mut World, record: i64) { assert!(world.api.choose_album_art(record, None)); }

/// Something with that cover.
fn covered(reference: &str, cover: &Path) -> NewItem { NewItem { cover: cover.display().to_string(), ..streamed(Kind::Album, reference) } }

#[track_caller]
fn tell(world: &mut World, command: Value) -> Value {
    let answer = world.tell_it(command);
    assert_eq!(answer["error"], "", "{answer}");
    answer
}

/// Adds a record, and answers its item.
fn add(world: &mut World, id: i64, record: i64) -> i64 {
    tell(world, json!({ "do": "add", "id": id, "kind": "album", "ids": [record] }));
    store::items(&world.library(), id).unwrap().last().unwrap().id
}

fn remove(world: &mut World, id: i64, item: i64) -> Value { tell(world, json!({ "do": "remove", "id": id, "items": [item] }))["removed"].take() }

fn remove_all(world: &mut World, id: i64) {
    let items: Vec<i64> = store::items(&world.library(), id).unwrap().iter().map(|item| item.id).collect();
    tell(world, json!({ "do": "remove", "id": id, "items": items }));
}

/// The covers a collection's items name, all of which have to be there.
#[track_caller]
fn shown(world: &World, id: i64) -> Vec<PathBuf> {
    let covers: Vec<PathBuf> = store::items(&world.library(), id).unwrap().into_iter().map(|item| item.item.cover.into()).collect();
    for cover in &covers { assert!(cover.is_file(), "{cover:?} is shown and is not there"); }
    covers
}

/// Chilpa starts, and lets go of what it has to. They go in the order they
/// were added in, so when the cover of the last one is gone, all are done.
#[track_caller]
fn start_again(world: &World) {
    let folder = chilpa_dirs::data().join("artwork");
    let last = folder.join("last.png");
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(&last, b"last").unwrap();
    let lib = world.library();
    let id = store::create(&lib, "Last", &[covered("album:last", &last)], 0).unwrap();
    store::remove(&lib, id, &[store::items(&lib, id).unwrap()[0].id], 0).unwrap();
    store::delete(&lib, id).unwrap();
    let mut started = Chilpa::with_listed(Vec::new(), Vec::new());
    started.mixtapes_json();
    let limit = Instant::now() + Duration::from_secs(20);
    while last.exists() {
        assert!(Instant::now() < limit, "nothing was let go");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(removed::items(&lib).unwrap().is_empty());
}

fn threads() -> HashSet<OsString> { std::fs::read_dir("/proc/self/task").unwrap().flatten().map(|task| task.file_name()).collect() }

/// Waits until no thread started since `before` lets covers go. One has the
/// name of the thread that started it until it says its own.
#[track_caller]
fn until_no_thread_lets_go(before: &HashSet<OsString>) {
    let name = |task: &Path| std::fs::read_to_string(task.join("comm")).unwrap_or_default();
    let mine = name(Path::new("/proc/thread-self"));
    let limit = Instant::now() + Duration::from_secs(20);
    while threads().difference(before).map(|task| name(&Path::new("/proc/self/task").join(task)))
        .any(|name| name == mine || name.starts_with("chilpa-removed-"))
    {
        assert!(Instant::now() < limit, "it is still letting go");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_cover_of_a_removed_item_is_there_for_the_undo_and_goes_at_the_next_start() {
    isolated("covers::the_cover_of_a_removed_item_is_there_for_the_undo_and_goes_at_the_next_start", true, |mut world| {
        let record = world.record("One", &["one"]);
        let cover = choose(&mut world, record, 1);
        let id = world.collection(&[]);
        let item = add(&mut world, id, record);
        choose_none(&mut world, record);
        let gone = remove(&mut world, id, item);
        assert!(cover.is_file(), "it can come back");
        tell(&mut world, json!({ "do": "undo", "id": id, "removed": gone }));
        assert_eq!(shown(&world, id), [cover.clone()]);
        start_again(&world);
        assert_eq!(shown(&world, id), [cover.clone()], "what came back is not removed");
        remove(&mut world, id, item);
        assert!(cover.is_file());
        start_again(&world);
        assert!(!cover.exists());
    });
}

#[test]
fn a_cover_that_changed_between_the_removal_and_the_undo_is_still_there() {
    isolated("covers::a_cover_that_changed_between_the_removal_and_the_undo_is_still_there", true, |mut world| {
        let record = world.record("One", &["one"]);
        let first = choose(&mut world, record, 1);
        let id = world.collection(&[]);
        let item = add(&mut world, id, record);
        let gone = remove(&mut world, id, item);
        let second = choose(&mut world, record, 2);
        assert!(second.is_file() && first != second);
        tell(&mut world, json!({ "do": "undo", "id": id, "removed": gone }));
        assert_eq!(shown(&world, id), [first.clone()]);
        remove(&mut world, id, item);
        start_again(&world);
        assert!(!first.exists() && second.is_file(), "the record shows the second");
    });
}

#[test]
fn a_cover_two_removed_items_share_stays_while_either_can_come_back() {
    isolated("covers::a_cover_two_removed_items_share_stays_while_either_can_come_back", true, |mut world| {
        let record = world.record("One", &["one"]);
        let cover = choose(&mut world, record, 1);
        let (one, two) = (world.collection(&[]), world.collection(&[]));
        let (first, second) = (add(&mut world, one, record), add(&mut world, two, record));
        choose_none(&mut world, record);
        let (first, second) = (remove(&mut world, one, first), remove(&mut world, two, second));
        tell(&mut world, json!({ "do": "undo", "id": one, "removed": first }));
        tell(&mut world, json!({ "do": "delete", "id": one }));
        tell(&mut world, json!({ "do": "undo", "id": two, "removed": second }));
        assert_eq!(shown(&world, two), [cover.clone()]);
        tell(&mut world, json!({ "do": "add", "id": two, "items": [covered("album:other", &cover)] }));
        remove_all(&mut world, two);
        start_again(&world);
        assert!(!cover.exists());
    });
}

/// The same picture for something in a collection, and for a record, a
/// playlist of a source, an artist and another collection.
#[test]
fn a_cover_that_is_still_chosen_stays_until_that_lets_it_go_too() {
    isolated("covers::a_cover_that_is_still_chosen_stays_until_that_lets_it_go_too", true, |mut world| {
        let record = world.record("One", &["one"]);
        let of_record = choose(&mut world, record, 1);
        let playlist = card(&world, "playlist:one");
        let picked = world.image("2.png", 2);
        assert!(world.api.choose_album_art(playlist, Some(&picked)));
        let of_playlist = PathBuf::from(world.library().remote_artworks().unwrap().into_values().next().unwrap());
        let picked = world.image("3.png", 3);
        assert!(world.api.choose_artist_art("Ana", Some(&picked)));
        let of_artist = PathBuf::from(world.api.artist_art("Ana"));
        let other = world.collection(&[]);
        let picked = world.image("4.png", 4);
        tell(&mut world, json!({ "do": "cover", "id": other, "path": picked }));
        let of_other = PathBuf::from(store::get(&world.library(), other).unwrap().unwrap().cover);
        let covers = [&of_record, &of_playlist, &of_artist, &of_other];
        let there = |wanted: [bool; 4]| assert_eq!(covers.map(|cover| cover.is_file()), wanted);

        let items: Vec<NewItem> = covers.iter().enumerate().map(|(at, cover)| covered(&format!("album:{at}"), cover)).collect();
        let (emptied, deleted) = (world.collection(&items), world.collection(&items));
        remove_all(&mut world, emptied);
        tell(&mut world, json!({ "do": "delete", "id": deleted }));
        there([true; 4]);
        start_again(&world);
        there([true; 4]);

        choose_none(&mut world, record);
        there([false, true, true, true]);
        assert!(world.api.choose_album_art(playlist, None));
        there([false, false, true, true]);
        assert!(world.api.choose_artist_art("Ana", None));
        there([false, false, false, true]);
        tell(&mut world, json!({ "do": "cover", "id": other, "path": "" }));
        there([false; 4]);
    });
}

/// A track of a source's record goes in a playlist of the listener's, and the
/// library's row for that record takes the cover it shows. It is never written
/// again: with the file gone, the playlist would show a hole.
#[test]
fn a_cover_a_playlist_took_from_a_record_of_a_source_stays() {
    isolated("covers::a_cover_a_playlist_took_from_a_record_of_a_source_stays", true, |mut world| {
        let rows = world.search();
        let song = rows.iter().find(|row| matches!(row, FoundRow::Remote(found) if found.entity == "track")).unwrap();
        let track = world.api.found_track_ids(song);
        let record = card(&world, "album:one");
        let picked = world.image("1.png", 1);
        assert!(world.api.choose_album_art(record, Some(&picked)));
        let cover = PathBuf::from(world.library().remote_artworks().unwrap().into_values().next().unwrap());
        let playlist = world.api.create_playlist("Mine").unwrap();
        assert!(!world.api.add_track_ids_to_playlist(playlist, &track).rejected);
        let mosaic = |world: &mut World| world.api.playlist_covers(playlist).into_iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(mosaic(&mut world), [cover.clone()]);

        let id = world.collection(&[]);
        tell(&mut world, json!({ "do": "add", "id": id, "kind": "playlist", "ids": [playlist] }));
        assert_eq!(shown(&world, id), [cover.clone()]);
        assert!(world.api.choose_album_art(record, None));
        assert!(cover.is_file());
        remove_all(&mut world, id);
        assert!(cover.is_file());
        start_again(&world);
        assert_eq!(mosaic(&mut world), [cover.clone()]);
        assert!(cover.is_file(), "the playlist shows it");
    });
}

/// The list of what is blocked keeps the cover the record showed that day.
#[test]
fn a_cover_the_list_of_blocked_records_shows_stays() {
    isolated("covers::a_cover_the_list_of_blocked_records_shows_stays", true, |mut world| {
        let record = world.record("One", &["one"]);
        let cover = choose(&mut world, record, 1);
        let id = world.collection(&[]);
        add(&mut world, id, record);
        assert_eq!(world.api.blacklist_album_call("blacklist:block", record), Some(true));
        choose_none(&mut world, record);
        assert!(cover.is_file());
        remove_all(&mut world, id);
        start_again(&world);
        let listed: Value = serde_json::from_str(&world.api.blacklist_json(1, "")).unwrap();
        assert_eq!(listed["albums"]["rows"][0]["artwork"], cover.display().to_string());
        assert!(cover.is_file(), "the list shows it");
    });
}

#[test]
fn the_covers_of_what_went_with_its_server_go_at_the_next_start() {
    isolated("covers::the_covers_of_what_went_with_its_server_go_at_the_next_start", true, |mut world| {
        let (record, other) = (world.record("One", &["one"]), world.record("Two", &["two"]));
        let (alone, shared) = (choose(&mut world, record, 1), choose(&mut world, other, 2));
        let lib = world.library();
        let source = lib.add_server(&chilpa_library::NewServer { provider: "server".into(), instance: "one".into(), libraries: "[]".into(), details: "{}".into(), ..Default::default() }).unwrap();
        let theirs = |reference: &str, cover: &Path| {
            let mut item = covered(reference, cover);
            (item.target.origin, item.target.provider, item.target.instance) = (Origin::Server, "server".into(), "one".into());
            item
        };
        let id = world.collection(&[theirs("1", &alone), theirs("2", &shared), covered("album:one", &shared)]);
        choose_none(&mut world, record);
        choose_none(&mut world, other);
        lib.remove_source(source).unwrap();
        assert_eq!(shown(&world, id), [shared.clone()], "only what was the server's left");
        start_again(&world);
        assert!(!alone.exists());
        assert_eq!(shown(&world, id), [shared]);
    });
}

#[test]
fn a_deleted_collection_leaves_no_cover_behind_not_even_of_what_was_removed_from_it() {
    isolated("covers::a_deleted_collection_leaves_no_cover_behind_not_even_of_what_was_removed_from_it", true, |mut world| {
        let (record, other) = (world.record("One", &["one"]), world.record("Two", &["two"]));
        let (out, kept) = (choose(&mut world, record, 1), choose(&mut world, other, 2));
        let id = world.collection(&[]);
        let item = add(&mut world, id, record);
        add(&mut world, id, other);
        choose_none(&mut world, record);
        choose_none(&mut world, other);
        remove(&mut world, id, item);
        tell(&mut world, json!({ "do": "delete", "id": id }));
        assert!(out.is_file() && !kept.exists(), "what it had goes at once");
        start_again(&world);
        assert!(!out.exists());
    });
}

/// It ends after the rows were forgotten and before the files went: they stay
/// for ever, and nothing that is shown is missing.
#[test]
fn a_start_cut_short_leaves_a_file_and_never_a_missing_one() {
    isolated("covers::a_start_cut_short_leaves_a_file_and_never_a_missing_one", true, |mut world| {
        let (record, other) = (world.record("One", &["one"]), world.record("Two", &["two"]));
        let (alone, shared) = (choose(&mut world, record, 1), choose(&mut world, other, 2));
        let id = world.collection(&[covered("album:one", &alone), covered("album:two", &shared)]);
        choose_none(&mut world, record);
        remove_all(&mut world, id);
        let lib = world.library();
        removed::release(&lib, &removed::items(&lib).unwrap(), |_| {}).unwrap();
        start_again(&world);
        assert!(alone.is_file() && shared.is_file());
        assert_eq!(PathBuf::from(world.api.album(other).unwrap().artwork_path), shared);
        // Picked again, it is the same file and goes as any other.
        assert_eq!(choose(&mut world, record, 1), alone);
        choose_none(&mut world, record);
        assert!(!alone.exists());
    });
}

#[test]
fn nothing_is_let_go_while_it_is_off() {
    isolated("covers::nothing_is_let_go_while_it_is_off", false, |mut world| {
        let record = world.record("One", &["one"]);
        let cover = choose(&mut world, record, 1);
        let id = world.collection(&[covered("album:one", &cover)]);
        let lib = world.library();
        store::remove(&lib, id, &[store::items(&lib, id).unwrap()[0].id], 0).unwrap();
        choose_none(&mut world, record);
        let kept = removed::items(&lib).unwrap();
        assert_eq!(kept.len(), 1);
        let mut started = Chilpa::with_listed(Vec::new(), Vec::new());
        let before = threads();
        assert!(started.album(record).is_some(), "it opens the library");
        until_no_thread_lets_go(&before);
        assert!(cover.is_file());
        assert_eq!(removed::items(&lib).unwrap(), kept);
    });
}
