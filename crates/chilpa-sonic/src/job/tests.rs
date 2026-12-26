use super::*;
use chilpa_library::store::mood::{ANALYZER, VECTOR_LENGTH};
use rusqlite::params;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Answers as a plugin does. `finish` decides how each track goes, by its
/// position in the pass from 0.
struct Fake<F> {
    finish: F,
    asked: Mutex<usize>,
}

fn fake<F: Fn(usize) -> Result<Value, String> + Send>(finish: F) -> Fake<F> {
    Fake { finish, asked: Mutex::new(0) }
}

impl<F: Fn(usize) -> Result<Value, String> + Send> Analyzer for Fake<F> {
    fn call(&self, method: &str, _: Value, _: Duration) -> Result<Value, String> {
        match method {
            "analysis.status" => Ok(json!({"enabled": true, "ready": true, "version": 1})),
            "analysis.begin" => Ok(json!({"stream": "s"})),
            "analysis.finish" => {
                let mut asked = self.asked.lock().unwrap();
                *asked += 1;
                (self.finish)(*asked - 1)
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
    let job = Job::start(path.clone(), None, fake(|_| Ok(features(0.5))), unreadable);
    let events = heard(&job);
    assert!(matches!(events.first(), Some(Progress::Counted { total: 4 })));
    assert!(matches!(events.last(), Some(Progress::Done { analyzed: 3, failed: 1, .. })));
    assert_eq!(analyzed(&path), 3);
    let library = Library::open(&path).unwrap();
    let run = &library.analysis_runs().unwrap()[0];
    assert_eq!((run.id, run.analyzer.as_str(), run.state.as_str(), run.saved, run.failed), (job.run_id(), ANALYZER, "completed", 3, 1));
}
