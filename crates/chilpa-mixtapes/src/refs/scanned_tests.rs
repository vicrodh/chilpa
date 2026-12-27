//! Items kept in a mixtape while real files are moved, retagged, replaced
//! and scanned again. Each case is a record and a single track of it.

use super::tests::{keep, kept as kept_item, library, now, record};
use super::*;
use crate::model::Added;
use crate::store;
use chilpa_library::scan::{scan_controlled, scan_root, scan_root_with, ContainedTrack, Containers, NoContainers, ScanControl};
use chilpa_library::{AlbumEdit, Put, TrackEdit};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;

const GONE: Found = Found::Missing(Why::Gone);
const EMPTY: Found = Found::Missing(Why::Empty);
const LIVE: [u64; 3] = [200_000, 210_000, 220_000];
const ALPHA: [u64; 3] = [230_000, 350_000, 470_000];

/// A FLAC with no audio: its header says how many ms it lasts. A name that is
/// empty is a tag the file does not have.
fn flac(path: &Path, [title, album, artist]: [&str; 3], ms: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut out = b"fLaC\x00\x00\x00\x22".to_vec();
    let mut header = [0u8; 34];
    header[..4].copy_from_slice(&[0x10, 0, 0x10, 0]);
    // 48,000 Hz, two channels, 16 bits, and how many samples.
    header[10..18].copy_from_slice(&((48_000u64 << 44) | (1 << 41) | (15 << 36) | (ms * 48)).to_be_bytes());
    out.extend(header);
    let tags = [("TITLE", title), ("ALBUM", album), ("ARTIST", artist), ("ALBUMARTIST", artist)];
    let lines: Vec<String> = tags.iter().filter(|(_, value)| !value.is_empty()).map(|(key, value)| format!("{key}={value}")).collect();
    let mut comments = b"\x04\x00\x00\x00test".to_vec();
    comments.extend((lines.len() as u32).to_le_bytes());
    for line in lines {
        comments.extend((line.len() as u32).to_le_bytes());
        comments.extend(line.as_bytes());
    }
    out.push(0x84);
    out.extend(&(comments.len() as u32).to_be_bytes()[1..]);
    out.extend(comments);
    fs::write(path, out).unwrap();
}

/// Where a ripper puts track `number`.
fn numbered(folder: &Path, number: usize) -> PathBuf { folder.join(format!("Track 0{number}.flac")) }

/// A record's files, named as a ripper names them. Without `titles` none has
/// a title of its own.
fn rip(folder: &Path, [titles, album, artist]: [&str; 3], lengths: &[u64]) {
    for (number, ms) in (1..).zip(lengths) {
        let title = if titles.is_empty() { String::new() } else { format!("{titles} {number}") };
        flac(&numbered(folder, number), [&title, album, artist], *ms);
    }
}

/// The row of the track at a path, and its record's.
fn rows_at(lib: &Library, path: &str) -> (i64, i64) {
    lib.connection().query_row("SELECT id, album_id FROM tracks WHERE external_id = ?1", [path], |row| Ok((row.get(0)?, row.get(1)?))).unwrap()
}

/// A folder of music and the library it is scanned into.
struct Music { home: tempfile::TempDir, lib: Library }

impl Music {
    /// One record, and another that keeps the folder from ever being empty,
    /// which would be a drive that is not mounted.
    fn with(place: &str, names: [&str; 3], lengths: &[u64]) -> Self {
        let music = Self { home: tempfile::tempdir().unwrap(), lib: library().0 };
        rip(&music.at("Zed"), ["Zed", "Zed", "Zed"], &[1_000]);
        rip(&music.at(place), names, lengths);
        music.scan();
        music
    }

    fn live() -> Self { Self::with("Rips", ["Live", "Live", "Ana"], &LIVE) }
    fn root(&self) -> PathBuf { self.home.path().join("music") }
    fn at(&self, place: &str) -> PathBuf { self.root().join(place) }
    fn scan(&self) { scan_root(&self.lib, &self.root()).unwrap(); }

