//! A scan of CUE sheets: the tracks they cut come in, and the audio they
//! cut does not come in beside them, whatever order or state things are in.
//!
//! The model is QBZ's `cue_changes_remove_obsolete_virtual_tracks_and_parse_failure_never_duplicates_audio`
//! (qbz-library `scan.rs`), with the rest of what must not show twice.

use chilpa_core::cue_tracks::path_of;
use chilpa_core::track_containers::TrackContainers;
use chilpa_library::scan::{scan_root_with, ScanReport};
use chilpa_library::Library;
use std::io::Write;
use std::path::{Path, PathBuf};

const RATE: u32 = 44_100;

fn write_wav(path: &Path, frames: u32) {
    let data = frames * 4;
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&RATE.to_le_bytes()).unwrap();
    f.write_all(&(RATE * 4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for i in 0..frames {
        f.write_all(&((i % 30_000) as i16).to_le_bytes()).unwrap();
        f.write_all(&0i16.to_le_bytes()).unwrap();
    }
}

/// Three seconds, cut at 0:00, 0:01 and 0:02.
const THREE: &str = "PERFORMER \"The Band\"\nTITLE \"The Album\"\nFILE \"image.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"One\"\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  TITLE \"Two\"\n  INDEX 01 00:01:00\n TRACK 03 AUDIO\n  TITLE \"Three\"\n  INDEX 01 00:02:00\n";

fn scan(lib: &Library, root: &Path) -> ScanReport {
    scan_root_with(lib, root, None, &|_| {}, &TrackContainers).unwrap()
}

/// Every track of the library that can be played: its path.
fn present(lib: &Library) -> Vec<String> {
    let mut stmt = lib.connection().prepare("SELECT external_id FROM tracks WHERE present = 1 ORDER BY external_id").unwrap();
    stmt.query_map([], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
}

fn albums(lib: &Library) -> Vec<chilpa_library::StoredAlbum> {
    lib.albums(100, 0).unwrap()
}

fn id_of(lib: &Library, path: &str) -> i64 {
    lib.connection().query_row("SELECT id FROM tracks WHERE external_id = ?1", [path], |r| r.get(0)).unwrap()
}

fn cue_paths(sheet: &Path, numbers: &[u16]) -> Vec<String> {
    let mut paths: Vec<String> = numbers.iter().map(|n| path_of(sheet, *n).display().to_string()).collect();
    paths.sort();
    paths
}

#[test]
fn a_sheet_gives_its_tracks_with_their_words_and_lengths_and_the_audio_is_not_listed() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("image.wav"), 3 * RATE);
    let sheet = dir.path().join("image.cue");
    std::fs::write(&sheet, THREE).unwrap();
    let lib = Library::in_memory().unwrap();
    let report = scan(&lib, dir.path());
    assert_eq!(report.read, 3);
    assert_eq!(present(&lib), cue_paths(&sheet, &[1, 2, 3]), "three virtual tracks and no whole file");
    let rows: Vec<(String, i64, i64)> = lib
        .connection()
        .prepare("SELECT title, duration_ms, track_number FROM tracks WHERE present = 1 ORDER BY track_number")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows, [("One".to_owned(), 1000, 1), ("Two".to_owned(), 1000, 2), ("Three".to_owned(), 1000, 3)]);
    let all = albums(&lib);
    assert_eq!((all.len(), all[0].title.as_str(), all[0].album_artist.as_str(), all[0].track_count), (1, "The Album", "The Band", 3));
    let again = scan(&lib, dir.path());
    assert_eq!((again.read, again.unchanged), (0, 3), "a rescan reads nothing");
    assert_eq!(present(&lib).len(), 3);
}

#[test]
fn the_audio_is_skipped_whichever_the_walk_reaches_first() {
    // The walk is in name order: the audio first, then the sheet; and the
    // other way round.
    for (audio, sheet) in [("a.wav", "z.cue"), ("z.wav", "a.cue")] {
        let dir = tempfile::tempdir().unwrap();
        write_wav(&dir.path().join(audio), 3 * RATE);
        let sheet_path = dir.path().join(sheet);
        std::fs::write(&sheet_path, THREE.replace("image.wav", audio)).unwrap();
        let lib = Library::in_memory().unwrap();
        scan(&lib, dir.path());
        assert_eq!(present(&lib), cue_paths(&sheet_path, &[1, 2, 3]), "{audio} before {sheet}");
        assert_eq!(albums(&lib).len(), 1);
    }
}

#[cfg(unix)]
#[test]
fn a_link_or_a_relative_name_does_not_dodge_the_skip() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    write_wav(&dir.path().join("image.wav"), 3 * RATE);
    std::os::unix::fs::symlink(dir.path().join("image.wav"), dir.path().join("alias.wav")).unwrap();
    // The sheet names the file through a folder and a `..`.
    let sheet = dir.path().join("image.cue");
    std::fs::write(&sheet, THREE.replace("\"image.wav\"", "\"sub/../image.wav\"")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), cue_paths(&sheet, &[1, 2, 3]), "neither the file nor its link is a track");
}

#[test]
fn a_sheet_that_does_not_read_this_time_keeps_hiding_its_audio_and_keeps_its_tracks() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("image.wav"), 3 * RATE);
    let sheet = dir.path().join("image.cue");
    std::fs::write(&sheet, THREE).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let before = present(&lib);

    // Garbage, then nothing at all, then larger than a sheet can be.
    for broken in [&b"this is not a cue sheet"[..], b"", &vec![b' '; 1_100_000]] {
        std::fs::write(&sheet, broken).unwrap();
        let report = scan(&lib, dir.path());
        assert_eq!(report.unreadable, 1, "it is said that the sheet could not be read");
        assert_eq!(present(&lib), before, "the whole file did not show up beside the tracks, and they did not go");
        assert_eq!(albums(&lib).len(), 1);
    }
    std::fs::write(&sheet, THREE).unwrap();
    assert_eq!(scan(&lib, dir.path()).unreadable, 0);
    assert_eq!(present(&lib), before);
}

