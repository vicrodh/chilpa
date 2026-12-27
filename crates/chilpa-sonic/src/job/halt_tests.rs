//! Who stopped a pass, whatever comes after.

use super::tests::*;
use super::*;

/// m1.
#[test]
fn a_pass_stopped_by_the_listener_and_then_by_chilpa_was_stopped_by_the_listener() {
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
    assert_eq!(last_run(&path).2, "cancelled");
}
