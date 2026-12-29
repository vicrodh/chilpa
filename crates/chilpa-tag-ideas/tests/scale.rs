//! What the ideas cost on a large library. A debug build says nothing of the
//! time, so it runs when asked:
//!
//! ```text
//! cargo test --release -p chilpa-tag-ideas --test scale -- --ignored --nocapture
//! ```
//!
//! `CHILPA_SCALE_LIBRARY` names where to leave the made library, to measure
//! it again.

use chilpa_library::store::sonic::{vector, Model, VECTOR_LENGTH};
use chilpa_library::Library;
use chilpa_tag_ideas::{dismiss, page, take, undo, Given, Page, Section};
use rusqlite::params;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

const TRACKS: i64 = 100_000;
/// The first of them that are no copy of another.
const SONGS: i64 = 90_000;
/// Of each mood; the rest are in none.
const IN_A_MOOD: i64 = 16_000;
const MOST: Duration = Duration::from_millis(500);

struct Random(u32);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }
}

fn song(track: i64) -> i64 {
    if track > SONGS { track - SONGS } else { track }
}

/// 100,000 analyzed tracks by 5,000 artists, the last tenth copies of the
/// first: 16,000 recordings in each of the five moods, and every one near one
/// of ten kinds of sound. Thirty tags, ten of them on 500 tracks of one kind
/// and the others on 100 records each.
fn made(path: &Path) {
    let library = Library::open(path).unwrap();
    let local = library.source_id("local", "default").unwrap();
    let db = library.connection();
    db.execute_batch("PRAGMA cache_size = -1000000; BEGIN").unwrap();
    db.execute("INSERT INTO roots (id, source_id, path) VALUES (1, ?1, '/m')", [local]).unwrap();
    let mut album = db.prepare("INSERT INTO albums (id, title, album_artist, artwork_path) VALUES (?1, ?2, ?3, ?4)").unwrap();
    for id in 0..TRACKS / 10 {
        album.execute(params![id + 1, format!("Record {id}"), format!("Artist {}", id % 5_000), format!("/covers/{id}.jpg")]).unwrap();
    }
    let mut track = db.prepare(
        "INSERT INTO tracks (id, source_id, external_id, title, title_key, artist, album_id, isrc, duration_ms, bit_depth, sample_rate_hz, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 16, 44100, 1)").unwrap();
    let mut file = db.prepare("INSERT INTO scanned_files (root_id, path, mtime, size, track_id, scanned_at) VALUES (1, ?1, 1, ?2, ?3, 1)").unwrap();
    let mut heard = db.prepare(
        "INSERT INTO sonic_results (track_id, model, version, duration_ms, size, happy, sad, relaxed, aggressive, party, danceability, analyzed_at, embedding)
         VALUES (?1, 'model', 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10)").unwrap();
    let mut random = Random(1);
    let mut vector = vec![0.0f32; VECTOR_LENGTH];
    for id in 1..=TRACKS {
        let song = song(id);
        let (path, title, artist) = (format!("/m/{id}.flac"), format!("Song {song}"), format!("Artist {}", (song - 1) / 10 % 5_000));
        let length = 60_000 + song * 7 % 300_000;
        track.execute(params![id, local, path, title, chilpa_library::title_key(&title), artist, (id - 1) / 10 + 1, format!("USAAA{song:07}"), length]).unwrap();
        file.execute(params![path, 1_000_000 + id, id]).unwrap();
        vector.iter_mut().for_each(|value| *value = random.next() - 0.5);
        vector[(song % 10) as usize] += 12.0;
        let scores: [f32; 6] = std::array::from_fn(|_| random.next());
        heard.execute(params![id, length, 1_000_000 + id, scores[0], scores[1], scores[2], scores[3], scores[4], scores[5], vector::pack(&vector).unwrap()]).unwrap();
    }
    db.execute_batch("INSERT INTO play_events (track_id, source_id, started_at, played_ms, duration_ms) SELECT id, source_id, id, duration_ms, duration_ms FROM tracks WHERE id % 50 = 0").unwrap();
    let moods: HashMap<i64, &str> = (1..=TRACKS)
        .filter_map(|id| Some((id, chilpa_sonic::MOODS.get(((song(id) - 1) / IN_A_MOOD) as usize)?.0)))
        .collect();
    library.set_sonic_moods(&Model::new("model", 1), &moods, &[]).unwrap();
    for at in 0..30i64 {
        let tag = library.create_tag(&format!("Tag {at}"), "mine").unwrap();
        if at < 10 {
            library.tag_tracks(tag, &(0..500).map(|n| 70 * n + at + 1).collect::<Vec<_>>(), true, "hand").unwrap();
        } else {
            library.tag_albums(tag, &(0..100).map(|n| n * 90 + at).collect::<Vec<_>>(), true, "hand").unwrap();
        }
    }
    db.execute_batch("COMMIT").unwrap();
    library.update_statistics().unwrap();
}

/// Seven times, and how long the one in the middle took.
fn timed<T>(what: &str, mut work: impl FnMut() -> T) -> (T, Duration) {
    let mut runs: Vec<(T, Duration)> = (0..7).map(|_| {
        let start = Instant::now();
        let made = work();
        (made, start.elapsed())
    }).collect();
    runs.sort_by_key(|(_, took)| *took);
    let of = |at: usize| runs[at].1.as_secs_f64() * 1000.0;
    println!("{what}: {:.0} ms at best, {:.0} in the middle, {:.0} at worst", of(0), of(3), of(6));
    runs.swap_remove(3)
}

fn said(page: &Page) -> String {
    let sections = page.sections.iter().map(|section| match section {
        Section::Ready(ideas) | Section::Copies(ideas) | Section::Moods(ideas) => {
            ideas.iter().map(|idea| format!("{:?} {} {}", idea.reason, idea.name, idea.tracks.len())).collect::<Vec<_>>().join(", ")
        }
        Section::Heard { albums, .. } => format!("{} records", albums.len()),
    });
    sections.collect::<Vec<_>>().join("; ")
}

#[test]
#[ignore = "sets up 100,000 analyzed tracks; run in release"]
fn the_ideas_of_a_large_library_are_there_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let path = std::env::var_os("CHILPA_SCALE_LIBRARY").map_or_else(|| folder.path().join("library.db"), std::path::PathBuf::from);
    if !path.exists() {
        let start = Instant::now();
        made(&path);
        println!("made in {:.0?}", start.elapsed());
    }
    let library = Library::open_read_only(&path).unwrap();
    let with = Given { moods: true, suggest: true, copies: true, mention: true, seed: 1 };
    let without = Given { moods: false, ..with };
    let model = library.sonic_shown().unwrap().unwrap();
    let recordings = library.recordings().unwrap();
    timed("  every recording", || library.recordings().unwrap());
    timed("  at once", || library.recordings_at_once().unwrap());
    timed("  every score", || library.sonic_scored(&model).unwrap());
    timed("  at once, with the moods", || chilpa_sonic::Learned::read(&library).unwrap());
    let mut learned: Vec<_> = (0..7).map(|_| chilpa_sonic::Learned::read(&library).unwrap()).collect();
    timed("  the shelves", || chilpa_sonic::shelves(&library, &recordings, learned.pop().unwrap()).unwrap());
    let sad = chilpa_sonic::shelves(&library, &recordings, chilpa_sonic::Learned::read(&library).unwrap()).unwrap().remove(0);
    timed("  a mood shuffled", || chilpa_sonic::shuffled(&recordings, sad.tracks.iter().map(|entry| entry.track), 1));
    timed("  every vector", || library.sonic_vectors(&model, |_, _| {}).unwrap());
    timed("  at once", || library.sonic_vectors_at_once(&model, |_: &mut (), _, _| {}).unwrap());
    timed("  every tag", || library.tag_words().unwrap());
    timed("  every tagged track", || library.tagged_tracks().unwrap());
    timed("  the records heard", || library.albums_heard(0, 50).unwrap());
    let (tagged, first) = timed("the page with tags and Moods", || page(&library, &with).unwrap());
    println!("  {}", said(&tagged));
    let (copies, second) = timed("the page with tags, without Moods", || page(&library, &without).unwrap());
    println!("  {}", said(&copies));
    drop(library);

    // The most it can have to read: with a mood that is a tag, the scores
    // count as much as the vectors. It takes some more than `MOST`.
    let other = folder.path().join("other.db");
    std::fs::copy(&path, &other).unwrap();
    let library = Library::open(&other).unwrap();
    library.word_tag("mood.sad", "Melancholic", "mood").unwrap();
    let (kept, _) = timed("the page with a mood that is a tag", || page(&library, &with).unwrap());
    println!("  {}", said(&kept));

    // With no tag there is nothing to look for but the moods.
    library.connection().execute_batch("DELETE FROM tags").unwrap();
    let (new, third) = timed("the page with no tag and Moods", || page(&library, &with).unwrap());
    println!("  {}", said(&new));
    let Section::Moods(ideas) = &new.sections[0] else { panic!("{}", said(&new)) };
    assert!(ideas.iter().all(|idea| idea.tracks.len() >= 10_000) && ideas[0].tracks.len() == IN_A_MOOD as usize, "{}", said(&new));
    let once = |what: &str, start: Instant| println!("{what}: {:.0?}", start.elapsed());
    let start = Instant::now();
    let taken = take(&library, &ideas[0]).unwrap();
    once("taking 16,000", start);
    let taken = taken.expect("the tag is there");
    assert_eq!(taken.tracks.len(), IN_A_MOOD as usize);
    let start = Instant::now();
    assert!(undo(&library, &taken).unwrap());
    once("taking them back", start);
    let start = Instant::now();
    assert!(dismiss(&library, &ideas[0]).unwrap().is_some());
    once("turning them down", start);
    let (_, fourth) = timed("the page with 16,000 turned down", || page(&library, &with).unwrap());
    for took in [first, second, third, fourth] {
        assert!(took < MOST, "{took:?}");
    }
}