#[test]
fn a_changed_sheet_drops_the_tracks_it_lost_and_the_others_keep_their_identity() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("image.wav"), 3 * RATE);
    let sheet = dir.path().join("image.cue");
    std::fs::write(&sheet, THREE).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let (one, three) = (id_of(&lib, &path_of(&sheet, 1).display().to_string()), id_of(&lib, &path_of(&sheet, 3).display().to_string()));

    // Track 2 is gone from the sheet; track 3 now starts earlier.
    std::fs::write(&sheet, THREE.replace(" TRACK 02 AUDIO\n  TITLE \"Two\"\n  INDEX 01 00:01:00\n", "").replace("00:02:00", "00:01:00")).unwrap();
    let report = scan(&lib, dir.path());
    assert_eq!(report.missing, 1);
    assert_eq!(present(&lib), cue_paths(&sheet, &[1, 3]));
    assert_eq!((id_of(&lib, &path_of(&sheet, 1).display().to_string()), id_of(&lib, &path_of(&sheet, 3).display().to_string())), (one, three));
    let ms: Vec<i64> = lib.connection().prepare("SELECT duration_ms FROM tracks WHERE present = 1 ORDER BY track_number").unwrap()
        .query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(ms, [1000, 2000], "track 1 ends where track 3 starts now");
    assert_eq!(albums(&lib).len(), 1);
}

#[test]
fn a_sheet_of_several_files_holds_nothing_and_clears_what_it_held() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("image.wav"), 2 * RATE);
    write_wav(&dir.path().join("two.wav"), RATE);
    let sheet = dir.path().join("image.cue");
    std::fs::write(&sheet, THREE.replace(" TRACK 03 AUDIO\n  TITLE \"Three\"\n  INDEX 01 00:02:00\n", "")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let mut with_two = cue_paths(&sheet, &[1, 2]);
    with_two.push(dir.path().join("two.wav").display().to_string());
    with_two.sort();
    assert_eq!(present(&lib), with_two, "two.wav is no part of this sheet's image and is a track as ever");

    // Now the sheet describes two files that are already split.
    std::fs::write(&sheet, "FILE \"image.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\nFILE \"two.wav\" WAVE\n TRACK 02 AUDIO\n  INDEX 01 00:00:00\n").unwrap();
    scan(&lib, dir.path());
    let mut files = vec![dir.path().join("image.wav").display().to_string(), dir.path().join("two.wav").display().to_string()];
    files.sort();
    assert_eq!(present(&lib), files, "the virtual tracks are gone and the split files index as usual");
}

#[test]
fn an_audio_file_already_in_the_library_leaves_when_a_sheet_claims_it_and_comes_back_with_it_gone() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("The Band").join("The Album");
    std::fs::create_dir_all(&dir).unwrap();
    let audio = dir.join("image.wav");
    write_wav(&audio, 3 * RATE);
    let lib = Library::in_memory().unwrap();
    // Before there was a sheet, or before there was this feature.
    scan(&lib, root.path());
    assert_eq!(present(&lib), [audio.display().to_string()]);
    assert_eq!(albums(&lib).len(), 1);
    let before = id_of(&lib, &audio.display().to_string());

    let sheet = dir.join("image.cue");
    std::fs::write(&sheet, THREE).unwrap();
    let report = scan(&lib, root.path());
    assert!(report.missing >= 1);
    assert_eq!(present(&lib), cue_paths(&sheet, &[1, 2, 3]), "the album does not show twice");
    assert_eq!(albums(&lib).len(), 1);

    std::fs::remove_file(&sheet).unwrap();
    scan(&lib, root.path());
    assert_eq!(present(&lib), [audio.display().to_string()], "the file is a track again");
    assert_eq!(id_of(&lib, &audio.display().to_string()), before, "the same one");
    assert_eq!(albums(&lib).len(), 1);
}

#[test]
fn two_sheets_for_one_audio_file_use_exactly_one() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("album.wav"), 3 * RATE);
    let plain = dir.path().join("album.cue");
    let utf8 = dir.path().join("album (UTF-8).cue");
    std::fs::write(&plain, THREE.replace("image.wav", "album.wav")).unwrap();
    std::fs::write(&utf8, THREE.replace("image.wav", "album.wav").replace("The Album", "The Album (utf8)")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), cue_paths(&plain, &[1, 2, 3]), "the shorter name wins, on every scan");
    assert_eq!(albums(&lib).len(), 1);
    scan(&lib, dir.path());
    assert_eq!(present(&lib), cue_paths(&plain, &[1, 2, 3]));

    // The one that is not used goes: nothing changes.
    std::fs::remove_file(&utf8).unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), cue_paths(&plain, &[1, 2, 3]));
    assert_eq!(albums(&lib).len(), 1);

    // The one that is used goes: the other takes over, and the album stays.
    std::fs::write(&utf8, THREE.replace("image.wav", "album.wav")).unwrap();
    std::fs::remove_file(&plain).unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), cue_paths(&utf8, &[1, 2, 3]));
    assert_eq!(albums(&lib).len(), 1);
}

