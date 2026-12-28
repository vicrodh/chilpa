//! Somebody else writes to the library for longer than a write waits: what
//! the listener said waits for its turn, and a stop outlives Chilpa closing.

use super::tests::{begin, follow, hearing, hears, standing, start, two_folders, under, NOTHING};
use super::*;
use crate::job::tests::{analyzed, asked, fake, gated, library, numbers, sound, Answer, Fake, Taken};
use crate::State;
use chilpa_library::Library;
use std::path::Path;
use std::time::{Duration, Instant};

/// Longer than a write waits, tried twice.
const LONG: Duration = Duration::from_millis(300);

/// Chilpa opens, with its plugins up.
fn opens(path: &Path) -> Desk {
    let mut desk = Desk::default();
    desk.go_on(path);
    desk
}

fn marked(path: &Path) -> bool {
    path.with_file_name("mood-stopped").exists()
}

fn paused(path: &Path) -> Vec<i64> {
    numbers(path, "SELECT paused FROM sonic_passes ORDER BY folder")
}

fn runs(path: &Path) -> i64 {
    numbers(path, "SELECT count(*) FROM analysis_runs")[0]
}

/// Looks at it for that long, as the window does.
fn looks(desk: &mut Desk, path: &Path, most: Duration) -> Vec<Progress> {
    let limit = Instant::now() + most;
    let mut said = Vec::new();
    while Instant::now() < limit {
        said.extend(desk.advance(true, start(path, hears())));
        std::thread::sleep(Duration::from_millis(2));
    }
    said
}

/// Everything waits for the listener, and nothing begins.
fn waits_for_them(path: &Path) {
    let before = runs(path);
    let mut desk = opens(path);
    assert!(follow(&mut desk, path, |_| false).is_empty());
    assert_eq!((runs(path), standing(path)), (before, State::Paused));
    assert!(paused(path).iter().all(|paused| *paused == 1));
    assert!(!marked(path));
}

/// I1.
#[test]
fn stopped_while_the_library_is_taken_it_waits_for_the_listener() {
    let (_folder, path, mut desk, go) = hearing();
    let taken = Taken::of(&path);
    desk.cancel(&path);
    go.send(()).unwrap();
    looks(&mut desk, &path, LONG);
    assert!(!desk.is_open(), "it does not wait for the library to leave");
    drop(taken);
    follow(&mut desk, &path, |_| false);
    // What is asked for after it has nothing to hear, and nothing else begins.
    assert!(desk.ask(&path, Scope { folder: Some("/nothing/here".into()), only_played: false }));
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 0"]);
    assert_eq!((paused(&path), standing(&path)), (vec![1], State::Paused));
    assert!(!marked(&path));
    drop(desk);
    waits_for_them(&path);
}

#[test]
fn stopped_and_closed_while_the_library_is_taken_it_waits_for_the_listener() {
    let (_folder, path) = two_folders();
    let taken = Taken::of(&path);
    let mut desk = opens(&path);
    desk.cancel(&path);
    let closing = Instant::now();
    drop(desk);
    assert!(closing.elapsed() < crate::job::LEAVE, "{:?}", closing.elapsed());
    drop(taken);
    waits_for_them(&path);
    assert!(analyzed(&path).is_empty());
}

/// Closed after each thing, with the library still taken and with it free
/// again. What was asked for and not written is lost with it taken, and never
/// what was stopped.
#[test]
fn closed_at_any_point_the_library_holds_what_was_said_last() {
    for (said, free) in [(1, false), (2, false), (3, false), (1, true), (2, true), (3, true)] {
        let (_folder, path) = two_folders();
        let taken = Taken::of(&path);
        let mut desk = Desk::default();
        desk.cancel(&path);
        if said > 1 {
            assert!(desk.ask(&path, Scope::default()));
        }
        if said > 2 {
            desk.cancel(&path);
        }
        if free {
            drop(taken);
            drop(desk);
        } else {
            drop(desk);
            drop(taken);
        }
        if said == 2 && free {
            assert_eq!(follow(&mut opens(&path), &path, |_| false), ["done 8"], "asked for after the stop");
        } else {
            waits_for_them(&path);
            assert!(analyzed(&path).is_empty(), "{said} {free}");
        }
    }
}

