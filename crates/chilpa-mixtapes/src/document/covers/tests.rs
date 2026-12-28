//! With files that are there, as nothing else is a cover to make a picture of.

use super::*;
use crate::document::{page, Now};
use crate::model::{Kind, NewItem};
use crate::tests::{item, library, plugin, Memory, NOW};
use crate::{refs, store, Origin};
use std::path::Path;

const ALL: usize = usize::MAX;

fn run(lib: &Library, sql: &str) { lib.connection().execute_batch(sql).unwrap() }

fn kept(lib: &Library, items: &[NewItem]) -> i64 { store::create(lib, "Mix", items, NOW).unwrap() }

fn of(lib: &Library, kind: Kind, id: i64) -> NewItem { refs::of(lib, kind, id).unwrap().unwrap() }

/// Files of these names.
fn files<const N: usize>(dir: &Path, names: [&str; N]) -> [String; N] {
    names.map(|name| {
        let path = dir.join(name);
        std::fs::write(&path, b"").unwrap();
        path.display().to_string()
    })
}

/// A record of a plugin's, kept with this cover.
fn with(reference: &str, cover: &str) -> NewItem { NewItem { cover: cover.into(), ..plugin(reference) } }

fn seen(cover: Option<&str>) -> Now { Now { title: "Seen".into(), cover: cover.map(Into::into), ..Now::default() } }

/// All of them, once they are seen to be those of the page's rows.
fn all(lib: &Library, id: i64, sources: &dyn Sources) -> Vec<String> {
    let covers = covers(lib, id, ALL, sources).unwrap();
    let mut rows: Vec<String> = Vec::new();
    for item in page(lib, id, sources)["items"].as_array().unwrap() {
        let cover = item["cover"].as_str().unwrap().to_string();
        if Path::new(&cover).is_file() && !rows.contains(&cover) { rows.push(cover); }
    }
    assert_eq!(covers, rows, "what the rows show");
    covers
}

#[test]
fn they_come_in_the_order_of_the_items_each_once() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [a, b, c] = files(dir.path(), ["a", "b", "c"]);
    // More than are looked at together, with one of its own at the end.
    let mut items = vec![with("1", &b), with("2", &a), with("3", ""), with("4", &b)];
    items.extend((0..200).map(|at| with(&format!("more:{at}"), &a)));
    items.push(with("last", &c));
    let id = kept(&lib, &items);
    assert_eq!(all(&lib, id, &Memory::default()), [b.clone(), a.clone(), c.clone()]);
    let last = store::items(&lib, id).unwrap().last().unwrap().id;
    store::move_item(&lib, id, last, 0, NOW).unwrap();
    assert_eq!(all(&lib, id, &Memory::default()), [c, b, a]);
}

#[test]
fn no_more_than_asked_for_are_given_or_looked_at() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [a, b, c] = files(dir.path(), ["a", "b", "c"]);
    let mut items = vec![with("1", "/not/there"), with("2", &a), with("3", &a), with("4", &b), with("5", &c)];
    items.extend((0..1000).map(|at| with(&format!("more:{at}"), "")));
    let id = kept(&lib, &items);
    let memory = Memory::default();
    assert_eq!(covers(&lib, id, 2, &memory).unwrap(), [a.clone(), b.clone()], "one that is missing takes no place");
    assert_eq!(memory.looks.get(), 4);
    assert_eq!(covers(&lib, id, 0, &memory).unwrap(), [""; 0]);
    assert_eq!(memory.looks.get(), 4);
    assert_eq!(covers(&lib, id, 3, &memory).unwrap(), [a, b, c]);
}

#[test]
fn a_cover_chosen_for_the_record_goes_over_its_own() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [own, chosen, other] = files(dir.path(), ["own", "chosen", "other"]);
    run(&lib, &format!("UPDATE albums SET artwork_path = '{own}' WHERE id = 1; UPDATE albums SET artwork_path = '{other}' WHERE id = 2;"));
    let id = kept(&lib, &[of(&lib, Kind::Album, 1), of(&lib, Kind::Track, 1), of(&lib, Kind::Track, 2)]);
    lib.set_album_artwork(1, Some(&chosen)).unwrap();
    assert_eq!(all(&lib, id, &Memory::default()), [chosen, other.clone()], "for the record and for its track");
    lib.set_album_artwork(1, None).unwrap();
    assert_eq!(all(&lib, id, &Memory::default()), [own, other]);
}