#[test]
fn the_tracks_of_one_sheet_are_one_album_even_when_each_has_its_own_performer() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("image.wav"), 3 * RATE);
    let sheet = dir.path().join("image.cue");
    let compilation = "PERFORMER \"Various Artists\"\nTITLE \"Now That's Music\"\nFILE \"image.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"A\"\n  PERFORMER \"Alice\"\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  TITLE \"B\"\n  PERFORMER \"Bob\"\n  INDEX 01 00:01:00\n TRACK 03 AUDIO\n  TITLE \"C\"\n  PERFORMER \"Carol\"\n  INDEX 01 00:02:00\n";
    std::fs::write(&sheet, compilation).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let all = albums(&lib);
    assert_eq!((all.len(), all[0].title.as_str(), all[0].album_artist.as_str(), all[0].track_count), (1, "Now That's Music", "Various Artists", 3));

    // No header performer at all: still one album, credited to many.
    std::fs::write(&sheet, compilation.replace("PERFORMER \"Various Artists\"\n", "")).unwrap();
    scan(&lib, dir.path());
    let all = albums(&lib);
    assert_eq!((all.len(), all[0].track_count), (1, 3));
    assert_eq!(all[0].album_artist, "Various Artists");

    // A header performer over tracks that differ from it: the header is the album artist.
    std::fs::write(&sheet, compilation.replace("\"Various Artists\"", "\"The Label\"")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let all = albums(&lib);
    assert_eq!((all.len(), all[0].album_artist.as_str(), all[0].track_count), (1, "The Label", 3));
}

#[test]
fn a_sheet_over_one_bit_audio_or_with_no_audio_holds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("image.dsf"), b"not really dsd").unwrap();
    std::fs::write(dir.path().join("image.cue"), THREE.replace("image.wav", "image.dsf")).unwrap();
    std::fs::write(dir.path().join("lost.cue"), THREE.replace("image.wav", "nowhere.wav")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    assert!(present(&lib).iter().all(|path| !path.starts_with("cue:")), "{:?}", present(&lib));
}

#[test]
fn the_audio_of_a_sheet_is_found_whatever_the_case_or_the_slashes() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("Image.WAV"), 3 * RATE);
    let sheet: PathBuf = dir.path().join("image.cue");
    std::fs::write(&sheet, THREE.replace("image.wav", "C:\\rips\\image.wav")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), cue_paths(&sheet, &[1, 2, 3]));
}

/// Scans and stops once `stop_after` files are done; true when it stopped.
fn scan_stopping(lib: &Library, root: &Path, stop_after: usize) -> bool {
    use chilpa_library::scan::{scan_controlled, ScanControl};
    let control = ScanControl::default();
    let report = scan_controlled(lib, root, None, &|done| if done >= stop_after { control.stop() }, &TrackContainers, &control, &|| {}).unwrap();
    report.interrupted
}

/// Nothing lists the album twice: the whole file and its cut tracks are
/// never both playable, and both albums never exist at once.
fn assert_one_of_each(lib: &Library, audio: &Path, when: &str) {
    assert_at_most_one(lib, audio, when);
    let now = present(lib);
    assert!(now.iter().any(|path| path == &audio.display().to_string()) || now.iter().any(|path| path.starts_with("cue:")), "{when}: neither is listed: {now:?}");
}

/// The same, where the audio's own row may not be there yet: a sheet that
/// went away takes its tracks at once, and the audio is listed when the walk
/// reaches it.
fn assert_at_most_one(lib: &Library, audio: &Path, when: &str) {
    let now = present(lib);
    let whole = now.iter().any(|path| path == &audio.display().to_string());
    let cut = now.iter().any(|path| path.starts_with("cue:"));
    assert!(!(whole && cut), "{when}: the file and its tracks are both listed: {now:?}");
    assert!(albums(lib).len() <= 2, "{when}");
}

fn fillers(dir: &Path, count: usize) {
    for n in 0..count {
        write_wav(&dir.join(format!("filler {n:03}.wav")), 100);
    }
}

#[test]
fn a_stopped_scan_never_lists_the_album_twice_after_a_sheet_arrives() {
    for stop_after in 0..45 {
        let dir = tempfile::tempdir().unwrap();
        fillers(dir.path(), 40);
        let audio = dir.path().join("image.wav");
        write_wav(&audio, 3 * RATE);
        let lib = Library::in_memory().unwrap();
        scan(&lib, dir.path());
        // The library had the file as an album; now a sheet cuts it.
        std::fs::write(dir.path().join("image.cue"), THREE).unwrap();
        scan_stopping(&lib, dir.path(), stop_after);
        assert_one_of_each(&lib, &audio, &format!("stopped after {stop_after}"));
        scan(&lib, dir.path());
        assert_one_of_each(&lib, &audio, "finished");
    }
}

#[test]
fn a_stopped_scan_never_lists_the_album_twice_after_a_sheet_is_deleted() {
    for stop_after in 0..45 {
        let dir = tempfile::tempdir().unwrap();
        fillers(dir.path(), 40);
        let audio = dir.path().join("image.wav");
        write_wav(&audio, 3 * RATE);
        let sheet = dir.path().join("image.cue");
        std::fs::write(&sheet, THREE).unwrap();
        let lib = Library::in_memory().unwrap();
        scan(&lib, dir.path());
        assert_one_of_each(&lib, &audio, "first scan");
        std::fs::remove_file(&sheet).unwrap();
        scan_stopping(&lib, dir.path(), stop_after);
        assert_at_most_one(&lib, &audio, &format!("stopped after {stop_after}"));
        scan(&lib, dir.path());
        assert_one_of_each(&lib, &audio, "finished");
        assert!(present(&lib).iter().all(|path| !path.starts_with("cue:")));
    }
}

#[test]
fn audio_whose_tags_cannot_be_read_still_gives_its_tracks() {
    // The data chunk claims more than the file holds: the tag reader refuses
    // it, the decoder plays what is there. The sheet's tracks must not
    // vanish with the audio hidden behind them.
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("image.wav");
    write_wav(&audio, 3 * RATE);
    let mut bytes = std::fs::read(&audio).unwrap();
    bytes.truncate(bytes.len() - 20_000);
    std::fs::write(&audio, bytes).unwrap();
    let sheet = dir.path().join("image.cue");
    std::fs::write(&sheet, THREE).unwrap();
    if chilpa_tags::read(&audio).is_ok() {
        eprintln!("the tag reader takes this file; the case is not reachable with it");
        return;
    }
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), cue_paths(&sheet, &[1, 2, 3]), "the tracks stand, and the audio is not listed beside them");
}