#[test]
fn asked_for_after_a_stop_that_waits_it_runs_and_is_not_paused() {
    let (_folder, path, mut desk, go) = hearing();
    let taken = Taken::of(&path);
    desk.cancel(&path);
    assert!(desk.ask(&path, Scope::default()));
    go.send(()).unwrap();
    let said = looks(&mut desk, &path, LONG);
    assert!(!said.iter().any(|event| !matches!(event, Progress::Moods | Progress::Cancelled)), "nothing goes wrong and nothing begins");
    assert!(!desk.is_open());
    drop(taken);
    let (analyzer, reached, go) = gated(1);
    begin(&mut desk, start(&path, analyzer));
    reached.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(paused(&path), [0]);
    go.send(()).unwrap();
    assert_eq!(follow(&mut desk, &path, |_| false).len(), 1);
    assert_eq!((analyzed(&path).len(), standing(&path)), (9, State::Finished));
}

/// Chilpa was closed on it.
#[test]
fn a_stop_of_another_session_is_of_what_was_there_and_not_of_what_is_asked_for_now() {
    let (folder, path) = two_folders();
    std::fs::write(path.with_file_name("mood-stopped"), b"").unwrap();
    // The plugins are not up yet.
    let mut desk = Desk::default();
    assert!(desk.ask(&path, under(&folder.path().join("m"))));
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 4"]);
    assert_eq!((analyzed(&path), paused(&path)), (vec![1, 2, 3, 4], vec![1]));
    drop(desk);
    waits_for_them(&path);
}

#[test]
fn asked_for_while_the_library_is_taken_it_waits_and_nothing_is_wrong() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let taken = Taken::of(&path);
    let mut desk = Desk::default();
    assert!(desk.ask(&path, Scope::default()));
    assert!(looks(&mut desk, &path, LONG).is_empty());
    assert_eq!(desk.doing(), Doing::Preparing { asked: true });
    drop(taken);
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 4"]);
}

/// Takes the library as a track is heard, and says so.
fn takes_at(path: &Path, track: usize) -> (Fake, std::sync::mpsc::Receiver<Taken>) {
    let (path, (give, taken)) = (path.to_path_buf(), std::sync::mpsc::channel());
    let give = std::sync::Mutex::new(give);
    (fake(move |_, at| {
        if at == track {
            give.lock().unwrap().send(Taken::of(&path)).unwrap();
        }
        Answer::Hears
    }), taken)
}

#[test]
fn a_pass_waits_for_a_library_that_is_taken_and_goes_on() {
    // In the middle, and with only the moods and the end left to write.
    for track in [2, 9] {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 10);
        let (analyzer, taken) = takes_at(&path, track);
        let mut desk = Desk::default();
        assert!(desk.ask(&path, Scope::default()));
        begin(&mut desk, start(&path, analyzer));
        let taken = taken.recv_timeout(Duration::from_secs(20)).unwrap();
        looks(&mut desk, &path, LONG);
        assert!(desk.is_open());
        drop(taken);
        assert_eq!(follow(&mut desk, &path, |_| false), ["done 10"]);
        let library = Library::open(&path).unwrap();
        assert_eq!(crate::moods_of(&library, &[10]).unwrap().get(&10).copied(), Some("mood.sad"));
    }
}

#[test]
fn a_pass_that_waits_for_the_library_leaves_when_chilpa_closes() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 10);
    let (analyzer, taken) = takes_at(&path, 2);
    let mut desk = Desk::default();
    assert!(desk.ask(&path, Scope::default()));
    begin(&mut desk, start(&path, analyzer));
    let taken = taken.recv_timeout(Duration::from_secs(20)).unwrap();
    looks(&mut desk, &path, Duration::from_millis(300));
    let closing = Instant::now();
    drop(desk);
    assert!(closing.elapsed() < crate::job::LEAVE, "{:?}", closing.elapsed());
    drop(taken);
    assert_eq!(follow(&mut opens(&path), &path, |_| false), ["done 8"], "the one it could not keep is heard again");
}

/// Has one table refuse to be written, for a reason that waiting does not
/// mend.
fn refuses(path: &Path, what: &str) {
    Library::open_existing(path).unwrap().connection().execute_batch(&format!("CREATE TRIGGER refuses BEFORE {what} BEGIN SELECT RAISE(ABORT, 'no room'); END")).unwrap();
}

