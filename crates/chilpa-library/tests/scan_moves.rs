//! A file that arrives at a path another track had, scanned for real.
//!
//! Every file here has a length of its own, so what stands at a path is told
//! from the duration the library holds for it.

use chilpa_library::scan::{self, ContainedTrack, Containers, NoContainers};
use chilpa_library::store::favorites::FavoriteTarget;
use chilpa_library::store::ratings::RatingTarget;
use chilpa_library::{scan_root, Library, PlaylistEntry, ScanReport};
use rusqlite::params;
use std::path::{Path, PathBuf};

#[path = "support/moves.rs"]
mod moves;

/// A wave file that lasts `ms`.
fn wave(path: &Path, ms: u32) {
    let data = ms * 16;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + data).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(8_000u32.to_le_bytes());
    bytes.extend(16_000u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data.to_le_bytes());
    bytes.resize(bytes.len() + data as usize, 0);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn rename(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::rename(from, to).unwrap();
}

struct Shelf {
    dir: tempfile::TempDir,
    lib: Library,
    playlist: i64,
    tag: i64,
}

impl Shelf {
    fn new() -> Self {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        let playlist = lib.create_playlist(source, "Road", "").unwrap();
        let tag = lib.create_tag("Mine", "mine").unwrap();
        Self { dir: tempfile::tempdir().unwrap(), lib, playlist, tag }
    }

    /// The folder every root of a test is under.
    fn root(&self) -> PathBuf {
        self.dir.path().join("music")
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root().join(name)
    }

    fn scan(&self) -> ScanReport {
        scan_root(&self.lib, &self.root()).expect("the scan ends well")
    }

    fn source(&self) -> i64 {
        self.lib.source_id("local", "default").unwrap()
    }

    fn track(&self, name: &str) -> Option<i64> {
        self.lib.track_by_path(self.source(), &self.at(name)).unwrap()
    }

    /// A file scanned with a history: `plays` plays, as many stars, a
    /// favourite, tagged and on the playlist. Returns its track.
    fn cherish(&self, name: &str, plays: u8) -> i64 {
        let id = self.track(name).expect("it was scanned");
        for at in 0..plays {
            self.lib.log_play(Some(id), Some(self.source()), i64::from(at) + 1, 1_000, 1_000, false, None, None, true).unwrap();
        }
        self.lib.rate(RatingTarget::Track(id), plays).unwrap();
        self.lib.set_favorite(FavoriteTarget::Track(id), true).unwrap();
        self.lib.tag_tracks(self.tag, &[id], true, "hand").unwrap();
        self.lib.append_to_playlist(self.playlist, &self.lib.playlist_entries_for_tracks(&[id]).unwrap()).unwrap();
        id
    }