#[test]
fn forgetting_a_root_forgets_what_its_sheets_held_and_only_that() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("my_music");
    std::fs::create_dir(&root).unwrap();
    write_wav(&root.join("image.wav"), 3 * RATE);
    std::fs::write(root.join("image.cue"), THREE).unwrap();
    // A sheet that cuts nothing keeps no scanned rows, but it has claims.
    let lib = Library::in_memory().unwrap();
    scan(&lib, &root);
    let others = [format!("{}/myXmusic/a.cue", dir.path().display()), format!("{}/MY_MUSIC/a.cue", dir.path().display()), format!("{}/my_music2/a.cue", dir.path().display())];
    for other in &others {
        lib.connection().execute("INSERT INTO container_claims (container, file) VALUES (?1, '/x')", [other]).unwrap();
    }
    lib.connection().execute("INSERT INTO container_claims (container, file) VALUES (?1, '/y')", [root.join("lost.cue").display().to_string()]).unwrap();
    let count = |lib: &Library| lib.connection().query_row("SELECT COUNT(*) FROM container_claims", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count(&lib), 2 + others.len() as i64, "the sheet's claim, the lost sheet's and the three others");
    let id = lib.roots().unwrap()[0].id;
    lib.forget_root(id).unwrap();
    assert_eq!(count(&lib), others.len() as i64, "the two of this root went; folders that only look like it stayed");
}

#[cfg(unix)]
#[test]
fn a_folder_the_walk_cannot_enter_keeps_the_claims_of_its_sheets() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("album");
    std::fs::create_dir(&sub).unwrap();
    write_wav(&sub.join("image.wav"), 3 * RATE);
    std::fs::write(sub.join("image.cue"), THREE).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let claims = |lib: &Library| lib.connection().query_row("SELECT COUNT(*) FROM container_claims", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(claims(&lib), 1);
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o000)).unwrap();
    let blocked = std::fs::read_dir(&sub).is_err();
    scan(&lib, dir.path());
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o755)).unwrap();
    if blocked {
        assert_eq!(claims(&lib), 1, "the sheet was not seen this time, it was not removed");
    }
}

// ---------------------------------------------------------------------
// One invariant: for an audio file, at every committed point, at most one
// thing is listed -- its own track, or the tracks of exactly one sheet.
// Checked at every stop point of a scan, through plain, symlinked-root,
// symlinked-file and symlinked-folder paths.
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum Layout {
    Plain,
    LinkedRoot,
    LinkedFile,
    LinkedFolder,
}

struct World {
    _dir: tempfile::TempDir,
    /// What is scanned.
    root: PathBuf,
    /// Where the audio and its sheets are, as the walk names it.
    folder: PathBuf,
}

const SHEET_FOR_M: &str = "PERFORMER \"The Band\"\nTITLE \"The Album\"\nFILE \"m.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"One\"\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  TITLE \"Two\"\n  INDEX 01 00:01:00\n TRACK 03 AUDIO\n  TITLE \"Three\"\n  INDEX 01 00:02:00\n";

fn world(layout: Layout, subfolder: Option<&str>) -> World {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().to_path_buf();
    let (root, mut folder) = match layout {
        Layout::Plain => {
            std::fs::create_dir(base.join("root")).unwrap();
            (base.join("root"), base.join("root"))
        }
        Layout::LinkedRoot => {
            std::fs::create_dir(base.join("real")).unwrap();
            std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
            (base.join("link"), base.join("link"))
        }
        Layout::LinkedFile => {
            std::fs::create_dir(base.join("root")).unwrap();
            (base.join("root"), base.join("root"))
        }
        Layout::LinkedFolder => {
            std::fs::create_dir(base.join("root")).unwrap();
            std::fs::create_dir(base.join("store")).unwrap();
            std::os::unix::fs::symlink(base.join("store"), base.join("root").join("disc")).unwrap();
            (base.join("root"), base.join("root").join("disc"))
        }
    };
    if let Some(sub) = subfolder {
        if !matches!(layout, Layout::LinkedFolder) {
            folder = folder.join(sub);
            std::fs::create_dir(&folder).unwrap();
        }
    }
    if matches!(layout, Layout::LinkedFile) {
        std::fs::create_dir(base.join("store")).unwrap();
        write_wav(&base.join("store").join("m.wav"), 3 * RATE);
        std::os::unix::fs::symlink(base.join("store").join("m.wav"), folder.join("m.wav")).unwrap();
    } else {
        write_wav(&folder.join("m.wav"), 3 * RATE);
    }
    for n in 0..4 {
        write_wav(&root.join(format!("f{n}.wav")), 100);
    }
    World { _dir: dir, root, folder }
}

/// The paths and titles of what can be played.
fn listed(lib: &Library) -> Vec<(String, String)> {
    let mut stmt = lib.connection().prepare("SELECT external_id, title FROM tracks WHERE present = 1 ORDER BY external_id").unwrap();
    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).unwrap().map(Result::unwrap).collect()
}

/// For each audio file, the whole file and the tracks cut from it (told by
/// their titles) are never both listed, and two sheets never list the tracks
/// of the same audio.
fn invariant(lib: &Library, when: &str) {
    let now = listed(lib);
    for (file, titles) in [("m.wav", ["One", "Two", "Three"]), ("n.wav", ["Alpha", "Beta", "Gamma"])] {
        let whole = now.iter().any(|(path, _)| !path.starts_with("cue:") && path.ends_with(&format!("/{file}")));
        let cut: std::collections::BTreeSet<&str> = now
            .iter()
            .filter(|(path, title)| path.starts_with("cue:") && titles.contains(&title.as_str()))
            .filter_map(|(path, _)| path.rsplit_once('#').map(|(sheet, _)| sheet))
            .collect();
        assert!(!(whole && !cut.is_empty()), "{when}: {file} and tracks cut from it are both listed: {now:?}");
        assert!(cut.len() <= 1, "{when}: tracks of two sheets cut {file}: {now:?}");
    }
}

