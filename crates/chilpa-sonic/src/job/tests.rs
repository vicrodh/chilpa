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

/// The same with the first track played, so a list grows out of it.
fn played(folder: &Path, tracks: i64) -> PathBuf {
    let path = library(folder, tracks);
    Library::open(&path).unwrap().connection().execute("INSERT INTO track_rollup (track_id, plays) VALUES (1, 5)", []).unwrap();
    path
}

/// The names of the generated lists that hold something.
fn lists(path: &Path) -> Vec<String> {
    let mut lists = Library::open(path).unwrap().playlists().unwrap();
    lists.retain(|list| list.external_id.starts_with(ANALYZER) && list.track_count > 0);
    lists.into_iter().map(|list| list.name).collect()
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

#[test]
fn the_lists_are_made_every_fifty_tracks_heard_and_not_only_at_the_end() {
    let folder = tempfile::tempdir().unwrap();
    let path = played(folder.path(), 60);
    let (reached, waiting) = channel();
    let (go, gate) = channel::<()>();
    let analyzer = fake(move |at| {
        if at == 50 {
            let _ = reached.send(());
            let _ = gate.recv_timeout(Duration::from_secs(20));
        }
        Answer::Hears(0.5)
    });
    let job = Job::start(path.clone(), None, analyzer, sound);
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(job.poll().iter().any(|event| matches!(event, Progress::Playlists)), "said while the pass goes on");
    assert!(lists(&path).contains(&"Like Track 1".to_string()), "and there to be played");
    go.send(()).unwrap();
    assert!(matches!(heard(&job).last(), Some(Progress::Done { analyzed: 60, .. })));
}

#[test]
fn cancelling_leaves_the_lists_of_what_was_heard() {
    let folder = tempfile::tempdir().unwrap();
    let path = played(folder.path(), 40);
    let (reached, waiting) = channel();
    let (go, gate) = channel::<()>();
    let analyzer = fake(move |at| {
        if at == 9 {
            let _ = reached.send(());
            let _ = gate.recv_timeout(Duration::from_secs(20));
        }
        Answer::Hears(0.5)
    });
    let job = Job::start(path.clone(), None, analyzer, sound);
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    job.cancel();
    go.send(()).unwrap();
    let events = heard(&job);
    assert!(matches!(events.last(), Some(Progress::Cancelled)));
    assert!(events.iter().any(|event| matches!(event, Progress::Playlists)));
    assert_eq!((analyzed(&path), last_run(&path).2.as_str()), (10, "cancelled"));
    assert!(lists(&path).contains(&"Like Track 1".to_string()));
}

#[test]
fn a_pass_stopped_by_failures_leaves_the_lists_of_what_was_heard() {
    let folder = tempfile::tempdir().unwrap();
    let path = played(folder.path(), 40);
    let job = Job::start(path.clone(), None, fake(|at| if at < 10 { Answer::Hears(0.5) } else { Answer::Fails }), sound);
    let events = heard(&job);
    assert!(matches!(events.last(), Some(Progress::Failed(_))));
    assert!(events.iter().any(|event| matches!(event, Progress::Playlists)));
    assert!(lists(&path).contains(&"Like Track 1".to_string()));
}

#[test]
fn the_lists_are_made_by_tracks_or_by_time_and_never_take_over_the_pass() {
    let start = Instant::now();
    let after = |heard, took, seconds| Rebuilds { heard, ended: start, took: Duration::from_millis(took) }.due(start + Duration::from_secs(seconds));
    assert!(!after(49, 0, 59) && after(50, 0, 0) && after(1, 0, 60));
    assert!(!after(0, 0, 600), "nothing new was heard");
    assert!(!after(50, 2_000, 39) && after(50, 2_000, 40), "two seconds of making are made up for with forty");
    assert!(!after(1, 5_000, 99) && after(1, 5_000, 100));
}
