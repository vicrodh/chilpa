use super::*;
use chilpa_library::store::mood::{ANALYZER, VECTOR_LENGTH};
use rusqlite::params;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How the analyzer answers for one track.
#[derive(Clone, Copy)]
enum Answer {
    Hears(f64),
    Fails,
    /// It ends, and is not there for that many calls.
    Ends(usize),
}

/// Answers as a plugin does. `finish` decides how each track goes, by its
/// position from 0 among those that reached the analyzer.
struct Fake {
    finish: Box<dyn Fn(usize) -> Answer + Send>,
    asked: Mutex<usize>,
    away: Mutex<usize>,
}

fn fake(finish: impl Fn(usize) -> Answer + Send + 'static) -> Fake {
    Fake { finish: Box::new(finish), asked: Mutex::new(0), away: Mutex::new(0) }
}

impl Analyzer for Fake {
    fn call(&self, method: &str, _: Value, _: Duration) -> Result<Value, Fault> {
        {
            let mut away = self.away.lock().unwrap();
            if *away > 0 {
                *away -= 1;
                return Err(Fault::Gone);
            }
        }
        match method {
            "analysis.status" => Ok(json!({"enabled": true, "ready": true, "version": 1})),
            "analysis.begin" => Ok(json!({"stream": "s"})),
            "analysis.finish" => {
                let at = {
                    let mut asked = self.asked.lock().unwrap();
                    *asked += 1;
                    *asked - 1
                };
                match (self.finish)(at) {
                    Answer::Hears(level) => Ok(features(level)),
                    Answer::Fails => Err(Fault::Said("the model failed".into())),
                    Answer::Ends(calls) => {
                        *self.away.lock().unwrap() = calls;
                        Err(Fault::Gone)
                    }
                }
            }
            _ => Ok(json!({})),
        }
    }
}

fn features(level: f64) -> Value {
    let mut vector = vec![0.1; VECTOR_LENGTH];
    vector[0] = level;
    json!({"scores": {"mood_happy": level, "mood_sad": level, "mood_relaxed": level, "mood_aggressive": level,
        "mood_party": level, "danceability": level}, "embedding": vector})
}

/// A library of `tracks` files on disk, each by an artist of its own.
fn library(folder: &Path, tracks: i64) -> PathBuf {
    let path = folder.join("library.db");
    let library = Library::open(&path).unwrap();
    let local = library.source_id("local", "default").unwrap();
    for id in 1..=tracks {
        library
            .connection()
            .execute(
                "INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1 * 10000, 1)",
                params![id, local, format!("/m/{id}.flac"), format!("Track {id}"), format!("Artist {id}")],
            )
            .unwrap();
    }
    path
}

fn sound(_: &Path) -> Option<(Vec<f32>, u32)> {
    Some((vec![0.1; 800], 8_000))
}

/// Everything the job said until it ended.
fn heard(job: &Job) -> Vec<Progress> {
    let limit = Instant::now() + Duration::from_secs(20);
    let mut events = Vec::new();
    while Instant::now() < limit {
        events.extend(job.poll());
        if events.iter().any(|e| matches!(e, Progress::Skipped | Progress::Cancelled | Progress::Done { .. } | Progress::Failed(_))) {
            return events;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the pass never ended");
}

fn analyzed(path: &Path) -> usize {
    Library::open(path).unwrap().mood_scores().unwrap().len()
}

#[test]
fn a_pass_saves_what_was_heard_and_counts_what_could_not_be_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let unreadable = |file: &Path| if file.ends_with("2.flac") { None } else { sound(file) };
    let job = Job::start(path.clone(), None, fake(|_| Answer::Hears(0.5)), unreadable);
    let events = heard(&job);
    assert!(matches!(events.first(), Some(Progress::Counted { total: 4 })));
    assert!(matches!(events.last(), Some(Progress::Done { analyzed: 3, failed: 1, .. })));
    assert_eq!(analyzed(&path), 3);
    let library = Library::open(&path).unwrap();
    let run = &library.analysis_runs().unwrap()[0];
    assert_eq!((run.id, run.analyzer.as_str(), run.state.as_str(), run.saved, run.failed), (job.run_id(), ANALYZER, "completed", 3, 1));
}

/// How many the last pass saved and failed, how it ended and why.
fn last_run(path: &Path) -> (usize, usize, String, String) {
    let run = Library::open(path).unwrap().analysis_runs().unwrap().remove(0);
    (run.saved, run.failed, run.state, run.error)
}

#[test]
fn a_track_the_analyzer_fails_on_does_not_stop_the_pass() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 6);
    // Two in a row, twice: one heard in between starts the count again.
    let job = Job::start(path.clone(), None, fake(|at| if at == 2 || at == 5 { Answer::Hears(0.5) } else { Answer::Fails }), sound);
    assert!(matches!(heard(&job).last(), Some(Progress::Done { analyzed: 2, failed: 4, .. })));
    assert_eq!(last_run(&path), (2, 4, "completed".into(), String::new()), "each track is tried once");
}

