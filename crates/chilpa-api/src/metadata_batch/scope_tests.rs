//! The album a release match is judged over is the one the library
//! assembles once the session is saved. Each case saves for real, lets the
//! library assemble, and compares with what the scope predicted.
use super::{
    candidate_tests::{
        ANOTHER_RELEASE, IDENTITY_AND_LABEL, R1, R2, fill_by_number, library_session, number_of, numbered_release,
        offer_each, one_of_four, regroup, request, set_release,
    },
    fields::Patch,
    model::Row,
    tests::mp3,
    worker::Session,
};
use chilpa_tags::edit::{self, Change, FileChanges, Options};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// A file on `disc`, numbered `track`, of `album` or of none, naming `release`.
fn file(folder: &Path, name: &str, disc: u32, track: u32, album: Option<&str>, release: Option<&str>) -> PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let path = mp3(folder, name, "Artist A");
    let mut changes = FileChanges::none(path.clone());
    changes.album = album.map_or(Change::Clear, |album| Change::Set(album.into()));
    changes.disc_number = Change::Set(disc);
    changes.track_number = Change::Set(track);
    if let Some(release) = release {
        changes.musicbrainz_release_id = Change::Set(release.into());
    }
    edit::stage(&[changes], Options::default(), &mut |_, _| {}).unwrap().commit().unwrap();
    path
}

fn select(session: &Session, files: &[PathBuf]) {
    regroup(session, |row| row.selected = files.iter().any(|file| Path::new(&row.path) == file));
}

/// Writes `value` over the selected files, pending until saved.
fn set(session: &Session, field: &str, value: &str) {
    session
        .patch(&Patch { field: field.into(), operation: "set".into(), value: json!(value), group_key: None })
        .unwrap();
}

/// What the scope predicts from the library for `targets`: the files it
/// will put in one album with them once the session is saved.
fn predicted(session: &Session, targets: &[PathBuf]) -> BTreeSet<String> {
    let mut rows = Vec::new();
    let mut after = 0;
    while let Some(entry) = session.manifest.next(after).unwrap() {
        after = entry.id;
        let row = Row::read(&entry).unwrap();
        if targets.iter().any(|target| Path::new(&row.path) == target) {
            rows.push((entry.id, row));
        }
    }
    assert_eq!(rows.len(), targets.len());
    let rows: Vec<(i64, &Row)> = rows.iter().map(|(id, row)| (*id, row)).collect();
    session.library_album(&rows, &HashMap::new(), &AtomicBool::new(false)).unwrap().into_iter().collect()
}

/// The files the library holds in one album with `targets`.
fn assembled(database: &Path, targets: &[PathBuf]) -> BTreeSet<String> {
    let library = chilpa_library::Library::open_read_only(database).unwrap();
    let mut files = BTreeSet::new();
    for target in targets {
        let id = library.metadata_track_id(target).unwrap().unwrap();
        let album: Option<i64> =
            library.connection().query_row("SELECT album_id FROM tracks WHERE id=?1", [id], |row| row.get(0)).unwrap();
        let Some(album) = album else { continue };
        let mut members = library.connection().prepare("SELECT external_id FROM tracks WHERE album_id=?1").unwrap();
        files.extend(members.query_map([album], |row| row.get::<_, String>(0)).unwrap().map(Result::unwrap));
    }
    files
}

/// Predicts the album of `targets`, saves the session for real and checks
/// the library assembled that album. Returns what was predicted.
fn predicted_is_saved(case: &str, directory: &Path, session: &Session, targets: &[PathBuf]) -> BTreeSet<String> {
    let before = predicted(session, targets);
    session.save(&AtomicBool::new(false)).unwrap();
    regroup(session, |row| assert!(row.error.is_empty(), "{case}: {} {}", row.path, row.error));
    assert_eq!(before, assembled(&directory.join("library.sqlite"), targets), "{case}");
    before
}

/// `targets` opened from the library and titled `title`, pending.
fn titled(directory: &Path, targets: &[PathBuf], title: &str) -> Session {
    let session = library_session(directory, &directory.join("music"));
    session.open(targets, &AtomicBool::new(false)).unwrap();
    select(&session, targets);
    set(&session, "album", title);
    session
}

fn paths(set: &BTreeSet<String>) -> Vec<String> {
    set.iter().map(|path| Path::new(path).file_name().unwrap().to_string_lossy().into_owned()).collect()
}

#[test]
fn a_disc_titled_beside_one_saved_with_the_title_is_its_album() {
    let directory = tempfile::tempdir().unwrap();
    let record = directory.path().join("music").join("Record");
    for track in 1..=2 {
        file(&record, &format!("a{track}"), 1, track, Some("X"), Some(R1));
    }
    let second: Vec<_> = (1..=2).map(|track| file(&record, &format!("b{track}"), 2, track, None, None)).collect();
    let session = titled(directory.path(), &second, "X");
    let album = predicted_is_saved("one folder", directory.path(), &session, &second);
    assert_eq!(paths(&album), ["a1.mp3", "a2.mp3", "b1.mp3", "b2.mp3"]);
}

