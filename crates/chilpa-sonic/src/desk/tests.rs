use super::*;
use crate::job::tests::{add, analyzed, fake, gated, library, sound, Answer, Fake};
use crate::{progress, State};
use chilpa_library::Library;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const NOTHING: Doing = Doing::Nothing;

pub(super) fn under(folder: &Path) -> Scope {
    Scope { folder: Some(folder.to_str().unwrap().into()), only_played: false }
}

pub(super) fn start(path: &Path, analyzer: Fake) -> impl FnOnce(Ask) -> Job {
    let path = path.to_path_buf();
    move |ask| Job::start(path, ask, analyzer, sound)
}

pub(super) fn hears() -> Fake {
    fake(|_, _| Answer::Hears)
}

/// Nobody comes back from there.
pub(super) fn away() -> Fake {
    let away = hears();
    *away.away.lock().unwrap() = usize::MAX;
    away
}

/// Follows it, free, until it has nothing to do or `until` says so. Gives how
/// each pass ended.
pub(super) fn follow(desk: &mut Desk, path: &Path, until: impl Fn(&Desk) -> bool) -> Vec<String> {
    let limit = Instant::now() + Duration::from_secs(30);
    let mut ended = Vec::new();
    while desk.doing() != NOTHING || desk.is_open() {
        if until(desk) {
            break;
        }
        assert!(Instant::now() < limit, "it never ended: {:?}", desk.doing());
        for event in desk.advance(true, start(path, hears())) {
            match event {
                Progress::Away { analyzed, away, .. } => ended.push(format!("away {analyzed} {away}")),
                Progress::Done { analyzed, .. } => ended.push(format!("done {analyzed}")),
                Progress::Cancelled => ended.push("cancelled".into()),
                Progress::Failed { reason, .. } => ended.push(format!("failed {reason}")),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    ended
}

/// Has the next one begin, once what was asked for is written.
pub(super) fn begin(desk: &mut Desk, start: impl FnOnce(Ask) -> Job) {
    let limit = Instant::now() + Duration::from_secs(20);
    let mut start = Some(start);
    while !desk.is_open() {
        assert!(Instant::now() < limit, "it never began: {:?}", desk.doing());
        desk.advance(true, |ask| start.take().unwrap()(ask));
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) fn standing(path: &Path) -> State {
    progress(&Library::open(path).unwrap(), false).unwrap().state
}

/// A library of nine, a pass over it stopped at the fourth track, and what
/// lets that one go.
pub(super) fn hearing() -> (tempfile::TempDir, PathBuf, Desk, std::sync::mpsc::Sender<()>) {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 9);
    let (analyzer, waiting, go) = gated(3);
    let mut desk = Desk::default();
    assert!(desk.ask(&path, Scope::default()));
    assert_eq!(desk.doing(), Doing::Preparing { asked: true });
    begin(&mut desk, start(&path, analyzer));
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    desk.advance(true, |_| unreachable!());
    assert_eq!(desk.doing(), Doing::Hearing);
    (folder, path, desk, go)
}

/// Finding 4.
#[test]
fn a_folder_just_added_goes_first_and_the_library_goes_on_after_it() {
    let (folder, path, mut desk, go) = hearing();
    assert!(!desk.ask(&path, Scope::default()), "one is going already");
    let added = folder.path().join("m");
    desk.add_folder(added.to_str().unwrap());
    assert_eq!(desk.next_folder(false), None, "a scan or another tempo analysis runs");
    assert_eq!(desk.doing(), Doing::Hearing, "and nothing is interrupted for that");
    assert_eq!(desk.next_folder(true).as_deref(), added.to_str());
    assert_eq!(desk.doing(), Doing::Preparing { asked: false });
    go.send(()).unwrap();
    // Its tempo is analyzed meanwhile.
    let limit = Instant::now() + Duration::from_secs(20);
    while desk.is_open() {
        assert!(Instant::now() < limit);
        let said = desk.advance(false, |_| unreachable!("the tempo analysis runs"));
        assert!(said.iter().all(|event| matches!(event, Progress::Moods)), "nobody stopped it");
    }
    assert_eq!(standing(&path), State::Interrupted, "it is not paused");
    // One file of the library is not in that folder.
    std::fs::write(folder.path().join("9.flac"), b"").unwrap();
    Library::open(&path).unwrap().connection().execute("UPDATE tracks SET external_id = ?1 WHERE id = 9", [folder.path().join("9.flac").to_str().unwrap()]).unwrap();
    desk.follow(&path, under(&added));
    assert_eq!(desk.doing(), Doing::Preparing { asked: true });
    let ended = follow(&mut desk, &path, |_| false);
    assert_eq!(ended, ["done 4", "done 1"], "the folder, and then the rest of the library");
    assert_eq!((analyzed(&path).len(), standing(&path)), (9, State::Finished));
}

#[test]
fn every_folder_added_is_analyzed_once_in_the_order_they_came() {
    let mut desk = Desk::default();
    ["/a", "/b", "/a"].iter().for_each(|folder| desk.add_folder(folder));
    assert_eq!(desk.folders(), ["/a", "/b"]);
    assert_eq!([desk.next_folder(true), desk.next_folder(true), desk.next_folder(true)], [Some("/a".into()), Some("/b".into()), None]);
}

#[test]
fn one_that_goes_on_by_itself_gives_way_to_what_the_listener_asks() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let library = Library::open(&path).unwrap();
    library.ask_sonic_pass(&under(&folder.path().join("m"))).unwrap();
    let mut desk = Desk::default();
    desk.go_on(&path);
    begin(&mut desk, start(&path, away()));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(desk.doing(), Doing::Preparing { asked: false });
    assert!(desk.ask(&path, Scope { folder: None, only_played: true }));
    assert_eq!(desk.doing(), Doing::Preparing { asked: true });
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 0", "done 5"], "what was asked, and then what was left");
    assert!(library.sonic_passes().unwrap().is_empty());
}

#[test]
fn what_the_listener_stops_waits_for_them_even_before_its_turn() {
    // While it hears.
    let (_folder, path, mut desk, go) = hearing();
    desk.cancel(&path);
    go.send(()).unwrap();
    assert_eq!(follow(&mut desk, &path, |_| false), ["cancelled"]);
    assert_eq!((standing(&path), desk.doing()), (State::Paused, NOTHING));
    // Before the one that makes way for it has left.
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let library = Library::open(&path).unwrap();
    let mut desk = Desk::default();
    library.ask_sonic_pass(&under(folder.path())).unwrap();
    desk.go_on(&path);
    begin(&mut desk, start(&path, away()));
    assert!(desk.ask(&path, Scope::default()));
    desk.cancel(&path);
    assert_eq!(desk.doing(), NOTHING);
    assert_eq!(follow(&mut desk, &path, |_| false), ["cancelled"], "it is told once");
    drop(desk);
    let left: Vec<(bool, bool)> = library.sonic_passes().unwrap().iter().map(|asked| (asked.scope == Scope::default(), asked.paused)).collect();
    assert!(left.contains(&(true, true)), "it was asked for, and waits: {left:?}");
    assert!(analyzed(&path).is_empty());
}

/// Two folders of four tracks, `m` and `n`, and a pass asked for over each.
pub(super) fn two_folders() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let other = folder.path().join("n");
    std::fs::create_dir(&other).unwrap();
    (5..=8).for_each(|id| add(&path, &other, id));
    let library = Library::open(&path).unwrap();
    for (at, name) in ["m", "n"].into_iter().enumerate() {
        library.ask_sonic_pass(&under(&folder.path().join(name))).unwrap();
        library.connection().execute("UPDATE sonic_passes SET asked_at = ?1 WHERE folder LIKE '%' || ?2", rusqlite::params![at as i64, format!("/{name}")]).unwrap();
    }
    (folder, path)
}