    /// The track still has everything `cherish` gave it.
    fn keeps(&self, id: i64, plays: u8, who: &str) {
        assert_eq!(self.lib.play_count(id).unwrap(), usize::from(plays), "the plays of {who}");
        assert_eq!(self.lib.ratings().unwrap().tracks.get(&id), Some(&plays), "the rating of {who}");
        assert!(self.lib.favorites().unwrap().tracks.contains(&id), "{who} is still a favourite");
        let tagged: bool = self.lib.connection().query_row(
            "SELECT EXISTS (SELECT 1 FROM track_tags WHERE track_id = ?1 AND tag_id = ?2)", params![id, self.tag], |r| r.get(0)).unwrap();
        assert!(tagged, "{who} is still tagged");
        let entries = self.lib.playlist_entries(self.playlist).unwrap();
        let own: Vec<&PlaylistEntry> = entries.iter().filter(|entry| entry.track_id == Some(id)).collect();
        assert_eq!(own.len(), 1, "{who} is still on the playlist, once");
        let address: String = self.lib.connection().query_row("SELECT external_id FROM tracks WHERE id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(own[0].external_id, address, "and the playlist names {who} where it is");
    }

    /// Whether it is listed, and how long the library says it lasts.
    fn heard(&self, id: i64) -> (bool, i64) {
        self.lib.connection().query_row("SELECT present, duration_ms FROM tracks WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
    }

    /// The scan after it finds everything as it is and writes no record.
    /// The paths remembered for a track that moved on while another file
    /// stands there.
    fn left_behind(&self) -> Vec<String> {
        let mut stmt = self.lib.connection().prepare("SELECT path FROM scanned_files WHERE track_id IS NULL ORDER BY path").unwrap();
        let paths = stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        paths
    }

    /// Every track as its row says it is.
    fn tracks(&self) -> Vec<(i64, String, bool, bool, i64)> {
        let mut stmt = self.lib.connection().prepare("SELECT id, external_id, present, reachable, duration_ms FROM tracks ORDER BY id").unwrap();
        let tracks = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap().map(Result::unwrap).collect();
        tracks
    }

    /// A folder with three songs and one beside it, each root scanned; then
    /// they are renumbered to make room for a new first one, and the scan of
    /// all of it is stopped the `left`th time it asks about a file. Whether
    /// it was.
    fn renumbered_and_stopped(roots: &[&str], left: usize) -> (Self, bool) {
        let shelf = Self::new();
        for n in 1..=3 {
            wave(&shelf.at(&format!("In/{n}.wav")), 100 * n);
        }
        wave(&shelf.at("x.wav"), 50);
        for under in roots {
            scan_root(&shelf.lib, &shelf.folder(under)).unwrap();
        }
        for n in (1..=3).rev() {
            rename(&shelf.at(&format!("In/{n}.wav")), &shelf.at(&format!("In/{}.wav", n + 1)));
        }
        wave(&shelf.at("In/1.wav"), 900);
        let control = scan::ScanControl::default();
        let stop = moves::Stop { left: std::cell::Cell::new(left), control: &control };
        let stopped = scan::scan_controlled(&shelf.lib, &shelf.root(), None, &|_| {}, &stop, &control, &|| {}).unwrap().interrupted;
        (shelf, stopped)
    }

    /// A root of its own inside the folder, or the folder itself.
    fn folder(&self, under: &str) -> PathBuf {
        self.at(under).components().collect()
    }

    fn is_settled(&self) {
        let again = self.scan();
        assert_eq!((again.read, again.missing, again.unreadable, again.changed), (0, 0, 0, false), "{again:?}");
        let loose: i64 = self.lib.connection().query_row(
            "SELECT count(*) FROM scanned_files f JOIN tracks t ON t.id = f.track_id WHERE f.path <> t.external_id OR t.present = 0", [], |r| r.get(0)).unwrap();
        assert_eq!(loose, 0, "what was scanned and what is listed say the same");
        assert!(self.left_behind().is_empty(), "no path is remembered for a track that moved on");
    }
}

#[test]
fn a_file_moved_to_the_path_of_a_deleted_one_keeps_its_history_and_leaves_the_other_its_own() {
    let shelf = Shelf::new();
    wave(&shelf.at("A/1.wav"), 100);
    wave(&shelf.at("B/1.wav"), 200);
    shelf.scan();
    let (old, moved) = (shelf.cherish("A/1.wav", 2), shelf.cherish("B/1.wav", 3));
    std::fs::remove_file(shelf.at("A/1.wav")).unwrap();
    assert_eq!(shelf.scan().missing, 1);

    rename(&shelf.at("B/1.wav"), &shelf.at("A/1.wav"));
    let report = shelf.scan();

    assert_eq!((report.read, report.missing), (0, 0), "a file that moved is not read again");
    assert_eq!(shelf.track("A/1.wav"), Some(moved));
    assert_eq!(shelf.heard(moved), (true, 200));
    assert_eq!(shelf.heard(old), (false, 100), "the deleted one is still missing, and still itself");
    shelf.keeps(moved, 3, "the moved track");
    shelf.keeps(old, 2, "the deleted track");
    // The playlist can tell the two apart by where they are.
    let entry = shelf.lib.playlist_entries_for_tracks(&[moved]).unwrap();
    assert_eq!(shelf.lib.playlist_membership(shelf.playlist, &entry).unwrap().exact, 1);
    shelf.is_settled();
}

#[test]
fn adding_the_moved_track_to_a_list_that_holds_the_deleted_one_is_not_a_repeat() {
    let shelf = Shelf::new();
    wave(&shelf.at("A/1.wav"), 100);
    wave(&shelf.at("B/1.wav"), 200);
    shelf.scan();
    shelf.cherish("A/1.wav", 1);
    let moved = shelf.track("B/1.wav").unwrap();
    std::fs::remove_file(shelf.at("A/1.wav")).unwrap();
    shelf.scan();
    rename(&shelf.at("B/1.wav"), &shelf.at("A/1.wav"));
    shelf.scan();
    let entry = shelf.lib.playlist_entries_for_tracks(&[moved]).unwrap();
    assert_eq!(shelf.lib.append_to_playlist(shelf.playlist, &entry).unwrap(), 1);
}

#[test]
fn a_file_moved_over_another_between_two_scans_is_the_moved_one() {
    let shelf = Shelf::new();
    wave(&shelf.at("A/1.wav"), 100);
    wave(&shelf.at("B/1.wav"), 200);
    shelf.scan();
    let (old, moved) = (shelf.cherish("A/1.wav", 2), shelf.cherish("B/1.wav", 3));
    rename(&shelf.at("B/1.wav"), &shelf.at("A/1.wav"));
    assert_eq!(shelf.scan().missing, 1, "the one it was moved over is gone");
    assert_eq!(shelf.track("A/1.wav"), Some(moved));
    assert_eq!((shelf.heard(moved), shelf.heard(old)), ((true, 200), (false, 100)));
    shelf.keeps(moved, 3, "the moved track");
    shelf.keeps(old, 2, "the one it was moved over");
    shelf.is_settled();
}

#[test]
fn a_chain_of_moves_in_one_scan_keeps_every_track() {
    // Both ways round: the file that frees a path is read before or after
    // the one that takes it.
    for names in [["1.wav", "2.wav", "3.wav"], ["3.wav", "2.wav", "1.wav"]] {
        let shelf = Shelf::new();
        wave(&shelf.at(names[0]), 100);
        wave(&shelf.at(names[1]), 200);
        shelf.scan();
        let (first, second) = (shelf.cherish(names[0], 1), shelf.cherish(names[1], 2));
        rename(&shelf.at(names[1]), &shelf.at(names[2]));
        rename(&shelf.at(names[0]), &shelf.at(names[1]));

        let report = shelf.scan();

        assert_eq!((report.read, report.missing), (0, 0), "{names:?}: {report:?}");
        assert_eq!((shelf.track(names[0]), shelf.track(names[1]), shelf.track(names[2])), (None, Some(first), Some(second)), "{names:?}");
        assert_eq!((shelf.heard(first), shelf.heard(second)), ((true, 100), (true, 200)));
        shelf.keeps(first, 1, "the first track");
        shelf.keeps(second, 2, "the second track");
        assert_eq!(shelf.lib.track_count(true).unwrap(), 2, "no row was made");
        shelf.is_settled();
    }
}

#[test]
fn files_that_swap_names_swap_nothing_else() {
    let shelf = Shelf::new();
    for (name, ms) in [("1.wav", 100), ("2.wav", 200), ("3.wav", 300)] {
        wave(&shelf.at(name), ms);
    }
    shelf.scan();
    let ids = [shelf.cherish("1.wav", 1), shelf.cherish("2.wav", 2), shelf.cherish("3.wav", 3)];
    let parked = shelf.dir.path().join("parked");
    // Two of them, then the three in a ring.
    rename(&shelf.at("1.wav"), &parked);
    rename(&shelf.at("2.wav"), &shelf.at("1.wav"));
    rename(&parked, &shelf.at("2.wav"));
    let report = shelf.scan();
    assert_eq!((report.read, report.missing), (0, 0), "{report:?}");
    assert_eq!((shelf.track("1.wav"), shelf.track("2.wav"), shelf.track("3.wav")), (Some(ids[1]), Some(ids[0]), Some(ids[2])));
    rename(&shelf.at("1.wav"), &parked);
    rename(&shelf.at("2.wav"), &shelf.at("1.wav"));
    rename(&shelf.at("3.wav"), &shelf.at("2.wav"));
    rename(&parked, &shelf.at("3.wav"));
    let report = shelf.scan();
    assert_eq!((report.read, report.missing), (0, 0), "{report:?}");
    assert_eq!((shelf.track("1.wav"), shelf.track("2.wav"), shelf.track("3.wav")), (Some(ids[0]), Some(ids[2]), Some(ids[1])));
    for (at, id) in ids.into_iter().enumerate() {
        assert_eq!(shelf.heard(id), (true, 100 * (at as i64 + 1)));
        shelf.keeps(id, at as u8 + 1, "a track that swapped");
    }
    assert_eq!(shelf.lib.track_count(true).unwrap(), 3);
    shelf.is_settled();
}

#[test]
fn a_swap_whose_scan_was_stopped_halfway_is_finished_by_the_next() {
    let shelf = Shelf::new();
    wave(&shelf.at("00.wav"), 100);
    wave(&shelf.at("99.wav"), 200);
    for n in 10..60 {
        wave(&shelf.at(&format!("{n}.wav")), 10);
    }
    shelf.scan();
    let (first, last) = (shelf.cherish("00.wav", 1), shelf.cherish("99.wav", 2));
    let parked = shelf.dir.path().join("parked");
    rename(&shelf.at("00.wav"), &parked);
    rename(&shelf.at("99.wav"), &shelf.at("00.wav"));
    rename(&parked, &shelf.at("99.wav"));
    let control = scan::ScanControl::default();
    let stopped = scan::scan_controlled(&shelf.lib, &shelf.root(), None, &|done| if done >= 25 { control.stop() }, &NoContainers, &control, &|| {}).unwrap();
    assert!(stopped.interrupted);
    assert_eq!(shelf.track("00.wav"), Some(last), "the first half was done");
    let report = shelf.scan();
    assert_eq!((report.read, report.missing), (0, 0), "{report:?}");
    assert_eq!((shelf.track("00.wav"), shelf.track("99.wav")), (Some(last), Some(first)));
    shelf.keeps(first, 1, "the first track");
    shelf.keeps(last, 2, "the last track");
    shelf.is_settled();
}

#[test]
fn a_file_saved_by_a_rename_is_the_same_track_when_it_moves_afterwards() {
    let shelf = Shelf::new();
    wave(&shelf.at("B/1.wav"), 200);
    shelf.scan();
    let edited = shelf.cherish("B/1.wav", 2);
    // As a tag editor does: a new file put in the place of the old one.
    wave(&shelf.dir.path().join("new.wav"), 250);
    rename(&shelf.dir.path().join("new.wav"), &shelf.at("B/1.wav"));
    assert_eq!(shelf.scan().read, 1);
    assert_eq!((shelf.track("B/1.wav"), shelf.heard(edited)), (Some(edited), (true, 250)));

    rename(&shelf.at("B/1.wav"), &shelf.at("A/1.wav"));
    shelf.scan();
    assert_eq!(shelf.track("A/1.wav"), Some(edited));
    shelf.keeps(edited, 2, "the edited track");
    assert_eq!(shelf.lib.track_count(true).unwrap(), 1, "no row was made");
    shelf.is_settled();
}

#[test]
fn an_inode_an_earlier_version_left_behind_is_put_right_by_a_scan_that_reads_nothing() {
    let shelf = Shelf::new();
    wave(&shelf.at("B/1.wav"), 200);
    shelf.scan();
    let edited = shelf.cherish("B/1.wav", 2);
    shelf.lib.connection().execute("UPDATE scanned_files SET inode = inode + 1", []).unwrap();
    shelf.is_settled();
    rename(&shelf.at("B/1.wav"), &shelf.at("A/1.wav"));
    shelf.scan();
    assert_eq!(shelf.track("A/1.wav"), Some(edited));
    shelf.keeps(edited, 2, "the edited track");
}

#[test]
fn files_that_change_number_beside_a_new_one_keep_their_own_history() {
    // Up by one with a new first, and down by one with a new last: the names
    // sort one way and the other. The new name at the end is new to the
    // library in both.
    for (names, new) in [(["1", "2", "3", "4"], "1"), (["3", "2", "1", "0"], "3")] {
        let shelf = Shelf::new();
        let at = |name: &str| format!("{name}.wav");
        for (n, name) in names[..3].iter().enumerate() {
            wave(&shelf.at(&at(name)), 100 * (n as u32 + 1));
        }
        shelf.scan();
        let ids: Vec<i64> = (0..3).map(|n| shelf.cherish(&at(names[n]), n as u8 + 1)).collect();
        for n in (0..3).rev() {
            rename(&shelf.at(&at(names[n])), &shelf.at(&at(names[n + 1])));
        }
        wave(&shelf.at(&at(new)), 900);
        let report = shelf.scan();
        assert_eq!((report.read, report.unchanged, report.missing), (1, 3, 0), "{names:?}: {report:?}");
        for (n, id) in ids.iter().enumerate() {
            assert_eq!(shelf.track(&at(names[n + 1])), Some(*id), "{names:?}");
            assert_eq!(shelf.heard(*id), (true, 100 * (n as i64 + 1)));
            shelf.keeps(*id, n as u8 + 1, "a renumbered track");
        }
        let fresh = shelf.track(&at(new)).unwrap();
        assert!(!ids.contains(&fresh), "the new file is a new track");
        assert_eq!((shelf.heard(fresh), shelf.lib.play_count(fresh).unwrap()), ((true, 900), 0));
        shelf.is_settled();
    }
}

#[test]
fn the_original_kept_aside_leaves_the_history_with_what_replaced_it() {
    // Renamed, or linked and then saved over; under a name that sorts before
    // it and one that sorts after.
    for linked in [false, true] {
        for kept in ["0-kept.wav", "9-kept.wav"] {
            let case = format!("{kept}, linked {linked}");
            let shelf = Shelf::new();
            wave(&shelf.at("5.wav"), 100);
            shelf.scan();
            let id = shelf.cherish("5.wav", 4);
            if linked {
                std::fs::hard_link(shelf.at("5.wav"), shelf.at(kept)).unwrap();
            } else {
                rename(&shelf.at("5.wav"), &shelf.at(kept));
            }
            wave(&shelf.dir.path().join("new.wav"), 900);
            rename(&shelf.dir.path().join("new.wav"), &shelf.at("5.wav"));
            let report = shelf.scan();
            assert_eq!((report.read, report.missing), (2, 0), "{case}: {report:?}");
            assert_eq!((shelf.track("5.wav"), shelf.heard(id)), (Some(id), (true, 900)), "{case}");
            shelf.keeps(id, 4, &format!("the track that stays, {case}"));
            let copy = shelf.track(kept).unwrap();
            assert_ne!(copy, id, "{case}");
            assert_eq!((shelf.heard(copy), shelf.lib.play_count(copy).unwrap()), ((true, 100), 0), "{case}");
            shelf.is_settled();
        }
    }
}

#[test]
fn a_backup_renewed_at_every_save_never_takes_the_history() {
    // The backup is deleted before each save or not, and that is scanned or
    // not; it had a history of its own or not.
    for kept in ["0-bak.wav", "9-bak.wav"] {
        for (deleted, scanned) in [(false, false), (true, false), (true, true)] {
            for own in [false, true] {
                let case = format!("{kept}, deleted {deleted}, and scanned {scanned}, with a history {own}");
                let shelf = Shelf::new();
                wave(&shelf.at("5.wav"), 100);
                if own {
                    wave(&shelf.at(kept), 90);
                }
                shelf.scan();
                let id = shelf.cherish("5.wav", 4);
                let backup = own.then(|| shelf.cherish(kept, 2));
                for save in 1..=4 {
                    if deleted && shelf.at(kept).exists() {
                        std::fs::remove_file(shelf.at(kept)).unwrap();
                        if scanned {
                            shelf.scan();
                        }
                    }
                    rename(&shelf.at("5.wav"), &shelf.at(kept));
                    wave(&shelf.at("5.wav"), 100 + save * 10);
                    let report = shelf.scan();
                    assert_eq!((report.read, report.missing), (2, 0), "save {save}, {case}: {report:?}");
                    assert_eq!((shelf.track("5.wav"), shelf.heard(id)), (Some(id), (true, 100 + i64::from(save) * 10)), "save {save}, {case}");
                    shelf.keeps(id, 4, &format!("the original, save {save}, {case}"));
                    let copy = shelf.track(kept).unwrap();
                    assert_eq!(shelf.heard(copy), (true, 90 + i64::from(save) * 10), "save {save}, {case}");
                    assert_eq!(shelf.lib.track_count(true).unwrap(), 2, "save {save}, {case}: one row for the backup");
                    if let Some(backup) = backup {
                        assert_eq!(copy, backup, "save {save}, {case}");
                        shelf.keeps(backup, 2, &format!("the backup's path, save {save}, {case}"));
                    }
                }
                shelf.is_settled();
            }
        }
    }
}

#[test]
fn a_file_moved_over_another_with_an_unknown_one_in_its_place_is_a_copy() {
    // One of the limits: on disk it is a backup renewed.
    let shelf = Shelf::new();
    wave(&shelf.at("1.wav"), 100);
    wave(&shelf.at("2.wav"), 200);
    shelf.scan();
    let (first, second) = (shelf.cherish("1.wav", 1), shelf.cherish("2.wav", 2));
    rename(&shelf.at("1.wav"), &shelf.at("2.wav"));
    wave(&shelf.at("1.wav"), 900);
    shelf.scan();
    assert_eq!((shelf.track("1.wav"), shelf.heard(first)), (Some(first), (true, 900)));
    assert_eq!((shelf.track("2.wav"), shelf.heard(second)), (Some(second), (true, 100)));
    shelf.is_settled();
}

#[test]
fn files_that_wait_are_as_they_were_when_the_scan_is_stopped() {
    let shelf = Shelf::new();
    wave(&shelf.at("00.wav"), 100);
    wave(&shelf.at("98.wav"), 200);
    for n in 10..60 {
        wave(&shelf.at(&format!("{n}.wav")), 10);
    }
    shelf.scan();
    let (first, last) = (shelf.cherish("00.wav", 1), shelf.cherish("98.wav", 2));
    rename(&shelf.at("98.wav"), &shelf.at("99.wav"));
    rename(&shelf.at("00.wav"), &shelf.at("98.wav"));
    wave(&shelf.at("00.wav"), 900);
    let control = scan::ScanControl::default();
    let stopped = scan::scan_controlled(&shelf.lib, &shelf.root(), None, &|done| if done >= 25 { control.stop() }, &NoContainers, &control, &|| {}).unwrap();
    assert!(stopped.interrupted);
    assert_eq!((stopped.read, shelf.heard(first)), (0, (true, 100)), "the first file was looked at and waits");
    let report = shelf.scan();
    assert_eq!((report.read, report.missing), (1, 0), "{report:?}");
    assert_eq!((shelf.track("98.wav"), shelf.heard(first)), (Some(first), (true, 100)));
    assert_eq!((shelf.track("99.wav"), shelf.heard(last)), (Some(last), (true, 200)));
    shelf.keeps(first, 1, "the first track");
    shelf.keeps(last, 2, "the last track");
    assert_eq!(shelf.lib.play_count(shelf.track("00.wav").unwrap()).unwrap(), 0);
    shelf.is_settled();
}

#[test]
fn a_scan_stopped_at_any_file_leaves_the_next_one_the_same_answer() {
    for up in [true, false] {
        for backup in [false, true] {
            for left in 0.. {
                let case = format!("up {up}, backup {backup}, stopped at {left}");
                // The names go up or down, so what moved on is found before
                // or after the file that took its place.
                let name = |n: usize| if up { format!("{n}.wav") } else { format!("{}.wav", 9 - n) };
                let shelf = Shelf::new();
                for n in 1..=3 {
                    wave(&shelf.at(&name(n)), 100 * n as u32);
                }
                shelf.scan();
                let ids: Vec<i64> = (1..=3).map(|n| shelf.cherish(&name(n), n as u8)).collect();
                if backup {
                    // The second saved, over the third.
                    rename(&shelf.at(&name(2)), &shelf.at(&name(3)));
                    wave(&shelf.at(&name(2)), 900);
                } else {
                    for n in (1..=3).rev() {
                        rename(&shelf.at(&name(n)), &shelf.at(&name(n + 1)));
                    }
                    wave(&shelf.at(&name(1)), 900);
                }
                let control = scan::ScanControl::default();
                let stop = moves::Stop { left: std::cell::Cell::new(left), control: &control };
                let stopped = scan::scan_controlled(&shelf.lib, &shelf.root(), None, &|_| {}, &stop, &control, &|| {}).unwrap();
                shelf.scan();
                for (n, id) in (1..=3).zip(&ids) {
                    shelf.keeps(*id, n as u8, &format!("track {n}, {case}"));
                    assert_eq!(shelf.track(&name(if backup { n } else { n + 1 })), Some(*id), "{case}");
                }
                assert_eq!(shelf.lib.track_count(true).unwrap(), if backup { 3 } else { 4 }, "{case}");
                shelf.is_settled();
                if !stopped.interrupted {
                    assert!(left > 6, "every file was asked about, the ones that waited twice");
                    break;
                }
            }
        }
    }
}

#[test]
fn a_path_left_behind_is_remembered_until_the_next_whole_scan() {
    // The file that stood there is still there or deleted since; the folder
    // is one root, or has another inside.
    for roots in [&[""][..], &["In", ""], &["", "In"]] {
        for deleted in [false, true] {
            let mut seen = 0;
            for left in 0.. {
                let case = format!("{roots:?}, deleted {deleted}, stopped at {left}");
                let (shelf, stopped) = Shelf::renumbered_and_stopped(roots, left);
                let paths = shelf.left_behind();
                if !stopped {
                    assert!(paths.is_empty(), "a scan that ends leaves none, {case}: {paths:?}");
                    break;
                }
                seen += paths.len();
                if deleted {
                    paths.iter().for_each(|path| std::fs::remove_file(path).unwrap());
                }
                let report = shelf.scan();
                assert_eq!((report.missing, report.unreadable), (0, 0), "{case}: {report:?}");
                assert_eq!(shelf.left_behind(), Vec::<String>::new(), "{case}");
                shelf.is_settled();
            }
            assert!(seen > 0, "{roots:?}: some stop left a path behind");
        }
    }
}

#[test]
fn a_path_left_behind_outside_the_root_is_forgotten_by_the_scan_of_its_own() {
    for deleted in [false, true] {
        let shelf = Shelf::new();
        for (name, ms) in [("A/1.wav", 100), ("In/2.wav", 200), ("x.wav", 50)] {
            wave(&shelf.at(name), ms);
        }
        for under in ["In", ""] {
            scan_root(&shelf.lib, &shelf.folder(under)).unwrap();
        }
        let (first, second) = (shelf.cherish("A/1.wav", 1), shelf.cherish("In/2.wav", 2));
        rename(&shelf.at("In/2.wav"), &shelf.at("In/3.wav"));
        rename(&shelf.at("A/1.wav"), &shelf.at("In/2.wav"));
        wave(&shelf.at("A/1.wav"), 900);
        scan_root(&shelf.lib, &shelf.folder("In")).unwrap();
        assert_eq!(shelf.left_behind(), [shelf.at("A/1.wav").display().to_string()], "the inner one does not look there");
        assert_eq!((shelf.track("In/2.wav"), shelf.track("In/3.wav")), (Some(first), Some(second)));
        if deleted {
            std::fs::remove_file(shelf.at("A/1.wav")).unwrap();
        }
        let report = shelf.scan();
        assert_eq!((report.missing, report.read), (0, usize::from(!deleted)), "{report:?}");
        shelf.keeps(first, 1, "the track that went into the folder");
        shelf.keeps(second, 2, "the track it made room beside");
        shelf.is_settled();
    }
}

#[test]
fn a_path_left_behind_is_neither_counted_nor_shown() {
    let (shelf, _) = (0..).map(|left| Shelf::renumbered_and_stopped(&["In", ""], left))
        .find(|(shelf, stopped)| !stopped || !shelf.left_behind().is_empty()).unwrap();
    assert!(!shelf.left_behind().is_empty());
    let ids: Vec<i64> = shelf.tracks().iter().map(|track| track.0).collect();
    let albums: Vec<i64> = {
        let mut stmt = shelf.lib.connection().prepare("SELECT id FROM albums ORDER BY id").unwrap();
        let albums = stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        albums
    };
    let shown = || {
        let (lib, folders) = (&shelf.lib, [shelf.root(), shelf.folder("In")].map(|dir| dir.display().to_string()));
        let mut shown = vec![format!("{:?}", lib.track_count(true)), format!("{:?}", lib.track_count(false)), format!("{:?}", lib.stats()),
            format!("{:?}", lib.roots()), format!("{:?}", lib.export_tracks(&ids))];
        shown.extend(albums.iter().map(|album| format!("{:?}", lib.album_technical(*album))));
        for dir in &folders {
            shown.push(format!("{:?} {:?} {:?}", lib.folder_children(dir), lib.folder_track_count(dir), lib.folder_paths(dir)));
        }
        shown
    };
    let with = shown();
    shelf.lib.connection().execute("DELETE FROM scanned_files WHERE track_id IS NULL", []).unwrap();
    assert_eq!(with, shown());
}

#[test]
fn forgetting_a_path_left_behind_touches_no_track() {
    for roots in [&[""][..], &["In", ""]] {
        let shelf = Shelf::new();
        for (name, ms) in [("In/1.wav", 100), ("x.wav", 50)] {
            wave(&shelf.at(name), ms);
        }
        for under in roots {
            scan_root(&shelf.lib, &shelf.folder(under)).unwrap();
        }
        let before = shelf.tracks();
        shelf.lib.connection().execute(
            "INSERT INTO scanned_files (root_id, path, mtime, size, scanned_at) SELECT id, path || '/gone.wav', -1, -1, 0 FROM roots", []).unwrap();
        assert_eq!(shelf.left_behind().len(), roots.len());
        for under in roots {
            let report = scan_root(&shelf.lib, &shelf.folder(under)).unwrap();
            assert_eq!((report.missing, report.read, report.unreadable, report.changed), (0, 0, 0, false), "{under}: {report:?}");
        }
        assert_eq!(shelf.tracks(), before);
        shelf.is_settled();
    }
}

/// What the scan said was done, against how many files the library has read.
struct Said<'a> {
    lib: &'a Library,
    committed: std::cell::RefCell<Vec<(usize, usize)>>,
    advanced: std::cell::Cell<usize>,
}

impl Said<'_> {
    fn read_again(&self) -> usize {
        let read: i64 = self.lib.connection().query_row("SELECT count(*) FROM tracks WHERE duration_ms = 20", [], |r| r.get(0)).unwrap();
        read as usize
    }
}

