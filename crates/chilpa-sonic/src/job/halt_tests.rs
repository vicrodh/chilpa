//! Who stopped a pass, whatever comes after.

use super::pass_tests::{resume, state};
use super::tests::*;
use super::*;
use crate::State;

/// m1.
#[test]
fn a_pass_stopped_by_the_listener_and_then_by_chilpa_waits_for_the_listener() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 9);
    let (analyzer, waiting, go) = gated(3);
    let job = start(&path, analyzer);
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    job.cancel();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        go.send(()).unwrap();
    });
    drop(job);
    assert_eq!((ending(&resume(&path)), state(&path)), ("nothing".into(), State::Paused));
    assert_eq!(last_run(&path).2, "cancelled");
}

#[test]
fn a_stop_is_written_down_before_a_read_that_takes_longer_than_closing_waits() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    let (reached, waiting) = channel();
    let reached = Mutex::new(reached);
    let job = Job::start(path.clone(), Ask::default(), fake(|_, _| Answer::Hears), move |file: &Path| {
        let _ = reached.lock().unwrap().send(());
        std::thread::sleep(LEAVE * 3);
        sound(file)
    });
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    job.cancel();
    drop(job);
    assert_eq!((ending(&resume(&path)), state(&path)), ("nothing".into(), State::Paused));
}