fn settled(lib: &Library, when: &str) {
    invariant(lib, when);
    let now = present(lib);
    assert!(now.iter().any(|path| path.ends_with("m.wav") || path.starts_with("cue:")), "{when}: nothing of the audio is listed once the scan finished");
}

/// Checks the invariant after every transaction the scan commits.
struct Probe<'a> {
    lib: &'a Library,
    name: String,
}

impl chilpa_library::scan::ScanWatch for Probe<'_> {
    fn transaction(&self) {
        invariant(self.lib, &format!("{} (at a commit)", self.name));
    }
}

/// The readers of the library, stopping the scan at the `stop_at`-th time it
/// asks one of them anything: a stop between any two steps of the scan, not
/// only at the reports it makes every 25 files.
struct Tripwire<'a> {
    calls: std::cell::Cell<usize>,
    stop_at: usize,
    control: &'a chilpa_library::scan::ScanControl,
}

impl Tripwire<'_> {
    fn step(&self) {
        let n = self.calls.get() + 1;
        self.calls.set(n);
        if n == self.stop_at {
            self.control.stop();
        }
    }
}

impl chilpa_library::scan::Containers for Tripwire<'_> {
    fn may_hold(&self, path: &Path) -> bool {
        self.step();
        TrackContainers.may_hold(path)
    }
    fn tracks(&self, path: &Path) -> Option<Vec<chilpa_library::scan::ContainedTrack>> {
        TrackContainers.tracks(path)
    }
    fn contents(&self, path: &Path) -> chilpa_library::scan::Contents {
        self.step();
        TrackContainers.contents(path)
    }
    fn evidence_stamp(&self, path: &Path) -> u64 {
        self.step();
        TrackContainers.evidence_stamp(path)
    }
    fn claims(&self, path: &Path) -> Option<Vec<PathBuf>> {
        self.step();
        TrackContainers.claims(path)
    }
    fn cover_from(&self, path: &Path) -> Option<PathBuf> {
        TrackContainers.cover_from(path)
    }
}

/// A scan watched at every commit and stopped at the `stop_at`-th step;
/// true when it was stopped.
fn scan_probed(lib: &Library, root: &Path, stop_at: usize, name: &str) -> bool {
    use chilpa_library::scan::{scan_watched, ScanControl};
    let control = ScanControl::default();
    let probe = Probe { lib, name: name.to_owned() };
    let readers = Tripwire { calls: std::cell::Cell::new(0), stop_at, control: &control };
    scan_watched(lib, root, None, &readers, &control, &probe).unwrap().interrupted
}

/// Runs `change` on a world scanned after `initial`, then a scan stopped
/// after each of its commits in turn, with the invariant checked at every
/// one, then a full scan.
fn through_every_stop(subfolder: Option<&str>, initial: impl Fn(&World), change: impl Fn(&World), name: &str) {
    for layout in [Layout::Plain, Layout::LinkedRoot, Layout::LinkedFile, Layout::LinkedFolder] {
        let mut stop = 1;
        loop {
            let w = world(layout, subfolder);
            initial(&w);
            let lib = Library::in_memory().unwrap();
            scan_probed(&lib, &w.root, usize::MAX, &format!("{name} {layout:?}: first scan"));
            change(&w);
            let label = format!("{name} {layout:?}: stopped at step {stop}");
            let stopped = scan_probed(&lib, &w.root, stop, &label);
            invariant(&lib, &label);
            // A second scan, with every commit checked.
            scan_probed(&lib, &w.root, usize::MAX, &format!("{name} {layout:?}: after stop {stop}"));
            settled(&lib, &format!("{name} {layout:?}: finished after stop {stop}"));
            if !stopped {
                break;
            }
            stop += 1;
        }
    }
}

fn put(w: &World, name: &str) {
    std::fs::write(w.folder.join(name), SHEET_FOR_M).unwrap();
}

#[test]
fn a_sheet_arriving_before_or_after_its_audio_never_lists_both() {
    // "a.cue" sorts before m.wav, "z.cue" after it.
    through_every_stop(None, |_| {}, |w| put(w, "a.cue"), "sheet before audio");
    through_every_stop(None, |_| {}, |w| put(w, "z.cue"), "sheet after audio");
}

#[test]
fn a_sheet_going_away_before_or_after_its_audio_never_lists_both() {
    through_every_stop(None, |w| put(w, "a.cue"), |w| std::fs::remove_file(w.folder.join("a.cue")).unwrap(), "sheet before audio");
    through_every_stop(None, |w| put(w, "z.cue"), |w| std::fs::remove_file(w.folder.join("z.cue")).unwrap(), "sheet after audio");
}

#[test]
fn a_renamed_sheet_never_lists_two_sets_of_tracks() {
    let rename = |from: &'static str, to: &'static str| move |w: &World| std::fs::rename(w.folder.join(from), w.folder.join(to)).unwrap();
    through_every_stop(None, |w| put(w, "b.cue"), rename("b.cue", "a.cue"), "renamed to sort before");
    through_every_stop(None, |w| put(w, "b.cue"), rename("b.cue", "z.cue"), "renamed to sort after");
    through_every_stop(None, |w| put(w, "a.cue"), rename("a.cue", "b.cue"), "renamed within the same side");
}

#[test]
fn a_moved_folder_never_lists_two_sets_of_tracks() {
    through_every_stop(
        Some("one"),
        |w| put(w, "album.cue"),
        |w| {
            let to = w.folder.parent().unwrap().join("two");
            std::fs::rename(&w.folder, to).unwrap();
        },
        "moved folder",
    );
}

