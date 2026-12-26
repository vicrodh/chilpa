use super::sonic::Model;
use super::plugin_reads::{plugin_query, MatchItem};
use super::Library;
use rusqlite::params;
use std::collections::HashSet;

/// The same record on disk and on a server, a jazz record and a thrash
/// record on disk. Tracks 1-2 and 3-4 are the two copies.
fn seeded_with_server_copy() -> Library {
    let lib = Library::in_memory().unwrap();
    let local = lib.source_id("local", "default").unwrap();
    let server = lib.source_id("server-a", "home").unwrap();
    let db = lib.connection();
    db.execute("UPDATE sources SET kind = 'server', label = 'Home Server' WHERE id = ?1", [server]).unwrap();
    for (id, title, artist, year) in [(1, "Ride the Lightning", "Band", 1984), (2, "Ride the Lightning", "Band", 1984), (3, "Kind of Blue", "Miles", 1959), (4, "Other", "Group", 1986)] {
        // Each copy is its own edition, as a scan or a server sync makes it.
        db.execute("INSERT INTO albums(id, title, album_artist, year, version_key) VALUES (?1, ?2, ?3, ?4, ?5)", params![id, title, artist, year, format!("edition-{id}")]).unwrap();
    }
    for (id, source, album, title, artist, path) in [
        (1, local, 1, "Fight Fire", "Band", "/m/1.flac"), (2, local, 1, "Creeping Death", "Band", "/m/2.flac"),
        (3, server, 2, "Fight Fire", "Band", "item-3"), (4, server, 2, "Creeping Death", "Band", "item-4"),
        (5, local, 3, "So What", "Miles", "/m/5.flac"), (6, local, 4, "Thrash", "Group", "/m/6.flac"),
    ] {
        db.execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, track_number, duration_ms, added_at, codec) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1000, 1, ?8)",
            params![id, source, path, title, artist, album, 2 - id % 2, if source == server { Some("flac") } else { None }]).unwrap();
    }
    db.execute("INSERT INTO genres(id, name) VALUES (1, 'Metal'), (2, 'Jazz'), (3, 'Thrash Metal')", []).unwrap();
    db.execute("INSERT INTO track_genres(track_id, genre_id) VALUES (1, 1), (2, 1), (3, 1), (4, 1), (5, 2), (6, 3)", []).unwrap();
    db.execute("UPDATE tracks SET isrc = 'USAB10000001' WHERE id = 5", []).unwrap();
    lib
}

/// The folders are not mounted: nothing on disk can play.
fn set_root_reachable_for_test(lib: &Library, reachable: bool) {
    lib.connection().execute("UPDATE tracks SET reachable = ?1 WHERE source_id = (SELECT id FROM sources WHERE kind = 'local')", [reachable]).unwrap();
}

#[test]
fn a_plugin_query_refuses_fields_that_count_what_the_listener_does() {
    for text in ["plays:5..", "rating:4", "tag:gym", "added:30d", "quality:hires", "bits:24", "rate:96k", "genre:jazz plays:1", "-(rating:1)"] {
        assert!(plugin_query(text).is_err(), "{text}");
    }
    for text in ["genre:\"heavy metal\",thrash year:1980..1989", "(genre:pop | artist:\"bill evans\") composer:x", "title:\"blue in green\"", ""] {
        assert!(plugin_query(text).is_ok(), "{text}");
    }
    assert!(plugin_query(&"a".repeat(1001)).is_err(), "a query has a size");
}

#[test]
fn the_same_record_on_a_server_and_on_disk_lists_once_and_the_local_copy_wins() {
    let lib = seeded_with_server_copy();
    let metal = plugin_query("genre:metal").unwrap();
    let (rows, total) = lib.list_tracks(Some(&metal), 0, 500).unwrap();
    assert_eq!(total, rows.len());
    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    assert_eq!(ids, [1, 2, 6], "one copy, and \"metal\" stands for Thrash Metal too: {rows:?}");
    assert!(rows.iter().all(|r| r.origin == "local"), "{rows:?}");
    assert_eq!(rows[0].codec.as_deref(), Some("flac"), "a file's extension says its format");
    set_root_reachable_for_test(&lib, false);
    let (rows, _) = lib.list_tracks(Some(&metal), 0, 500).unwrap();
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), [3, 4], "the server copy plays when the disk is gone");
    assert!(rows.iter().all(|r| r.origin == "Home Server"), "{rows:?}");
    let (albums, total) = lib.list_albums(Some(&metal), 0, 500).unwrap();
    assert_eq!((albums.len(), total), (1, 1));
    assert_eq!((albums[0].id, albums[0].tracks, albums[0].origin.as_str()), (2, 2, "Home Server"));
}

