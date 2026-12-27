//! What waits for its turn, seen from the facade.

use crate::test_support::in_own_profile;
use crate::Chilpa;
use chilpa_library::store::sonic::{Model, ANALYZER, VECTOR_LENGTH};
use chilpa_library::Library;
use chilpa_sonic::{Analyzer, Fault, Job, Scope};
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

/// An analyzer that hears nothing until it is let go.
struct Slow(std::sync::Mutex<std::sync::mpsc::Receiver<()>>);

impl Analyzer for Slow {
    fn call(&self, method: &str, _: Value, _: Duration) -> Result<Value, Fault> {
        match method {
            "analysis.status" => Ok(json!({"enabled": true, "ready": true, "model": "model", "version": 1})),
            _ => {
                let _ = self.0.lock().unwrap().recv();
                Err(Fault::Said("let go".into()))
            }
        }
    }
}

fn track(library: &Library, id: i64) {
    let local = library.source_id("local", "default").unwrap();
    library.connection().execute(
        "INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?3, ?3, ?1 * 20000, 0)",
        rusqlite::params![id, local, format!("/m/{id}.flac")]).unwrap();
}

fn until(api: &mut Chilpa, what: &str, done: impl Fn(&mut Chilpa) -> bool) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !done(api) {
        assert!(Instant::now() < limit, "{what}: {:?}", api.analysis_status());
        api.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The folders the tempo analysis was run for, the first one first.
fn analyzed() -> Vec<Option<String>> {
    let library = Library::open(&Library::default_path()).unwrap();
    library.analysis_runs().unwrap().into_iter().rev().filter(|run| run.analyzer != ANALYZER).map(|run| run.folder).collect()
}

fn folders(names: &[&str]) -> Vec<Option<String>> {
    names.iter().map(|name| Some((*name).to_string())).collect()
}

/// Has the next pass begin with this analyzer and not with the plugin.
fn begin(api: &mut Chilpa, analyzer: impl Analyzer + 'static, excerpt: fn(&Path) -> Option<(Vec<f32>, u32)>) {
    let limit = Instant::now() + Duration::from_secs(20);
    let mut analyzer = Some(analyzer);
    while !api.moods.desk.is_open() {
        assert!(Instant::now() < limit);
        api.moods.desk.advance(true, |ask| Job::start(Library::default_path(), ask, analyzer.take().unwrap(), excerpt));
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn hearing(api: &mut Chilpa, analyzer: Slow) {
    assert!(api.moods.desk.ask(&Library::default_path(), Scope::default()));
    begin(api, analyzer, |_| Some((vec![0.1; 10], 8_000)));
}

/// Finding 4.
#[test]
fn a_folder_added_while_the_tempo_is_analyzed_is_analyzed_after_it() {
    if !in_own_profile("mood::line_tests::a_folder_added_while_the_tempo_is_analyzed_is_analyzed_after_it") { return }
    let mut api = Chilpa::new();
    drop(Library::open(&Library::default_path()).unwrap());
    for folder in ["/m/one", "/m/two", "/m/three", "/m/two"] {
        api.analyze_after_scan(folder);
        assert_eq!(api.now.error, "", "{folder}");
    }
    until(&mut api, "all three", |api| !api.analysis_status().going());
    assert_eq!(analyzed(), folders(&["/m/one", "/m/two", "/m/three"]));
}

/// Finding 4: only the last one was remembered.
#[test]
fn every_folder_added_during_a_scan_is_analyzed_when_it_ends() {
    if !in_own_profile("mood::line_tests::every_folder_added_during_a_scan_is_analyzed_when_it_ends") { return }
    let music = tempfile::tempdir().unwrap();
    crate::test_support::wave(&music.path().join("track.wav"), 100);
    let mut api = Chilpa::new();
    assert!(api.start_scan(music.path()), "{}", api.now.error);
    api.analyze_after_scan("/m/one");
    api.analyze_after_scan("/m/two");
    assert!(api.analysis_status().going() && !api.analysis_status().running);
    until(&mut api, "the scan and both", |api| api.scan.is_none() && !api.analysis_status().going());
    assert_eq!(api.now.error, "");
    assert_eq!(analyzed(), folders(&["/m/one", "/m/two"]));
}

/// Finding 4 and N1: the pass over the library makes way, and is not lost.
#[test]
fn a_folder_added_while_the_moods_are_analyzed_goes_before_them() {
    if !in_own_profile("mood::line_tests::a_folder_added_while_the_moods_are_analyzed_goes_before_them") { return }
    track(&Library::open(&Library::default_path()).unwrap(), 1);
    let mut api = Chilpa::new();
    let (go, gate) = std::sync::mpsc::channel();
    hearing(&mut api, Slow(std::sync::Mutex::new(gate)));
    until(&mut api, "Mood", |api| api.analysis_status().running && api.analysis_status().total == 1);
    api.analyze_after_scan("/m/new");
    assert_eq!(api.now.error, "");
    drop(go);
    until(&mut api, "the folder", |_| analyzed() == folders(&["/m/new"]));
    let library = Library::open(&Library::default_path()).unwrap();
    let left: Vec<bool> = library.connection().prepare("SELECT paused FROM sonic_passes").unwrap().query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(left, [false], "the library's is still wanted");
}

/// N1: what was heard before an update has its moods when Chilpa opens, with
/// the plugin off or gone.
#[test]
fn the_first_moods_need_no_plugin() {
    if !in_own_profile("mood::line_tests::the_first_moods_need_no_plugin") { return }
    let library = Library::open(&Library::default_path()).unwrap();
    for id in 1..=10 {
        track(&library, id);
        library.hear_now(id, &Model::new("model", 1), [0.1, id as f32 / 10.0, 0.1, 0.1, 0.1, 0.1], &vec![0.5; VECTOR_LENGTH]).unwrap();
    }
    let mut api = Chilpa::new();
    api.moods.desk.go_on(&Library::default_path());
    until(&mut api, "the moods", |api| api.moods.revision() == 1);
    assert_eq!(chilpa_sonic::moods_of(&library, &[10]).unwrap().get(&10).copied(), Some("mood.sad"));
    until(&mut api, "it has nothing else to do", |api| api.moods.desk.doing() == chilpa_sonic::Doing::Nothing);
    assert_eq!(api.analysis_status().last, "", "nobody asked, so nobody is told");
    assert_eq!(api.now.error, "");
}

/// One that is there and has nothing to hear.
struct Idle;

impl Analyzer for Idle {
    fn call(&self, _: &str, _: Value, _: Duration) -> Result<Value, Fault> {
        Ok(json!({"enabled": true, "ready": true, "model": "model", "version": 1}))
    }
}

/// A pass over a file that is not there, that the facade is told of.
fn waits_for_a_file(api: &mut Chilpa) {
    begin(api, Idle, |_| None);
    until(api, "it waits for the file", |api| api.moods.desk.doing() == chilpa_sonic::Doing::Nothing);
}

/// The listener is told what is missing, and a scan or the look at the folders
/// that finds it again has it heard.
#[test]
fn a_file_that_cannot_be_reached_is_told_of_and_waited_for() {
    if !in_own_profile("mood::line_tests::a_file_that_cannot_be_reached_is_told_of_and_waited_for") { return }
    track(&Library::open(&Library::default_path()).unwrap(), 1);
    let mut api = Chilpa::new();
    assert!(api.moods.desk.ask(&Library::default_path(), Scope::default()));
    waits_for_a_file(&mut api);
    assert_eq!(api.analysis_status().last, "1 track cannot be reached now. Moods goes on when it is.");
    assert!(!api.analysis_status().running);
    assert_eq!(api.now.error, "");
    let music = tempfile::tempdir().unwrap();
    crate::test_support::wave(&music.path().join("track.wav"), 100);
    assert!(api.start_scan(music.path()), "{}", api.now.error);
    let limit = Instant::now() + Duration::from_secs(20);
    while api.scan.is_some() {
        assert!(Instant::now() < limit);
        // Not `poll`, which would start the pass with the plugin.
        api.scan_status();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(api.moods.desk.doing(), chilpa_sonic::Doing::Preparing { asked: false }, "it has another look");
}

/// m2: one button stops both, the tempo analysis that runs and the pass that
/// made way for it.
#[test]
fn stopping_the_analysis_of_a_folder_stops_the_moods_as_well() {
    if !in_own_profile("mood::line_tests::stopping_the_analysis_of_a_folder_stops_the_moods_as_well") { return }
    let library = Library::open(&Library::default_path()).unwrap();
    track(&library, 1);
    let mut api = Chilpa::new();
    let (go, gate) = std::sync::mpsc::channel();
    hearing(&mut api, Slow(std::sync::Mutex::new(gate)));
    until(&mut api, "Mood", |api| api.analysis_status().total == 1);
    api.analyze_after_scan("/m/new");
    assert!(api.analysis.is_some());
    api.cancel_analysis();
    drop(go);
    until(&mut api, "both", |api| api.analysis.is_none() && !api.moods.desk.is_open());
    drop(api);
    let left: Vec<bool> = library.sonic_passes().unwrap().into_iter().map(|asked| asked.paused).collect();
    assert_eq!(left, [true], "it waits for the listener");
}

/// B1: the pass waits for a disk, and only the library knows of it.
#[test]
fn stopping_the_tempo_stops_the_moods_that_wait_for_a_disk() {
    if !in_own_profile("mood::line_tests::stopping_the_tempo_stops_the_moods_that_wait_for_a_disk") { return }
    let library = Library::open(&Library::default_path()).unwrap();
    track(&library, 1);
    let mut api = Chilpa::new();
    assert!(api.moods.desk.ask(&Library::default_path(), Scope::default()));
    waits_for_a_file(&mut api);
    api.start_analysis();
    assert!(api.analysis.is_some(), "{}", api.now.error);
    api.cancel_analysis();
    until(&mut api, "the tempo", |api| api.analysis.is_none());
    drop(api);
    let left: Vec<bool> = library.sonic_passes().unwrap().into_iter().map(|asked| asked.paused).collect();
    assert_eq!(left, [true], "it waits for the listener");
}

/// One that nobody asked for says how it went in its line, and nowhere the
/// listener has to look.
#[test]
fn what_went_on_by_itself_and_failed_is_no_error_of_the_window() {
    if !in_own_profile("mood::line_tests::what_went_on_by_itself_and_failed_is_no_error_of_the_window") { return }
    struct Breaks;
    impl Analyzer for Breaks {
        fn call(&self, method: &str, _: Value, _: Duration) -> Result<Value, Fault> {
            match method {
                "analysis.status" => Ok(json!({"enabled": true, "ready": true, "model": "model", "version": 1})),
                _ => Err(Fault::Off),
            }
        }
    }
    let library = Library::open(&Library::default_path()).unwrap();
    track(&library, 1);
    let mut api = Chilpa::new();
    for asked in [false, true] {
        if asked {
            assert!(api.moods.desk.ask(&Library::default_path(), Scope::default()));
        } else {
            library.ask_sonic_pass(&Scope::default()).unwrap();
            api.moods.desk.go_on(&Library::default_path());
        }
        begin(&mut api, Breaks, |_| Some((vec![0.1; 10], 8_000)));
        assert!(api.moods.is_hearing());
        until(&mut api, "it fails", |api| !api.moods.is_hearing());
        assert_eq!(api.analysis_status().last, "Mood analysis stopped: Mood was turned off or removed.");
        assert_eq!(api.now.error.is_empty(), !asked, "{}", api.now.error);
        assert_eq!(library.sonic_passes().unwrap().len(), 1);
    }
}