/// What the kernel says of this process, in KiB.
#[cfg(target_os = "linux")]
fn kept(field: &str) -> i64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    status.lines().find_map(|line| line.strip_prefix(field)?.split_whitespace().nth(1)?.parse().ok()).unwrap()
}

/// What a visit leaves behind, as the window reads: its own library open, and
/// a reader on a thread of its own. It says something only of a process that
/// allocates as Chilpa does (`chilpa_api::heap_arenas`):
///
/// ```text
/// MALLOC_ARENA_MAX=2 MALLOC_MMAP_THRESHOLD_=1048576 MALLOC_TRIM_THRESHOLD_=2097152 CHILPA_SCALE_LIBRARY=...
/// ```
#[cfg(target_os = "linux")]
#[test]
#[ignore = "reads a library that is there already, alone in its process; run in release"]
fn what_a_visit_leaves_in_memory() {
    let path = std::path::PathBuf::from(std::env::var_os("CHILPA_SCALE_LIBRARY").expect("a library made by the other test"));
    let window = Library::open(&path).unwrap();
    let descriptors = || std::fs::read_dir("/proc/self/fd").unwrap().count();
    std::thread::spawn(move || {
        let library = Library::open_read_only(&path).unwrap();
        library.tag_words().unwrap();
        let said = |when: &str, took: Duration, before: i64| {
            println!("{when}: {:.0} ms, peak +{:.1} MiB, after 10 s {:+.1} MiB (anonymous {:.1}), {} descriptors", took.as_secs_f64() * 1000.0,
                (kept("VmHWM") - before) as f64 / 1024.0, (kept("VmRSS") - before) as f64 / 1024.0, kept("RssAnon") as f64 / 1024.0, descriptors());
        };
        let start = kept("VmRSS");
        println!("before: {:.1} MiB, {} descriptors", start as f64 / 1024.0, descriptors());
        for (what, moods) in [("with Moods", true), ("again", true), ("without", false), ("with Moods, the last", true)] {
            std::fs::write("/proc/self/clear_refs", "5").unwrap();
            let clock = Instant::now();
            drop(page(&library, &Given { moods, suggest: true, copies: true, mention: true, seed: 1 }).unwrap());
            let took = clock.elapsed();
            std::thread::sleep(Duration::from_secs(10));
            said(what, took, start);
        }
    }).join().unwrap();
    drop(window);
}