impl scan::ScanWatch for Said<'_> {
    fn advanced(&self, done: usize) {
        assert!(done >= self.advanced.replace(done) && done <= self.read_again(), "{done} said, {} read", self.read_again());
    }

    fn committed(&self, done: usize, _: u64) {
        self.committed.borrow_mut().push((done, self.read_again()));
    }
}

#[test]
fn files_that_wait_are_not_said_to_be_done() {
    let shelf = Shelf::new();
    let write = |ms| (0..230).for_each(|n| wave(&shelf.at(&format!("{n:03}.wav")), ms));
    write(10);
    shelf.scan();
    write(20);
    let said = Said { lib: &shelf.lib, committed: Default::default(), advanced: Default::default() };
    let report = scan::scan_watched(&shelf.lib, &shelf.root(), None, &NoContainers, &scan::ScanControl::default(), &said).unwrap();
    assert_eq!((report.seen, report.read), (230, 230));
    let mut committed = said.committed.take();
    committed.dedup();
    assert_eq!(committed, [(25, 25), (200, 200), (230, 230)], "in batches of the size they always are");
}

#[test]
fn a_file_that_goes_while_it_waits_is_unreadable_like_any_other() {
    let shelf = Shelf::new();
    wave(&shelf.at("1.wav"), 100);
    for n in 2..=30 {
        wave(&shelf.at(&format!("{n:02}.wav")), 10);
    }
    shelf.scan();
    let id = shelf.cherish("1.wav", 1);
    wave(&shelf.at("1.wav"), 150);
    let gone = shelf.at("1.wav");
    // Twenty-five files are done once "1.wav", in the middle of them by its
    // name, was looked at.
    let report = scan::scan_controlled(&shelf.lib, &shelf.root(), None, &|done| if done == 25 { let _ = std::fs::remove_file(&gone); },
        &NoContainers, &scan::ScanControl::default(), &|| {}).unwrap();
    assert_eq!((report.seen, report.unreadable, report.missing, report.read), (30, 1, 1, 0), "{report:?}");
    assert_eq!(shelf.heard(id), (false, 100));
    shelf.keeps(id, 1, "the deleted track");
}

