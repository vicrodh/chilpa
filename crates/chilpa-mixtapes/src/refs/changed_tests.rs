//! A local record or track kept in a mixtape, after its files were moved,
//! retagged or replaced: each case goes through what the library does then.

use super::tests::{keep, kept, library, now, record, run, tracks};
use super::*;
use crate::store;
use chilpa_library::scan_root;
use rusqlite::params;
use std::path::Path;

/// A record in the library: its title, artist, folder and tracks.
type Shelved<'a> = (&'a str, &'a str, &'a str, &'a [i64]);

const LIVE: Shelved = ("Live", "Ana", "/m/Z", &[1, 2, 3]);
/// Its folder comes first, so the assembly names its record first and gives
/// it the lowest row its tracks were in.
const ALPHA: Shelved = ("Alpha", "Bea", "/m/A", &[10, 11, 12]);

/// Records in rows 1, 2..., each track as long as its id says.
fn shelf(records: &[Shelved]) -> Library {
    let (lib, home) = library();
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
    lib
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
fn a_track_moved_into_another_record_leaves_the_rest_as_the_record() {
    // Whichever track goes, and whichever record ends in row 1.
    for (gone, left) in [(1, ["/m/Z/2.flac", "/m/Z/3.flac"]), (2, ["/m/Z/1.flac", "/m/Z/3.flac"])] {
        let (lib, id) = live_kept(&[LIVE, ALPHA]);
        refiled(&lib, &[gone], ALPHA);
        lib.assemble_local_releases().unwrap();
        assert_eq!(row_of(&lib, 10), Some(1), "the other record took the row");
        assert_eq!((now(&lib, id), record(&lib, id)), (tracks(left), row_of(&lib, 3)), "track {gone} moved");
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
fn a_track_retitled_into_a_record_of_its_own_is_not_the_record() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    refiled(&lib, &[1], ("Bonus", "Ana", "/m/Z", &[]));
    lib.assemble_local_releases().unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (tracks(["/m/Z/2.flac", "/m/Z/3.flac"]), row_of(&lib, 2)));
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
fn a_record_plays_what_was_added_to_it_since() {
    let (lib, id) = live_kept(&[LIVE, ("live ", "ANA", "/m/Y", &[4])]);
    refiled(&lib, &[4], LIVE);
    lib.assemble_local_releases().unwrap();
    assert_eq!(row_of(&lib, 4), row_of(&lib, 1));
    assert_eq!(now(&lib, id), tracks(["/m/Z/1.flac", "/m/Z/2.flac", "/m/Z/3.flac", "/m/Z/4.flac"]));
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
fn a_record_on_a_drive_that_is_not_mounted_dims() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    run(&lib, "UPDATE tracks SET reachable = 0 WHERE id IN (1, 2, 3);");
    assert_eq!((now(&lib, id), record(&lib, id)), (Found::Missing(Why::Empty), Some(1)));
    // Renamed before the drive went away: nothing has its title any more.
    refiled(&lib, &[1, 2, 3], ("Concert", "Ana", "/m/Z", &[]));
    lib.assemble_local_releases().unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (Found::Missing(Why::Empty), row_of(&lib, 1)));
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

#[test]
fn a_record_split_while_it_was_out_comes_back_as_the_part_with_its_title() {
    let (lib, id) = live_kept(&[LIVE, ALPHA]);
    let gone = store::remove(&lib, id, &[store::items(&lib, id).unwrap()[0].id], 0).unwrap();
    refiled(&lib, &[1], ("Bonus", "Ana", "/m/Z", &[]));
    lib.assemble_local_releases().unwrap();
    store::restore(&lib, id, &gone, 0).unwrap();
    assert_eq!(kept(&lib, id), gone[0].item, "it comes back as it was");
    assert_eq!(now(&lib, id), tracks(["/m/Z/2.flac", "/m/Z/3.flac"]));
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

/// A FLAC with no audio: its header says how long it is, in tenths of a second.
fn flac(path: &Path, title: &str, album: &str, artist: &str, tenths: u64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut out = b"fLaC\x00\x00\x00\x22".to_vec();
    let mut header = [0u8; 34];
    header[..4].copy_from_slice(&[0x10, 0, 0x10, 0]);
    // 44,100 Hz, two channels, 16 bits, and how many samples.
    header[10..18].copy_from_slice(&((44_100u64 << 44) | (1 << 41) | (15 << 36) | (tenths * 4_410)).to_be_bytes());
    out.extend(header);
    let mut comments = b"\x04\x00\x00\x00test\x04\x00\x00\x00".to_vec();
    for (key, value) in [("TITLE", title), ("ALBUM", album), ("ARTIST", artist), ("ALBUMARTIST", artist)] {
        let line = format!("{key}={value}");
        comments.extend((line.len() as u32).to_le_bytes());
        comments.extend(line.as_bytes());
    }
    out.push(0x84);
    out.extend(&(comments.len() as u32).to_be_bytes()[1..]);
    out.extend(comments);
    std::fs::write(path, out).unwrap();
}

/// A record of three files named as a ripper names them.
fn rip(folder: &Path, album: &str, artist: &str, lengths: [u64; 3]) {
    for (at, tenths) in (1..).zip(lengths) {
        flac(&folder.join(format!("Track 0{at}.flac")), &format!("{album} {at}"), album, artist, tenths);
    }
}

const LIVE_LENGTHS: [u64; 3] = [2_000, 3_100, 4_200];
const ALPHA_LENGTHS: [u64; 3] = [2_300, 3_500, 4_700];

/// A folder scanned with "Live" in `Rips` and one more record, which keeps
/// the folder from being taken for a drive that is not mounted.
fn ripped() -> (tempfile::TempDir, Library, i64) {
    let root = tempfile::tempdir().unwrap();
    let (lib, _) = library();
    rip(&root.path().join("Rips"), "Live", "Ana", LIVE_LENGTHS);
    rip(&root.path().join("Other"), "Other", "Cid", [1_000, 1_100, 1_200]);
    scan_root(&lib, root.path()).unwrap();
    let id = keep(&lib, of_album(&lib, album_called(&lib, "Live")).unwrap());
    assert_eq!(now(&lib, id), files(root.path(), "Rips"));
    (root, lib, id)
}

fn album_called(lib: &Library, title: &str) -> i64 {
    lib.connection().query_row("SELECT id FROM albums WHERE title = ?1", [title], |row| row.get(0)).unwrap()
}

fn files(root: &Path, folder: &str) -> Found {
    Found::Tracks([1, 2, 3].map(|at| root.join(folder).join(format!("Track 0{at}.flac")).display().to_string()).to_vec())
}

#[test]
fn another_record_ripped_to_the_same_files_is_not_it() {
    let (root, lib, id) = ripped();
    let song = keep(&lib, of_track(&lib, lib.album_tracks(album_called(&lib, "Live")).unwrap()[0].id).unwrap());
    std::fs::remove_dir_all(root.path().join("Rips")).unwrap();
    scan_root(&lib, root.path()).unwrap();
    assert_eq!([now(&lib, id), now(&lib, song)], [Found::Missing(Why::Empty), Found::Missing(Why::Empty)]);
    rip(&root.path().join("Rips"), "Alpha", "Bea", ALPHA_LENGTHS);
    scan_root(&lib, root.path()).unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (Found::Missing(Why::Gone), None));
    assert_eq!(now(&lib, song), Found::Missing(Why::Gone), "another song took its path");
}

#[test]
fn a_record_moved_while_another_took_its_files_is_not_the_other() {
    let (root, lib, id) = ripped();
    std::fs::create_dir(root.path().join("Ana")).unwrap();
    std::fs::rename(root.path().join("Rips"), root.path().join("Ana/Live")).unwrap();
    rip(&root.path().join("Rips"), "Alpha", "Bea", ALPHA_LENGTHS);
    scan_root(&lib, root.path()).unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (Found::Missing(Why::Gone), None));
}

#[test]
fn two_folders_that_swap_names_do_not_swap_records() {
    let (root, lib, live) = ripped();
    let at = |name: &str| root.path().join(name);
    rip(&at("Second"), "Alpha", "Bea", ALPHA_LENGTHS);
    scan_root(&lib, root.path()).unwrap();
    let alpha = keep(&lib, of_album(&lib, album_called(&lib, "Alpha")).unwrap());
    for (from, to) in [("Rips", "x"), ("Second", "Rips"), ("x", "Second")] { std::fs::rename(at(from), at(to)).unwrap(); }
    scan_root(&lib, root.path()).unwrap();
    for id in [live, alpha] { assert_eq!((now(&lib, id), record(&lib, id)), (Found::Missing(Why::Gone), None)); }
}

#[test]
fn a_record_ripped_again_over_its_files_plays_whole() {
    let (root, lib, id) = ripped();
    rip(&root.path().join("Rips"), "Live", "Ana", ALPHA_LENGTHS);
    scan_root(&lib, root.path()).unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (files(root.path(), "Rips"), Some(album_called(&lib, "Live"))));
}

#[test]
fn files_retagged_in_place_are_still_the_record_and_the_track() {
    let (root, lib, id) = ripped();
    let song = keep(&lib, of_track(&lib, lib.album_tracks(album_called(&lib, "Live")).unwrap()[0].id).unwrap());
    rip(&root.path().join("Rips"), "Concert", "Ana and Bea", LIVE_LENGTHS);
    scan_root(&lib, root.path()).unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (files(root.path(), "Rips"), Some(album_called(&lib, "Concert"))));
    assert_eq!(now(&lib, song), tracks([&root.path().join("Rips/Track 01.flac").display().to_string()]));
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