    fn rename(&self, from: &str, to: &str) {
        fs::create_dir_all(self.at(to).parent().unwrap()).unwrap();
        fs::rename(self.at(from), self.at(to)).unwrap();
    }

    /// The row of the first track in a folder, and its record's.
    fn rows(&self, place: &str) -> (i64, i64) { rows_at(&self.lib, &numbered(&self.at(place), 1).display().to_string()) }

    fn record(&self, place: &str) -> NewItem { of_album(&self.lib, self.rows(place).1).unwrap().unwrap() }

    /// The record in a folder and its first track, each in a mixtape.
    fn keep(&self, place: &str) -> [i64; 2] {
        [Some(self.record(place)), of_track(&self.lib, self.rows(place).0).unwrap()].map(|item| keep(&self.lib, item))
    }

    fn now(&self, kept: [i64; 2]) -> [Found; 2] { kept.map(|mixtape| now(&self.lib, mixtape)) }

    fn plays(&self, place: &str, numbers: &[usize]) -> Found {
        Found::Tracks(numbers.iter().map(|number| numbered(&self.at(place), *number).display().to_string()).collect())
    }

    /// A record of three tracks, and its first.
    fn whole(&self, place: &str) -> [Found; 2] { [self.plays(place, &[1, 2, 3]), self.plays(place, &[1])] }
}

#[test]
fn another_record_ripped_to_the_same_files_is_not_it() {
    let music = Music::live();
    let kept = music.keep("Rips");
    fs::remove_dir_all(music.at("Rips")).unwrap();
    music.scan();
    assert_eq!(music.now(kept), [EMPTY; 2]);
    rip(&music.at("Rips"), ["Alpha", "Alpha", "Bea"], &ALPHA);
    music.scan();
    assert_eq!(music.now(kept), [GONE; 2]);
    assert_eq!(record(&music.lib, kept[0]), None);
}

#[test]
fn a_record_moved_while_another_took_its_files_is_not_the_other() {
    let music = Music::live();
    let kept = music.keep("Rips");
    music.rename("Rips", "Ana/Live");
    rip(&music.at("Rips"), ["Alpha", "Alpha", "Bea"], &ALPHA);
    music.scan();
    assert_eq!(music.now(kept), [GONE; 2]);
}

/// The scan knows each file under its new name, and what was kept goes with
/// it: neither is lost, and neither is taken for the other.
#[test]
fn two_folders_that_swap_names_do_not_swap_records() {
    let music = Music::live();
    rip(&music.at("Second"), ["Alpha", "Alpha", "Bea"], &ALPHA);
    music.scan();
    let kept = ["Rips", "Second"].map(|place| music.keep(place));
    for (from, to) in [("Rips", "x"), ("Second", "Rips"), ("x", "Second")] { music.rename(from, to); }
    music.scan();
    assert_eq!(kept.map(|kept| music.now(kept)), [music.whole("Second"), music.whole("Rips")]);
}

/// The names of a file without tags are its folders', whatever disc is there.
#[test]
fn another_disc_over_the_files_of_one_without_names_is_not_it() {
    for (place, names) in [("Rips", ["", "", ""]), ("Rips", ["Track", "Unknown Album", "Unknown Artist"]), ("Import/Rips", ["", "", ""])] {
        let music = Music::with(place, names, &LIVE);
        let kept = music.keep(place);
        assert_eq!(music.now(kept), music.whole(place));
        rip(&music.at(place), names, &ALPHA);
        music.scan();
        assert_eq!(music.now(kept), [GONE; 2], "{names:?} in {place}");
    }
}

#[test]
fn another_record_with_the_same_title_and_artist_is_not_it() {
    let music = Music::with("Rips", ["Blue", "Weezer", "Weezer"], &LIVE);
    let kept = music.keep("Rips");
    rip(&music.at("Rips"), ["Green", "Weezer", "Weezer"], &ALPHA);
    music.scan();
    assert_eq!(music.now(kept), [GONE; 2]);
}