#[test]
fn a_move_the_library_refuses_is_made_by_the_next_scan() {
    // Into an empty place, with a new file where it was and room made for it,
    // and with another moved over it, before or after the refusal by their names.
    for (to, behind) in [("z.wav", None), ("m.wav", None), ("m.wav", Some("new")), ("z.wav", Some("b.wav")), ("0.wav", Some("b.wav"))] {
        let case = format!("a.wav to {to}, then {behind:?} in its place");
        let shelf = Shelf::new();
        for (name, ms) in [("a.wav", 100), ("b.wav", 200), ("m.wav", 300)] {
            wave(&shelf.at(name), ms);
        }
        shelf.scan();
        let (moved, next, over) = (shelf.cherish("a.wav", 4), shelf.cherish("b.wav", 2), shelf.cherish("m.wav", 1));
        if behind != Some("new") {
            rename(&shelf.at("a.wav"), &shelf.at(to));
        }
        match behind {
            Some("new") => {
                rename(&shelf.at(to), &shelf.at("n.wav"));
                rename(&shelf.at("a.wav"), &shelf.at(to));
                wave(&shelf.at("a.wav"), 900);
            }
            Some(other) => rename(&shelf.at(other), &shelf.at("a.wav")),
            None => {}
        }
        shelf.lib.connection().execute_batch(&format!(
            "CREATE TRIGGER refuse BEFORE UPDATE OF external_id ON tracks WHEN new.external_id LIKE '%/{to}' BEGIN SELECT RAISE(ABORT, 'refused'); END;")).unwrap();
        for _ in 0..2 {
            let report = shelf.scan();
            assert_eq!((report.unreadable, report.missing), (if behind == Some("new") { 2 } else { 1 }, 0), "{case}: {report:?}");
            assert_eq!((shelf.heard(moved).1, shelf.lib.play_count(moved).unwrap()), (100, 4), "{case}");
            // Where the refused one stands, that the track there moved on is
            // still to be known.
            let left = if behind == Some("new") { vec![shelf.at(to).display().to_string()] } else { Vec::new() };
            assert_eq!(shelf.left_behind(), left, "{case}");
        }
        shelf.lib.connection().execute_batch("DROP TRIGGER refuse").unwrap();
        shelf.scan();
        assert_eq!((shelf.track(to), shelf.heard(moved)), (Some(moved), (true, 100)), "{case}");
        shelf.keeps(moved, 4, &format!("the track refused at first, {case}"));
        shelf.keeps(next, 2, &format!("the track beside it, {case}"));
        shelf.keeps(over, 1, &format!("the track at the place it went to, {case}"));
        match behind {
            Some("new") => assert_eq!(shelf.lib.play_count(shelf.track("a.wav").unwrap()).unwrap(), 0, "{case}"),
            Some(_) => assert_eq!(shelf.track("a.wav"), Some(next), "{case}"),
            None => assert_eq!(shelf.lib.track_count(true).unwrap(), 3, "{case}: no row was made"),
        }
        shelf.is_settled();
    }
}

