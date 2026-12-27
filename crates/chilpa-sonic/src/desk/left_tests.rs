//! What goes on after a pass that waits for a disk.

use super::tests::{begin, hears, standing, two_folders, NOTHING};
use super::*;
use crate::job::left_tests::{reads, scan};
use crate::job::tests::{analyzed, library};
use crate::State;
use std::path::Path;

/// Follows it with files that may not be there.
pub(super) fn ends(desk: &mut Desk, path: &Path) -> Vec<String> {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut ended = Vec::new();
    while desk.doing() != NOTHING || desk.is_open() {
        assert!(std::time::Instant::now() < limit && ended.len() < 9, "it goes round: {ended:?}");
        for event in desk.advance(true, |ask| Job::start(path.to_path_buf(), ask, hears(), reads)) {
            match event {
                Progress::Done { analyzed, .. } => ended.push(format!("done {analyzed}")),
                Progress::Away { analyzed, away, .. } => ended.push(format!("away {analyzed} {away}")),
                Progress::Failed { reason, .. } => ended.push(reason),
                _ => {}
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    ended
}

#[test]
fn a_pass_that_waits_for_a_disk_holds_no_other_back_and_goes_on_after_a_scan() {
    let (folder, path) = two_folders();
    let (there, gone) = (folder.path().join("m"), folder.path().join("gone"));
    std::fs::rename(&there, &gone).unwrap();
    let mut desk = Desk::default();
    desk.go_on(&path);
    assert_eq!(ends(&mut desk, &path), ["away 0 4", "done 4"]);
    assert_eq!((analyzed(&path), standing(&path)), (vec![5, 6, 7, 8], State::Away));
    // Another scan that finds nothing new asks once, and does not go round.
    scan(&path);
    desk.look_again();
    assert_eq!(ends(&mut desk, &path), ["away 0 4"]);
    std::fs::rename(&gone, &there).unwrap();
    scan(&path);
    desk.look_again();
    assert_eq!(ends(&mut desk, &path), ["done 4"]);
    assert_eq!((analyzed(&path).len(), standing(&path)), (8, State::Finished));
    desk.look_again();
    assert_eq!(desk.doing(), NOTHING, "nobody waits for a scan");
}

/// The scan ends before the pass does, and nothing else would tell it.
#[test]
fn a_scan_that_ends_during_a_pass_is_not_missed() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let (there, gone) = (folder.path().join("m"), folder.path().join("gone"));
    let (began, waiting) = std::sync::mpsc::channel();
    let (go, gate) = std::sync::mpsc::channel::<()>();
    let (began, gate) = (std::sync::Mutex::new(began), std::sync::Mutex::new(gate));
    let mut desk = Desk::default();
    assert!(desk.ask(&path, Scope::default()));
    std::fs::rename(&there, &gone).unwrap();
    begin(&mut desk, |ask| Job::start(path.clone(), ask, hears(), move |file: &Path| {
        let read = reads(file);
        if file.ends_with("4.flac") {
            // It was not there, and by the time that is known it is.
            began.lock().unwrap().send(()).unwrap();
            let _ = gate.lock().unwrap().recv();
        }
        read
    }));
    waiting.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
    scan(&path);
    desk.look_again();
    go.send(()).unwrap();
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while desk.is_open() {
        assert!(std::time::Instant::now() < limit);
        desk.advance(false, |_| unreachable!());
    }
    std::fs::rename(&gone, &there).unwrap();
    scan(&path);
    assert_eq!(ends(&mut desk, &path), ["done 4"]);
}

#[test]
fn what_waits_is_tried_again_when_the_listener_asks_and_when_chilpa_opens() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let (there, gone) = (folder.path().join("m"), folder.path().join("gone"));
    std::fs::rename(&there, &gone).unwrap();
    let mut desk = Desk::default();
    for _ in 0..2 {
        assert!(desk.ask(&path, Scope::default()));
        assert_eq!(ends(&mut desk, &path), ["away 0 4"]);
    }
    std::fs::rename(&gone, &there).unwrap();
    let mut desk = Desk::default();
    desk.go_on(&path);
    assert_eq!(ends(&mut desk, &path), ["done 4"]);
}