#[test]
fn a_new_shorter_named_sheet_takes_over_without_listing_both() {
    through_every_stop(None, |w| put(w, "bbbb.cue"), |w| put(w, "a.cue"), "shorter sheet sorting first");
    through_every_stop(None, |w| put(w, "bbbb.cue"), |w| put(w, "c.cue"), "shorter sheet sorting after");
}

const SHEET_FOR_N: &str = "PERFORMER \"The Band\"\nTITLE \"Other Album\"\nFILE \"n.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"Alpha\"\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  TITLE \"Beta\"\n  INDEX 01 00:01:00\n TRACK 03 AUDIO\n  TITLE \"Gamma\"\n  INDEX 01 00:02:00\n";

#[test]
fn an_edited_sheet_that_cuts_another_file_hands_the_first_back() {
    through_every_stop(
        None,
        |w| {
            write_wav(&w.folder.join("n.wav"), 3 * RATE);
            put(w, "a.cue");
        },
        |w| std::fs::write(w.folder.join("a.cue"), SHEET_FOR_N).unwrap(),
        "edited to another file",
    );
}

#[test]
fn an_edited_sheet_that_stops_cutting_anything_gives_the_audio_back() {
    let none = "PERFORMER \"The Band\"\nFILE \"m.wav\" WAVE\n";
    let past_the_end = SHEET_FOR_M.replace("00:00:00", "50:00:00").replace("00:01:00", "51:00:00").replace("00:02:00", "52:00:00");
    for text in [none.to_owned(), past_the_end] {
        through_every_stop(None, |w| put(w, "a.cue"), |w| std::fs::write(w.folder.join("a.cue"), &text).unwrap(), "edited to cut nothing");
    }
}

#[test]
fn a_sheet_that_cuts_nothing_is_not_a_claim_and_a_longer_valid_one_is_used() {
    let none = "PERFORMER \"The Band\"\nFILE \"m.wav\" WAVE\n";
    for layout in [Layout::Plain, Layout::LinkedRoot, Layout::LinkedFile, Layout::LinkedFolder] {
        let w = world(layout, None);
        std::fs::write(w.folder.join("a.cue"), none).unwrap();
        let lib = Library::in_memory().unwrap();
        scan_probed(&lib, &w.root, usize::MAX, "empty sheet alone");
        let now = present(&lib);
        assert!(now.iter().any(|path| path.ends_with("/m.wav")), "{layout:?}: the audio vanished behind a sheet that cuts nothing: {now:?}");
        std::fs::write(w.folder.join("album.cue"), SHEET_FOR_M).unwrap();
        scan_probed(&lib, &w.root, usize::MAX, "empty sheet and a longer valid one");
        let now = present(&lib);
        assert_eq!(now.iter().filter(|path| path.starts_with("cue:") && path.contains("album.cue")).count(), 3, "{layout:?}: the valid sheet is used: {now:?}");
        assert!(!now.iter().any(|path| path.ends_with("/m.wav")), "{layout:?}: {now:?}");
    }
}

#[test]
fn a_file_name_in_another_case_is_found_under_the_name_the_folder_has() {
    through_every_stop(None, |_| {}, |w| std::fs::write(w.folder.join("a.cue"), SHEET_FOR_M.replace("m.wav", "M.WAV")).unwrap(), "name in another case");
}

const SHEET_FOR_N_TWO: &str = "PERFORMER \"The Band\"\nTITLE \"Other Album\"\nFILE \"n.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"Alpha\"\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  TITLE \"Beta\"\n  INDEX 01 00:01:00\n";

#[test]
fn a_sheet_edited_to_cut_another_file_with_fewer_tracks_leaves_no_old_track() {
    // The sheet had three tracks of m.wav and now has two of n.wav: its third
    // row must not stay listed beside the audio it was cut from.
    through_every_stop(
        None,
        |w| {
            write_wav(&w.folder.join("n.wav"), 3 * RATE);
            put(w, "a.cue");
        },
        |w| std::fs::write(w.folder.join("a.cue"), SHEET_FOR_N_TWO).unwrap(),
        "edited to another file with fewer tracks",
    );
}

#[test]
fn an_unreadable_sheet_with_nothing_listed_does_not_keep_the_file_from_the_one_that_holds_it() {
    // album.cue holds m.wav. A shorter-named sheet held it once, cannot be
    // read now and has no tracks listed: it must not keep the claim and set
    // album.cue aside, which would list m.wav by nothing.
    for layout in [Layout::Plain, Layout::LinkedRoot, Layout::LinkedFolder] {
        let w = world(layout, None);
        std::fs::write(w.folder.join("album.cue"), SHEET_FOR_M).unwrap();
        let lib = Library::in_memory().unwrap();
        scan_probed(&lib, &w.root, usize::MAX, "first");
        let held = std::fs::canonicalize(w.folder.join("m.wav")).unwrap().display().to_string();
        let ghost = w.folder.join("a.cue").display().to_string();
        lib.connection().execute("INSERT INTO container_claims (container, file) VALUES (?1, ?2)", rusqlite::params![ghost, held]).unwrap();
        std::fs::write(w.folder.join("a.cue"), b"this is not a cue sheet").unwrap();
        scan_probed(&lib, &w.root, usize::MAX, "with an unreadable one");
        let now = present(&lib);
        assert_eq!(now.iter().filter(|p| p.starts_with("cue:") && p.contains("album.cue")).count(), 3, "{layout:?}: {now:?}");
        assert!(!now.iter().any(|p| p.ends_with("/m.wav")), "{layout:?}: {now:?}");
    }
}

