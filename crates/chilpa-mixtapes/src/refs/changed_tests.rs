//! A local record kept in a mixtape, after the library made other records of
//! its tracks: each case goes through what the library does then.

use super::tests::{keep, library, now, record, run, tracks};
use super::*;
use crate::store;
use rusqlite::functions::FunctionFlags;
use rusqlite::params;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;

/// A record in the library: its title, artist, folder and tracks.
type Shelved<'a> = (&'a str, &'a str, &'a str, &'a [i64]);

const LIVE: Shelved = ("Live", "Ana", "/m/Z", &[1, 2, 3]);
/// Its folder comes first, so the assembly names its record first and gives
/// it the lowest row its tracks were in.
const ALPHA: Shelved = ("Alpha", "Bea", "/m/A", &[10, 11, 12]);

/// Records in rows 1, 2..., each track as long as its id says.
fn shelf(records: &[Shelved]) -> Library {
    let (lib, _) = library();
    fill(&lib, records);
    lib
}

fn fill(lib: &Library, records: &[Shelved]) {
    let home = lib.source_id("local", "default").unwrap();
    for (at, (title, artist, folder, ids)) in records.iter().enumerate() {
        let row = at as i64 + 1;
        lib.connection().execute("INSERT INTO albums(id, title, album_artist, version_key) VALUES (?1, ?2, ?3, ?4)",
            params![row, title, artist, format!("{home}:{folder}")]).unwrap();
        for id in *ids {
            lib.connection().execute(
                "INSERT INTO tracks(id, source_id, external_id, title, artist, album_credit, album_id, album_title, track_number, duration_ms, added_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7, ?1, ?8, 1)",
                params![id, home, format!("{folder}/{id}.flac"), format!("Song {id}"), artist, row, title, 60_000 + id]).unwrap();
        }
    }
    lib.assemble_local_releases().unwrap();
}

/// What the scan writes for a file it finds moved, retagged or both. Its
/// record is the assembly's to choose.
fn refiled(lib: &Library, ids: &[i64], (title, artist, folder, _): Shelved) {
    for id in ids {
        lib.connection().execute("UPDATE tracks SET external_id = ?2, album_title = ?3, artist = ?4, album_credit = ?4 WHERE id = ?1",
            params![id, format!("{folder}/{id}.flac"), title, artist]).unwrap();
    }
}

fn row_of(lib: &Library, track: i64) -> Option<i64> {
    lib.connection().query_row("SELECT album_id FROM tracks WHERE id = ?1", [track], |row| row.get(0)).unwrap()
}

/// "Live", kept from row 1 beside "Alpha".
fn live_kept(records: &[Shelved]) -> (Library, i64) {
    let lib = shelf(records);
    let id = keep(&lib, of_album(&lib, 1).unwrap());
    (lib, id)
}

#[test]
fn a_track_moved_into_another_record_is_still_in_the_item() {
    // Whichever track goes, and whichever record ends in row 1.
    for (gone, own) in [(1, ["/m/A/1.flac", "/m/Z/2.flac", "/m/Z/3.flac"]), (2, ["/m/Z/1.flac", "/m/A/2.flac", "/m/Z/3.flac"])] {
        let (lib, id) = live_kept(&[LIVE, ALPHA]);
        refiled(&lib, &[gone], ALPHA);
        lib.assemble_local_releases().unwrap();
        assert_eq!(row_of(&lib, 10), Some(1), "the other record took the row");
        assert_eq!((now(&lib, id), record(&lib, id)), (tracks(own), row_of(&lib, 3)), "track {gone} moved");
    }
}

#[test]
fn a_record_renamed_after_losing_a_track_plays_its_own_tracks_only() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    refiled(&lib, &[2], ALPHA);
    lib.assemble_local_releases().unwrap();
    refiled(&lib, &[1, 3], ("Live (Deluxe)", "Ana", "/m/Z", &[]));
    lib.assemble_local_releases().unwrap();
    assert_eq!(now(&lib, id), tracks(["/m/Z/1.flac", "/m/A/2.flac", "/m/Z/3.flac"]), "in the order they were kept");
    assert_eq!(record(&lib, id), row_of(&lib, 1), "its page is where most of them are");
}

