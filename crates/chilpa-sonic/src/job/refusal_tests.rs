//! What an analyzer says when it does not take a track, and why it cannot
//! work.

use super::tests::*;
use super::*;
use serde_json::Value;
use std::collections::HashMap;

/// A plugin that answers `finish` with an error and its reason, while `errs`
/// says so for the track and how many times it came.
struct Reasons<F>(Fake, F, Mutex<HashMap<i64, usize>>);

impl<F: Fn(i64, usize) -> Option<&'static str> + Send + Sync> Analyzer for Reasons<F> {
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault> {
        if method == "analysis.finish" {
            let track: i64 = params["stream"].as_str().unwrap().parse().unwrap();
            let mut came = self.2.lock().unwrap();
            let times = came.entry(track).or_default();
            *times += 1;
            if let Some(reason) = (self.1)(track, *times) {
                return Err(Fault::told((!reason.is_empty()).then_some(reason), format!("because {reason}")));
            }
        }
        self.0.call(method, params, timeout)
    }
}

fn reasons(path: &Path, patience: Duration, errs: impl Fn(i64, usize) -> Option<&'static str> + Send + Sync + 'static) -> Job {
    let analyzer = Reasons(fake(|_, _| Answer::Hears), errs, Mutex::default());
    Job::start_with(path.to_path_buf(), Ask::default(), Box::new(analyzer), Box::new(sound), patience)
}

fn failures(path: &Path) -> Vec<i64> {
    numbers(path, "SELECT track_id FROM sonic_failures ORDER BY 1")
}

#[test]
fn a_track_the_analyzer_had_no_room_for_is_heard_later_and_not_blamed() {
    for reason in ["busy", "unknown_stream", "aborted"] {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 5);
        // More in a row than failures would stop it.
        let job = reasons(&path, RETURN, move |track, times| (track <= 4 && times == 1).then_some(reason));
        assert_eq!(ending(&job), "done 5 0", "{reason}");
        assert!(failures(&path).is_empty());
        assert_eq!(last_run(&path), (5, 0, "completed".into(), String::new()));
    }
}

#[test]
fn an_analyzer_that_never_has_room_ends_the_pass_with_its_reason() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let start = Instant::now();
    let job = reasons(&path, Duration::from_millis(400), |track, _| (track > 1).then_some("busy"));
    assert_eq!(ending(&job), "failed because busy");
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(analyzed(&path), [1]);
    assert!(failures(&path).is_empty());
}

#[test]
fn stopping_a_pass_does_not_wait_for_an_analyzer_with_no_room() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let job = reasons(&path, RETURN, |_, _| Some("busy"));
    std::thread::sleep(Duration::from_millis(1_500));
    let start = Instant::now();
    job.cancel();
    assert_eq!(ending(&job), "cancelled");
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
}

#[test]
fn audio_it_cannot_work_with_is_the_tracks_and_no_failure_of_the_analyzer() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 8);
    assert_eq!(ending(&reasons(&path, RETURN, |track, _| (track <= 5).then_some("audio"))), "done 3 5");
    assert_eq!(failures(&path), [1, 2, 3, 4, 5]);
}

#[test]
fn a_plugin_that_gives_no_reason_goes_as_before() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 8);
    assert_eq!(ending(&reasons(&path, RETURN, |track, _| (track <= 3).then_some(""))), "failed because ");
    assert_eq!(failures(&path), [1, 2, 3]);
}

/// While it runs, each ends it at once with what is wrong.
#[test]
fn an_analyzer_that_cannot_work_any_more_ends_the_pass_and_says_which() {
    let said = |reason: &'static str| {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 5);
        let said = ending(&reasons(&path, RETURN, move |track, _| (track > 2).then_some(reason)));
        assert_eq!(analyzed(&path), [1, 2]);
        assert!(failures(&path).is_empty());
        said
    };
    assert_eq!(said("disabled"), format!("failed {}", chilpa_i18n::t("Mood was turned off or removed.")));
    assert_eq!(said("missing"), format!("failed {}", chilpa_i18n::t("The Mood models are not downloaded. Download them in Mood models first.")));
    assert_eq!(said("downloading"), format!("failed {}", chilpa_i18n::t("The Mood models are still downloading. Analyze again when they are ready.")));
}

#[test]
fn an_analyzer_that_is_not_ready_says_whether_it_is_on_its_way() {
    struct Says(Value);
    impl Analyzer for Says {
        fn call(&self, _: &str, _: Value, _: Duration) -> Result<Value, Fault> {
            Ok(self.0.clone())
        }
    }
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 1);
    let ends = |answer: Value| ending(&Job::start(path.clone(), Ask::default(), Says(answer), sound));
    let state = |state: &str| json!({"enabled": state != "disabled", "ready": state == "ready", "version": 1, "state": state});
    let mut downloading = state("downloading");
    downloading["progress"] = json!({"file": "a.onnx", "index": 2, "done": 5, "total": 9});
    let mut missing = state("missing");
    assert_eq!(ends(missing.clone()), format!("failed {}", chilpa_i18n::t("The Mood models are not downloaded. Download them in Mood models first.")));
    missing["error"] = json!("no network");
    assert_eq!(ends(missing), format!("failed {}", chilpa_i18n::t_args("The Mood models could not be downloaded: {}", &["no network"])));
    assert_eq!(ends(downloading.clone()), format!("failed {}", chilpa_i18n::t("The Mood models are still downloading. Analyze again when they are ready.")));
    assert_eq!(ends(state("disabled")), "skipped");
    assert_eq!(ends(json!({"enabled": true, "ready": false})), format!("failed {}", chilpa_i18n::t("The Mood models are not ready. Finish the download in Mood models first.")));
    let there = crate::readiness(&Says(downloading)).unwrap();
    assert_eq!(there, Readiness::Downloading(Some(crate::Download { file: "a.onnx".into(), index: 2, done: 5, total: 9 })));
}