#[test]
fn a_decomposed_file_name_is_found_when_the_directory_ignores_unicode_form() {
    // On HFS+ and APFS an NFC spelling opens an NFD file. Where this file
    // system does not do that there is nothing to test.
    let decomposed = "Cafe\u{301}.wav";
    let composed = "Caf\u{e9}.wav";
    let w = world(Layout::Plain, None);
    write_wav(&w.folder.join(decomposed), 3 * RATE);
    if !w.folder.join(composed).exists() {
        return;
    }
    std::fs::write(w.folder.join("a.cue"), SHEET_FOR_M.replace("m.wav", composed)).unwrap();
    let lib = Library::in_memory().unwrap();
    scan_probed(&lib, &w.root, usize::MAX, "decomposed");
    let now = present(&lib);
    assert_eq!(now.iter().filter(|p| p.starts_with("cue:")).count(), 3, "{now:?}");
    assert!(!now.iter().any(|p| p.contains("Cafe")), "the audio is not listed beside its tracks: {now:?}");
}

#[test]
fn a_scan_of_sheets_says_how_far_it_is() {
    use chilpa_library::scan::{scan_watched, ScanControl, ScanWatch};
    struct Said(std::cell::RefCell<Vec<usize>>);
    impl ScanWatch for Said {
        fn advanced(&self, done: usize) {
            self.0.borrow_mut().push(done);
        }
    }
    let w = world(Layout::Plain, None);
    for n in 0..60 {
        std::fs::write(w.folder.join(format!("s{n:02}.cue")), format!("FILE \"none{n}.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\n")).unwrap();
    }
    let lib = Library::in_memory().unwrap();
    let said = Said(Default::default());
    scan_watched(&lib, &w.root, None, &TrackContainers, &ScanControl::default(), &said).unwrap();
    let said = said.0.into_inner();
    assert!(said.windows(2).all(|pair| pair[0] <= pair[1]), "progress never goes back: {said:?}");
    assert!(said.iter().any(|done| *done >= 50), "the sheets are counted as they are handled: {said:?}");
}

fn codecs(lib: &Library) -> Vec<Option<String>> {
    lib.connection().prepare("SELECT codec FROM tracks WHERE present = 1 ORDER BY external_id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn the_tracks_cut_from_a_file_carry_its_codec_and_an_old_library_gets_it_on_rescan() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("image.wav"), 3 * RATE);
    std::fs::write(dir.path().join("image.cue"), THREE).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    assert_eq!(codecs(&lib), vec![Some("wav".to_owned()); 3]);
    // A library scanned before the codec was kept: no codec, and rows from a
    // reading that did not know it.
    lib.connection().execute("UPDATE tracks SET codec = NULL", []).unwrap();
    lib.connection().execute("UPDATE scanned_files SET size = size + 1 WHERE container IS NOT NULL", []).unwrap();
    scan(&lib, dir.path());
    assert_eq!(codecs(&lib), vec![Some("wav".to_owned()); 3], "the next scan fills it in");
}

// ---------------------------------------------------------------------
// A sheet cuts the file its FILE line names and no other, as QBZ does: a
// named file that is missing cuts nothing, whatever lies beside it.

/// One second of silence, as the decoder's own tests have it.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../chilpa-decode/tests/fixtures/offline").join(name)
}

/// Two halves of one second.
const HALVES: &str = "PERFORMER \"The Band\"\nTITLE \"The Album\"\nFILE \"image.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"One\"\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  TITLE \"Two\"\n  INDEX 01 00:00:37\n";

/// Every file a sheet holds, as the library keeps it.
fn held_files(lib: &Library) -> Vec<String> {
    let mut stmt = lib.connection().prepare("SELECT file FROM container_claims ORDER BY file").unwrap();
    stmt.query_map([], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
}

fn ids_of(lib: &Library, paths: &[String]) -> Vec<i64> {
    paths.iter().map(|path| id_of(lib, path)).collect()
}

fn sorted(mut paths: Vec<String>) -> Vec<String> {
    paths.sort();
    paths
}

#[test]
fn a_sheet_of_files_converted_one_by_one_lists_each_file_and_cuts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut text = String::from("PERFORMER \"The Band\"\nTITLE \"The Album\"\n");
    let mut files = Vec::new();
    for (number, name) in ["01. One", "02. Two", "03. Three"].iter().enumerate() {
        let flac = dir.path().join(format!("{name}.flac"));
        std::fs::copy(fixture("silence.flac"), &flac).unwrap();
        files.push(flac.display().to_string());
        text.push_str(&format!("FILE \"{name}.wav\" WAVE\n TRACK {:02} AUDIO\n  TITLE \"{name}\"\n  INDEX 01 00:00:00\n", number + 1));
    }
    std::fs::write(dir.path().join("The Album.cue"), text).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), sorted(files), "each file is a track of its own");
    assert!(held_files(&lib).is_empty(), "the sheet holds nothing");
}

#[test]
fn a_sheet_naming_a_missing_wav_does_not_cut_the_flac_of_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let flac = dir.path().join("image.flac");
    std::fs::copy(fixture("silence.flac"), &flac).unwrap();
    let sheet = dir.path().join("image.cue");
    std::fs::write(&sheet, HALVES).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), vec![flac.display().to_string()], "the FLAC is listed whole");
    assert!(held_files(&lib).is_empty(), "the sheet holds nothing");
    assert!(chilpa_core::cue_tracks::open_decoder(&path_of(&sheet, 1)).is_err(), "the sheet has no track to play");
}

