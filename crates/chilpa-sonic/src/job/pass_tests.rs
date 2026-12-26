//! What was asked for outlives how it went.

use super::tests::*;
use super::*;
use crate::{progress, State};

fn resume(path: &Path) -> Job {
    Job::start(path.to_path_buf(), Ask { resume: true, ..Ask::default() }, fake(|_, _| Answer::Hears), sound)
}

fn state(path: &Path) -> State {
    progress(&Library::open(path).unwrap()).unwrap().state
}

/// Stops a pass at its fourth track, as Chilpa does when it closes.
fn closed_at_four(path: &Path, scope: Scope) {
    let (analyzer, waiting, go) = gated(3);
    let job = Job::start(path.to_path_buf(), Ask { scope, ..Ask::default() }, analyzer, sound);
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        go.send(()).unwrap();
    });
    drop(job);
}

/// N11: an analyzer that is not back yet, and the listener changes their mind.
#[test]
fn a_pass_cancelled_while_it_is_prepared_waits_for_the_listener() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    closed_at_four(&path, Scope::default());
    let away = fake(|_, _| Answer::Hears);
    *away.away.lock().unwrap() = usize::MAX;
    let job = Job::start(path.clone(), Ask::default(), away, sound);
    std::thread::sleep(Duration::from_millis(300));
    job.cancel();
    assert_eq!(ending(&job), "cancelled");
    assert_eq!(ending(&resume(&path)), "nothing", "it starts by itself");
    assert_eq!((state(&path), analyzed(&path).len()), (State::Paused, 4));
}

/// N10: the whole library was left in the middle, and a folder ended since.
#[test]
fn a_folder_that_ended_does_not_hide_the_library_that_did_not() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 9);
    closed_at_four(&path, Scope::default());
    let nothing = Scope { folder: Some("/nothing/here".into()), only_played: false };
    let job = Job::start(path.clone(), Ask { scope: nothing, ..Ask::default() }, fake(|_, _| Answer::Hears), sound);
    assert_eq!(ending(&job), "done 0 0");
    assert_eq!(state(&path), State::Interrupted, "and not finished");
    assert_eq!(ending(&resume(&path)), "done 5 0");
    assert_eq!((analyzed(&path).len(), state(&path)), (9, State::Finished));
    assert_eq!(ending(&resume(&path)), "nothing");
}

/// N10: "Only what I've played".
#[test]
fn going_on_hears_only_what_was_asked_for() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 9);
    Library::open(&path).unwrap().connection().execute("INSERT INTO track_rollup (track_id, plays) VALUES (1, 9), (2, 8), (3, 7), (4, 6), (5, 5), (6, 4)", []).unwrap();
    closed_at_four(&path, Scope { folder: None, only_played: true });
    assert_eq!(ending(&resume(&path)), "done 2 0");
    assert_eq!(analyzed(&path), [1, 2, 3, 4, 5, 6]);
}
