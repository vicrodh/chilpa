//! The mark of a stop that cannot be taken away stops what was asked for until
//! then, once, and nothing that is asked for after it.

use super::tests::{begin, follow, start, two_folders, under};
use super::*;
use crate::job::tests::{analyzed, gated, numbers, Taken};
use crate::{progress, State};
use chilpa_library::Library;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn mark(path: &Path) -> PathBuf {
    path.with_file_name("mood-stopped")
}

fn paused(path: &Path) -> Vec<i64> {
    numbers(path, "SELECT paused FROM sonic_passes ORDER BY folder")
}

fn opens(path: &Path) -> Desk {
    let mut desk = Desk::default();
    desk.go_on(path);
    desk
}

/// Asks for one folder and then for the other, and follows both: the second
/// does not stop the first, nor any of them itself.
fn both_run(desk: &mut Desk, folder: &Path, path: &Path) {
    assert!(desk.ask(path, under(&folder.join("m"))));
    desk.follow(path, under(&folder.join("n")));
    let (analyzer, reached, go) = gated(1);
    begin(desk, start(path, analyzer));
    reached.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(paused(path), [0, 0]);
    go.send(()).unwrap();
    assert_eq!(follow(desk, path, |_| false), ["done 4", "done 4"]);
}

/// Nothing that was asked for begins, and it says so.
fn nothing_begins(path: &Path) {
    let runs = || numbers(path, "SELECT count(*) FROM analysis_runs");
    let before = runs();
    assert!(follow(&mut opens(path), path, |_| false).is_empty());
    assert_eq!(runs(), before);
    assert!(paused(path).iter().all(|paused| *paused == 1));
    assert_eq!(progress(&Library::open(path).unwrap(), false).unwrap().state, State::Paused);
}

/// Whatever is there with that name, it is nothing that Chilpa left.
#[test]
fn a_folder_with_the_name_of_the_mark_stops_nothing() {
    let (folder, path) = two_folders();
    std::fs::create_dir(mark(&path)).unwrap();
    std::fs::write(mark(&path).join("kept"), b"").unwrap();
    let mut desk = Desk::default();
    both_run(&mut desk, folder.path(), &path);
    // What is asked for and has not begun goes on when Chilpa opens.
    let library = Library::open(&path).unwrap();
    library.forget_sonic().unwrap();
    assert!(desk.ask(&path, Scope::default()));
    drop(desk);
    let mut desk = opens(&path);
    let (analyzer, reached, go) = gated(1);
    begin(&mut desk, start(&path, analyzer));
    reached.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(progress(&library, true).unwrap().state, State::Running);
    // And a stop is one, with nowhere to leave its mark.
    desk.cancel(&path);
    go.send(()).unwrap();
    drop(desk);
    nothing_begins(&path);
    assert!(mark(&path).join("kept").exists());
}

/// The disk is full, and there is nowhere to leave the mark.
#[test]
fn a_stop_that_can_be_written_nowhere_is_written_before_what_is_asked_for_next() {
    let (folder, path) = two_folders();
    std::fs::create_dir(mark(&path)).unwrap();
    let run = |sql: &str| Library::open_existing(&path).unwrap().connection().execute_batch(sql).unwrap();
    run("CREATE TRIGGER refuses BEFORE UPDATE OF paused ON sonic_passes BEGIN SELECT RAISE(ABORT, 'no room'); END");
    let mut desk = Desk::default();
    desk.cancel(&path);
    while !desk.ledger.is_written() {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(paused(&path), [0, 0]);
    run("DROP TRIGGER refuses");
    assert!(desk.ask(&path, under(&folder.path().join("m"))));
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 4"]);
    assert_eq!((analyzed(&path), paused(&path)), (vec![1, 2, 3, 4], vec![1]));
}

#[cfg(unix)]
mod locked {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// The folder of the library, where nothing can be created nor removed
    /// while this lives.
    struct Locked<'a> {
        folder: &'a Path,
        /// Or the log of the library would be created and removed there.
        _library: Library,
    }

    fn allow(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    impl<'a> Locked<'a> {
        fn new(folder: &'a Path, path: &Path) -> Self {
            let library = Library::open(path).unwrap();
            allow(folder, 0o555);
            assert!(std::fs::write(folder.join("other"), b"").is_err(), "this one may write anywhere");
            Self { folder, _library: library }
        }
    }

    impl Drop for Locked<'_> {
        fn drop(&mut self) {
            allow(self.folder, 0o755);
        }
    }

    #[test]
    fn a_mark_that_cannot_be_removed_is_of_one_stop() {
        let (folder, path) = two_folders();
        std::fs::write(mark(&path), b"").unwrap();
        let locked = Locked::new(folder.path(), &path);
        nothing_begins(&path);
        let mut desk = opens(&path);
        both_run(&mut desk, folder.path(), &path);
        let library = Library::open(&path).unwrap();
        library.forget_sonic().unwrap();
        // Asked for after it, it goes on when Chilpa opens.
        assert!(desk.ask(&path, Scope::default()));
        drop(desk);
        let mut desk = opens(&path);
        let (analyzer, reached, go) = gated(1);
        begin(&mut desk, start(&path, analyzer));
        reached.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(progress(&library, true).unwrap().state, State::Running);
        // Another stop is as good as the first, even with the library taken
        // until after Chilpa closes.
        let taken = Taken::of(&path);
        desk.cancel(&path);
        go.send(()).unwrap();
        drop(desk);
        drop(taken);
        assert_eq!(paused(&path), [0]);
        nothing_begins(&path);
        drop(locked);
        // Once it can be removed, the next stop does.
        let mut desk = Desk::default();
        desk.cancel(&path);
        drop(desk);
        assert!(!mark(&path).exists());
    }

    /// Nor written to: Chilpa remembers it while it is open.
    #[test]
    fn a_mark_that_cannot_be_touched_stops_once_while_chilpa_is_open() {
        let (folder, path) = two_folders();
        std::fs::write(mark(&path), b"").unwrap();
        allow(&mark(&path), 0o444);
        let _locked = Locked::new(folder.path(), &path);
        let mut desk = opens(&path);
        assert!(follow(&mut desk, &path, |_| false).is_empty());
        assert_eq!(paused(&path), [1, 1]);
        both_run(&mut desk, folder.path(), &path);
        // A stop after it is one as well.
        assert!(desk.ask(&path, Scope::default()));
        desk.cancel(&path);
        drop(desk);
        assert_eq!(paused(&path), [1]);
    }
}