#[test]
fn a_track_retitled_into_a_record_of_its_own_is_still_in_the_item() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    refiled(&lib, &[1], ("Bonus", "Ana", "/m/Z", &[]));
    lib.assemble_local_releases().unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (tracks(["/m/Z/1.flac", "/m/Z/2.flac", "/m/Z/3.flac"]), row_of(&lib, 2)));
}

#[test]
fn what_is_left_of_a_record_never_brings_the_record_it_went_to() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    refiled(&lib, &[1], ALPHA);
    run(&lib, "UPDATE tracks SET present = 0 WHERE id IN (2, 3);");
    lib.assemble_local_releases().unwrap();
    assert_eq!(now(&lib, id), tracks(["/m/A/1.flac"]));
}

#[test]
fn a_record_of_one_track_moved_into_another_is_still_that_track() {
    let (lib, id) = live_kept(&[("Live", "Ana", "/m/Z", &[1]), ALPHA]);
    refiled(&lib, &[1], ALPHA);
    lib.assemble_local_releases().unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (tracks(["/m/A/1.flac"]), row_of(&lib, 10)));
}

#[test]
fn a_record_renamed_whole_is_still_it() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    refiled(&lib, &[1, 2, 3], ("Concert", "Ana and Bea", "/m/Z", &[]));
    lib.assemble_local_releases().unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (tracks(["/m/Z/1.flac", "/m/Z/2.flac", "/m/Z/3.flac"]), row_of(&lib, 1)));
}

#[test]
fn a_strangers_record_of_the_same_title_is_not_it() {
    let (lib, id) = live_kept(&[LIVE, ("Live", "Bea", "/m/A", &[10, 11, 12])]);
    refiled(&lib, &[1], ("Live", "Bea", "/m/A", &[]));
    run(&lib, "UPDATE tracks SET present = 0 WHERE id IN (2, 3);");
    lib.assemble_local_releases().unwrap();
    assert_eq!(row_of(&lib, 1), row_of(&lib, 10));
    assert_eq!(now(&lib, id), tracks(["/m/A/1.flac"]), "its own track, and none of the stranger's");
}

#[test]
fn what_is_away_dims_and_comes_back() {
    let (lib, disc) = live_kept(&[LIVE, ALPHA]);
    let kept = [disc, keep(&lib, of_track(&lib, 2).unwrap())];
    let there = [tracks(["/m/Z/1.flac", "/m/Z/2.flac", "/m/Z/3.flac"]), tracks(["/m/Z/2.flac"])];
    for (away, back) in [
        ("UPDATE tracks SET reachable = 0 WHERE id IN (1, 2, 3);", "UPDATE tracks SET reachable = 1;"),
        ("UPDATE tracks SET present = 0 WHERE id IN (1, 2, 3);", "UPDATE tracks SET present = 1;"),
        ("UPDATE sources SET enabled = 0;", "UPDATE sources SET enabled = 1;"),
    ] {
        run(&lib, away);
        assert_eq!(kept.map(|id| now(&lib, id)), [(); 2].map(|()| Found::Missing(Why::Empty)), "{away}");
        assert_eq!(record(&lib, disc), Some(1), "its page can still say why");
        run(&lib, back);
        assert_eq!(kept.map(|id| now(&lib, id)), there, "{back}");
    }
}

