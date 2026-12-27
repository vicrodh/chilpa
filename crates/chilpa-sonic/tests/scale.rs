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
//!
//! What an answer holds is told from what it asks of the allocator, for the
//! process keeps what it freed. SQLite asks for its own apart, and has a cap.
//! To see what the process keeps, run it with the limits Chilpa sets for
//! itself (`chilpa_api::heap_arenas`):
//!
//! ```text
//! MALLOC_ARENA_MAX=2 MALLOC_MMAP_THRESHOLD_=1048576 MALLOC_TRIM_THRESHOLD_=2097152
//! ```

use chilpa_library::store::sonic::pending::Scope;
use chilpa_library::store::sonic::{Model, VECTOR_LENGTH};
use chilpa_library::Library;
use chilpa_sonic::{Analyzer, Ask, Fault, Job, Progress};
use rusqlite::params;
use serde_json::{json, Value};
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const TRACKS: i64 = 100_000;
const MIB: usize = 1024 * 1024;

/// Counts what is asked for and not given back, and the most it has been.
struct Counting;

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: it asks the system's for everything and only counts beside it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        MOST.fetch_max(HELD.fetch_add(layout.size(), Ordering::Relaxed) + layout.size(), Ordering::Relaxed);
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Ordering::Relaxed);
        System.dealloc(at, layout);
    }
}

/// What the process has that is its own and not pages of the library's file.
fn own() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status.lines().find_map(|line| line.strip_prefix("RssAnon:")?.trim().strip_suffix(" kB")?.parse::<usize>().ok()).unwrap_or(0) / 1024
}

/// Does it in less than `most` and without holding `room` MiB more than there
/// was at any moment.
fn timed<T>(what: &str, most: Duration, room: usize, work: impl FnOnce() -> T) -> T {
    let (made, took) = measured(what, room, work);
    assert!(took < most, "{what} took {took:?}");
    made
}

/// The same with the best of three, for one so short that whatever else the
/// computer does shows in it.
fn timed_at_best<T>(what: &str, most: Duration, room: usize, mut work: impl FnMut() -> T) -> T {
    let (made, took) = (0..3).map(|_| measured(what, room, &mut work)).min_by_key(|(_, took)| *took).unwrap();
    assert!(took < most, "{what} took {took:?} at best");
    made
}