#[test]
fn a_leftover_sheet_in_a_subfolder_does_not_take_the_file_a_sheet_above_names() {
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("Album");
    let flac_dir = album.join("flac");
    std::fs::create_dir_all(&flac_dir).unwrap();
    std::fs::copy(fixture("silence.flac"), flac_dir.join("image.flac")).unwrap();
    let named = album.join("Artist - Album.cue");
    std::fs::write(&named, HALVES.replace("image.wav", "flac/image.flac")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let tracks = cue_paths(&named, &[1, 2]);
    assert_eq!(present(&lib), tracks);
    let before = ids_of(&lib, &tracks);
    std::fs::write(flac_dir.join("image.cue"), HALVES).unwrap();
    scan(&lib, dir.path());
    assert_eq!(present(&lib), tracks, "the sheet above keeps the file it names");
    assert_eq!(ids_of(&lib, &tracks), before, "and its tracks keep their ids");
    let fresh = Library::in_memory().unwrap();
    scan(&fresh, dir.path());
    assert_eq!(present(&fresh), tracks, "found together, the same");
}

#[test]
fn files_arriving_beside_a_named_file_do_not_change_what_its_tracks_play() {
    let dir = tempfile::tempdir().unwrap();
    let flac = dir.path().join("x.flac");
    std::fs::copy(fixture("silence.flac"), &flac).unwrap();
    let sheet = dir.path().join("x.cue");
    std::fs::write(&sheet, HALVES.replace("image.wav", "x.flac")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let tracks = cue_paths(&sheet, &[1, 2]);
    assert_eq!(present(&lib), tracks);
    let before = ids_of(&lib, &tracks);
    let ogg = dir.path().join("x.ogg");
    let aiff = dir.path().join("x.aiff");
    std::fs::copy(fixture("silence.ogg"), &ogg).unwrap();
    std::fs::copy(fixture("silence.aiff"), &aiff).unwrap();
    // An AppleDouble file a Mac leaves on a share, and a sheet naming the
    // WAV the FLAC was converted from.
    std::fs::write(dir.path().join("._x.cue"), [0u8, 5, 22, 7, 0, 2, 0, 0]).unwrap();
    std::fs::write(dir.path().join("y.cue"), HALVES.replace("image.wav", "x.wav")).unwrap();
    let plays = |when: &str| {
        for number in [1, 2] {
            let track = path_of(&sheet, number);
            assert!(chilpa_core::cue_tracks::open_decoder(&track).is_ok(), "track {number} plays {when}");
            let played = chilpa_core::cue_tracks::range_of(&track).map(|range| range.0);
            assert_eq!(played.as_ref(), Some(&flac), "track {number} plays the file it names {when}");
        }
    };
    plays("before the next scan");
    scan(&lib, dir.path());
    plays("after it");
    let mut listed = tracks.clone();
    listed.extend([aiff.display().to_string(), ogg.display().to_string()]);
    assert_eq!(present(&lib), sorted(listed), "the new audio files are tracks of their own");
    assert_eq!(ids_of(&lib, &tracks), before, "the sheet's tracks keep their ids");
}

#[cfg(unix)]
#[test]
fn a_named_subfolder_that_cannot_be_listed_leaves_the_file_of_its_name_beside_the_sheet() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    std::fs::copy(fixture("silence.flac"), sub.join("x.flac")).unwrap();
    let beside = dir.path().join("x.flac");
    std::fs::copy(fixture("silence.flac"), &beside).unwrap();
    let sheet = dir.path().join("x.cue");
    std::fs::write(&sheet, HALVES.replace("image.wav", "sub/x.flac")).unwrap();
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o000)).unwrap();
    let blocked = std::fs::read_dir(&sub).is_err();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let listed = present(&lib);
    let played = chilpa_core::cue_tracks::range_of(&path_of(&sheet, 1)).map(|range| range.0);
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(blocked, "the folder must not be listable: run as a user its permissions bind");
    assert_eq!(listed, cue_paths(&sheet, &[1, 2]), "the sheet cuts the file of its name beside it");
    assert_eq!(played, Some(beside), "and that file plays");
}

#[test]
fn a_named_file_gone_after_the_scan_plays_no_other_file() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("x.wav");
    write_wav(&wav, RATE);
    let flac = dir.path().join("x.flac");
    std::fs::copy(fixture("silence.flac"), &flac).unwrap();
    let sheet = dir.path().join("x.cue");
    std::fs::write(&sheet, HALVES.replace("image.wav", "x.wav")).unwrap();
    let lib = Library::in_memory().unwrap();
    scan(&lib, dir.path());
    let mut listed = cue_paths(&sheet, &[1, 2]);
    listed.push(flac.display().to_string());
    assert_eq!(present(&lib), sorted(listed), "the sheet cuts the WAV and the FLAC is a track of its own");
    std::fs::remove_file(&wav).unwrap();
    for number in [1, 2] {
        let track = path_of(&sheet, number);
        assert!(chilpa_core::cue_tracks::open_decoder(&track).is_err(), "track {number} plays nothing");
        assert_eq!(chilpa_core::cue_tracks::range_of(&track), None, "track {number} is cut from no file");
        assert_eq!(chilpa_core::cue_tracks::audio_codec(&track), None, "track {number} names no codec");
    }
}

#[test]
fn what_plays_is_the_file_the_scan_holds_in_every_layout_a_sheet_names() {
    // On disk, and as the FILE line names it.
    let layouts = [
        ("image.flac", "image.flac"),
        ("Image.FLAC", "image.flac"),
        ("image.flac", "C:\\rips\\image.flac"),
        ("flac/image.flac", "flac/image.flac"),
    ];
    for (on_disk, named) in layouts {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join(on_disk);
        std::fs::create_dir_all(audio.parent().unwrap()).unwrap();
        std::fs::copy(fixture("silence.flac"), &audio).unwrap();
        let sheet = dir.path().join("image.cue");
        std::fs::write(&sheet, HALVES.replace("image.wav", named)).unwrap();
        let lib = Library::in_memory().unwrap();
        scan(&lib, dir.path());
        assert_eq!(present(&lib), cue_paths(&sheet, &[1, 2]), "{named}: the sheet cuts its file");
        let held = held_files(&lib);
        for number in [1, 2] {
            let played = chilpa_core::cue_tracks::range_of(&path_of(&sheet, number)).map(|range| std::fs::canonicalize(range.0).unwrap().display().to_string());
            assert_eq!(played.map(|file| vec![file]), Some(held.clone()), "{named}: track {number} plays the file the scan holds");
        }
    }
}