/// The page that shows most of what plays, then most of the rest, then the
/// first.
#[test]
fn a_record_in_several_rows_opens_the_one_that_plays_most() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    refiled(&lib, &[3], ("Bonus", "Ana", "/m/Z", &[]));
    lib.assemble_local_releases().unwrap();
    let (large, small) = (row_of(&lib, 1), row_of(&lib, 3));
    assert_ne!(large, small);
    assert_eq!(record(&lib, id), large);
    run(&lib, "UPDATE tracks SET present = 0 WHERE id = 1;");
    assert_eq!(record(&lib, id), large, "as many play, and it holds more");
    run(&lib, "UPDATE tracks SET present = 0 WHERE id = 2;");
    assert_eq!((record(&lib, id), now(&lib, id)), (small, tracks(["/m/Z/3.flac"])));
    run(&lib, "UPDATE tracks SET present = 0 WHERE id = 3;");
    assert_eq!((record(&lib, id), now(&lib, id)), (large, Found::Missing(Why::Empty)));

    refiled(&lib, &[2], ("Rarities", "Ana", "/m/Z", &[]));
    lib.assemble_local_releases().unwrap();
    assert_eq!(record(&lib, id), [1, 2, 3].map(|track| row_of(&lib, track)).into_iter().min().unwrap());
}

#[test]
fn two_halves_of_a_joined_record_play_each_its_own() {
    let records: [Shelved; 2] = [("Openings", "Ana", "/m/Openings", &[1, 3]), ("Openings", "Bea", "/m/Openings", &[2, 4])];
    let (lib, home) = library();
    for (at, (title, artist, folder, ids)) in records.iter().enumerate() {
        lib.connection().execute("INSERT INTO albums(id, title, album_artist) VALUES (?1, ?2, ?3)", params![at as i64 + 1, title, artist]).unwrap();
        for id in *ids {
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, track_number, duration_ms, added_at)
                VALUES (?1, ?2, ?3, 'Song', ?4, ?5, ?1, ?1 * 1000, 1)", params![id, home, format!("{folder}/{id}.flac"), artist, at as i64 + 1]).unwrap();
        }
    }
    let halves = [1, 2].map(|row| keep(&lib, of_album(&lib, row).unwrap()));
    assert_eq!(lib.regroup_split_albums().unwrap(), 1);
    assert_eq!(halves.map(|id| now(&lib, id)),
        [tracks(["/m/Openings/1.flac", "/m/Openings/3.flac"]), tracks(["/m/Openings/2.flac", "/m/Openings/4.flac"])]);
    assert_eq!(halves.map(|id| record(&lib, id)), [Some(1); 2], "both open the record they are in");
}

/// The parts of a compilation, each credited to its own artist.
#[test]
fn the_part_of_a_compilation_plays_itself_once_they_are_joined() {
    let (lib, home) = library();
    for (row, artist) in [(1i64, "Ana"), (2, "Bea")] {
        lib.connection().execute("INSERT INTO albums(id, title, album_artist, folder, version_key) VALUES (?1, 'Hits', ?2, '/m/Hits', ?3)",
            params![row, artist, format!("{home}:/m/Hits")]).unwrap();
        for id in [row, row + 2] {
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, track_number, duration_ms, added_at)
                VALUES (?1, ?2, ?3, 'Song', ?4, ?5, ?1, ?1 * 1000, 1)", params![id, home, format!("/m/Hits/{id}.flac"), artist, row]).unwrap();
        }
    }
    let id = keep(&lib, of_album(&lib, 2).unwrap());
    assert_eq!(lib.join_local_compilations().unwrap(), 1);
    assert_eq!((now(&lib, id), record(&lib, id)), (tracks(["/m/Hits/2.flac", "/m/Hits/4.flac"]), Some(1)));
}

/// What the editor writes to show two records as one, and as two again.
#[test]
fn a_record_grouped_with_another_plays_itself() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    let own = tracks(["/m/Z/1.flac", "/m/Z/2.flac", "/m/Z/3.flac"]);
    run(&lib, "INSERT INTO local_release_members(track_id, group_key, title, artist, evidence) SELECT id, 'box', 'Box', 'Ana', '{}' FROM tracks;");
    lib.assemble_local_releases().unwrap();
    assert_eq!(row_of(&lib, 1), row_of(&lib, 10));
    assert_eq!((now(&lib, id), record(&lib, id)), (own.clone(), row_of(&lib, 1)));
    run(&lib, "DELETE FROM local_release_members;");
    lib.assemble_local_releases().unwrap();
    assert_ne!(row_of(&lib, 1), row_of(&lib, 10));
    assert_eq!((now(&lib, id), record(&lib, id)), (own, row_of(&lib, 1)));
}

