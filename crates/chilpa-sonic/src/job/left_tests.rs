//! A pass is over when the library has nothing left it was asked for.

use super::pass_tests::{closed_at_four, state};
use super::tests::*;
use super::*;
use crate::{progress, State};
use rusqlite::params;

/// What a scan leaves written: a file that is there can play, one whose
/// folder is not there cannot be reached, and any other is gone.
pub(crate) fn scan(path: &Path) {
    scan_in(&Library::open_existing(path).unwrap());
}

/// The same by whoever has the library.
pub(crate) fn scan_in(library: &Library) {
    let files: Vec<(i64, String)> = library.connection().prepare("SELECT id, external_id FROM tracks").unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect();
    for (id, file) in files {
        let (file, folder) = (Path::new(&file), Path::new(&file).parent().unwrap());
        let (present, reachable) = if file.exists() { (1, 1) } else if folder.exists() { (0, 0) } else { (1, 0) };
        library.connection().execute("UPDATE tracks SET present = ?2, reachable = ?3 WHERE id = ?1", params![id, present, reachable]).unwrap();
    }
}

/// Reads as a decoder does: nothing of a file that is not there.
pub(crate) fn reads(file: &Path) -> Option<(Vec<f32>, u32)> {
    file.exists().then(|| sound(file)).flatten()
}

fn asks(path: &Path, analyzer: Fake) -> Job {
    asked(path, &Scope::default());
    Job::start(path.to_path_buf(), Ask::default(), analyzer, reads)
}

fn goes_on(path: &Path) -> String {
    ending(&Job::start(path.to_path_buf(), Ask { resume: true, ..Ask::default() }, fake(|_, _| Answer::Hears), reads))
}

/// Four of nine heard, and the disk goes: `scanned` before it goes on or not.
fn a_disk_that_goes_and_comes_back(scanned: bool) {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 9);
    closed_at_four(&path, Scope::default());
    let (there, gone) = (folder.path().join("m"), folder.path().join("gone"));
    std::fs::rename(&there, &gone).unwrap();
    if scanned {
        scan(&path);
    }
    for _ in 0..2 {
        assert_eq!(goes_on(&path), "away 0 0 5");
        let standing = progress(&Library::open(&path).unwrap(), false).unwrap();
        assert_eq!((standing.state, standing.away), (State::Away, 5));
        assert_eq!(last_run(&path).2, "interrupted");
    }
    std::fs::rename(&gone, &there).unwrap();
    scan(&path);
    assert_eq!(goes_on(&path), "done 5 0");
    assert_eq!((analyzed(&path).len(), state(&path)), (9, State::Finished));
    assert_eq!(goes_on(&path), "nothing");
}

#[test]
fn files_that_are_not_there_are_waited_for() {
    a_disk_that_goes_and_comes_back(false);
}

#[test]
fn a_folder_that_a_scan_could_not_reach_is_waited_for() {
    a_disk_that_goes_and_comes_back(true);
}

#[test]
fn with_one_folder_of_two_away_the_other_is_heard() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let other = folder.path().join("n");
    std::fs::create_dir(&other).unwrap();
    (5..=8).for_each(|id| add(&path, &other, id));
    std::fs::rename(folder.path().join("m"), folder.path().join("gone")).unwrap();
    assert_eq!(ending(&asks(&path, fake(|_, _| Answer::Hears))), "away 4 0 4");
    assert_eq!(analyzed(&path), [5, 6, 7, 8]);
}

#[test]
fn the_progress_does_not_run_to_the_end_on_a_disk_that_was_taken_away() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 9);
    let (there, gone) = (folder.path().join("m"), folder.path().join("gone"));
    let job = Job::start(path.clone(), Ask::default(), fake(|_, _| Answer::Hears), move |file: &Path| {
        let read = reads(file);
        if file.ends_with("4.flac") && there.exists() {
            std::fs::rename(&there, &gone).unwrap();
        }
        read
    });
    let events = heard(&job);
    assert!(matches!(events.last(), Some(Progress::Away { analyzed: 4, failed: 0, away: 5, .. })));
    let steps: Vec<(usize, usize)> = events.iter().filter_map(|event| match event {
        Progress::Advanced { done, total, .. } => Some((*done, *total)),
        _ => None,
    }).collect();
    assert_eq!(steps, [(1, 9), (2, 9), (3, 9), (4, 9)]);
}

