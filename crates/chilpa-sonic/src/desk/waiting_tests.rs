//! What is asked for, stopped or waited for while the passes know nothing of
//! it: the library does.

use super::left_tests::ends;
use super::tests::{away, begin, follow, hearing, standing, start, two_folders, under, NOTHING};
use super::*;
use crate::job::left_tests::{reads, scan};
use crate::job::tests::{analyzed, fake, gated, library, numbers, Answer};
use crate::{Analyzer, Fault, State};
use chilpa_library::Library;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Four tracks on a disk that is not there, and a pass that waits for it.
struct Waiting {
    folder: tempfile::TempDir,
    path: PathBuf,
    desk: Desk,
}

impl Waiting {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 4);
        std::fs::rename(folder.path().join("m"), folder.path().join("gone")).unwrap();
        let mut desk = Desk::default();
        assert!(desk.ask(&path, Scope::default()));
        assert_eq!(ends(&mut desk, &path), ["away 0 4"]);
        Self { folder, path, desk }
    }

    /// The disk is back, and a scan finds it.
    fn back(&mut self) {
        std::fs::rename(self.folder.path().join("gone"), self.folder.path().join("m")).unwrap();
        scan(&self.path);
        self.desk.look_again();
    }
}

fn paused(path: &Path) -> Vec<i64> {
    numbers(path, "SELECT paused FROM sonic_passes")
}

