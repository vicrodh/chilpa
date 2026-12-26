//! What the answers cost on a large library. Nothing here is fast to set up,
//! and a debug build says nothing of the time, so it runs when asked:
//!
//! ```text
//! cargo test --release -p chilpa-sonic --test scale -- --ignored --nocapture
//! ```
//!
//! `CHILPA_SCALE_LIBRARY` names a copy of a library to measure, which is
//! written to, or where to leave the made one. `CHILPA_SCALE_OLDER` names a
//! copy of one of an older version, to time what moving it takes.

use chilpa_library::store::sonic::pending::Scope;
use chilpa_library::store::sonic::{Model, VECTOR_LENGTH};
use chilpa_library::Library;
use chilpa_sonic::{Analyzer, Ask, Fault, Job, Progress};
use rusqlite::params;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

const TRACKS: i64 = 100_000;

/// The most memory this process has held since it was last asked, and what
/// it holds now that is its own and not pages of the library's file, in MiB.
fn held() -> (f64, f64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let read = |name: &str| status.lines().find_map(|line| line.strip_prefix(name)?.trim().strip_suffix(" kB")?.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    (read("VmHWM:"), read("RssAnon:"))
}

fn timed<T>(what: &str, most: Duration, work: impl FnOnce() -> T) -> T {
    held();
    let start = Instant::now();
    let made = work();
    let took = start.elapsed();
    let (peak, own) = held();
    println!("{what}: {:.1} ms, peak {peak:.0} MiB, own {own:.0} MiB", took.as_secs_f64() * 1000.0);
    assert!(took < most, "{what} took {took:?}");
    made
}

/// 100,000 analyzed tracks by 5,000 artists, 400 of them played.
fn made(path: &Path) {
    let library = Library::open(path).unwrap();
    let local = library.source_id("local", "default").unwrap();
    let db = library.connection();
    db.execute_batch("BEGIN").unwrap();
    let mut state = 1u32;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    };
    let mut album = db.prepare("INSERT INTO albums (id, title, album_artist, artwork_path) VALUES (?1, ?2, ?3, ?4)").unwrap();
    for id in 0..TRACKS / 10 {
        album.execute(params![id + 1, format!("Record {id}"), format!("Artist {}", id % 5_000), format!("/covers/{id}.jpg")]).unwrap();
    }
    let mut track = db.prepare(
        "INSERT INTO tracks (id, source_id, external_id, title, title_key, artist, album_id, isrc, duration_ms, bit_depth, sample_rate_hz, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 16, 44100, 1)").unwrap();
    let mut file = db.prepare("INSERT INTO scanned_files (root_id, path, mtime, size, track_id, scanned_at) VALUES (1, ?1, 1, ?2, ?3, 1)").unwrap();
    db.execute("INSERT INTO roots (id, source_id, path) VALUES (1, ?1, '/m')", [local]).unwrap();
    for id in 1..=TRACKS {
        let (path, title) = (format!("/m/{id}.flac"), format!("Song {id}"));
        let record = (id - 1) / 10;
        track.execute(params![id, local, path, title, chilpa_library::title_key(&title), format!("Artist {}", record % 5_000), record + 1,
            format!("USAAA{id:07}"), 60_000 + id * 7 % 300_000]).unwrap();
        file.execute(params![path, 1_000_000 + id, id]).unwrap();
    }
    db.execute_batch("INSERT INTO play_events (track_id, source_id, started_at, played_ms, duration_ms) SELECT id, source_id, id, duration_ms, duration_ms FROM tracks WHERE id % 250 = 0").unwrap();
    let model = Model::new("model", 1);
    let mut vector = vec![0.0f32; VECTOR_LENGTH];
    for id in 1..=TRACKS {
        vector.iter_mut().for_each(|value| *value = random() - 0.5);
        assert!(library.hear_now(id, &model, std::array::from_fn(|_| random()), &vector).unwrap());
    }
    library.connection().execute_batch("COMMIT").unwrap();
}

