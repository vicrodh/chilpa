//! What a stop stops.

use super::tests::{follow, hearing, standing, two_folders, NOTHING};
use super::*;
use crate::job::tests::{analyzed, numbers};
use crate::State;
use chilpa_library::Library;
use std::path::Path;
/// Chilpa opens again: nothing begins, and everything waits for the listener.
fn nothing_goes_on(path: &Path) {
    let runs = numbers(path, "SELECT count(*) FROM analysis_runs");
    let mut desk = Desk::default();
    desk.go_on();
    assert!(follow(&mut desk, path, |_| false).is_empty());
    assert_eq!((numbers(path, "SELECT count(*) FROM analysis_runs"), standing(path)), (runs, State::Paused));
    assert!(numbers(path, "SELECT paused FROM sonic_passes").iter().all(|paused| *paused == 1));
}

/// m1.
#[test]
fn stopped_and_then_closed_it_waits_for_the_listener() {
    let (_folder, path, mut desk, go) = hearing();
    desk.cancel(&path);
    go.send(()).unwrap();
    drop(desk);
    nothing_goes_on(&path);
}

/// m2.
#[test]
fn stopped_and_then_a_folder_is_added_it_waits_for_the_listener() {
    let (_folder, path, mut desk, go) = hearing();
    desk.cancel(&path);
    desk.add_folder("/new");
    assert!(desk.next_folder(true).is_some());
    go.send(()).unwrap();
    follow(&mut desk, &path, |_| false);
    nothing_goes_on(&path);
}

/// And the other way round: on its way out, or gone already with only the
/// tempo analysis running. A stop then is of both.
#[test]
fn stopped_while_a_folder_goes_first_it_waits_for_the_listener() {
    for left in [false, true] {
        let (_folder, path, mut desk, go) = hearing();
        desk.add_folder("/new");
        assert!(desk.next_folder(true).is_some());
        if left {
            go.send(()).unwrap();
            while desk.is_open() {
                desk.advance(false, |_| unreachable!("the tempo analysis runs"));
            }
            assert_eq!(standing(&path), State::Interrupted);
        }
        desk.cancel(&path);
        if !left {
            go.send(()).unwrap();
        }
        assert_eq!(desk.doing(), NOTHING);
        assert!(follow(&mut desk, &path, |_| false).is_empty());
        drop(desk);
        nothing_goes_on(&path);
    }
}

#[test]
fn a_stop_is_of_everything_that_was_to_go_on() {
    let (_folder, path) = two_folders();
    let mut desk = Desk::default();
    desk.go_on();
    desk.cancel(&path);
    assert!(follow(&mut desk, &path, |_| false).is_empty());
    drop(desk);
    nothing_goes_on(&path);
    assert!(analyzed(&path).is_empty());
    // What is asked for after a stop is not stopped by it.
    let mut desk = Desk::default();
    desk.go_on();
    desk.cancel(&path);
    assert!(desk.ask(Scope::default()));
    assert_eq!(follow(&mut desk, &path, |_| false), ["done 8"]);
    // And with nothing going on there is nothing to stop.
    Library::open(&path).unwrap().ask_sonic_pass(&Scope::default()).unwrap();
    desk.cancel(&path);
    drop(desk);
    assert_eq!(numbers(&path, "SELECT paused FROM sonic_passes"), [0]);
}