#[test]
fn disc_folders_are_one_album_once_titled() {
    let directory = tempfile::tempdir().unwrap();
    let record = directory.path().join("music").join("Record");
    for track in 1..=2 {
        file(&record.join("CD1"), &format!("a{track}"), 1, track, Some("X"), Some(R1));
    }
    let second: Vec<_> = (1..=2).map(|track| file(&record.join("CD2"), &format!("b{track}"), 2, track, None, None)).collect();
    let session = titled(directory.path(), &second, "X");
    let album = predicted_is_saved("disc folders", directory.path(), &session, &second);
    assert_eq!(paths(&album), ["a1.mp3", "a2.mp3", "b1.mp3", "b2.mp3"]);
}

#[test]
fn sibling_folders_of_one_title_are_one_album() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    for track in 1..=2 {
        file(&music.join("Record A"), &format!("a{track}"), 1, track, Some("X"), Some(R1));
    }
    let second: Vec<_> =
        (1..=2).map(|track| file(&music.join("Record B"), &format!("b{track}"), 2, track, Some("Other"), None)).collect();
    let session = titled(directory.path(), &second, "X");
    let album = predicted_is_saved("sibling folders", directory.path(), &session, &second);
    assert_eq!(paths(&album), ["a1.mp3", "a2.mp3", "b1.mp3", "b2.mp3"]);
}

#[test]
fn files_without_a_title_are_in_an_album_once_they_have_one() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    let files: Vec<_> = (1..=4).map(|track| file(&music, &format!("t{track}"), 1, track, None, None)).collect();
    let session = titled(directory.path(), &files[2..], "X");
    let album = predicted_is_saved("titled now", directory.path(), &session, &files[2..]);
    assert_eq!(paths(&album), ["t3.mp3", "t4.mp3"]);
}

#[test]
fn files_left_without_a_title_are_in_no_album() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    let files: Vec<_> = (1..=4).map(|track| file(&music, &format!("t{track}"), 1, track, None, None)).collect();
    let session = library_session(directory.path(), &music);
    session.open(&files[2..], &AtomicBool::new(false)).unwrap();
    select(&session, &files[2..]);
    set(&session, "label", "A label");
    let album = predicted_is_saved("no title", directory.path(), &session, &files[2..]);
    assert!(album.is_empty(), "{album:?}");
}

#[test]
fn a_joined_album_is_one_album_once_saved() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    let discs = super::tests::two_discs(&music);
    let session = library_session(directory.path(), &music);
    let cancel = AtomicBool::new(false);
    session.open(&discs, &cancel).unwrap();
    session.group_plan(&super::tests::joining(&session), &cancel).unwrap();
    let plan = session.document("plan").unwrap();
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    session.save(&cancel).unwrap();
    select(&session, &discs[..1]);
    set(&session, "label", "A label");
    let album = predicted_is_saved("joined", directory.path(), &session, &discs[..1]);
    assert_eq!(album.len(), 2, "{album:?}");
}

/// The disc 1 folder was saved with R1 and the disc 2 folder takes its
/// title, pending: R2 is kept off disc 2.
#[test]
fn a_disc_folder_saved_with_one_release_keeps_another_off_the_next() {
    let directory = tempfile::tempdir().unwrap();
    let record = directory.path().join("music").join("Record");
    for track in 1..=2 {
        file(&record.join("CD1"), &format!("a{track}"), 1, track, Some("X"), Some(R1));
    }
    let second: Vec<_> = (1..=2).map(|track| file(&record.join("CD2"), &format!("b{track}"), 2, track, None, None)).collect();
    let session = titled(directory.path(), &second, "X");
    let group = offer_each(&session, set_release(R2, 2, 2), |row| 1 + number_of(row));
    session.candidate(&request(&session, &group, &IDENTITY_AND_LABEL, true)).unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], false, "{plan}");
    let error = plan["error"].as_str().unwrap();
    assert!(error.contains(ANOTHER_RELEASE) && (error.contains("a1.mp3") || error.contains("a2.mp3")), "{plan}");
}

#[test]
fn a_file_of_the_album_that_cannot_be_read_refuses_the_plan() {
    let directory = tempfile::tempdir().unwrap();
    let session = one_of_four(directory.path());
    std::fs::write(directory.path().join("music").join("t2.mp3"), b"no audio here").unwrap();
    let plan = fill_by_number(&session, numbered_release(R1, 4));
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains("t2.mp3"), "the plan names the file: {plan}");
}

#[test]
fn a_sidecar_written_beside_the_album_is_read_again() {
    let directory = tempfile::tempdir().unwrap();
    let session = one_of_four(directory.path());
    let plan = fill_by_number(&session, numbered_release(R1, 4));
    assert_eq!(plan["canApply"], true, "{plan}");
    assert_eq!(session.scope_reads.get(), 3);
    // Another program writes the folder's sidecar.
    let first = directory.path().join("music").join("t1.mp3");
    let home = chilpa_library::Home::of(first.to_str().unwrap(), None);
    let mut sidecar = chilpa_library::Sidecar::new(1);
    sidecar.album.musicbrainz_release_id = chilpa_library::sidecar::Override::Value(R2.into());
    std::fs::write(home.sidecar(), sidecar.to_json()).unwrap();
    let plan = fill_by_number(&session, numbered_release(R1, 4));
    assert_eq!(session.scope_reads.get(), 6, "the three files are read again with their sidecar");
    assert_eq!(plan["canApply"], false, "the sidecar names R2: {plan}");
}

