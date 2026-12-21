//! Scanning folders that carry a sidecar.

use chilpa_library::scan::{scan_root_with, ContainedTrack, Containers, NoContainers};
use chilpa_library::sidecar::{stage, store, Home, Override, Sidecar};
use chilpa_library::{scan_root, Library};
use std::path::{Path, PathBuf};
use std::process::Command;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chilpa-scan-sidecar-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A tagged FLAC. False without ffmpeg.
fn tagged(target: &Path, title: &str, track: u32) -> bool {
    let _ = std::fs::create_dir_all(target.parent().unwrap());
    Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "flac"])
        .args(["-metadata", &format!("title={title}")])
        .args(["-metadata", "artist=File artist"])
        .args(["-metadata", "album_artist=File artist"])
        .args(["-metadata", "album=File album"])
        .args(["-metadata", "genre=Rock"])
        .args(["-metadata", "date=2019-03-15"])
        .args(["-metadata", &format!("track={track}")])
        .arg(target)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// A record of two files in one folder. `None` without ffmpeg.
fn record(name: &str) -> Option<PathBuf> {
    let dir = folder(name);
    (tagged(&dir.join("Record/01.flac"), "One", 1) && tagged(&dir.join("Record/02.flac"), "Two", 2)).then_some(dir)
}

fn home_of(dir: &Path) -> (Home, String) {
    let file = dir.join("Record/01.flac").to_string_lossy().into_owned();
    (Home::of(&file, None), file)
}

/// Title, artist and track number of every track, by path.
fn rows(lib: &Library) -> Vec<(String, String, String, Option<i64>, Option<i64>)> {
    let mut stmt = lib
        .connection()
        .prepare(
            "SELECT t.external_id, t.title, t.artist, t.track_number, t.disc_number
             FROM tracks t ORDER BY t.external_id",
        )
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap();
    rows.map(|r| r.unwrap()).collect()
}

fn albums(lib: &Library) -> Vec<(String, String, Option<i64>, Option<String>)> {
    let mut stmt = lib
        .connection()
        .prepare(
            "SELECT a.title, a.album_artist, a.year, a.artwork_path FROM albums a
             WHERE EXISTS (SELECT 1 FROM tracks t WHERE t.album_id = a.id) ORDER BY a.title",
        )
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
    rows.map(|r| r.unwrap()).collect()
}

fn overriding() -> Sidecar {
    let mut s = Sidecar::new(0);
    s.album.title = Override::Value("Sidecar album".into());
    s.album.album_artist = Override::Value("Sidecar artist".into());
    s.album.genres = Override::Value(vec!["Blues".into(), "Soul".into()]);
    let one = s.track_mut("01.flac");
    one.title = Override::Value("Sidecar one".into());
    one.artist_credit = Override::Value("Someone feat. Someone else".into());
    one.track_number = Override::Value(9);
    one.disc_number = Override::Value(2);
    s
}