/// What the scan has read is told apart at once, though the titles of the
/// records wait for its end. What it has not read plays, as on its own page.
/// A file that changed is read after all the others: 48 come before these,
/// and the scan stops at the last of the first record.
#[test]
fn a_replaced_file_plays_until_the_scan_reads_it() {
    let music = Music::with("A", ["Live", "Live", "Ana"], &LIVE);
    rip(&music.at("B"), ["Other", "Other", "Cid"], &[100_000; 47]);
    rip(&music.at("C"), ["Late", "Late", "Dan"], &LIVE);
    music.scan();
    let [read, unread] = ["A", "C"].map(|place| music.keep(place));
    rip(&music.at("A"), ["Alpha", "Alpha", "Bea"], &ALPHA);
    rip(&music.at("C"), ["Omega", "Omega", "Eve"], &ALPHA);
    let control = ScanControl::default();
    let report = scan_controlled(&music.lib, &music.root(), None, &|done| if done >= 50 { control.stop() }, &NoContainers, &control, &|| {}).unwrap();
    assert!(report.interrupted);
    assert_eq!(music.now(unread), music.whole("C"));
    assert_eq!(music.now(read), [GONE; 2]);
    music.scan();
    assert_eq!([music.now(read), music.now(unread)], [[GONE; 2], [GONE; 2]]);
}

#[test]
fn the_same_record_ripped_again_with_its_lengths_plays() {
    for scanned_between in [false, true] {
        let music = Music::live();
        let kept = music.keep("Rips");
        if scanned_between {
            fs::remove_dir_all(music.at("Rips")).unwrap();
            music.scan();
            assert_eq!(music.now(kept), [EMPTY; 2]);
        }
        rip(&music.at("Rips"), ["Live", "Live", "Ana"], &LIVE);
        music.scan();
        assert_eq!(music.now(kept), music.whole("Rips"));
    }
}

#[test]
fn a_copy_with_other_lengths_is_added_again() {
    let music = Music::live();
    let kept = music.keep("Rips");
    rip(&music.at("Rips"), ["Live", "Live", "Ana"], &ALPHA);
    music.scan();
    assert_eq!(music.now(kept), [GONE; 2]);
    let copy = [music.record("Rips")];
    assert_eq!(store::already(&music.lib, kept[0], &copy).unwrap(), 0);
    assert_eq!(store::add(&music.lib, kept[0], &copy, false, 0).unwrap(), Added { added: 1, already: 0 });
    let both: Vec<Found> = store::items(&music.lib, kept[0]).unwrap().iter().map(|item| find(&music.lib, &item.item).unwrap()).collect();
    assert_eq!(both, [GONE, music.plays("Rips", &[1, 2, 3])]);
}

#[test]
fn a_track_that_joins_a_record_later_is_not_in_the_item() {
    let music = Music::live();
    let kept = music.keep("Rips");
    flac(&numbered(&music.at("Rips"), 4), ["Live 4", "Live", "Ana"], 230_000);
    music.scan();
    assert_eq!(music.record("Rips").tracks, Some(4), "it is in the record");
    assert_eq!(music.now(kept), music.whole("Rips"));
}

#[test]
fn a_track_missing_when_its_record_was_added_never_plays() {
    let music = Music::live();
    let away = music.home.path().join("away");
    fs::rename(numbered(&music.at("Rips"), 3), &away).unwrap();
    music.scan();
    let items = music.keep("Rips");
    assert_eq!(kept_item(&music.lib, items[0]).tracks, Some(2));
    fs::rename(&away, numbered(&music.at("Rips"), 3)).unwrap();
    music.scan();
    assert_eq!(music.record("Rips").tracks, Some(3), "it is back in the record");
    assert_eq!(music.now(items), [music.plays("Rips", &[1, 2]), music.plays("Rips", &[1])]);
}