#[test]
fn a_file_refused_when_only_its_sidecar_changed_is_tried_again() {
    use chilpa_library::sidecar::{store, Home, Override, Sidecar};
    let shelf = Shelf::new();
    wave(&shelf.at("Record/01.wav"), 100);
    shelf.scan();
    let id = shelf.track("Record/01.wav").unwrap();
    let file = shelf.at("Record/01.wav").to_string_lossy().into_owned();
    let mut said = Sidecar::new(0);
    said.track_mut("01.wav").title = Override::Value("From the sidecar".into());
    store(&Home::of(&file, None), &said, 1).unwrap();
    shelf.lib.connection().execute_batch("CREATE TRIGGER refuse BEFORE UPDATE OF title ON tracks BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
    assert_eq!(shelf.scan().unreadable, 1);
    shelf.lib.connection().execute_batch("DROP TRIGGER refuse").unwrap();
    assert_eq!(shelf.scan().read, 1, "nothing on disk changed since the refusal");
    let title: String = shelf.lib.connection().query_row("SELECT title FROM tracks WHERE id = ?1", [id], |r| r.get(0)).unwrap();
    assert_eq!(title, "From the sidecar");
    shelf.is_settled();
}

#[test]
fn a_file_deleted_from_a_root_inside_another_is_missing_once() {
    for order in [["In", ""], ["", "In"]] {
        let shelf = Shelf::new();
        for (name, ms) in [("In/1.wav", 100), ("In/2.wav", 200), ("x.wav", 300)] {
            wave(&shelf.at(name), ms);
        }
        let root = |under: &str| shelf.at(under).components().collect::<PathBuf>();
        // Recorded under the inner one.
        for under in ["In", ""] {
            scan_root(&shelf.lib, &root(under)).unwrap();
        }
        let id = shelf.track("In/1.wav").unwrap();
        std::fs::remove_file(shelf.at("In/1.wav")).unwrap();
        let mut said = Vec::new();
        for _ in 0..3 {
            for under in order {
                let report = scan_root(&shelf.lib, &root(under)).unwrap();
                said.push((report.missing, report.changed));
            }
        }
        assert_eq!(said.iter().filter(|said| **said == (1, true)).count(), 1, "{order:?}: {said:?}");
        assert_eq!(said.iter().filter(|said| **said == (0, false)).count(), 5, "{order:?}: {said:?}");
        assert!(!shelf.heard(id).0);
        let left: i64 = shelf.lib.connection().query_row("SELECT count(*) FROM scanned_files", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 2, "{order:?}: nothing scanned is remembered of it");
    }
}

/// More seeds with `MOVES_SEEDS=<how many>`.
#[test]
fn whatever_is_done_to_the_files_every_song_keeps_its_track() {
    let seeds: u64 = std::env::var("MOVES_SEEDS").ok().and_then(|seeds| seeds.parse().ok()).unwrap_or(8);
    let mut wrong = Vec::new();
    for (nested, stopped) in [(false, false), (false, true), (true, false), (true, true)] {
        wrong.extend((1..=seeds).filter_map(|seed| {
            moves::storm(seed, nested, stopped).err().map(|e| (e.split(':').next().unwrap().to_string(), format!("seed {seed}, nested {nested}, stopped {stopped}: {e}")))
        }));
    }
    let mut kinds = std::collections::BTreeMap::new();
    for (kind, _) in &wrong {
        *kinds.entry(kind.as_str()).or_insert(0) += 1;
    }
    let first: Vec<&str> = wrong.iter().take(3).map(|(_, told)| told.as_str()).collect();
    assert!(wrong.is_empty(), "{} of {} storms, by what was done: {kinds:?}\n{}", wrong.len(), 4 * seeds, first.join("\n"));
}

#[test]
fn a_deleted_file_put_back_where_it_was_is_its_track_again() {
    let shelf = Shelf::new();
    wave(&shelf.at("A/1.wav"), 100);
    wave(&shelf.at("B/1.wav"), 200);
    shelf.scan();
    let old = shelf.cherish("A/1.wav", 2);
    let trash = shelf.dir.path().join("trash.wav");
    rename(&shelf.at("A/1.wav"), &trash);
    shelf.scan();
    rename(&trash, &shelf.at("A/1.wav"));
    shelf.scan();
    assert_eq!((shelf.track("A/1.wav"), shelf.heard(old)), (Some(old), (true, 100)));
    shelf.keeps(old, 2, "the track that came back");
    shelf.is_settled();
}

#[test]
fn a_deleted_file_that_comes_back_after_its_path_was_taken_is_a_new_track() {
    let shelf = Shelf::new();
    wave(&shelf.at("A/1.wav"), 100);
    wave(&shelf.at("B/1.wav"), 200);
    shelf.scan();
    let (old, moved) = (shelf.cherish("A/1.wav", 2), shelf.cherish("B/1.wav", 3));
    let trash = shelf.dir.path().join("trash.wav");
    rename(&shelf.at("A/1.wav"), &trash);
    shelf.scan();
    rename(&shelf.at("B/1.wav"), &shelf.at("A/1.wav"));
    shelf.scan();
    rename(&trash, &shelf.at("A/1 again.wav"));
    shelf.scan();
    let back = shelf.track("A/1 again.wav").unwrap();
    assert!(back != old && back != moved);
    shelf.keeps(old, 2, "the deleted track");
    shelf.keeps(moved, 3, "the moved track");
    shelf.is_settled();
}

#[test]
fn a_move_onto_a_removed_album_s_track_comes_in_and_the_removed_one_stays_out() {
    let shelf = Shelf::new();
    wave(&shelf.at("Band/First/1.wav"), 100);
    wave(&shelf.at("Band/First/2.wav"), 150);
    wave(&shelf.at("Band/Second/1.wav"), 200);
    shelf.scan();
    let (old, stays, moved) = (shelf.cherish("Band/First/1.wav", 1), shelf.track("Band/First/2.wav").unwrap(), shelf.cherish("Band/Second/1.wav", 3));
    let album: i64 = shelf.lib.connection().query_row("SELECT album_id FROM tracks WHERE id = ?1", [old], |r| r.get(0)).unwrap();
    shelf.lib.remove_album(album, 1_000).unwrap();
    std::fs::remove_file(shelf.at("Band/First/1.wav")).unwrap();
    shelf.scan();
    rename(&shelf.at("Band/Second/1.wav"), &shelf.at("Band/First/1.wav"));
    shelf.scan();
    assert_eq!(shelf.track("Band/First/1.wav"), Some(moved));
    assert_eq!((shelf.heard(moved), shelf.heard(old), shelf.heard(stays)), ((true, 200), (false, 100), (false, 150)));
    shelf.keeps(old, 1, "the removed track");
    shelf.keeps(moved, 3, "the moved track");

    let gone: i64 = shelf.lib.connection().query_row("SELECT album_id FROM tracks WHERE id = ?1", [old], |r| r.get(0)).unwrap();
    shelf.lib.restore_album(gone).unwrap();
    assert!(!shelf.heard(old).0, "brought back, a track whose file is gone is missing and not listed");
}

#[test]
fn a_removed_track_that_moves_stays_out_and_is_listed_when_its_album_is_brought_back() {
    let shelf = Shelf::new();
    wave(&shelf.at("Band/First/1.wav"), 100);
    wave(&shelf.at("Band/First/2.wav"), 200);
    shelf.scan();
    let (one, two) = (shelf.track("Band/First/1.wav").unwrap(), shelf.track("Band/First/2.wav").unwrap());
    let album: i64 = shelf.lib.connection().query_row("SELECT album_id FROM tracks WHERE id = ?1", [one], |r| r.get(0)).unwrap();
    shelf.lib.remove_album(album, 1_000).unwrap();
    let parked = shelf.dir.path().join("parked");
    rename(&shelf.at("Band/First/1.wav"), &parked);
    rename(&shelf.at("Band/First/2.wav"), &shelf.at("Band/First/1.wav"));
    rename(&parked, &shelf.at("Band/First/2.wav"));
    shelf.scan();
    assert_eq!((shelf.track("Band/First/1.wav"), shelf.track("Band/First/2.wav")), (Some(two), Some(one)));
    assert_eq!((shelf.heard(one).0, shelf.heard(two).0), (false, false));
    let album: i64 = shelf.lib.connection().query_row("SELECT album_id FROM tracks WHERE id = ?1", [one], |r| r.get(0)).unwrap();
    shelf.lib.restore_album(album).unwrap();
    assert_eq!((shelf.heard(one).0, shelf.heard(two).0), (true, true));
}

#[test]
fn a_rename_that_differs_only_in_case_onto_a_deleted_track_s_name_is_a_move() {
    let shelf = Shelf::new();
    wave(&shelf.at("song.wav"), 100);
    shelf.scan();
    let old = shelf.cherish("song.wav", 1);
    std::fs::remove_file(shelf.at("song.wav")).unwrap();
    wave(&shelf.at("Song.wav"), 200);
    shelf.scan();
    let moved = shelf.cherish("Song.wav", 2);
    rename(&shelf.at("Song.wav"), &shelf.at("song.wav"));
    shelf.scan();
    assert_eq!(shelf.track("song.wav"), Some(moved));
    shelf.keeps(old, 1, "the deleted track");
    shelf.keeps(moved, 2, "the renamed track");
    shelf.is_settled();
}

/// A sheet that holds the wave of its own name: `album.sheet`, `album.wav`.
struct Sheets;

impl Containers for Sheets {
    fn may_hold(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "sheet")
    }

    fn tracks(&self, path: &Path) -> Option<Vec<ContainedTrack>> {
        Some((1..=2u16).map(|n| ContainedTrack {
            path: format!("cue:{}#{n}", path.display()),
            info: chilpa_tags::FileInfo {
                tags: chilpa_tags::Tags { title: Some(format!("Part {n}")), album: Some("Whole".into()), track_number: Some(n), ..Default::default() },
                duration: std::time::Duration::from_millis(std::fs::metadata(path).unwrap().len()),
                sample_rate_hz: Some(8_000), bit_depth: Some(16), channels: Some(1),
            },
            codec: None,
        }).collect())
    }

    fn claims(&self, path: &Path) -> Option<Vec<PathBuf>> {
        Some(vec![path.with_extension("wav")])
    }
}