#[test]
fn an_item_gives_the_cover_it_has_now_and_not_the_one_it_was_kept_with() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [old, new, server, theirs, mine] = files(dir.path(), ["old", "new", "server", "theirs", "mine"]);
    run(&lib, &format!("INSERT INTO sources(id, provider, instance, label, kind) VALUES (7, 'server', 'one:8080', 'Home', 'server');
        INSERT INTO albums(id, title, album_artist, version_key, artwork_path) VALUES (7, 'Away', 'Ana', '7:al', '{old}');
        INSERT INTO tracks(id, source_id, external_id, title, album_id, duration_ms, added_at) VALUES (7, 7, 'away', 'Far', 7, 1000, 1);
        UPDATE albums SET artwork_path = '{old}';"));
    let list = lib.create_playlist(lib.source_id("local", "default").unwrap(), "Evening", "").unwrap();
    run(&lib, &format!("INSERT INTO playlist_tracks(playlist_id, position, track_id, external_id) VALUES ({list}, 0, 2, '/m/2.flac'), ({list}, 1, 1, '/m/1.flac')"));
    let items = [of(&lib, Kind::Track, 1), of(&lib, Kind::Album, 7), with("album:1", &old), of(&lib, Kind::Playlist, list)];
    assert!(items.iter().all(|item| item.cover == old));
    let id = kept(&lib, &items);
    run(&lib, &format!("UPDATE albums SET artwork_path = '{new}' WHERE id = 1; UPDATE albums SET artwork_path = '{server}' WHERE id = 7;
        UPDATE albums SET artwork_path = '{mine}' WHERE id = 2;"));
    let memory = Memory::with("album:1", seen(Some(&theirs)));
    assert_eq!(all(&lib, id, &memory), [new.clone(), server.clone(), theirs.clone(), mine], "a playlist gives the first of its records', as its row");
    run(&lib, &format!("UPDATE playlists SET artwork_path = '{old}';"));
    assert_eq!(all(&lib, id, &memory), [new.clone(), server, theirs.clone(), old.clone()], "or its own");
    // One that lost its cover has none, whatever it was kept with.
    run(&lib, "UPDATE albums SET artwork_path = NULL WHERE id = 7; UPDATE playlists SET artwork_path = NULL; DELETE FROM playlist_tracks;");
    assert_eq!(all(&lib, id, &memory), [new, theirs]);
}

#[test]
fn a_playlist_gives_the_cover_chosen_for_it_over_its_own() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [own, chosen] = files(dir.path(), ["own", "chosen"]);
    let list = lib.create_playlist(lib.source_id("local", "default").unwrap(), "Evening", "").unwrap();
    run(&lib, &format!("UPDATE playlists SET artwork_path = '{own}' WHERE id = {list};"));
    let id = kept(&lib, &[of(&lib, Kind::Playlist, list)]);
    lib.set_playlist_artwork(list, Some(&chosen)).unwrap();
    assert_eq!(all(&lib, id, &Memory::default()), std::slice::from_ref(&chosen));
    assert_eq!(of(&lib, Kind::Playlist, list).cover, chosen, "and is kept with it from now on");
    lib.set_playlist_artwork(list, None).unwrap();
    assert_eq!(all(&lib, id, &Memory::default()), [own]);
}

#[test]
fn an_item_of_a_plugin_gives_what_the_plugin_showed_of_it() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [then, now, track] = files(dir.path(), ["then", "now", "track"]);
    let id = kept(&lib, &[with("album:1", ""), NewItem { cover: then.clone(), ..item(Kind::Track, Origin::Plugin, "track:1", "Song") }]);
    let mut memory = Memory::with("album:1", seen(Some(&now)));
    memory.known.insert("track:1".into(), seen(Some(&track)));
    assert_eq!(all(&lib, id, &memory), [now, track]);
    memory.known.insert("track:1".into(), seen(None));
    memory.known.insert("album:1".into(), seen(None));
    assert_eq!(all(&lib, id, &memory), std::slice::from_ref(&then), "it does not say one, so it is the one kept");
    memory.known.insert("track:1".into(), seen(Some("https://example.invalid/never-fetched.jpg")));
    assert_eq!(all(&lib, id, &memory), [""; 0], "an address is not a file");
}

#[test]
fn an_item_nothing_is_known_of_gives_the_one_it_was_kept_with() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [lost, unseen, off, new] = files(dir.path(), ["lost", "unseen", "off", "new"]);
    run(&lib, &format!("UPDATE albums SET artwork_path = '{lost}' WHERE id = 1;"));
    let mut away = item(Kind::Album, Origin::Server, "al", "Away");
    away.cover = off.clone();
    let id = kept(&lib, &[of(&lib, Kind::Album, 1), with("album:1", &unseen), away]);
    run(&lib, &format!("DELETE FROM tracks WHERE id = 1; DELETE FROM albums WHERE id = 1;
        INSERT INTO sources(id, provider, instance, label, kind, enabled) VALUES (7, 'server', 'one:8080', 'Home', 'server', 0);
        INSERT INTO albums(id, title, album_artist, version_key, artwork_path) VALUES (7, 'Away', 'Ana', '7:al', '{new}');"));
    assert_eq!(all(&lib, id, &Memory::default()), [lost.clone(), unseen.clone(), off.clone()], "a server that is off is as it was");
    let mut memory = Memory::with("album:1", seen(Some(&new)));
    memory.off = true;
    assert_eq!(all(&lib, id, &memory), [lost, unseen, off], "and so is a plugin");
    assert_eq!(memory.looks.get(), 0);
}

#[test]
fn a_file_that_is_gone_is_left_out_with_its_item() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [a, b] = files(dir.path(), ["a", "b"]);
    run(&lib, &format!("UPDATE albums SET artwork_path = '{a}';"));
    let folder = dir.path().display().to_string();
    let id = kept(&lib, &[of(&lib, Kind::Album, 1), with("1", &folder), with("2", &b)]);
    run(&lib, "UPDATE albums SET artwork_path = '/gone' WHERE id = 1;");
    assert_eq!(all(&lib, id, &Memory::default()), std::slice::from_ref(&b), "not the one it was kept with either");
    std::fs::remove_file(&b).unwrap();
    assert_eq!(all(&lib, id, &Memory::default()), [""; 0]);
}

#[test]
fn a_smart_playlist_gives_none_and_neither_does_the_collection_itself() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [own, a] = files(dir.path(), ["own", "a"]);
    run(&lib, "INSERT INTO smart_playlists(id, name, definition_json, created_at, updated_at) VALUES (3, 'Loud', '{}', 1, 1);");
    let id = kept(&lib, &[of(&lib, Kind::Smart, 3), with("1", &a)]);
    store::set_cover(&lib, id, &own, NOW).unwrap();
    assert_eq!(all(&lib, id, &Memory::default()), [a]);
}