#[test]
fn a_record_over_the_files_of_one_that_is_kept_is_not_there_yet() {
    let music = Music::live();
    let kept = music.keep("Rips");
    rip(&music.at("Rips"), ["Alpha", "Alpha", "Bea"], &ALPHA);
    music.scan();
    let new = [music.record("Rips")];
    let song = [of_track(&music.lib, music.rows("Rips").0).unwrap().unwrap()];
    assert_eq!(store::add(&music.lib, kept[0], &new, false, 0).unwrap(), Added { added: 1, already: 0 });
    assert_eq!(store::add(&music.lib, kept[1], &song, false, 0).unwrap(), Added { added: 1, already: 0 });
}

#[test]
fn files_retagged_in_place_are_still_the_record_and_the_track() {
    let music = Music::live();
    let kept = music.keep("Rips");
    rip(&music.at("Rips"), ["Song", "Concert", "Ana and Bea"], &LIVE);
    music.scan();
    assert_eq!(music.now(kept), music.whole("Rips"));
    assert_eq!(record(&music.lib, kept[0]), Some(music.rows("Rips").1));
}

#[test]
fn a_record_renamed_in_the_editor_is_still_it() {
    let music = Music::live();
    let kept = music.keep("Rips");
    let album = music.rows("Rips").1;
    let tracks = music.lib.album_tracks(album).unwrap().iter()
        .map(|track| TrackEdit { title: Put::Set("Renamed".into()), artist: Put::Set("Bea".into()), ..TrackEdit::none(track.id) }).collect();
    music.lib.apply_edit(&AlbumEdit { album_id: album, title: "Concert".into(), album_artist: "Bea".into(), year: Put::Keep, label: Put::Keep, artwork: Put::Keep, tracks }).unwrap();
    assert_eq!(music.record("Rips").title, "Concert");
    assert_eq!(music.now(kept), music.whole("Rips"));
}

/// A FLAC written to a pipe does not say how long it is. Its size proves it.
#[test]
fn a_file_of_unknown_length_plays_until_it_is_written_again() {
    let names = ["Live", "Live", "Ana"];
    let music = Music::with("Rips", names, &[0, 210_000, 0]);
    let kept = music.keep("Rips");
    assert_eq!(music.now(kept), music.whole("Rips"));
    music.rename("Rips", "Ana/Live");
    music.scan();
    assert_eq!(music.now(kept), music.whole("Ana/Live"), "moved");

    rip(&music.at("Ana/Live"), ["Longer title", "Live", "Ana"], &[0, 210_000, 0]);
    music.scan();
    assert_eq!(music.now(kept), [music.plays("Ana/Live", &[2]), GONE], "retagged");

    let music = Music::with("Rips", names, &[0; 3]);
    let kept = music.keep("Rips");
    rip(&music.at("Rips"), ["Alpha", "Alpha", "Bea"], &[0; 3]);
    music.scan();
    assert_eq!(music.now(kept), [GONE; 2], "another record of unknown lengths");
}

#[test]
fn a_record_is_followed_only_where_the_scan_follows_its_files() {
    let music = Music::live();
    let kept = music.keep("Rips");
    music.rename("Rips", "Ana/Live");
    music.scan();
    assert_eq!(music.now(kept), music.whole("Ana/Live"));
    assert_eq!(record(&music.lib, kept[0]), Some(music.rows("Ana/Live").1));

    // As on another drive: the same files, and none of them is the one it was.
    fs::create_dir_all(music.at("Copy")).unwrap();
    for number in 1..=3 { fs::copy(numbered(&music.at("Ana/Live"), number), numbered(&music.at("Copy"), number)).unwrap(); }
    fs::remove_dir_all(music.at("Ana/Live")).unwrap();
    music.scan();
    assert_eq!(music.now(kept), [EMPTY; 2]);

    let kept = music.keep("Copy");
    music.rename("Copy", "Retagged");
    rip(&music.at("Retagged"), ["Song", "Live", "Ana"], &LIVE);
    music.scan();
    assert_eq!(music.now(kept), [EMPTY; 2], "moved and retagged before one scan");
}