#[test]
fn a_file_moved_to_the_path_a_sheet_s_audio_had_keeps_its_history() {
    let shelf = Shelf::new();
    wave(&shelf.at("album.wav"), 100);
    wave(&shelf.at("other.wav"), 200);
    shelf.scan();
    let (whole, other) = (shelf.cherish("album.wav", 1), shelf.cherish("other.wav", 2));
    let scan = || scan::scan_root_with(&shelf.lib, &shelf.root(), None, &|_| {}, &Sheets).expect("the scan ends well");
    std::fs::write(shelf.at("album.sheet"), b"sheet").unwrap();
    scan();
    assert_eq!(shelf.heard(whole), (false, 100), "the sheet's tracks stand for it");

    // The sheet and its audio go, and another file takes the audio's name:
    // letting go of the audio lists again whatever track had that path.
    std::fs::remove_file(shelf.at("album.sheet")).unwrap();
    rename(&shelf.at("other.wav"), &shelf.at("album.wav"));
    scan();
    assert_eq!(shelf.track("album.wav"), Some(other));
    assert_eq!((shelf.heard(other), shelf.heard(whole)), ((true, 200), (false, 100)));
    shelf.keeps(whole, 1, "the audio the sheet held");
    shelf.keeps(other, 2, "the moved track");
    assert_eq!(shelf.lib.track_count(false).unwrap(), 1);
}