fn measured<T>(what: &str, room: usize, work: impl FnOnce() -> T) -> (T, Duration) {
    let before = HELD.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let start = Instant::now();
    let made = work();
    let took = start.elapsed();
    let peak = MOST.load(Ordering::Relaxed) - before;
    let kept = HELD.load(Ordering::Relaxed).saturating_sub(before);
    println!("{what}: {:.1} ms, {:.1} MiB at most and {:.1} kept; the process has {} MiB of its own",
        took.as_secs_f64() * 1000.0, peak as f64 / MIB as f64, kept as f64 / MIB as f64, own());
    assert!(peak < room * MIB, "{what} held {} MiB", peak / MIB);
    (made, took)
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
    // The first to open one that was made at once puts its records together,
    // which a scan does as it goes and nobody waits for again.
    drop(Library::open(&path).unwrap());
    // It looks over every record and every name, whoever opens it to write.
    let library = timed("opening the library", 4 * second, 120, || Library::open(&path).unwrap());
    println!("{} tracks analyzed", library.sonic_count(&library.sonic_shown().unwrap().unwrap()).unwrap());
    let model = library.sonic_shown().unwrap().unwrap();
    timed("pending, nothing left", 4 * second, 30, || library.sonic_pending(&model, &Scope::default()).unwrap());
    let all = timed("pending, all of it", 4 * second, 30, || library.sonic_pending(&Model::new("another", 1), &Scope::default()).unwrap());
    timed("moods() before a pass worked them out", 5 * second, 60, || chilpa_sonic::moods(&library).unwrap());
    // Of a folder with no music, a pass is only its moods. It opens the
    // library as well, which holds more than they do.
    let nothing = Ask { scope: Scope { folder: Some("/nothing/here".into()), only_played: false }, ..Ask::default() };
    timed("a pass with nothing left, with the moods worked out twice", 20 * second, 120, || {
        let job = Job::start(path.clone(), nothing, Idle(model.clone()), |_| None);
        loop {
            match job.poll().pop() {
                Some(Progress::Done { .. }) => break,
                Some(Progress::Failed { reason, .. }) => panic!("{reason}"),
                _ => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    });
    let cards = timed("moods()", 5 * second, 60, || chilpa_sonic::moods(&library).unwrap());
    let most = cards.iter().max_by_key(|card| card.tracks).unwrap();
    let mood = timed_at_best(&format!("mood() of {} tracks", most.tracks), Duration::from_millis(700), 60, || chilpa_sonic::mood(&library, most.key, 1).unwrap());
    assert_eq!(mood.play.len(), most.tracks);
    let seeds = timed("like_seeds()", second, 30, || chilpa_sonic::like_seeds(&library).unwrap());
    assert_eq!((seeds.is_empty(), all.len() >= seeds.len()), (false, true));
    let seed = seeds[0];
    // The vectors of the 100,000 take 244 MiB, and are read a page at a time.
    let alike = timed("like() for 50", 2 * second, 30, || chilpa_sonic::like(&library, seed, 50).unwrap().unwrap());
    assert_eq!(alike.len(), 50);
    timed("like() for 500", 2 * second, 30, || chilpa_sonic::like(&library, seed, 500).unwrap().unwrap());
    timed("reject()", second, 30, || chilpa_sonic::reject(&library, most.key, mood.play[0]).unwrap());
    timed("undo()", second, 30, || chilpa_sonic::undo(&library, most.key, mood.play[0]).unwrap());
    timed("progress()", 2 * second, 30, || chilpa_sonic::progress(&library, false).unwrap());
}

#[test]
#[ignore = "needs a copy of an older library; run in release"]
fn an_older_library_moves_in_time() {
    use chilpa_library::schema::upgrade;
    let path = std::path::PathBuf::from(std::env::var_os("CHILPA_SCALE_OLDER").unwrap());
    let start = Instant::now();
    // It ends by opening the library, which holds the most: see below.
    timed("moving the library to this version", Duration::from_secs(120), 120, || {
        upgrade::run(&path, &mut |at| println!("  {:?} from {:.1} s", at.phase, start.elapsed().as_secs_f64()), &upgrade::Stop::default()).unwrap();
    });
    assert!(Library::open(&path).unwrap().sonic_shown().unwrap().is_some());
}

/// What the index on the plain code adds to a scan.
#[test]
#[ignore = "sets up 100,000 tracks twice; run in release"]
fn keeping_the_codes_plain_costs_a_scan_little() {
    let writes = |index: bool| {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::open(&folder.path().join("library.db")).unwrap();
        let local = library.source_id("local", "default").unwrap();
        let db = library.connection();
        if !index {
            db.execute_batch("DROP INDEX tracks_isrc_plain").unwrap();
        }
        let start = Instant::now();
        // As a scan does, some at a time.
        for batch in 0..TRACKS / 500 {
            db.execute_batch("BEGIN").unwrap();
            let mut track = db.prepare_cached("INSERT INTO tracks (source_id, external_id, title, title_key, artist, isrc, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)").unwrap();
            for id in batch * 500..(batch + 1) * 500 {
                let title = format!("Song {id}");
                track.execute(params![local, format!("/m/{id}.flac"), title, chilpa_library::title_key(&title), format!("Artist {}", id % 5_000),
                    format!("USAAA{:07}", id * 7_919 % 10_000_000), 60_000 + id]).unwrap();
            }
            db.execute_batch("COMMIT").unwrap();
        }
        start.elapsed()
    };
    let (without, with) = (writes(false), writes(true));
    println!("100,000 tracks written in {without:.1?} without the index and {with:.1?} with it");
    assert!(with < without * 2, "{without:?} and {with:?}");
}