#[test]
fn a_record_changed_while_it_was_out_comes_back_with_its_own_tracks() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    let gone = store::remove(&lib, id, &[store::items(&lib, id).unwrap()[0].id], 0).unwrap();
    refiled(&lib, &[1], ("Bonus", "Ana", "/m/Z", &[]));
    refiled(&lib, &[2], ALPHA);
    lib.assemble_local_releases().unwrap();
    store::restore(&lib, id, &gone, 0).unwrap();
    assert_eq!(store::items(&lib, id).unwrap(), gone, "it comes back as it was");
    assert_eq!(now(&lib, id), tracks(["/m/Z/1.flac", "/m/A/2.flac", "/m/Z/3.flac"]));
}

#[test]
fn a_record_deleted_while_it_was_out_is_not_the_one_that_took_its_row() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    let gone = store::remove(&lib, id, &[store::items(&lib, id).unwrap()[0].id], 0).unwrap();
    run(&lib, "DELETE FROM tracks WHERE album_id = 1; DELETE FROM albums WHERE id = 1;
        INSERT INTO albums(id, title, album_artist) VALUES (1, 'Live', 'Ana');
        INSERT INTO tracks(source_id, external_id, title, artist, album_id, duration_ms, added_at)
            SELECT source_id, '/m/New/1.flac', 'Song 1', 'Ana', 1, 60001, 1 FROM tracks WHERE id = 10;");
    store::restore(&lib, id, &gone, 0).unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (Found::Missing(Why::Gone), None));
}

/// A reader of the library at `path` that is overtaken in its next read:
/// `change` is written by another connection while the statement that reads
/// `table` runs, so the statements after it are the first to see it.
fn overtaken(path: &Path, table: &str, change: &'static str) -> Library {
    let reader = Library::open_read_only(path).unwrap();
    let (path, once) = (path.to_path_buf(), Once::new());
    reader.connection().create_scalar_function("overtaken", 0, FunctionFlags::SQLITE_UTF8, move |_| {
        once.call_once(|| run(&Library::open(&path).unwrap(), change));
        Ok(true)
    }).unwrap();
    run(&reader, &format!("CREATE TEMP VIEW {table} AS SELECT * FROM main.{table} WHERE overtaken();"));
    reader
}

/// A title of before with the tracks of after would keep one record under the
/// name of another, for good.
#[test]
fn what_is_kept_is_all_of_one_moment() {
    type Read = fn(&Library, i64) -> rusqlite::Result<Option<NewItem>>;
    let cases: [(Read, &str, &str); 2] = [
        (of_album, "album_rollup", "BEGIN; UPDATE tracks SET album_id = 3 - album_id;
            UPDATE albums SET title = CASE id WHEN 1 THEN 'Alpha' ELSE 'Live' END; COMMIT;"),
        (of_track, "albums", "UPDATE tracks SET title = 'Stranger', duration_ms = 99999, release_year = 1999 WHERE id = 1;"),
    ];
    for (read, table, change) in cases {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        let lib = Library::open(&path).unwrap();
        fill(&lib, &[LIVE, ALPHA]);
        let before = read(&lib, 1).unwrap().unwrap();
        let reader = overtaken(&path, table, change);
        assert_eq!(read(&reader, 1).unwrap().unwrap(), before, "{table}");
        let after = read(&reader, 1).unwrap().unwrap();
        assert!(after.title != before.title && after.target.members != before.target.members, "{table}: it did change, and the next read sees it");
    }
}

#[test]
fn what_is_kept_can_be_read_inside_a_transaction() {
    let lib = shelf(&[LIVE]);
    let tx = lib.connection().unchecked_transaction().unwrap();
    run(&lib, "UPDATE albums SET title = 'Renamed'; UPDATE tracks SET title = 'Renamed';");
    assert_eq!([of_album(&lib, 1), of_track(&lib, 1)].map(|item| item.unwrap().unwrap().title), ["Renamed"; 2], "it sees what the caller wrote");
    assert!(!lib.connection().is_autocommit(), "the transaction is still the caller's to end");
    tx.rollback().unwrap();
    assert_eq!(of_album(&lib, 1).unwrap().unwrap().title, "Live");
}

/// Lowers a flag when it goes, by a panic too: whoever waits for the flag
/// would wait for ever.
struct Lowers<'f>(&'f AtomicBool);