fn mended(path: &Path) {
    Library::open_existing(path).unwrap().connection().execute_batch("DROP TRIGGER refuses").unwrap();
}

/// Minor 4.
#[test]
fn only_what_could_not_be_written_down_is_told_and_the_rest_begins() {
    for first in ["m", "n"] {
        let (folder, path) = two_folders();
        Library::open(&path).unwrap().connection().execute("DELETE FROM sonic_passes", []).unwrap();
        refuses(&path, "INSERT ON sonic_passes WHEN NEW.folder LIKE '%/m'");
        let mut desk = Desk::default();
        assert!(desk.ask(&path, under(&folder.path().join(first))));
        desk.follow(&path, under(&folder.path().join(if first == "m" { "n" } else { "m" })));
        let ended = follow(&mut desk, &path, |_| false);
        assert!(ended.len() == 2 && ended[0].starts_with("failed ") && ended[0].contains("no room"), "{ended:?}");
        assert_eq!((ended[1].as_str(), analyzed(&path)), ("done 4", vec![5, 6, 7, 8]));
        assert!(!desk.busy());
    }
}

/// Until what was said last is written, or cannot be.
fn written(desk: &Desk) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !desk.ledger.is_written() {
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The disk is full, say.
#[test]
fn a_stop_that_cannot_be_written_is_kept_until_it_can() {
    let (folder, path) = two_folders();
    refuses(&path, "UPDATE OF paused ON sonic_passes");
    let mut desk = opens(&path);
    desk.cancel(&path);
    written(&desk);
    assert!(follow(&mut desk, &path, |_| false).is_empty());
    assert!(marked(&path));
    desk.look_again();
    assert!(follow(&mut desk, &path, |_| false).is_empty());
    drop(desk);
    let mut desk = opens(&path);
    assert!(follow(&mut desk, &path, |_| false).is_empty());
    assert_eq!((runs(&path), paused(&path), marked(&path)), (0, vec![0, 0], true), "nothing begins while it stands");
    assert!(desk.ask(&path, under(&folder.path().join("m"))));
    let ended = follow(&mut desk, &path, |_| false);
    assert!(ended.len() == 1 && ended[0].contains("no room"), "{ended:?}");
    mended(&path);
    assert!(desk.ask(&path, under(&folder.path().join("m"))));
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 4"]);
    assert_eq!((paused(&path), marked(&path)), (vec![1], false));
}

/// Follows it with that analyzer until it has nothing to do.
fn heard_by(desk: &mut Desk, path: &Path, analyzer: impl Fn() -> Fake) -> usize {
    let limit = Instant::now() + Duration::from_secs(30);
    let mut failed = 0;
    while desk.doing() != NOTHING || desk.is_open() {
        assert!(Instant::now() < limit, "it never ended");
        failed += desk.advance(true, start(path, analyzer())).iter().filter(|event| matches!(event, Progress::Failed { .. })).count();
        std::thread::sleep(Duration::from_millis(2));
    }
    failed
}

/// Minor 1: each time it gives up on three more tracks.
#[test]
fn what_failed_is_not_tried_again_after_every_scan() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 30);
    asked(&path, &Scope::default());
    let fails = || fake(|_, _| Answer::Fails);
    let mut desk = opens(&path);
    assert_eq!(heard_by(&mut desk, &path, fails), 1);
    for _ in 0..6 {
        desk.look_again();
        assert_eq!(heard_by(&mut desk, &path, fails), 0);
    }
    assert_eq!((runs(&path), numbers(&path, "SELECT count(*) FROM sonic_failures")), (1, vec![3]));
    // Chilpa opens, or Moods is turned on.
    desk.go_on(&path);
    assert_eq!(heard_by(&mut desk, &path, fails), 1);
    assert_eq!(runs(&path), 2);
    // And the listener asks.
    assert!(desk.ask(&path, Scope::default()));
    assert_eq!(follow(&mut desk, &path, |_| false).len(), 1);
    assert_eq!(standing(&path), State::Finished);
}

/// Turned off in the middle and on again before anybody looked.
#[test]
fn told_to_go_on_before_its_failure_is_known_it_does() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    asked(&path, &Scope::default());
    let mut desk = opens(&path);
    begin(&mut desk, start(&path, fake(|_, _| Answer::TurnsOff)));
    let limit = Instant::now() + Duration::from_secs(20);
    while numbers(&path, "SELECT count(*) FROM analysis_runs WHERE state = 'failed'") != [1] {
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(5));
    }
    desk.go_on(&path);
    follow(&mut desk, &path, |_| false);
    assert_eq!((analyzed(&path).len(), standing(&path)), (5, State::Finished));
}