#[test]
fn a_container_moved_to_the_path_of_a_deleted_one_is_listed_there() {
    let shelf = Shelf::new();
    let scan = || scan::scan_root_with(&shelf.lib, &shelf.root(), None, &|_| {}, &Sheets).expect("the scan ends well");
    std::fs::create_dir_all(shelf.root()).unwrap();
    std::fs::write(shelf.at("a.sheet"), b"sheet").unwrap();
    std::fs::write(shelf.at("b.sheet"), b"longer sheet").unwrap();
    scan();
    std::fs::remove_file(shelf.at("a.sheet")).unwrap();
    scan();
    rename(&shelf.at("b.sheet"), &shelf.at("a.sheet"));
    scan();
    let listed: Vec<String> = shelf.lib.connection().prepare("SELECT external_id FROM tracks WHERE present = 1 ORDER BY 1").unwrap()
        .query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(listed, [format!("cue:{}#1", shelf.at("a.sheet").display()), format!("cue:{}#2", shelf.at("a.sheet").display())]);
}

#[test]
fn a_move_between_two_roots_one_inside_the_other_keeps_its_history() {
    // Into the inner folder and out of it, with either root scanned first.
    for (from, to) in [("B/1.wav", "In/1.wav"), ("In/1.wav", "B/1.wav")] {
        for scanned_by in [["", "In"], ["In", ""]] {
            for then in [["", "In"], ["In", ""]] {
                let case = format!("{from} to {to}, first read {scanned_by:?}, then {then:?}");
                let shelf = Shelf::new();
                let scan = |order: [&str; 2]| for root in order {
                    scan_root(&shelf.lib, &shelf.at(root).components().collect::<PathBuf>()).expect("the scan ends well");
                };
                wave(&shelf.at("In/keep.wav"), 50);
                wave(&shelf.at(from), 200);
                wave(&shelf.at(to), 100);
                scan(scanned_by);
                let (old, moved) = (shelf.cherish(to, 1), shelf.cherish(from, 2));
                std::fs::remove_file(shelf.at(to)).unwrap();
                scan(scanned_by);
                rename(&shelf.at(from), &shelf.at(to));
                scan(then);
                assert_eq!(shelf.track(to), Some(moved), "{case}");
                assert_eq!((shelf.heard(moved), shelf.heard(old)), ((true, 200), (false, 100)), "{case}");
                shelf.keeps(old, 1, &format!("the deleted track, {case}"));
                shelf.keeps(moved, 2, &format!("the moved track, {case}"));
                scan(["", "In"]);
                assert_eq!((shelf.heard(moved), shelf.heard(old)), ((true, 200), (false, 100)), "{case}, scanned again");
            }
        }
    }
}