/// It has heard everything already.
struct Idle(Model);

impl Analyzer for Idle {
    fn call(&self, _: &str, _: Value, _: Duration) -> Result<Value, Fault> {
        Ok(json!({"enabled": true, "ready": true, "model": self.0.name, "version": self.0.version}))
    }
}

#[test]
#[ignore = "sets up 100,000 analyzed tracks; run in release"]
fn a_large_library_answers_in_time_and_without_its_vectors_in_memory() {
    let folder = tempfile::tempdir().unwrap();
    let path = std::env::var_os("CHILPA_SCALE_LIBRARY").map_or_else(|| folder.path().join("library.db"), std::path::PathBuf::from);
    if !path.exists() {
        made(&path);
    }
    let second = Duration::from_secs(1);
    let library = Library::open(&path).unwrap();
    println!("{} tracks analyzed", library.sonic_count(&library.sonic_shown().unwrap().unwrap()).unwrap());
    let model = library.sonic_shown().unwrap().unwrap();
    timed("pending, nothing left", 4 * second, || library.sonic_pending(&model, &Scope::default()).unwrap());
    let all = timed("pending, all of it", 4 * second, || library.sonic_pending(&Model::new("another", 1), &Scope::default()).unwrap());
    timed("moods() before a pass worked them out", 5 * second, || chilpa_sonic::moods(&library).unwrap());
    // Of a folder with no music, a pass is only its moods.
    let nothing = Ask { scope: Scope { folder: Some("/nothing/here".into()), only_played: false }, ..Ask::default() };
    timed("a pass with nothing left, with the moods worked out twice", 20 * second, || {
        let job = Job::start(path.clone(), nothing, Idle(model.clone()), |_| None);
        loop {
            match job.poll().pop() {
                Some(Progress::Done { .. }) => break,
                Some(Progress::Failed(reason)) => panic!("{reason}"),
                _ => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    });
    let cards = timed("moods()", 5 * second, || chilpa_sonic::moods(&library).unwrap());
    let most = cards.iter().max_by_key(|card| card.tracks).unwrap();
    let mood = timed(&format!("mood() of {} tracks", most.tracks), 5 * second, || chilpa_sonic::mood(&library, most.key, 1).unwrap());
    assert_eq!(mood.play.len(), most.tracks);
    let seeds = timed("like_seeds()", second, || chilpa_sonic::like_seeds(&library).unwrap());
    assert_eq!((seeds.is_empty(), all.len() >= seeds.len()), (false, true));
    let seed = seeds[0];
    let before = held().1;
    let alike = timed("like() for 50", 2 * second, || chilpa_sonic::like(&library, seed, 50).unwrap().unwrap());
    assert_eq!(alike.len(), 50);
    timed("like() for 500", 2 * second, || chilpa_sonic::like(&library, seed, 500).unwrap().unwrap());
    assert!(held().1 - before < 30.0, "the vectors are 244 MiB and are read a page at a time");
    timed("reject()", second, || chilpa_sonic::reject(&library, most.key, mood.play[0]).unwrap());
    timed("undo()", second, || chilpa_sonic::undo(&library, most.key, mood.play[0]).unwrap());
    timed("progress()", 2 * second, || chilpa_sonic::progress(&library).unwrap());
}

#[test]
#[ignore = "needs a copy of an older library; run in release"]
fn an_older_library_moves_in_time() {
    use chilpa_library::schema::upgrade;
    let path = std::path::PathBuf::from(std::env::var_os("CHILPA_SCALE_OLDER").unwrap());
    let start = Instant::now();
    timed("moving the library to this version", Duration::from_secs(120), || {
        upgrade::run(&path, &mut |at| println!("  {:?} from {:.1} s", at.phase, start.elapsed().as_secs_f64()), &upgrade::Stop::default()).unwrap();
    });
    assert!(Library::open(&path).unwrap().sonic_shown().unwrap().is_some());
}