/// Until what the listener said is written, with nothing of it to begin.
fn written(desk: &mut Desk, path: &Path, wanted: &[i64]) {
    let limit = Instant::now() + Duration::from_secs(20);
    while paused(path) != wanted {
        assert!(Instant::now() < limit, "it was never written: {:?}", paused(path));
        desk.advance(false, |_| unreachable!("it is not free"));
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// B1.
#[test]
fn stopped_while_it_waits_for_a_disk_and_the_tempo_runs_it_waits_for_the_listener() {
    for folder_added in [false, true] {
        let mut waiting = Waiting::new();
        if folder_added {
            waiting.desk.add_folder("/new");
            assert!(waiting.desk.next_folder(true).is_some());
        } else {
            waiting.desk.make_way();
        }
        waiting.desk.cancel(&waiting.path);
        written(&mut waiting.desk, &waiting.path, &[1]);
        waiting.back();
        assert!(ends(&mut waiting.desk, &waiting.path).is_empty());
        assert_eq!((analyzed(&waiting.path), standing(&waiting.path)), (vec![], State::Paused));
    }
}

#[test]
fn stopped_while_it_waits_for_a_disk_it_does_not_begin_when_chilpa_opens() {
    let mut waiting = Waiting::new();
    waiting.desk.cancel(&waiting.path);
    waiting.desk = Desk::default();
    waiting.desk.go_on(&waiting.path);
    waiting.back();
    assert!(ends(&mut waiting.desk, &waiting.path).is_empty());
    assert_eq!((analyzed(&waiting.path), standing(&waiting.path)), (vec![], State::Paused));
}

/// Minor 2: the plugins are not up yet.
#[test]
fn stopped_before_anything_was_told_to_go_on_it_waits_for_the_listener() {
    let (_folder, path) = two_folders();
    let mut desk = Desk::default();
    desk.cancel(&path);
    desk.go_on(&path);
    assert!(follow(&mut desk, &path, |_| false).is_empty());
    assert_eq!((analyzed(&path), paused(&path)), (vec![], vec![1, 1]));
}

struct Off;

impl Analyzer for Off {
    fn call(&self, _: &str, _: serde_json::Value, _: Duration) -> Result<serde_json::Value, Fault> {
        Err(Fault::Off)
    }
}

/// Follows it with the analyzer turned off, and says how often it tried.
fn tries(desk: &mut Desk, path: &Path) -> usize {
    let limit = Instant::now() + Duration::from_secs(20);
    let mut tries = 0;
    while desk.doing() != NOTHING || desk.is_open() {
        assert!(Instant::now() < limit && tries < 9, "it goes round");
        let said = desk.advance(true, |ask| {
            tries += 1;
            Job::start(path.to_path_buf(), ask, Off, reads)
        });
        assert!(!said.iter().any(|event| matches!(event, Progress::Failed { .. } | Progress::Skipped | Progress::Cancelled)), "nobody asked now");
        std::thread::sleep(Duration::from_millis(2));
    }
    tries
}

/// Minor 1.
#[test]
fn a_look_while_the_analyzer_is_off_does_not_forget_what_waits() {
    let mut waiting = Waiting::new();
    waiting.desk.look_again();
    assert_eq!(tries(&mut waiting.desk, &waiting.path), 1);
    waiting.back();
    assert_eq!(ends(&mut waiting.desk, &waiting.path), ["done 4"]);
    assert_eq!((analyzed(&waiting.path).len(), standing(&waiting.path)), (4, State::Finished));
}

/// The same with nothing that waits for a disk: Chilpa opens with the
/// analyzer off.
#[test]
fn what_could_not_go_on_with_the_analyzer_off_does_at_the_next_look() {
    let (_folder, path) = two_folders();
    let mut desk = Desk::default();
    desk.go_on(&path);
    assert_eq!(tries(&mut desk, &path), 1);
    desk.look_again();
    assert_eq!(ends(&mut desk, &path), ["done 4", "done 4"]);
    desk.look_again();
    assert_eq!(desk.doing(), NOTHING, "the library said that nothing is left");
}

#[test]
fn one_that_fails_at_a_look_does_not_lose_the_other_that_waits() {
    let (folder, path) = two_folders();
    for name in ["m", "n"] {
        std::fs::rename(folder.path().join(name), folder.path().join(format!("{name}.gone"))).unwrap();
    }
    let mut desk = Desk::default();
    desk.go_on(&path);
    assert_eq!(ends(&mut desk, &path), ["away 0 4", "away 0 4"]);
    for name in ["m", "n"] {
        std::fs::rename(folder.path().join(format!("{name}.gone")), folder.path().join(name)).unwrap();
    }
    scan(&path);
    desk.look_again();
    begin(&mut desk, |ask| Job::start(path.clone(), ask, fake(|_, _| Answer::TurnsOff), reads));
    assert_eq!(ends(&mut desk, &path), [chilpa_i18n::t("Mood was turned off or removed.")]);
    desk.look_again();
    assert_eq!(ends(&mut desk, &path), ["done 4"], "the other");
    // A scan does not turn the analyzer on, and whoever does says so.
    desk.go_on(&path);
    assert_eq!(ends(&mut desk, &path), ["done 4"]);
    assert_eq!((analyzed(&path).len(), standing(&path)), (8, State::Finished));
}

/// What the listener stopped is still in the middle of a read.
#[test]
fn asked_for_again_right_after_a_stop_it_is_heard() {
    let (_folder, path, mut desk, go) = hearing();
    desk.cancel(&path);
    assert!(desk.ask(&path, Scope::default()), "what they stopped is in nobody's way");
    assert!(!desk.ask(&path, Scope::default()), "and what they asked for is");
    for _ in 0..50 {
        desk.advance(true, |_| unreachable!("the one before is there yet"));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(desk.doing(), Doing::Preparing { asked: true });
    go.send(()).unwrap();
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 5"]);
    assert_eq!((analyzed(&path).len(), standing(&path)), (9, State::Finished));
}

/// M7. Somebody else writes to the library for a while.
#[test]
fn asked_for_again_it_does_not_begin_before_the_stop_is_written() {
    let mut waiting = Waiting::new();
    let (path, desk) = (waiting.path.clone(), &mut waiting.desk);
    let other = Library::open(&path).unwrap();
    other.connection().execute_batch("BEGIN IMMEDIATE").unwrap();
    desk.cancel(&path);
    assert!(desk.ask(&path, Scope::default()));
    for _ in 0..100 {
        desk.advance(true, |_| panic!("the stop is not written yet"));
        std::thread::sleep(Duration::from_millis(5));
    }
    other.connection().execute_batch("ROLLBACK").unwrap();
    // It hears one, and what was written of it by then is what stays.
    std::fs::rename(waiting.folder.path().join("gone"), waiting.folder.path().join("m")).unwrap();
    let (analyzer, reached, go) = gated(1);
    begin(desk, start(&path, analyzer));
    reached.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(paused(&path), [0]);
    go.send(()).unwrap();
    assert_eq!(follow(desk, &path, |_| false), ["done 4"]);
}

/// M16. The moods are worked out with nothing left to hear, and a scan adds a
/// track meanwhile.
#[test]
fn a_track_that_comes_while_the_moods_are_worked_out_is_heard_and_in_them() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 10);
    Library::open(&path).unwrap().connection().execute_batch(
        "CREATE TRIGGER comes AFTER INSERT ON sonic_moods
         WHEN (SELECT count(*) FROM sonic_results) = 10 AND NOT EXISTS (SELECT 1 FROM tracks WHERE id = 11)
         BEGIN INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at)
             SELECT 11, source_id, '/m/11.flac', 'Track 11', 'Artist 11', 110000, 1 FROM tracks WHERE id = 1; END").unwrap();
    let mut desk = Desk::default();
    assert!(desk.ask(&path, Scope::default()));
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 11"]);
    let library = Library::open(&path).unwrap();
    assert_eq!(crate::moods_of(&library, &[11]).unwrap().get(&11).copied(), Some("mood.sad"));
}

/// Nothing begins that the library does not know was asked for, and what it
/// did know of is not forgotten for that.
#[test]
fn what_could_not_be_written_down_is_told_and_does_not_begin() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let rename = |from: &str, to: &str| Library::open_existing(&path).unwrap().connection().execute_batch(&format!("ALTER TABLE {from} RENAME TO {to}")).unwrap();
    rename("sonic_passes", "elsewhere");
    let mut desk = Desk::default();
    assert!(desk.ask(&path, Scope::default()));
    let ended = follow(&mut desk, &path, |_| false);
    assert!(ended.len() == 1 && ended[0].starts_with("failed ") && ended[0].contains("sonic_passes"), "{ended:?}");
    assert!(!desk.busy() && analyzed(&path).is_empty());
    rename("elsewhere", "sonic_passes");
    assert!(desk.ask(&path, Scope::default()));
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 4"]);
}