/// A track heard is not kept with a stop on its way, and nothing it says is
/// that the library is broken.
#[test]
fn stopped_while_it_waits_for_the_library_it_says_that_it_was_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let (analyzer, taken) = takes_at(&path, 1);
    let mut desk = Desk::default();
    assert!(desk.ask(&path, Scope::default()));
    begin(&mut desk, |ask| Job::start(path.clone(), ask, analyzer, sound));
    let taken = taken.recv_timeout(Duration::from_secs(20)).unwrap();
    looks(&mut desk, &path, Duration::from_millis(300));
    desk.cancel(&path);
    assert_eq!(follow(&mut desk, &path, |_| false), ["cancelled"]);
    drop(taken);
    drop(desk);
    waits_for_them(&path);
}

/// It was not written, and nobody waits for it any more. Asked for again, it
/// is told of again.
#[test]
fn what_could_not_be_written_down_and_was_stopped_is_told_as_stopped() {
    let (_folder, path) = two_folders();
    refuses(&path, "INSERT ON sonic_passes");
    let mut desk = Desk::default();
    assert!(desk.ask(&path, Scope::default()));
    written(&desk);
    desk.cancel(&path);
    let said = looks(&mut desk, &path, LONG);
    assert!(matches!(said[..], [Progress::Cancelled]), "{}", said.len());
    assert!(desk.ask(&path, Scope::default()));
    let ended = follow(&mut desk, &path, |_| false);
    assert!(ended.len() == 1 && ended[0].contains("no room"), "{ended:?}");
}

/// By whoever lets nobody read either.
#[test]
fn closed_while_the_library_cannot_even_be_opened_it_does_not_wait_for_it() {
    let (_folder, path) = two_folders();
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE").unwrap();
    let mut desk = Desk::default();
    desk.cancel(&path);
    let closing = Instant::now();
    drop(desk);
    assert!(closing.elapsed() < crate::job::LEAVE / 2, "{:?}", closing.elapsed());
    drop(other);
    waits_for_them(&path);
}

/// A track takes longer to hear than Chilpa to close. Its analyzer is ended,
/// and the track is not one that failed.
#[test]
fn closed_while_a_track_is_heard_it_leaves_with_the_analyzer_and_hears_it_another_time() {
    use crate::{Analyzer, Fault};
    use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc};
    struct Ends { ears: Fake, gone: Arc<AtomicBool>, hears: mpsc::Sender<()> }
    impl Analyzer for Ends {
        fn call(&self, method: &str, params: serde_json::Value, timeout: Duration) -> Result<serde_json::Value, Fault> {
            if method == "analysis.finish" {
                let _ = self.hears.send(());
                while !self.gone.load(Ordering::SeqCst) { std::thread::sleep(Duration::from_millis(2)); }
            }
            if self.gone.load(Ordering::SeqCst) { Err(Fault::Gone) } else { self.ears.call(method, params, timeout) }
        }
    }
    let (_folder, path) = two_folders();
    let (gone, (hears_one, hearing_one)) = (Arc::new(AtomicBool::new(false)), mpsc::channel());
    let mut desk = opens(&path);
    let limit = Instant::now() + Duration::from_secs(20);
    while hearing_one.try_recv().is_err() {
        assert!(Instant::now() < limit, "it never heard one");
        desk.advance(true, |ask| Job::start(path.clone(), ask, Ends { ears: fake(|_, _| Answer::Hears), gone: gone.clone(), hears: hears_one.clone() }, sound));
        std::thread::sleep(Duration::from_millis(2));
    }
    let closing = Instant::now();
    desk.leave();
    gone.store(true, Ordering::SeqCst);
    drop(desk);
    assert!(closing.elapsed() < crate::job::LEAVE / 2, "{:?}", closing.elapsed());
    assert!(analyzed(&path).is_empty());
    assert_eq!(numbers(&path, "SELECT count(*) FROM sonic_failures"), [0], "nor is it one that failed");
    // Another time every track is heard, that one as well.
    let mut desk = opens(&path);
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 4", "done 4"]);
}