#[test]
fn the_scope_read_stops_when_cancelled_halfway() {
    let directory = tempfile::tempdir().unwrap();
    let session = one_of_four(directory.path());
    session.cancel_at_read.set(Some(1));
    let group = offer_each(&session, numbered_release(R1, 4), |row| number_of(row) - 1);
    let request = request(&session, &group, &IDENTITY_AND_LABEL, true);
    assert!(session.candidate_with(&request, &AtomicBool::new(false)).is_err(), "a cancelled read decides nothing");
    assert_eq!(session.scope_reads.get(), 1, "one file was read before the cancel");
    assert!(session.document("plan").unwrap().is_null(), "no plan is made");
}

/// G names R2 as "A record", H is another album and F has no title, all
/// in one folder: F alone agrees with R1, and the title the plan writes
/// on it puts it in G's album. The plan is judged on the album it leaves.
#[test]
fn a_title_the_plan_writes_into_another_release_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let record = directory.path().join("music").join("Record");
    file(&record, "g", 1, 1, Some("A record"), Some(R2));
    file(&record, "h", 1, 2, Some("Other"), None);
    let untitled = file(&record, "f", 1, 3, None, None);
    let session = library_session(directory.path(), &directory.path().join("music"));
    session.open(std::slice::from_ref(&untitled), &AtomicBool::new(false)).unwrap();
    select(&session, std::slice::from_ref(&untitled));
    let group = offer_each(&session, numbered_release(R1, 3), |row| number_of(row) - 1);
    let fields = [&IDENTITY_AND_LABEL[..], &["album"]].concat();
    session.candidate(&request(&session, &group, &fields, true)).unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains("f.mp3"), "the plan names the file: {plan}");
    assert!(super::candidate_tests::planned(&session).iter().all(Vec::is_empty), "{plan}");
}

/// F1 takes a title and F2, without one, is saved after it: the save
/// gives F2 the album its neighbour now has.
#[test]
fn a_file_without_a_title_joins_the_one_saved_before_it() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    let files: Vec<_> = (1..=4).map(|track| file(&music, &format!("t{track}"), 1, track, None, None)).collect();
    let session = library_session(directory.path(), &music);
    session.open(&files[..2], &AtomicBool::new(false)).unwrap();
    select(&session, &files[..1]);
    set(&session, "album", "X");
    select(&session, &files[1..2]);
    set(&session, "label", "A label");
    // The save writes what is selected.
    select(&session, &files[..2]);
    let album = predicted_is_saved("joins after", directory.path(), &session, &files[..1]);
    assert_eq!(paths(&album), ["t1.mp3", "t2.mp3"]);
}

/// T4 has a title pending that would part it from the album, and is not
/// selected: the save leaves it where it is, and so does the prediction.
#[test]
fn a_changed_file_the_save_skips_stays_in_its_album() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    let files: Vec<_> = (1..=4).map(|track| file(&music, &format!("t{track}"), 1, track, Some("X"), None)).collect();
    let session = library_session(directory.path(), &music);
    session.open(&files, &AtomicBool::new(false)).unwrap();
    select(&session, &files[3..]);
    set(&session, "album", "Y");
    select(&session, &files[..1]);
    set(&session, "label", "A label");
    let album = predicted_is_saved("skipped", directory.path(), &session, &files[..1]);
    assert_eq!(paths(&album), ["t1.mp3", "t2.mp3", "t3.mp3", "t4.mp3"]);
}

/// Another artist on the second disc folder parts it from the first, as
/// the save reads the artist field.
#[test]
fn another_artist_parts_a_disc_folder_as_a_save_does() {
    let directory = tempfile::tempdir().unwrap();
    let record = directory.path().join("music").join("Record");
    for track in 1..=2 {
        file(&record.join("CD1"), &format!("a{track}"), 1, track, Some("X"), None);
    }
    let second: Vec<_> = (1..=2).map(|track| file(&record.join("CD2"), &format!("b{track}"), 2, track, Some("X"), None)).collect();
    let session = library_session(directory.path(), &directory.path().join("music"));
    session.open(&second, &AtomicBool::new(false)).unwrap();
    select(&session, &second);
    assert_eq!(paths(&predicted(&session, &second)), ["a1.mp3", "a2.mp3", "b1.mp3", "b2.mp3"], "one album before");
    set(&session, "artist_credit", "Artist B");
    let album = predicted_is_saved("another artist", directory.path(), &session, &second);
    assert_eq!(paths(&album), ["b1.mp3", "b2.mp3"]);
}