#[test]
fn a_sidecar_changes_what_the_scan_writes_down() {
    let Some(dir) = record("changes") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let (home, _) = home_of(&dir);
    store(&home, &overriding(), 1).unwrap();

    let lib = Library::in_memory().unwrap();
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!((report.seen, report.read), (2, 2), "a sidecar is not a track");

    let tracks = rows(&lib);
    assert_eq!(tracks[0].1, "Sidecar one");
    assert_eq!(tracks[0].2, "Someone feat. Someone else");
    assert_eq!((tracks[0].3, tracks[0].4), (Some(9), Some(2)));
    assert_eq!(tracks[1].1, "Two", "the other track keeps its own title");
    assert_eq!(tracks[1].2, "File artist");

    let records = albums(&lib);
    assert_eq!(records.len(), 1, "and both are on the record the sidecar names");
    assert_eq!((records[0].0.as_str(), records[0].1.as_str()), ("Sidecar album", "Sidecar artist"));
    assert_eq!(records[0].2, Some(2019), "the year nobody overrode is the file's");

    let id: i64 = lib.connection().query_row("SELECT id FROM tracks ORDER BY external_id LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(lib.track_genres(id).unwrap(), ["Blues", "Soul"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn advisory_overrides_survive_rescans_and_unknown_clears_the_file_value() {
    let Some(dir) = record("advisory") else { panic!("ffmpeg is required for advisory rescan coverage"); };
    let (home, file) = home_of(&dir);
    let mut changes = chilpa_tags::edit::FileChanges::none(PathBuf::from(&file));
    changes.explicit = chilpa_tags::edit::Change::Set(true);
    chilpa_tags::edit::stage(&[changes], Default::default(), &mut |_, _| {}).unwrap().commit().unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    let advisory = || lib.connection().query_row("SELECT explicit FROM tracks WHERE external_id = ?1", [&file], |row| row.get::<_, Option<bool>>(0)).unwrap();
    assert_eq!(advisory(), Some(true));
    for (index, value) in [Override::Value(false), Override::Cleared, Override::Value(true), Override::Absent].into_iter().enumerate() {
        let expected = match value { Override::Value(value) => Some(value), Override::Cleared => None, Override::Absent => Some(true) };
        let mut sidecar = Sidecar::new(index as i64 + 1);
        sidecar.track_mut("01.flac").explicit = value;
        store(&home, &sidecar, index as i64 + 1).unwrap();
        scan_root(&lib, &dir).unwrap();
        assert_eq!(advisory(), expected);
        scan_root(&lib, &dir).unwrap();
        assert_eq!(advisory(), expected, "unchanged rescans preserve the advisory");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_second_scan_with_the_same_sidecar_rereads_nothing() {
    let Some(dir) = record("same") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let (home, _) = home_of(&dir);
    store(&home, &overriding(), 1).unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    let before = rows(&lib);

    let again = scan_root(&lib, &dir).unwrap();
    assert_eq!((again.read, again.unchanged), (0, 2));
    assert_eq!(rows(&lib), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_changed_sidecar_rereads_its_folder_and_no_other() {
    let Some(dir) = record("changed") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    assert!(tagged(&dir.join("Other/01.flac"), "Elsewhere", 1));
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();

    let (home, _) = home_of(&dir);
    store(&home, &overriding(), 1).unwrap();
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!((report.read, report.unchanged), (2, 1), "the two beside the sidecar, and not the third");
    assert_eq!(rows(&lib).iter().filter(|r| r.1 == "Sidecar one").count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_removed_sidecar_gives_the_files_their_own_word_back() {
    let Some(dir) = record("removed") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let (home, _) = home_of(&dir);
    store(&home, &overriding(), 1).unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();

    std::fs::remove_file(home.sidecar()).unwrap();
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!(report.read, 2);
    let tracks = rows(&lib);
    assert_eq!(tracks[0].1, "One");
    assert_eq!((tracks[0].3, tracks[0].4), (Some(1), None));
    assert_eq!(albums(&lib)[0].0, "File album");

    let kept: i64 = lib.connection().query_row("SELECT count(*) FROM sidecars", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, 0, "and the library forgets a sidecar that is gone");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sidecar_cover_replaces_the_album_s_cover() {
    let Some(dir) = record("cover") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    std::fs::write(dir.join("Record/cover.jpg"), b"the folder's").unwrap();
    let lib = Library::in_memory().unwrap();
    let cache = dir.join("cache");
    chilpa_library::scan_root_with_cache(&lib, &dir, Some(&cache)).unwrap();
    assert!(albums(&lib)[0].3.as_deref().unwrap().ends_with("cover.jpg"));

    let (home, _) = home_of(&dir);
    stage(&home, Sidecar::new(0), Some((b"the chosen one", "jpg")), 1).unwrap().land().unwrap();
    chilpa_library::scan_root_with_cache(&lib, &dir, Some(&cache)).unwrap();
    assert_eq!(albums(&lib)[0].3.as_deref(), Some(home.cover("jpg").to_string_lossy().as_ref()));
    assert_eq!(std::fs::read(dir.join("Record/cover.jpg")).unwrap(), b"the folder's", "and the folder's own is as it was");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sidecar_that_cannot_be_read_is_counted_and_skipped() {
    let Some(dir) = record("junk") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    std::fs::write(dir.join("Record/.chilpa.json"), b"{ not json").unwrap();
    let lib = Library::in_memory().unwrap();
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!(report.sidecars_unreadable, 1);
    assert_eq!(report.read, 2);
    assert_eq!(rows(&lib)[0].1, "One");

    let again = scan_root(&lib, &dir).unwrap();
    assert_eq!(again.read, 0, "and it is not a reason to read the folder every time");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_qbz_sidecar_is_honored_when_there_is_no_other() {
    let Some(dir) = record("qbz") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    // The path QBZ knew the file by is from before the folder was renamed.
    let theirs = r#"{"version":1,"updatedAt":1,
        "album":{"albumTitle":"From QBZ","albumArtist":null,"year":1999,"genre":null,"catalogNumber":null},
        "tracks":[{"filePath":"/somewhere/else/entirely/01.flac","cueStartSecs":null,"title":"Theirs","discNumber":null,"trackNumber":null}]}"#;
    std::fs::write(dir.join("Record/.qbz.json"), theirs).unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    assert_eq!(rows(&lib)[0].1, "Theirs");
    assert_eq!(albums(&lib)[0].0, "From QBZ");
    assert_eq!(albums(&lib)[0].2, Some(1999));
    assert_eq!(std::fs::read_to_string(dir.join("Record/.qbz.json")).unwrap(), theirs);
    let _ = std::fs::remove_dir_all(dir);
}

/// A file that holds two tracks, standing in for a disc image.
struct Boxes;

impl Containers for Boxes {
    fn may_hold(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "box")
    }

    fn tracks(&self, path: &Path) -> Option<Vec<ContainedTrack>> {
        Some(
            (1..=2u16)
                .map(|n| ContainedTrack {
                    path: format!("box:{}#{n}", path.display()),
                    info: chilpa_tags::FileInfo {
                        tags: chilpa_tags::Tags {
                            title: Some(format!("Boxed {n}")),
                            artists: vec!["Boxer".into()],
                            album: Some("The Box".into()),
                            album_artist: Some("Boxer".into()),
                            track_number: Some(n),
                            ..chilpa_tags::Tags::default()
                        },
                        duration: std::time::Duration::from_secs(60),
                        sample_rate_hz: Some(2_822_400),
                        bit_depth: Some(1),
                        channels: Some(2),
                    },
                    codec: None,
                })
                .collect(),
        )
    }
}

#[test]
fn a_disc_s_sidecar_reaches_the_tracks_inside_it() {
    let dir = folder("disc");
    let disc = dir.join("album.box");
    std::fs::write(&disc, b"box").unwrap();
    let held = format!("box:{}#2", disc.display());
    let home = Home::of(&held, Some(&disc.to_string_lossy()));
    assert_eq!(home.key(&held), "#2");
    let mut s = Sidecar::new(0);
    s.album.title = Override::Value("The Box, corrected".into());
    s.track_mut("#2").title = Override::Value("Second, corrected".into());
    store(&home, &s, 1).unwrap();

    let lib = Library::in_memory().unwrap();
    let report = scan_root_with(&lib, &dir, None, &|_| {}, &Boxes).unwrap();
    assert_eq!((report.seen, report.read), (2, 2));
    let tracks = rows(&lib);
    assert_eq!(tracks[0].1, "Boxed 1");
    assert_eq!(tracks[1].1, "Second, corrected");
    assert_eq!(albums(&lib)[0].0, "The Box, corrected");

    let again = scan_root_with(&lib, &dir, None, &|_| {}, &Boxes).unwrap();
    assert_eq!((again.read, again.unchanged), (0, 2));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sidecar_written_outside_a_scan_is_not_news_to_the_next_one() {
    let Some(dir) = record("noted") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    let (home, file) = home_of(&dir);
    store(&home, &overriding(), 1).unwrap();
    lib.note_home(&home, &file, 2).unwrap();

    let report = scan_root_with(&lib, &dir, None, &|_| {}, &NoContainers).unwrap();
    assert_eq!(report.read, 0, "whoever wrote it said so");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_scan_after_an_edit_changes_nothing() {
    use chilpa_library::{AlbumEdit, Put, TrackEdit};

    let Some(dir) = record("invariant") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    let album: i64 = lib.connection().query_row("SELECT id FROM albums LIMIT 1", [], |r| r.get(0)).unwrap();
    let tracks = lib.edit_tracks(album).unwrap();

    // What an editor does: the sidecar first, then the library.
    let (home, file) = home_of(&dir);
    store(&home, &overriding(), 1).unwrap();
    lib.note_home(&home, &file, 1).unwrap();
    let mut first = TrackEdit::none(tracks[0].id);
    first.title = Put::Set("Sidecar one".into());
    first.artist = Put::Set("Someone feat. Someone else".into());
    first.track_number = Put::Set(Some(9));
    first.disc_number = Put::Set(Some(2));
    first.genres = Put::Set(vec!["Blues".into(), "Soul".into()]);
    let mut second = TrackEdit::none(tracks[1].id);
    second.genres = Put::Set(vec!["Blues".into(), "Soul".into()]);
    lib.apply_edit(&AlbumEdit {
        album_id: album,
        title: "Sidecar album".into(),
        album_artist: "Sidecar artist".into(),
        year: Put::Keep,
        label: Put::Keep,
        artwork: Put::Keep,
        tracks: vec![first, second],
    })
    .unwrap();
    let edited = (rows(&lib), albums(&lib));

    // The files are made to look changed, so the scan reads every one again.
    lib.connection().execute("UPDATE scanned_files SET mtime = 0", []).unwrap();
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!(report.read, 2);
    assert_eq!((rows(&lib), albums(&lib)), edited, "the scan and the edit say the same");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn a_sidecar_that_cannot_be_read_this_time_is_asked_again_next_time() {
    use std::os::unix::fs::PermissionsExt;

    let Some(dir) = record("transient") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let (home, _) = home_of(&dir);
    store(&home, &overriding(), 1).unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    let with = rows(&lib);

    // Changed, and then out of reach for one scan: what the library has from
    // it stays, and nothing is written down about it.
    store(&home, &overriding(), 2).unwrap();
    std::fs::set_permissions(home.sidecar(), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(home.sidecar()).is_ok() {
        // Running as a user no permission stops.
        eprintln!("the sidecar is readable anyway: skipped");
        let _ = std::fs::remove_dir_all(dir);
        return;
    }
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!(report.read, 0, "the files are not read again without their sidecar");
    assert_eq!(rows(&lib), with);

    std::fs::set_permissions(home.sidecar(), std::fs::Permissions::from_mode(0o644)).unwrap();
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!(report.read, 2, "the next scan asks again");
    assert_eq!(rows(&lib), with);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_deleted_sidecar_read_back_file_by_file_leaves_the_files_title_and_the_folder_s_cover() {
    let Some(dir) = record("deleted") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    std::fs::write(dir.join("Record/cover.jpg"), b"the folder's").unwrap();
    let lib = Library::in_memory().unwrap();
    let cache = dir.join("cache");
    let (home, _) = home_of(&dir);
    stage(&home, overriding(), Some((b"the chosen one", "jpg")), 1).unwrap().land().unwrap();
    chilpa_library::scan_root_with_cache(&lib, &dir, Some(&cache)).unwrap();
    assert_eq!(rows(&lib)[0].1, "Sidecar one");
    assert_eq!(albums(&lib)[0].3.as_deref(), Some(home.cover("jpg").to_string_lossy().as_ref()));

    // What the editor's delete does: an empty sidecar lands, then each file is read again.
    stage(&home, Sidecar::new(2), None, 2).unwrap().land().unwrap();
    assert!(!home.sidecar().exists() && !home.cover("jpg").exists(), "the sidecar goes with its cover");
    let ids: Vec<(i64, String)> = lib.connection().prepare("SELECT id, external_id FROM tracks ORDER BY external_id").unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap();
    for (id, file) in &ids {
        chilpa_library::scan::reconcile_metadata_file(&lib, *id, file, Path::new(file)).unwrap();
        chilpa_library::scan::reclaim_cover(&lib, *id, Path::new(file), &cache).unwrap();
    }
    assert_eq!(rows(&lib)[0].1, "One", "the file's own title");
    assert!(albums(&lib).iter().any(|album| album.3.as_deref().is_some_and(|cover| cover.ends_with("Record/cover.jpg"))), "the folder's cover again: {:?}", albums(&lib));
    let _ = std::fs::remove_dir_all(dir);
}

fn synchsafe(n: usize) -> [u8; 4] {
    [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f]
}

/// An ID3v2.4 tag of text frames.
fn id3(frames: &[(&[u8; 4], &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, value) in frames {
        let mut text = vec![3];
        text.extend(value.as_bytes());
        body.extend(id.iter());
        body.extend(synchsafe(text.len()));
        body.extend([0, 0]);
        body.extend(text);
    }
    let mut tag = b"ID3\x04\x00\x00".to_vec();
    tag.extend(synchsafe(body.len()));
    tag.extend(body);
    tag
}

fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend((payload.len() as u64).to_be_bytes());
    out.extend(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A DSDIFF file with a little DSD and its ID3 tag after it, where taggers
/// put it.
fn dsdiff(target: &Path, title: &str, track: u32) {
    dsdiff_by(target, title, track, "Lead feat. Guest", "Fused");
}

/// The same, credited to `artist` on `album`.
fn dsdiff_by(target: &Path, title: &str, track: u32, artist: &str, album: &str) {
    let tag = id3(&[
        (b"TIT2", title),
        (b"TPE1", artist),
        (b"TPE2", artist),
        (b"TALB", album),
        (b"TRCK", &track.to_string()),
    ]);
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"FS  ", &2_822_400u32.to_be_bytes()));
    prop.extend(chunk(b"CHNL", b"\x00\x02SLFTSRGT"));
    let mut form = b"DSD ".to_vec();
    form.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
    form.extend(chunk(b"PROP", &prop));
    form.extend(chunk(b"DSD ", &[0x69; 4096]));
    form.extend(chunk(b"ID3 ", &tag));
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(target, chunk(b"FRM8", &form)).unwrap();
}

/// A FLAC credited to two, that nobody may write to. False without ffmpeg.
fn read_only_flac(target: &Path, title: &str, track: u32) -> bool {
    let _ = std::fs::create_dir_all(target.parent().unwrap());
    let made = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "flac"])
        .args(["-metadata", &format!("title={title}")])
        .args(["-metadata", "artist=Lead feat. Guest"])
        .args(["-metadata", "album_artist=Lead feat. Guest"])
        .args(["-metadata", "album=Fused"])
        .args(["-metadata", &format!("track={track}")])
        .arg(target)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    let Some(mut permissions) = made.then(|| std::fs::metadata(target).ok()).flatten().map(|m| m.permissions()) else { return false };
    permissions.set_readonly(true);
    std::fs::set_permissions(target, permissions).is_ok()
}

/// What the editor leaves for a record it cannot write into: the record is
/// the lead's, both are its artists, and each track is by the lead, played
/// by both.
fn named_apart(keys: &[&str]) -> Sidecar {
    let mut s = Sidecar::new(0);
    s.album.album_artist = Override::Value("Lead".into());
    s.album.album_artists = Override::Value(vec!["Lead".into(), "Guest".into()]);
    for key in keys {
        let track = s.track_mut(key);
        track.artists = Override::Value(vec!["Lead".into()]);
        track.performers = Override::Value(vec!["Lead".into(), "Guest".into()]);
    }
    s
}

/// The artists a track is filed under, by its path.
fn filed_under(lib: &Library, external_id: &str) -> Vec<String> {
    let mut stmt = lib
        .connection()
        .prepare("SELECT m.artist FROM album_members m JOIN tracks t ON t.id = m.track_id WHERE t.external_id = ?1 ORDER BY m.artist")
        .unwrap();
    let rows = stmt.query_map([external_id], |r| r.get(0)).unwrap();
    rows.map(|r| r.unwrap()).collect()
}

/// The track's credit, as the Artist field says it, and who it names.
fn credit_of(lib: &Library, external_id: &str) -> (String, Vec<String>) {
    let credit: String = lib.connection().query_row("SELECT artist FROM tracks WHERE external_id = ?1", [external_id], |r| r.get(0)).unwrap();
    let names = lib.credit_names(&credit).unwrap();
    (credit, names)
}

#[test]
fn a_sidecar_s_artists_are_who_its_dsdiff_and_read_only_tracks_are_filed_under() {
    let dir = folder("artists");
    let dsd = dir.join("DSD/Fused");
    dsdiff(&dsd.join("A1. Dopamine.dff"), "Dopamine", 1);
    dsdiff(&dsd.join("A2. Wasted Again.dff"), "Wasted Again", 2);
    store(&Home::Folder(dsd.clone()), &named_apart(&["A1. Dopamine.dff", "A2. Wasted Again.dff"]), 1).unwrap();
    let mut files = vec![dsd.join("A1. Dopamine.dff"), dsd.join("A2. Wasted Again.dff")];
    let flac = dir.join("FLAC/Fused");
    if read_only_flac(&flac.join("01.flac"), "Dopamine", 1) {
        store(&Home::Folder(flac.clone()), &named_apart(&["01.flac"]), 1).unwrap();
        files.push(flac.join("01.flac"));
    } else {
        eprintln!("no ffmpeg: the read-only FLAC is skipped");
    }

    let lib = Library::in_memory().unwrap();
    let check = |when: &str| {
        for file in &files {
            let file = file.to_string_lossy();
            let (credit, names) = credit_of(&lib, &file);
            assert_eq!(credit, "Lead feat. Guest", "{when}: the credit is what the Artist field says: {file}");
            assert_eq!(names, ["Lead"], "{when}: the sidecar's artists are who it names: {file}");
            assert_eq!(filed_under(&lib, &file), ["Lead"], "{when}: and the track is filed under them alone: {file}");
        }
    };
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!(report.read, files.len());
    check("the first scan");

    // Every file read again, as a rescan of changed files would.
    lib.connection().execute("UPDATE scanned_files SET mtime = 0", []).unwrap();
    let report = scan_root(&lib, &dir).unwrap();
    assert_eq!(report.read, files.len());
    check("a rescan");
    let _ = std::fs::remove_dir_all(dir);
}

/// A sheet over one audio file, as the library sees one: two tracks by the
/// sheet's performer.
struct Sheets;

impl Containers for Sheets {
    fn may_hold(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "sheet")
    }

    fn tracks(&self, path: &Path) -> Option<Vec<ContainedTrack>> {
        Some(
            (1..=2u16)
                .map(|n| ContainedTrack {
                    path: format!("sheet:{}#{n}", path.display()),
                    info: chilpa_tags::FileInfo {
                        tags: chilpa_tags::Tags {
                            title: Some(format!("Part {n}")),
                            artists: vec!["Lead feat. Guest".into()],
                            album: Some("Fused".into()),
                            album_artist: Some("Lead feat. Guest".into()),
                            track_number: Some(n),
                            ..chilpa_tags::Tags::default()
                        },
                        duration: std::time::Duration::from_secs(60),
                        sample_rate_hz: Some(44_100),
                        bit_depth: Some(16),
                        channels: Some(2),
                    },
                    codec: None,
                })
                .collect(),
        )
    }
}

#[test]
fn a_sheet_s_sidecar_files_its_tracks_under_their_artists() {
    let dir = folder("sheet-artists");
    let sheet = dir.join("Fused.sheet");
    std::fs::write(&sheet, b"sheet").unwrap();
    let home = Home::of("", Some(&sheet.to_string_lossy()));
    let held = |n: u16| format!("sheet:{}#{n}", sheet.display());
    assert_eq!(home.key(&held(1)), "#1");
    store(&home, &named_apart(&["#1"]), 1).unwrap();

    let lib = Library::in_memory().unwrap();
    scan_root_with(&lib, &dir, None, &|_| {}, &Sheets).unwrap();
    assert_eq!(credit_of(&lib, &held(1)), ("Lead feat. Guest".to_string(), vec!["Lead".to_string()]));
    assert_eq!(filed_under(&lib, &held(1)), ["Lead"]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A disc image whose file names its artists apart, as a sheet's audio does
/// for the whole image.
struct Image;

impl Containers for Image {
    fn may_hold(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "image")
    }

    fn tracks(&self, path: &Path) -> Option<Vec<ContainedTrack>> {
        Some(vec![ContainedTrack {
            path: format!("image:{}#1", path.display()),
            info: chilpa_tags::FileInfo {
                tags: chilpa_tags::Tags {
                    title: Some("Only".into()),
                    artists: vec!["Performer".into()],
                    artist_names: vec!["Image A".into(), "Image B".into()],
                    album: Some("Image".into()),
                    track_number: Some(1),
                    ..chilpa_tags::Tags::default()
                },
                duration: std::time::Duration::from_secs(60),
                sample_rate_hz: Some(44_100),
                bit_depth: Some(16),
                channels: Some(2),
            },
            codec: None,
        }])
    }
}

#[test]
fn the_names_a_holding_file_gives_are_not_its_tracks() {
    let dir = folder("image-names");
    std::fs::write(dir.join("whole.image"), b"image").unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root_with(&lib, &dir, None, &|_| {}, &Image).unwrap();
    assert_eq!(lib.credit_names("Performer").unwrap(), ["Performer"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_artists_the_editor_writes_into_a_file_are_who_its_credit_names() {
    let dir = folder("written-names");
    let file = dir.join("Record/01.flac");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let made = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "flac"])
        .args(["-metadata", "title=One", "-metadata", "artist=Lead feat. Guest", "-metadata", "album=Fused"])
        .arg(&file)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !made {
        eprintln!("no ffmpeg: skipped");
        return;
    }
    let mut changes = chilpa_tags::edit::FileChanges::none(file.clone());
    changes.artists = chilpa_tags::edit::Change::Set(vec!["Lead".into(), "Guest".into()]);
    chilpa_tags::edit::stage(&[changes], Default::default(), &mut |_, _| {}).unwrap().commit().unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    let file = file.to_string_lossy();
    assert_eq!(credit_of(&lib, &file), ("Lead feat. Guest".to_string(), vec!["Lead".to_string(), "Guest".to_string()]));
    assert_eq!(filed_under(&lib, &file), ["Guest", "Lead"]);

    // the_artists_taken_off_the_file_leave_its_credit_whole_again
    let path = std::path::PathBuf::from(file.as_ref());
    let mut changes = chilpa_tags::edit::FileChanges::none(path);
    changes.artists = chilpa_tags::edit::Change::Clear;
    chilpa_tags::edit::stage(&[changes], Default::default(), &mut |_, _| {}).unwrap().commit().unwrap();
    lib.connection().execute("UPDATE scanned_files SET mtime = 0", []).unwrap();
    scan_root(&lib, &dir).unwrap();
    assert_eq!(credit_of(&lib, &file), ("Lead feat. Guest".to_string(), vec!["Lead feat. Guest".to_string()]));
    assert_eq!(filed_under(&lib, &file), ["Lead feat. Guest"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sidecar_s_composers_and_label_hold_when_the_file_is_read_again() {
    let Some(dir) = record("composers") else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let (home, file) = home_of(&dir);
    let mut sidecar = Sidecar::new(0);
    sidecar.album.label = Override::Value("Sidecar label".into());
    sidecar.track_mut("01.flac").composers = Override::Value(vec!["Writer".into()]);
    store(&home, &sidecar, 1).unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    let said = || -> (Option<String>, Vec<String>) {
        let label = lib.connection().query_row("SELECT label FROM tracks WHERE external_id = ?1", [&file], |r| r.get(0)).unwrap();
        let mut stmt = lib.connection().prepare(
            "SELECT c.name FROM track_composers tc JOIN composers c ON c.id = tc.composer_id
             JOIN tracks t ON t.id = tc.track_id WHERE t.external_id = ?1").unwrap();
        let composers = stmt.query_map([&file], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        (label, composers)
    };
    assert_eq!(said(), (Some("Sidecar label".to_string()), vec!["Writer".to_string()]));
    lib.connection().execute("UPDATE scanned_files SET mtime = 0", []).unwrap();
    scan_root(&lib, &dir).unwrap();
    assert_eq!(said(), (Some("Sidecar label".to_string()), vec!["Writer".to_string()]), "and a rescan keeps them");
    let _ = std::fs::remove_dir_all(dir);
}

/// The editor's sidecar for the two DSDIFF tracks of `Fused`, with the
/// Artists field emptied on every track not in `keep`.
fn naming(dsd: &Path, keep: &[&str], at: i64) {
    let keys = ["A1. Dopamine.dff", "A2. Wasted Again.dff"];
    let mut sidecar = named_apart(&keys);
    for key in keys.iter().filter(|key| !keep.contains(key)) {
        sidecar.track_mut(key).artists = Override::Cleared;
    }
    store(&Home::Folder(dsd.to_path_buf()), &sidecar, at).unwrap();
}

/// Every file read again, as a rescan of changed files would.
fn read_again(lib: &Library, dir: &Path) {
    lib.connection().execute("UPDATE scanned_files SET mtime = 0", []).unwrap();
    scan_root(lib, dir).unwrap();
}

#[test]
fn a_credit_nobody_names_apart_any_more_is_filed_whole_again() {
    let dir = folder("unnamed");
    let dsd = dir.join("Fused");
    let (one, two) = ("A1. Dopamine.dff", "A2. Wasted Again.dff");
    dsdiff(&dsd.join(one), "Dopamine", 1);
    dsdiff(&dsd.join(two), "Wasted Again", 2);
    let path = |name: &str| dsd.join(name).to_string_lossy().into_owned();
    let lib = Library::in_memory().unwrap();

    naming(&dsd, &[one, two], 1);
    read_again(&lib, &dir);
    assert_eq!(credit_of(&lib, &path(one)).1, ["Lead"]);
    // One track stops naming the lead, read before and then after the
    // other: the other still names it, either way.
    naming(&dsd, &[two], 2);
    read_again(&lib, &dir);
    assert_eq!(credit_of(&lib, &path(one)).1, ["Lead"], "the track read after it still names the lead");
    naming(&dsd, &[one], 3);
    read_again(&lib, &dir);
    assert_eq!(credit_of(&lib, &path(two)).1, ["Lead"], "the track read before it still names the lead");

    naming(&dsd, &[], 4);
    read_again(&lib, &dir);
    for name in [one, two] {
        assert_eq!(credit_of(&lib, &path(name)), ("Lead feat. Guest".to_string(), vec!["Lead feat. Guest".to_string()]), "nobody names it apart: {name}");
        assert_eq!(filed_under(&lib, &path(name)), ["Lead", "Lead feat. Guest"], "under its credit, and its record's artist: {name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_credit_nobody_names_apart_any_more_is_matched_again() {
    let dir = folder("matched-again");
    let dsd = dir.join("Fused");
    dsdiff(&dsd.join("A1. Dopamine.dff"), "Dopamine", 1);
    dsdiff(&dsd.join("A2. Wasted Again.dff"), "Wasted Again", 2);
    dsdiff_by(&dir.join("Solo/01.dff"), "Alone", 1, "Lead", "Solo");
    dsdiff_by(&dir.join("Guested/01.dff"), "Visit", 1, "Guest", "Guested");
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    assert_eq!(lib.credit_names("Lead feat. Guest").unwrap(), ["Lead", "Guest"], "both are artists of their own");

    naming(&dsd, &["A1. Dopamine.dff", "A2. Wasted Again.dff"], 1);
    read_again(&lib, &dir);
    assert_eq!(lib.credit_names("Lead feat. Guest").unwrap(), ["Lead"], "what the tracks name wins");
    naming(&dsd, &[], 2);
    read_again(&lib, &dir);
    assert_eq!(lib.credit_names("Lead feat. Guest").unwrap(), ["Lead", "Guest"], "and once nobody does, as it was before");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_another_source_states_for_a_credit_is_not_taken_back_with_a_track_s_names() {
    let dir = folder("stated-elsewhere");
    let dsd = dir.join("Fused");
    dsdiff(&dsd.join("A1. Dopamine.dff"), "Dopamine", 1);
    dsdiff(&dsd.join("A2. Wasted Again.dff"), "Wasted Again", 2);
    let lib = Library::in_memory().unwrap();
    naming(&dsd, &["A1. Dopamine.dff", "A2. Wasted Again.dff"], 1);
    read_again(&lib, &dir);
    assert_eq!(lib.credit_names("Lead feat. Guest").unwrap(), ["Lead"]);
    // A server lists the same credit with its artists apart, after the
    // files named theirs.
    lib.state_credit("Lead feat. Guest", &["Lead".into(), "Guest".into()]).unwrap();
    naming(&dsd, &[], 2);
    read_again(&lib, &dir);
    assert_eq!(lib.credit_names("Lead feat. Guest").unwrap(), ["Lead", "Guest"], "the server's word stays");
    let _ = std::fs::remove_dir_all(dir);
}

/// A FLAC with the tags given. Panics without ffmpeg: a skipped test is a
/// failed one.
fn flac_with(target: &Path, tags: &[(&str, &str)]) {
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    let mut command = Command::new("ffmpeg");
    command.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "flac"]);
    for (key, value) in tags {
        command.args(["-metadata", &format!("{key}={value}")]);
    }
    assert!(command.arg(target).output().expect("ffmpeg").status.success(), "ffmpeg wrote {}", target.display());
}

#[test]
fn a_sidecar_that_adds_a_lyricist_leaves_the_song_s_writer_as_written() {
    let dir = folder("lyricist");
    let song = dir.join("Song/01.flac");
    let symphony = dir.join("Symphony/01.flac");
    flac_with(&song, &[("title", "Angels"), ("album", "Life thru a Lens"), ("album_artist", "Singer"), ("composer", "R. Williams")]);
    flac_with(&symphony, &[("title", "Allegro"), ("album", "A Sea Symphony"), ("album_artist", "Orchestra"),
        ("composer", "Ralph Vaughan Williams"), ("work", "A Sea Symphony")]);
    let song = song.to_string_lossy().into_owned();
    let mut sidecar = Sidecar::new(0);
    sidecar.track_mut("01.flac").lyricists = Override::Value(vec!["R. Williams".into()]);
    store(&Home::of(&song, None), &sidecar, 1).unwrap();

    let lib = Library::in_memory().unwrap();
    scan_root(&lib, &dir).unwrap();
    let composer = |file: &str| -> (i64, String) {
        lib.connection().query_row(
            "SELECT c.id, c.name FROM track_composers tc JOIN composers c ON c.id = tc.composer_id
             JOIN tracks t ON t.id = tc.track_id WHERE t.external_id = ?1",
            [file],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap()
    };
    let writer = composer(&song);
    let classical = composer(&symphony.to_string_lossy());
    assert_eq!(classical.1, "Ralph Vaughan Williams", "the work makes the symphony's file classical");
    assert_eq!(writer.1, "R. Williams", "a lyricist laid over a song does not");
    assert_ne!(writer.0, classical.0);
    let _ = std::fs::remove_dir_all(dir);
}