#[test]
fn a_folder_scanned_from_two_roots_gives_each_track_once() {
    let music = Music::with("Rips", ["Live", "Live", "Ana"], &[0, 210_000, 220_000]);
    scan_root(&music.lib, &music.at("Rips")).unwrap();
    let kept = music.keep("Rips");
    assert_eq!(kept.map(|id| kept_item(&music.lib, id).target.members.len()), [3, 1]);
    assert_eq!(music.now(kept), music.whole("Rips"));
    music.scan();
    assert_eq!(music.now(kept), music.whole("Rips"));
}

/// Reads what stands for a disc image or a sheet: a line for each track, with
/// its title and its length in ms.
struct Discs;

impl Containers for Discs {
    fn may_hold(&self, path: &Path) -> bool { path.extension().is_some_and(|extension| extension == "iso" || extension == "cue") }
    /// Sizes mixed with it are below zero.
    fn evidence_stamp(&self, _: &Path) -> u64 { !0 }
    fn tracks(&self, path: &Path) -> Option<Vec<ContainedTrack>> {
        let text = fs::read_to_string(path).unwrap();
        Some((1..).zip(text.lines()).map(|(number, line)| {
            let (title, ms) = line.split_once('|').unwrap();
            let tags = chilpa_tags::Tags { title: Some(title.into()), artists: vec!["Ana".into()], album: Some("Disc".into()), track_number: Some(number), ..Default::default() };
            let duration = std::time::Duration::from_millis(ms.parse().unwrap());
            ContainedTrack { path: inside(path, number), info: chilpa_tags::FileInfo { tags, duration, sample_rate_hz: None, bit_depth: None, channels: None }, codec: None }
        }).collect())
    }
}

/// A track of a disc image, or one that a sheet cuts.
fn inside(file: &Path, number: u16) -> String {
    format!("{}:{}#{number}", if file.extension().is_some_and(|extension| extension == "iso") { "sacd" } else { "cue" }, file.display())
}

#[test]
fn tracks_inside_another_file_are_told_like_any_other() {
    for name in ["disc.iso", "disc.cue"] {
        let music = Music::live();
        let file = music.at(name);
        let write = |lines: [&str; 3]| { fs::write(&file, lines.join("\n")).unwrap(); scan_root_with(&music.lib, &music.root(), None, &|_| {}, &Discs).unwrap(); };
        let plays = |numbers: &[u16]| Found::Tracks(numbers.iter().map(|number| inside(&file, *number)).collect());
        let keep_disc = || { let (track, album) = rows_at(&music.lib, &inside(&file, 1)); [of_album(&music.lib, album), of_track(&music.lib, track)].map(|item| keep(&music.lib, item.unwrap())) };

        write(["One|200000", "Two|210000", "Three|220000"]);
        let kept = keep_disc();
        assert_eq!(music.now(kept), [plays(&[1, 2, 3]), plays(&[1])]);
        write(["Uno|200000", "Dos|210000", "Tres|220000"]);
        assert_eq!(music.now(kept), [plays(&[1, 2, 3]), plays(&[1])], "retitled");
        write(["Uno|205000", "Dos|205000", "Tres|220000"]);
        assert_eq!(music.now(kept), [plays(&[3]), GONE], "the second starts later");

        // The last one's length may not be known.
        write(["One|200000", "Two|210000", "Three|0"]);
        let last = keep_disc()[0];
        assert!(kept_size(&music.lib, last) < 0);
        write(["One|200000", "Two|210000", "Three|0"]);
        assert_eq!(now(&music.lib, last), plays(&[1, 2, 3]), "written again as it was");
        write(["One|200000", "Two|210000", "Another|0"]);
        assert_eq!(now(&music.lib, last), plays(&[1, 2]));

        fs::create_dir_all(music.at("Moved")).unwrap();
        fs::rename(&file, music.at("Moved").join(name)).unwrap();
        scan_root_with(&music.lib, &music.root(), None, &|_| {}, &Discs).unwrap();
        assert_eq!(now(&music.lib, last), EMPTY);
    }
}