#[test]
fn a_library_whose_scans_were_failing_is_put_right_by_the_next_one() {
    // On disk, opened again, as the version that failed left it: the deleted
    // track holds the path and nothing scanned is remembered of it.
    let dir = tempfile::tempdir().unwrap();
    let (db, root) = (dir.path().join("library.db"), dir.path().join("music"));
    wave(&root.join("A/1.wav"), 100);
    wave(&root.join("B/1.wav"), 200);
    let paths = [root.join("A/1.wav"), root.join("B/1.wav")];
    let moved = {
        let lib = Library::open(&db).unwrap();
        scan_root(&lib, &root).unwrap();
        lib.connection().execute("UPDATE tracks SET present = 0 WHERE external_id = ?1", [paths[0].to_string_lossy()]).unwrap();
        lib.connection().execute("DELETE FROM scanned_files WHERE path = ?1", [paths[0].to_string_lossy()]).unwrap();
        let source = lib.source_id("local", "default").unwrap();
        lib.track_by_path(source, &paths[1]).unwrap().unwrap()
    };
    rename(&paths[1], &paths[0]);
    // A file that sorts after it, which a scan that gave up never reached.
    wave(&root.join("C/new.wav"), 300);
    let lib = Library::open(&db).unwrap();
    let report = scan_root(&lib, &root).expect("the scan ends well");
    assert_eq!((report.read, report.unchanged, report.unreadable), (1, 1, 0));
    let source = lib.source_id("local", "default").unwrap();
    assert_eq!(lib.track_by_path(source, &paths[0]).unwrap(), Some(moved));
    assert!(lib.track_by_path(source, &root.join("C/new.wav")).unwrap().is_some());
}

#[test]
fn a_file_the_library_refuses_does_not_stop_the_scan_and_is_tried_again() {
    let shelf = Shelf::new();
    for name in ["1.wav", "2.wav", "3.wav"] {
        wave(&shelf.at(name), 100);
    }
    shelf.lib.connection().execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON scanned_files WHEN new.path LIKE '%2.wav' BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
    let report = shelf.scan();
    assert_eq!((report.read, report.unreadable), (2, 1), "{report:?}");
    assert!(shelf.track("1.wav").is_some() && shelf.track("3.wav").is_some());
    assert_eq!(shelf.track("2.wav"), None, "nothing half written is left of it");
    shelf.lib.connection().execute_batch("DROP TRIGGER refuse").unwrap();
    assert_eq!(shelf.scan().read, 1, "the next scan reads it");
    shelf.is_settled();
}

#[test]
fn a_container_the_library_refuses_keeps_what_it_had_and_does_not_stop_the_scan() {
    let shelf = Shelf::new();
    let scan = || scan::scan_root_with(&shelf.lib, &shelf.root(), None, &|_| {}, &Sheets).expect("the scan ends well");
    wave(&shelf.at("album.wav"), 100);
    std::fs::write(shelf.at("album.sheet"), b"sheet").unwrap();
    scan();
    shelf.lib.connection().execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON scanned_files WHEN new.path LIKE 'cue:%#2' BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
    std::fs::write(shelf.at("album.sheet"), b"another sheet").unwrap();
    wave(&shelf.at("new.wav"), 300);
    let report = scan();
    assert_eq!((report.unreadable, report.missing), (1, 0), "{report:?}");
    let listed: Vec<String> = shelf.lib.connection().prepare("SELECT title FROM tracks WHERE present = 1 AND reachable = 1 ORDER BY 1").unwrap()
        .query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(listed, ["Part 1", "Part 2", "new"], "the sheet's tracks as they were, and its audio not beside them");
}

#[test]
fn a_database_that_cannot_be_written_still_ends_the_scan() {
    let shelf = Shelf::new();
    wave(&shelf.at("1.wav"), 100);
    shelf.scan();
    for n in 0..200 {
        wave(&shelf.at(&format!("more/{n}.wav")), 10);
    }
    let pages: i64 = shelf.lib.connection().query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
    let _: i64 = shelf.lib.connection().query_row(&format!("PRAGMA max_page_count = {pages}"), params![], |r| r.get(0)).unwrap();
    let error = scan_root(&shelf.lib, &shelf.root()).expect_err("a full database is said, not skipped file by file");
    assert_eq!(error.sqlite_error_code(), Some(rusqlite::ErrorCode::DiskFull), "{error}");
}

#[cfg(unix)]
#[test]
#[ignore = "a measurement: cargo test -p chilpa-library --test scan_moves -- --ignored --nocapture"]
fn rescanning_twenty_thousand_unchanged_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    for n in 0..20_000 {
        wave(&root.join(format!("{:03}/{n:05}.wav", n / 100)), 1);
    }
    let lib = Library::open(&dir.path().join("library.db")).unwrap();
    // Listed by hand as a scan would leave it, which reading them would take
    // two minutes to do; the first rescan puts their records together.
    let source = lib.source_id("local", "default").unwrap();
    let db = lib.connection();
    let tx = db.unchecked_transaction().unwrap();
    tx.execute("INSERT INTO roots (id, source_id, path) VALUES (1, ?1, ?2)", params![source, root.to_string_lossy()]).unwrap();
    for n in 0..20_000i64 {
        let (album, path) = (n / 100 + 1, root.join(format!("{:03}/{n:05}.wav", n / 100)));
        let meta = std::fs::metadata(&path).unwrap();
        tx.execute("INSERT OR IGNORE INTO albums (id, title, album_artist, version_key) VALUES (?1, 'Album ' || ?1, 'Artist', 'album ' || ?1)", [album]).unwrap();
        tx.execute("INSERT INTO tracks (id, source_id, external_id, title, artist, album_id, album_title, added_at, release_evidence_read)
             VALUES (?1, ?2, ?3, 'Track', 'Artist', ?4, 'Album ' || ?4, 0, 1)", params![n + 1, source, path.to_string_lossy(), album]).unwrap();
        tx.execute("INSERT INTO scanned_files (root_id, path, mtime, size, inode, track_id, scanned_at) VALUES (1, ?1, ?2, ?3, ?4, ?5, 0)",
            params![path.to_string_lossy(), meta.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as i64,
                meta.len() as i64, std::os::unix::fs::MetadataExt::ino(&meta) as i64, n + 1]).unwrap();
    }
    tx.commit().unwrap();
    scan_root(&lib, &root).unwrap();
    let mut took: Vec<_> = (0..9).map(|_| {
        let start = std::time::Instant::now();
        let report = scan::scan_root_with(&lib, &root, None, &|_| {}, &NoContainers).unwrap();
        assert_eq!((report.unchanged, report.read), (20_000, 0));
        start.elapsed()
    }).collect();
    took.sort();
    println!("rescan: median {:?}, fastest {:?}, slowest {:?}", took[4], took[0], took[8]);
    lib.connection().execute("UPDATE scanned_files SET inode = -id", []).unwrap();
    let start = std::time::Instant::now();
    scan_root(&lib, &root).unwrap();
    println!("rescan with every inode changed: {:?}", start.elapsed());
}