impl Drop for Lowers<'_> {
    fn drop(&mut self) { self.0.store(false, Ordering::Relaxed); }
}

/// The path and what proves it are read at once: a writer that replaces the
/// file between two reads would have the stranger play.
#[test]
fn a_track_replaced_without_pause_never_plays_the_other_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("library.db");
    let lib = Library::open(&path).unwrap();
    fill(&lib, &[LIVE, ALPHA]);
    let item = of_album(&lib, 1).unwrap().unwrap();
    let writing = AtomicBool::new(true);
    let (mut whole, mut without) = (0, 0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _done = Lowers(&writing);
            let writer = Library::open(&path).unwrap();
            for turn in 0..300 {
                let (path, length, title, artist) = if turn % 2 == 0 { ("/m/A/stranger.flac", 99_999, "Alpha", "Bea") } else { ("/m/Z/1.flac", 60_001, "Live", "Ana") };
                writer.connection().execute("UPDATE tracks SET external_id = ?1, duration_ms = ?2, album_title = ?3, artist = ?4, album_credit = ?4 WHERE id = 1",
                    params![path, length, title, artist]).unwrap();
                writer.assemble_local_releases().unwrap();
            }
        });
        let reader = Library::open_read_only(&path).unwrap();
        while writing.load(Ordering::Relaxed) {
            match find(&reader, &item).unwrap() {
                found if found == tracks(["/m/Z/1.flac", "/m/Z/2.flac", "/m/Z/3.flac"]) => whole += 1,
                found if found == tracks(["/m/Z/2.flac", "/m/Z/3.flac"]) => without += 1,
                found => panic!("{found:?} after {} reads", whole + without),
            }
        }
    });
    assert!(whole > 0 && without > 0, "both were seen: {whole} and {without}");
}

/// The time is only printed: `--nocapture` shows it.
#[test]
fn three_hundred_records_are_added_and_found_in_a_library_of_twenty_thousand_tracks() {
    let (lib, home) = library();
    run(&lib, "BEGIN;");
    for album in 1..=1_667i64 {
        lib.connection().execute("INSERT INTO albums(id, title, album_artist) VALUES (?1, 'Record ' || ?1, 'Ana')", [album]).unwrap();
        for id in (album * 12 - 11)..=(album * 12) {
            lib.connection().prepare_cached("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, track_number, duration_ms, added_at)
                VALUES (?1, ?2, '/m/' || ?1, 'Song', 'Ana', ?3, ?1, ?1, 1)").unwrap().execute(params![id, home, album]).unwrap();
        }
    }
    run(&lib, "COMMIT;");
    let clock = std::time::Instant::now();
    let items: Vec<NewItem> = (1..=300).map(|album| of_album(&lib, album * 5).unwrap().unwrap()).collect();
    let read = clock.elapsed();
    let id = store::create(&lib, "Many", &[], 0).unwrap();
    store::add(&lib, id, &items, false, 0).unwrap();
    let added = clock.elapsed();
    let there = store::already(&lib, id, &items).unwrap();
    let compared = clock.elapsed();
    let found = store::items(&lib, id).unwrap().iter().filter(|item| matches!(find(&lib, &item.item).unwrap(), Found::Tracks(paths) if paths.len() == 12)).count();
    println!("300 records: read {read:?}, added {:?}, compared {:?}, found {:?}", added - read, compared - added, clock.elapsed() - compared);
    assert_eq!((there, found), (300, 300));
}