/// The size kept for the last track of an item.
fn kept_size(lib: &Library, mixtape: i64) -> i64 { kept_item(lib, mixtape).target.members.last().unwrap().size }

/// The same numbers on every run.
struct Chance(u64);

impl Chance {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides.max(1) as u64) as usize
    }

    fn of<'a>(&mut self, from: &[&'a str]) -> &'a str { from[self.roll(from.len())] }
}

/// A file that was ever made, told by a length of its own.
#[derive(Clone)]
struct Made { who: u64, title: String, album: String, artist: String }

/// Music as somebody leaves it over the months, and what is where.
struct Months { music: Music, disk: BTreeMap<PathBuf, Made>, used: HashSet<PathBuf>, made: u64 }

impl Months {
    fn put(&mut self, path: PathBuf, file: Made) {
        flac(&path, [&file.title, &file.album, &file.artist], 60_000 + file.who * 37);
        self.used.insert(path.clone());
        self.disk.insert(path, file);
    }

    fn within(&self, place: &str) -> Vec<PathBuf> { self.disk.keys().filter(|path| path.starts_with(self.music.at(place))).cloned().collect() }

    /// Whether a file can be moved there. The scan fails when it follows one
    /// to the path of a track that is missing, which is not what is tested.
    fn free(&self, path: &Path) -> bool { self.disk.contains_key(path) || !self.used.contains(path) }

    /// Moves them all at once, each to its place.
    fn shift(&mut self, moves: Vec<(PathBuf, PathBuf)>) {
        if !moves.iter().all(|(_, to)| self.free(to)) { return; }
        let held: Vec<(PathBuf, PathBuf, Made)> = moves.into_iter().map(|(from, to)| {
            let file = self.disk.remove(&from).unwrap();
            let aside = self.music.home.path().join(file.who.to_string());
            fs::rename(from, &aside).unwrap();
            (aside, to, file)
        }).collect();
        for (aside, to, file) in held {
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::rename(aside, &to).unwrap();
            self.used.insert(to.clone());
            self.disk.insert(to, file);
        }
    }

    fn who(&self, paths: &[String]) -> Vec<u64> { paths.iter().map(|path| self.disk[Path::new(path)].who).collect() }
}