#[test]
fn a_file_that_was_deleted_ends_the_wait_once_a_scan_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    std::fs::remove_file(folder.path().join("m/3.flac")).unwrap();
    assert_eq!(ending(&asks(&path, fake(|_, _| Answer::Hears))), "away 4 0 1");
    scan(&path);
    assert_eq!(goes_on(&path), "done 0 0");
    assert_eq!(state(&path), State::Finished);
}

#[test]
fn a_file_that_changes_while_it_is_heard_is_heard_another_time() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let base = path.clone();
    let analyzer = fake(move |track, _| {
        if track == 2 {
            Library::open_existing(&base).unwrap().connection().execute("UPDATE tracks SET duration_ms = 77000 WHERE id = 2", []).unwrap();
        }
        Answer::Hears
    });
    let order = analyzer.order.clone();
    assert_eq!(ending(&asks(&path, analyzer)), "away 4 0 1");
    assert_eq!(*order.lock().unwrap(), [1, 2, 3, 4, 5], "each once");
    assert_eq!(goes_on(&path), "done 1 0");
    assert_eq!(analyzed(&path), [1, 2, 3, 4, 5]);
}

#[test]
fn what_a_scan_adds_during_a_pass_is_heard_before_it_ends() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    let (base, there) = (path.clone(), folder.path().join("m"));
    let analyzer = fake(move |track, _| {
        if (3..=5).contains(&track) {
            add(&base, &there, track + 1);
        }
        Answer::Hears
    });
    assert_eq!(ending(&asks(&path, analyzer)), "done 6 0");
    assert_eq!(analyzed(&path), [1, 2, 3, 4, 5, 6]);
}

/// The last in the line ends the analyzer, which takes a while to be back.
#[test]
fn what_a_scan_adds_is_not_blamed_for_an_analyzer_that_ended_before() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    let (base, there) = (path.clone(), folder.path().join("m"));
    let analyzer = fake(move |track, _| {
        if track != 3 {
            return Answer::Hears;
        }
        add(&base, &there, 4);
        Answer::Ends(4)
    });
    assert_eq!(ending(&asks(&path, analyzer)), "done 3 1");
    assert_eq!(numbers(&path, "SELECT track_id FROM sonic_failures"), [3]);
}

#[test]
fn a_track_that_failed_once_does_not_hold_a_pass_nor_is_tried_twice_in_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    let analyzer = fake(|track, _| if track == 2 { Answer::Fails } else { Answer::Hears });
    let order = analyzer.order.clone();
    assert_eq!(ending(&asks(&path, analyzer)), "done 2 1");
    assert_eq!(*order.lock().unwrap(), [1, 2, 3]);
    assert_eq!((goes_on(&path), state(&path)), ("nothing".into(), State::Finished));
}

#[test]
fn a_track_two_passes_wait_for_is_counted_once() {
    let library = Library::in_memory().unwrap();
    let under = |folder: &str| Scope { folder: Some(folder.into()), only_played: false };
    let waits = |scope: Scope, away| {
        library.ask_sonic_pass(&scope).unwrap();
        library.leave_sonic_pass(&scope, away).unwrap();
        progress(&library, false).unwrap().away
    };
    assert_eq!(waits(under("/a/b"), 2), 2);
    assert_eq!(waits(under("/a"), 5), 5);
    assert_eq!(waits(under("/ab"), 3), 8);
    assert_eq!(waits(Scope::default(), 9), 9);
    library.ask_sonic_pass(&under("/c")).unwrap();
    let standing = progress(&library, false).unwrap();
    assert_eq!((standing.state, standing.away), (State::Interrupted, 0), "one of them can go on");
    library.pause_sonic_passes().unwrap();
    assert_eq!(progress(&library, false).unwrap().state, State::Paused);
}