#[test]
fn a_collection_that_is_not_there_gives_none() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let [a] = files(dir.path(), ["a"]);
    let id = kept(&lib, &[with("1", &a)]);
    assert_eq!(all(&lib, id, &Memory::default()), [a]);
    assert_eq!(covers(&lib, id + 1, ALL, &Memory::default()).unwrap(), [""; 0], "unknown");
    store::delete(&lib, id).unwrap();
    assert_eq!(covers(&lib, id, ALL, &Memory::default()).unwrap(), [""; 0], "deleted");
}

/// The time goes to whoever runs it with `--ignored --nocapture`: a shared
/// machine is no place to assert one. That a long one is read to its end is
/// in `they_come_in_the_order_of_the_items_each_once`.
#[test]
#[ignore = "it measures: minutes under load, and nothing else is checked here"]
fn a_collection_of_five_thousand_items() {
    let (lib, dir) = (library(), tempfile::tempdir().unwrap());
    let home = lib.source_id("local", "default").unwrap();
    for at in 0..40 { files(dir.path(), [format!("{at}").as_str()]); }
    let folder = dir.path().display();
    run(&lib, &format!("BEGIN;
        WITH RECURSIVE n(i) AS (SELECT 100 UNION ALL SELECT i + 1 FROM n WHERE i < 5099) INSERT INTO albums(id, title, album_artist, artwork_path) SELECT i, 'Record ' || i, 'Ana', '{folder}/' || (i % 40) FROM n;
        WITH RECURSIVE n(i) AS (SELECT 1000 UNION ALL SELECT i + 1 FROM n WHERE i < 50999)
            INSERT INTO tracks(id, source_id, external_id, title, album_id, duration_ms, added_at)
            SELECT i, {home}, '/m/' || i || '.flac', 'Song ' || i, 100 + (i - 1000) / 10, 1000, 1 FROM n;
        COMMIT;"));
    // Fifty lists of a hundred tracks.
    let lists: Vec<NewItem> = (0..50).map(|at| {
        let list = lib.create_playlist(home, &format!("List {at}"), "").unwrap();
        run(&lib, &format!("INSERT INTO playlist_tracks(playlist_id, position, track_id, external_id)
            SELECT {list}, id, id, external_id FROM tracks WHERE id >= {} LIMIT 100", 1000 + at * 100));
        of(&lib, Kind::Playlist, list)
    }).collect();
    lib.update_statistics().unwrap();
    let mixed = |at: i64| match at % 4 {
        0 => plugin(&format!("album:{at}")),
        1 => of(&lib, Kind::Track, 1000 + at),
        _ => of(&lib, Kind::Album, 100 + at),
    };
    let every: [(&str, Vec<NewItem>); 4] = [("mixed", (0..5000).map(mixed).collect()), ("records", (0..5000).map(|at| of(&lib, Kind::Album, 100 + at)).collect()),
        ("tracks", (0..5000).map(|at| of(&lib, Kind::Track, 1000 + at)).collect()), ("playlists", lists.into_iter().cycle().take(5000).collect())];
    for (name, items) in every {
        let id = kept(&lib, &items);
        // There are forty at the most, so the last two look at every item.
        for most in [20, 41, ALL] {
            let start = std::time::Instant::now();
            let covers = covers(&lib, id, most, &Memory::default()).unwrap();
            println!("5000 {name}, at most {most}: {} covers in {:?}", covers.len(), start.elapsed());
            assert!(!covers.is_empty() && covers.len() <= most.min(40));
        }
    }
}