#[test]
fn a_file_that_breaks_the_decoder_is_one_more_that_cannot_be_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    let broken = |file: &Path| if file.ends_with("2.flac") { panic!("a broken file") } else { sound(file) };
    let job = Job::start(path.clone(), None, fake(|_| Answer::Hears(0.5)), broken);
    assert!(matches!(heard(&job).last(), Some(Progress::Done { analyzed: 2, failed: 1, .. })));
}

#[test]
fn an_analyzer_that_ends_is_waited_for_and_the_pass_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let job = Job::start(path.clone(), None, fake(|at| if at == 1 { Answer::Ends(4) } else { Answer::Hears(0.5) }), sound);
    assert!(matches!(heard(&job).last(), Some(Progress::Done { analyzed: 3, failed: 1, .. })));
    assert_eq!(analyzed(&path), 3);
}

#[test]
fn an_analyzer_that_never_comes_back_stops_the_pass_with_the_reason() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let ends = fake(|at| if at == 1 { Answer::Ends(usize::MAX) } else { Answer::Hears(0.5) });
    let job = Job::start_with(path.clone(), None, Box::new(ends), Box::new(sound), Duration::from_millis(250));
    let reason = chilpa_i18n::t("the plugin is not running");
    assert!(matches!(heard(&job).last(), Some(Progress::Failed(said)) if *said == reason));
    assert_eq!(last_run(&path), (1, 1, "failed".into(), reason), "the other two are not failures of theirs");
}

#[test]
fn three_failures_in_a_row_stop_the_pass_and_unreadable_files_are_not_counted() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 30);
    // Two are heard and the analyzer then fails on every one, with files
    // that cannot be read in between.
    let odd = |file: &Path| {
        let id: usize = file.file_stem().unwrap().to_str().unwrap().parse().unwrap();
        if id % 2 == 0 { None } else { sound(file) }
    };
    let job = Job::start(path.clone(), None, fake(|at| if at < 2 { Answer::Hears(0.5) } else { Answer::Fails }), odd);
    assert!(matches!(heard(&job).last(), Some(Progress::Failed(said)) if said == "the model failed"));
    // Heard 1 and 3, failed 5, 7 and 9, could not read 2, 4, 6 and 8.
    assert_eq!(last_run(&path), (2, 7, "failed".into(), "the model failed".into()));
}

#[test]
fn a_pass_that_cannot_read_any_file_goes_through_them_all() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 8);
    let job = Job::start(path.clone(), None, fake(|_| Answer::Hears(0.5)), |_: &Path| None);
    assert!(matches!(heard(&job).last(), Some(Progress::Done { analyzed: 0, failed: 8, .. })));
}

#[test]
fn dropping_a_pass_does_not_wait_for_an_analyzer_that_does_not_answer() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 2);
    let (reached, waiting) = channel();
    let stuck = fake(move |_| {
        let _ = reached.send(());
        std::thread::sleep(Duration::from_secs(8));
        Answer::Fails
    });
    let job = Job::start(path, None, stuck, sound);
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    let start = Instant::now();
    drop(job);
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}