/// Months of ordinary use. Answers how many times an item played, and how
/// many it had nothing to play.
fn months_of_use(seed: u64, albums: &[&str], artists: &[&str]) -> (usize, usize) {
    const FOLDERS: [&str; 5] = ["Rips", "A", "Z/CD1", "Z/CD2", "M"];
    let mut chance = Chance(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut months = Months { music: Music::with("Zed", ["Zed", "Zed", "Zed"], &[1_000]), disk: BTreeMap::new(), used: HashSet::new(), made: 0 };
    let mixtape = store::create(&months.music.lib, "Mine", &[], 0).unwrap();
    let mut own = BTreeMap::<i64, Vec<u64>>::new();
    let (mut removed, mut played, mut dimmed) = (Vec::new(), 0, 0);
    for step in 0..22 {
        let (place, album, artist) = (chance.of(&FOLDERS), chance.of(albums), chance.of(artists));
        let run = |sql: &str| months.music.lib.connection().execute_batch(sql).unwrap();
        match chance.roll(9) {
            0 | 1 => for number in 1..=1 + chance.roll(4) {
                months.made += 1;
                let title = if album.is_empty() { String::new() } else { format!("{album} {number}") };
                let file = Made { who: months.made, title, album: album.into(), artist: artist.into() };
                months.put(numbered(&months.music.at(place), number), file);
            },
            2 => {
                let mut there = months.within(place);
                if chance.roll(2) == 0 { there.truncate(1); }
                for path in there {
                    let file = Made { album: album.into(), artist: artist.into(), ..months.disk[&path].clone() };
                    months.put(path, file);
                }
            }
            3 => if let Some(from) = months.disk.keys().nth(chance.roll(months.disk.len())).cloned() {
                let to = numbered(&months.music.at(place), 1 + chance.roll(6));
                months.shift(vec![(from, to.clone())]);
                if chance.roll(2) == 0 && months.disk.contains_key(&to) {
                    let file = Made { album: album.into(), artist: artist.into(), ..months.disk[&to].clone() };
                    months.put(to, file);
                }
            },
            4 => {
                let other = chance.of(&FOLDERS);
                if other != place {
                    let to = |from: PathBuf, place: &str| { let to = months.music.at(place).join(from.file_name().unwrap()); (from, to) };
                    let there = months.within(place).into_iter().map(|from| to(from, other));
                    let moves = there.chain(months.within(other).into_iter().map(|from| to(from, place))).collect();
                    months.shift(moves);
                }
            }
            5 => for path in months.within(place) { fs::remove_file(&path).unwrap(); months.disk.remove(&path); },
            6 => {
                if chance.roll(2) == 0 { run("DELETE FROM local_release_members;"); }
                else { run(&format!("INSERT OR REPLACE INTO local_release_members(track_id, group_key, title, artist, evidence)
                    SELECT id, 'box', 'Box', 'Ana', '{{}}' FROM tracks WHERE album_id % 3 = {};", chance.roll(3))); }
                months.music.lib.assemble_local_releases().unwrap();
            }
            7 => {
                let there = store::items(&months.music.lib, mixtape).unwrap();
                if removed.is_empty() && !there.is_empty() { removed = store::remove(&months.music.lib, mixtape, &[there[chance.roll(there.len())].id], 0).unwrap(); }
                else { store::restore(&months.music.lib, mixtape, &std::mem::take(&mut removed), 0).unwrap(); }
            }
            _ => {}
        }
        months.music.scan();
        let lib = &months.music.lib;
        if let (true, Some(path)) = (chance.roll(3) == 0, months.disk.keys().nth(chance.roll(months.disk.len()))) {
            let (track, album) = rows_at(lib, &path.display().to_string());
            let whole = chance.roll(3) > 0;
            let item = if whole { of_album(lib, album) } else { of_track(lib, track) }.unwrap().unwrap();
            let shown: Vec<String> = lib.album_tracks(album).unwrap().into_iter().filter(|shown| shown.playable && (whole || shown.id == track)).map(|shown| shown.external_id).collect();
            store::add(lib, mixtape, &[item], true, 0).unwrap();
            own.insert(store::items(lib, mixtape).unwrap().last().unwrap().id, months.who(&shown));
        }
        for item in store::items(lib, mixtape).unwrap() {
            let Found::Tracks(paths) = find(lib, &item.item).unwrap() else { dimmed += 1; continue };
            played += 1;
            let playing = months.who(&paths);
            let kept: Vec<u64> = own[&item.id].iter().copied().filter(|who| playing.contains(who)).collect();
            assert_eq!(playing, kept, "seed {seed}, step {step}: of {:?}, in the order kept", own[&item.id]);
        }
    }
    (played, dimmed)
}

#[test]
fn whatever_is_done_to_the_files_an_item_plays_only_its_own() {
    let (mut played, mut dimmed) = (0, 0);
    for seed in 1..=6 {
        for (albums, artists) in [(["Live", "live ", "Alpha", "Hits"], ["Ana", "ANA", "Bea", "Various Artists"]), (["Live", "Alpha", "", "Unknown Album"], ["Ana", "Bea", "", "Unknown Artist"])] {
            let run = months_of_use(seed, &albums, &artists);
            (played, dimmed) = (played + run.0, dimmed + run.1);
        }
    }
    println!("played {played} times, dimmed {dimmed}");
    assert!(played > 100 && dimmed > 20, "both happened often: {played} and {dimmed}");
}