/// A pass over everything takes out all that was asked for, with one that has
/// not had its turn. Chilpa may close in the middle of that one.
#[test]
fn what_waits_for_its_turn_is_still_asked_for_after_a_pass_over_everything() {
    let (folder, path, mut desk, go) = hearing();
    let added = under(&folder.path().join("m"));
    desk.follow(&path, added.clone());
    go.send(()).unwrap();
    let limit = Instant::now() + Duration::from_secs(20);
    while desk.is_open() {
        assert!(Instant::now() < limit);
        desk.advance(false, |_| unreachable!("it is not free"));
        std::thread::sleep(Duration::from_millis(2));
    }
    begin(&mut desk, start(&path, away()));
    let asked: Vec<Scope> = Library::open(&path).unwrap().sonic_passes().unwrap().into_iter().map(|asked| asked.scope).collect();
    assert_eq!(asked, [added]);
}

/// Another runs meanwhile, and leaves for the next look what it does not end.
#[test]
fn a_look_while_another_runs_is_of_what_waits_as_well() {
    let mut waiting = Waiting::new();
    let (path, desk) = (waiting.path.clone(), &mut waiting.desk);
    let other = waiting.folder.path().join("n");
    std::fs::create_dir(&other).unwrap();
    (5..=9).for_each(|id| crate::job::tests::add(&path, &other, id));
    assert!(desk.ask(&path, under(&other)));
    let (reached, stopped) = std::sync::mpsc::channel();
    let (go, gate) = std::sync::mpsc::channel::<()>();
    let (reached, gate) = (std::sync::Mutex::new(reached), std::sync::Mutex::new(gate));
    begin(desk, start(&path, fake(move |_, _| {
        reached.lock().unwrap().send(()).unwrap();
        let _ = gate.lock().unwrap().recv();
        Answer::TurnsOff
    })));
    stopped.recv_timeout(Duration::from_secs(20)).unwrap();
    waiting.back();
    go.send(()).unwrap();
    let ended = ends(&mut waiting.desk, &path);
    assert_eq!(ended.len(), 2, "{ended:?}");
    assert_eq!(ended[1], "done 9", "the whole library, that waited");
}