#[test]
fn a_disabled_server_is_not_part_of_the_library() {
    let lib = seeded_with_server_copy();
    set_root_reachable_for_test(&lib, false);
    lib.connection().execute("UPDATE sources SET enabled = 0 WHERE kind = 'server'", []).unwrap();
    let (rows, total) = lib.list_tracks(None, 0, 500).unwrap();
    assert!(rows.is_empty() && total == 0, "{rows:?}");
    let found = lib.match_tracks(&[MatchItem { title: "Fight Fire", artist: "Band", ..Default::default() }], 3).unwrap();
    assert!(found[0].is_empty(), "{found:?}");
    assert_eq!(lib.match_albums(&[("Ride the Lightning", "Band")]).unwrap(), [None]);
}

#[test]
fn pages_carry_no_paths_and_add_up_to_the_total() {
    let lib = seeded_with_server_copy();
    let mut seen = Vec::new();
    let mut totals = HashSet::new();
    for after in [0, 2, 4] {
        let (rows, total) = lib.list_tracks(None, after, 2).unwrap();
        assert!(!format!("{rows:?}").contains("/m/"), "{rows:?}");
        totals.insert(total);
        seen.extend(rows.into_iter().map(|r| r.id));
    }
    assert_eq!(totals, HashSet::from([4]));
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert_eq!(seen.iter().collect::<HashSet<_>>().len(), 4, "no track twice");
}

#[test]
fn match_finds_by_title_and_artist_or_isrc_and_keeps_the_order_of_the_items() {
    let lib = seeded_with_server_copy();
    let items = [
        MatchItem { title: "Creeping Death", artist: "Band", ..Default::default() },
        MatchItem { title: "So What", artist: "Miles", ..Default::default() },
        MatchItem { title: "Nothing Here", artist: "Nobody", ..Default::default() },
        MatchItem { title: "Unknown", artist: "", album: "", isrc: "usab10000001" },
        MatchItem { title: "Creeping Death", artist: "Band feat. Someone", ..Default::default() },
    ];
    let found = lib.match_tracks(&items, 3).unwrap();
    let ids: Vec<Vec<i64>> = found.iter().map(|rows| rows.iter().map(|r| r.id).collect()).collect();
    assert_eq!(ids, vec![vec![2], vec![5], vec![], vec![5], vec![2]], "the server copy is the same record");
    let albums = lib.match_albums(&[("Kind of Blue", "Miles"), ("Ride the Lightning (Remastered)", "Band"), ("Nope", "Nobody")]).unwrap();
    assert_eq!(albums.iter().map(|a| a.as_ref().map(|a| a.id)).collect::<Vec<_>>(), [Some(3), Some(1), None]);
}

#[test]
fn only_present_reachable_tracks_of_enabled_library_sources_are_available() {
    let lib = seeded_with_server_copy();
    let db = lib.connection();
    let service = lib.source_id("service-a", "account").unwrap();
    db.execute("INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (7, ?1, 'x:7', 'Elsewhere', 'Band', 1000, 1)", [service]).unwrap();
    db.execute("UPDATE tracks SET present = 0 WHERE id = 6", []).unwrap();
    let available = |id| lib.is_available_library_track(id).unwrap();
    assert!(available(1) && available(3), "on disk and on a server");
    assert!(!available(6), "removed");
    assert!(!available(7), "a service is not the library");
    db.execute("UPDATE sources SET enabled = 0 WHERE kind = 'server'", []).unwrap();
    assert!(!available(3), "the server is off");
    set_root_reachable_for_test(&lib, false);
    assert!(!available(1), "the folder is not mounted");
}

