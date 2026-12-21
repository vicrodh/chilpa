//! Every list the library orders for a person counts up the way a person
//! does: "B2" before "B10", "Track 9" before "Track 10".

use super::{AlbumSort, Filter, Library, TrackOrder};
use rusqlite::params;
use std::cmp::Ordering;

/// Four records and five tracks whose names hold numbers that text order
/// puts out of place, in mixed case.
fn numbered() -> Library {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    for (id, title, artist) in [(1, "Volume 10", "B10"), (2, "Volume 2", "B2"), (3, "volume 1", "b1"), (4, "Volume 9", "B9")] {
        lib.connection()
            .execute("INSERT INTO albums(id, title, album_artist, year) VALUES (?1, ?2, ?3, 2000)", params![id, title, artist])
            .unwrap();
    }
    for (id, album, title, artist) in [(1, 1, "Track 10", "B10"), (2, 2, "Track 2", "B2"), (3, 3, "track 1", "b1"), (4, 4, "Track 9", "B9"), (5, 1, "Track 11", "B10")] {
        lib.connection()
            .execute(
                "INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, disc_number, track_number, added_at, duration_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?1, 0, 1000)",
                params![id, source, format!("/{id}.flac"), title, artist, album],
            )
            .unwrap();
        lib.set_track_genres(id, &[format!("Genre {}", id * 3)]).unwrap();
    }
    lib
}

fn in_order(db: &rusqlite::Connection) -> Vec<String> {
    let mut stmt = db
        .prepare("SELECT column1 FROM (VALUES ('B10'), ('b2'), ('B1'), ('B11'), ('B9')) ORDER BY column1 COLLATE NATURAL_ORDER")
        .unwrap();
    stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn every_connection_the_library_opens_knows_the_natural_order() {
    let expected = ["B1", "b2", "B9", "B10", "B11"];
    assert_eq!(in_order(Library::in_memory().unwrap().connection()), expected, "in memory");
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let main = Library::open(&path).unwrap();
    assert_eq!(in_order(main.connection()), expected, "the main connection");
    assert_eq!(in_order(Library::open_existing(&path).unwrap().connection()), expected, "a background writer");
    assert_eq!(in_order(Library::open_read_only(&path).unwrap().connection()), expected, "a reader");
}

#[test]
fn records_count_up_on_the_grid() {
    let lib = numbered();
    assert_eq!(lib.album_ids(AlbumSort::Title).unwrap(), [3, 2, 4, 1], "by title");
    assert_eq!(lib.album_ids(AlbumSort::Artist).unwrap(), [3, 2, 4, 1], "by artist");
    let titles: Vec<String> = lib.albums(50, 0).unwrap().into_iter().map(|album| album.title).collect();
    assert_eq!(titles, ["volume 1", "Volume 2", "Volume 9", "Volume 10"]);
    let column: Vec<String> = lib.facet_albums(&Filter::default()).unwrap().into_iter().map(|entry| entry.label).collect();
    assert_eq!(column, ["volume 1", "Volume 2", "Volume 9", "Volume 10"], "the albums column");
}

#[test]
fn artists_count_up() {
    let lib = numbered();
    let names: Vec<String> = lib.artists(50, 0).unwrap().into_iter().map(|artist| artist.name).collect();
    assert_eq!(names, ["b1", "B2", "B9", "B10"]);
    let labels: Vec<String> = lib.facet_artists(&Filter::default()).unwrap().into_iter().map(|entry| entry.label).collect();
    assert_eq!(labels, ["b1", "B2", "B9", "B10"], "the artists column");
}

#[test]
fn tracks_count_up() {
    let lib = numbered();
    let ids = |order: &str| lib.browse_ids(&Filter::default(), TrackOrder::from_name(order)).unwrap().ids;
    assert_eq!(ids("title"), [3, 2, 4, 1, 5], "track 1, 2, 9, 10, 11");
    assert_eq!(ids("title-desc"), [5, 1, 4, 2, 3]);
    assert_eq!(ids("album"), [3, 2, 4, 1, 5], "volume 1, 2, 9, 10");
    assert_eq!(ids("artist"), [3, 2, 4, 1, 5], "b1, B2, B9, B10");
    assert_eq!(ids("performer"), [3, 2, 4, 1, 5]);
}

#[test]
fn genres_count_up() {
    let lib = numbered();
    let names: Vec<String> = lib.facet_genres(&Filter::default()).unwrap().into_iter().map(|entry| entry.label).collect();
    assert_eq!(names, ["Genre 3", "Genre 6", "Genre 9", "Genre 12", "Genre 15"]);
}

/// Tracks a source keeps outside the library are ordered in Rust and
/// merged with these: both have to give the same order.
#[test]
fn the_rust_order_is_the_natural_order_the_database_gives() {
    let lib = numbered();
    let orders = ["artist", "album", "year", "added", "title", "plays", "duration", "duration-desc", "disc",
        "artist-desc", "title-desc", "year-desc", "performer", "album-desc", "added-asc", "plays-asc"];
    for group in ["", "album", "artist", "name", "genre"] {
        for name in orders {
            let order = TrackOrder::from_name(name);
            let filter = Filter { grouped_by: group.into(), ..Filter::default() };
            let (snapshot, keys) = lib.browse_rows(&filter, order, true).unwrap();
            let mut sorted: Vec<(i64, _)> = snapshot.ids.iter().copied().zip(keys).collect();
            let expected = sorted.clone();
            sorted.reverse();
            sorted.sort_by(|a, b| order.compare(group, &a.1, &b.1));
            for (actual, expected) in sorted.iter().zip(&expected) {
                assert_eq!(order.compare(group, &actual.1, &expected.1), Ordering::Equal, "{name} grouped by '{group}': {} vs {}", actual.0, expected.0);
            }
        }
    }
    for order in AlbumSort::all() {
        let ids = lib.album_ids(order).unwrap();
        let keys = lib.album_keys(&ids).unwrap();
        let mut sorted = ids.clone();
        sorted.reverse();
        sorted.sort_by(|a, b| order.compare(&keys[a], &keys[b]));
        assert_eq!(sorted, ids, "{order:?}");
    }
}