/// The disk is back, and the listener asks before a scan knows.
#[test]
fn what_the_listener_asks_for_does_not_wait_any_more() {
    let mut waiting = Waiting::new();
    std::fs::rename(waiting.folder.path().join("gone"), waiting.folder.path().join("m")).unwrap();
    let (path, desk) = (waiting.path.clone(), &mut waiting.desk);
    assert!(desk.ask(&path, Scope::default()));
    let (analyzer, reached, go) = gated(1);
    begin(desk, start(&path, analyzer));
    reached.recv_timeout(Duration::from_secs(20)).unwrap();
    // A folder goes first.
    desk.make_way();
    go.send(()).unwrap();
    assert_eq!(ends(desk, &path), ["done 2"]);
    assert_eq!((analyzed(&path).len(), standing(&path)), (4, State::Finished));
}

/// Nobody comes back from where that analyzer is, for a minute.
#[test]
fn what_follows_the_tempo_does_not_wait_for_one_that_nobody_asked_for() {
    let (folder, path) = two_folders();
    let mut desk = Desk::default();
    desk.go_on(&path);
    begin(&mut desk, start(&path, away()));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(desk.doing(), Doing::Preparing { asked: false });
    desk.follow(&path, under(&folder.path().join("n")));
    assert_eq!(ends(&mut desk, &path), ["done 4", "done 4"]);
}

/// The analyzer is back: what stopped for want of it goes on, and what failed
/// with it there does not.
#[test]
fn what_stopped_for_want_of_the_analyzer_goes_on_when_it_is_back() {
    for (answer, goes_on) in [(Answer::TurnsOff, true), (Answer::Fails, false)] {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 40);
        let mut desk = Desk::default();
        assert!(desk.ask(&path, Scope::default()));
        let fails = matches!(answer, Answer::Fails);
        begin(&mut desk, start(&path, fake(move |_, _| if fails { Answer::Fails } else { Answer::TurnsOff })));
        assert_eq!(ends(&mut desk, &path).len(), 1);
        desk.look_again();
        assert!(ends(&mut desk, &path).is_empty(), "a scan is not for either");
        desk.back(&path);
        assert_eq!(!ends(&mut desk, &path).is_empty(), goes_on);
        desk.go_on(&path);
        ends(&mut desk, &path);
        assert_eq!(standing(&path), State::Finished, "Moods turned on is for both");
    }
}

#[test]
fn the_analyzer_back_does_not_spend_the_last_try_of_a_track() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let mut desk = Desk::default();
    let hears = |desk: &mut Desk| {
        begin(desk, start(&path, fake(|track, _| if track == 2 { Answer::Fails } else { Answer::Hears })));
        ends(desk, &path)
    };
    assert!(desk.ask(&path, Scope::default()));
    assert_eq!(hears(&mut desk), ["done 4"]);
    let tries = || numbers(&path, "SELECT attempts FROM sonic_failures");
    assert_eq!(tries(), [1]);
    desk.back(&path);
    desk.follow(&path, Scope::default());
    hears(&mut desk);
    assert_eq!((tries(), analyzed(&path).len()), (vec![1], 4));
    desk.go_on(&path);
    desk.follow(&path, Scope::default());
    hears(&mut desk);
    assert_eq!(tries(), [2], "opening Chilpa does");
}