fn vector(direction: usize, noise: f32) -> Vec<f32> {
    (0..crate::store::sonic::VECTOR_LENGTH).map(|i| if i == direction { 1.0 } else { noise * ((i % 7) as f32 - 3.0) / 3.0 }).collect()
}

/// Twelve rock tracks pointing one way, eight jazz tracks another.
fn analyzed() -> Library {
    let lib = Library::in_memory().unwrap();
    let local = lib.source_id("local", "default").unwrap();
    let db = lib.connection();
    db.execute("INSERT INTO genres(id, name) VALUES (1, 'Rock'), (2, 'Jazz')", []).unwrap();
    for id in 1..=20 {
        db.execute("INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, 'A', 1000, 1)",
            params![id, local, format!("/m/{id}.flac"), format!("Track {id}")]).unwrap();
        db.execute("INSERT INTO track_genres(track_id, genre_id) VALUES (?1, ?2)", params![id, if id <= 12 { 1 } else { 2 }]).unwrap();
        let direction = if id <= 12 { 0 } else { 5 };
        let noise = if id <= 12 { 0.01 * id as f32 } else { 0.02 };
        assert!(lib.hear_now(id, &Model::new("a", 1), [0.1; 6], &vector(direction, noise)).unwrap());
    }
    lib
}

#[test]
fn fewer_than_five_analyzed_seeds_give_no_answer() {
    let lib = analyzed();
    assert!(lib.similar_to(&[1, 2, 3, 4], None, &HashSet::new(), 10).unwrap().is_none());
    assert!(lib.similar_to(&[1, 2, 3, 4, 900], None, &HashSet::new(), 10).unwrap().is_none(), "a track without a vector is not a seed");
}

#[test]
fn seeds_and_neighbours_are_of_one_version_of_the_model() {
    let lib = analyzed();
    // The next version has heard three of them, and says they are jazz.
    for id in [1, 2, 7] {
        assert!(lib.hear_now(id, &Model::new("a", 2), [0.1; 6], &vector(5, 0.0)).unwrap());
    }
    let (seeds, found) = lib.similar_to(&[13, 14, 15, 16, 17], None, &HashSet::new(), 20).unwrap().unwrap();
    assert_eq!((seeds, found.len()), (5, 15), "each track once");
    let ids: Vec<i64> = found.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids[..3], [18, 19, 20], "the first version's jazz, and not what the second calls so");
}

#[test]
fn the_closest_tracks_come_first_and_excluded_ones_never_come() {
    let lib = analyzed();
    let (seeds, found) = lib.similar_to(&[1, 2, 3, 4, 5], None, &HashSet::from([6]), 10).unwrap().unwrap();
    assert_eq!(seeds, 5);
    let ids: Vec<i64> = found.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), 10);
    assert_eq!(&ids[..6], [7, 8, 9, 10, 11, 12], "the rock tracks, nearest first: {ids:?}");
    assert!(!ids.contains(&6) && !ids.iter().any(|id| (1..=5).contains(id)), "{ids:?}");
    assert!(found.iter().all(|(_, like)| (1..=5).contains(like)), "{found:?}");
}

#[test]
fn a_scope_keeps_the_neighbours_inside_it() {
    let lib = analyzed();
    let jazz = plugin_query("genre:jazz").unwrap();
    let (_, found) = lib.similar_to(&[1, 2, 3, 4, 5], Some(&jazz), &HashSet::new(), 4).unwrap().unwrap();
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|(id, _)| (13..=20).contains(id)), "closer rock tracks stay out: {found:?}");
}

#[test]
fn a_recording_comes_once_and_not_as_a_copy_of_what_was_given_or_excluded() {
    let lib = analyzed();
    lib.connection().execute_batch("UPDATE tracks SET title = 'Track 1' WHERE id = 7; UPDATE tracks SET title = 'Track 6' WHERE id = 8;
        UPDATE tracks SET title = 'Track 9' WHERE id = 10").unwrap();
    let (_, found) = lib.similar_to(&[1, 2, 3, 4, 5], None, &HashSet::from([6]), 4).unwrap().unwrap();
    let ids: Vec<i64> = found.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids[..3], [9, 11, 12], "7 is the seed 1, 8 the excluded 6 and 10 is 9 again: {ids:?}");
    assert_eq!(ids.len(), 4, "and what is left out takes no place");
}
