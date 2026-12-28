use super::*;
use std::collections::{BTreeSet, HashMap};

/// A row as a test writes it.
#[derive(Clone, Default)]
struct Track {
    title: &'static str,
    artist: &'static str,
    ms: i64,
    isrc: Option<&'static str>,
    mbid: Option<&'static str>,
    depth: i64,
    server: bool,
    gone: bool,
    /// A scan has just written it: its title has no key yet.
    unsettled: bool,
}

/// Each track gets the id its place in `order` says.
fn library(tracks: &[Track], order: &[usize]) -> Library {
    let lib = Library::in_memory().unwrap();
    fill(&lib, tracks, order);
    lib
}

fn fill(lib: &Library, tracks: &[Track], order: &[usize]) {
    let (local, server) = (lib.source_id("local", "default").unwrap(), lib.source_id("subsonic", "home").unwrap());
    lib.connection().execute_batch(&format!("DELETE FROM tracks; UPDATE sources SET kind = 'server' WHERE id = {server}")).unwrap();
    for (track, id) in tracks.iter().zip(order) {
        lib.connection().execute(
            "INSERT INTO tracks (id, source_id, external_id, title, title_key, artist, duration_ms, isrc, recording_mbid, bit_depth, sample_rate_hz, present, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11, 1)",
            params![*id as i64 + 1, if track.server { server } else { local }, format!("/m/{id}"), track.title,
                (!track.unsettled).then(|| crate::title_key(track.title)), track.artist, track.ms, track.isrc, track.mbid, track.depth, !track.gone]).unwrap();
    }
}

fn in_order(tracks: &[Track]) -> Library {
    library(tracks, &(0..tracks.len()).collect::<Vec<_>>())
}

/// The tracks of each recording, the best first.
fn groups(lib: &Library) -> Vec<Vec<i64>> {
    let all = lib.recordings().unwrap();
    all.ids().map(|id| all.copies(id).iter().map(|copy| copy.track).collect()).collect()
}

fn named(title: &'static str, artist: &'static str, ms: i64) -> Track {
    Track { title, artist, ms, ..Track::default() }
}

const CODE_A: Option<&str> = Some("GB-AAA-00-00001");

#[test]
fn copies_share_a_code_or_their_names_and_nearly_their_length() {
    let pair = |a: Track, b: Track| groups(&in_order(&[a, b])).len() == 1;
    let coded = |title, ms, isrc| Track { isrc, ..named(title, "A", ms) };
    assert!(pair(coded("One", 200_000, CODE_A), coded("Two", 210_000, Some("gbaaa0000001"))), "however it is written");
    assert!(!pair(coded("One", 200_000, CODE_A), coded("Two", 210_001, CODE_A)), "one code on two songs");
    assert!(!pair(coded("One", 200_000, Some("PMEDIA")), coded("Two", 200_000, Some("PMEDIA"))), "a word a store writes on every file");
    let mbid = |mbid, title| Track { mbid: Some(mbid), ..named(title, "A", 200_000) };
    assert!(pair(mbid("698d6608-3a33-44fd-b475-01500c04678d", "One"), mbid("698D6608-3A33-44FD-B475-01500C04678D", "Two")));
    assert!(!pair(mbid("unknown", "One"), mbid("unknown", "Two")));
    assert!(pair(named("Same", "Beyoncé", 200_000), named("SAME ", "beyonce", 203_000)));
    assert!(pair(named("Track 07", "A", 200_000), named("track 7", "A", 200_000)));
    assert!(!pair(named("Same", "A", 200_000), named("Same", "A", 203_001)));
    assert!(!pair(named("Same", "A", 200_000), named("Same", "B", 200_000)));
    assert!(!pair(named("Same", "", 200_000), named("Same", "", 200_000)), "no artist is not an artist");
    assert!(!pair(named("Same", "A", 0), named("Same", "A", 2_000)), "a length that is not known is not a short one");
    assert!(pair(named("Same", "A", 0), named("Same", "A", 0)));
    assert!(pair(Track { unsettled: true, ..named("Same", "A", 200_000) }, named("same", "A", 200_000)), "just scanned");
}

#[test]
fn a_code_on_a_record_with_no_lengths_joins_nothing() {
    let titles = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n"];
    let record: Vec<Track> = titles.into_iter().map(|title| Track { isrc: CODE_A, ..named(title, "A", 0) }).collect();
    assert_eq!(groups(&in_order(&record)).len(), 14);
}

#[test]
fn a_copy_of_a_copy_is_a_copy_and_the_best_comes_first() {
    let lib = in_order(&[
        named("Same", "A", 200_000), Track { depth: 16, ..named("Same", "A", 205_000) },
        Track { depth: 24, server: true, ..named("Same", "A", 202_500) }, named("Other", "A", 200_000),
    ]);
    let all = lib.recordings().unwrap();
    assert_eq!(groups(&lib), [vec![3, 2, 1], vec![4]]);
    assert!(all.of(1) == all.of(2) && all.of(4) != all.of(1));
    assert_eq!(all.of(99), all.of(99), "one that is not there is its own");
    assert!(all.copies(all.of(99)).is_empty());
    assert_eq!(all.copies(all.of(1)).iter().map(|copy| copy.playable_here).collect::<Vec<_>>(), [false, true, true]);
    let one = lib.recording_of(2).unwrap().unwrap();
    assert_eq!((one.id, one.here().map(|copy| copy.track).collect::<Vec<_>>()), (all.of(2), vec![2, 1]));
    assert!(one.holds(3) && !one.holds(4));
    assert!(lib.recording_of(99).unwrap().is_none());
}

#[test]
fn a_track_is_found_whatever_ids_are_missing() {
    let song = named("Same", "A", 200_000);
    let (mut tracks, ids) = (vec![song.clone(); 6], [4, 5, 9, 40, 41, 90]);
    tracks[1] = named("Other", "A", 200_000);
    tracks[4] = named("One more", "A", 200_000);
    let all = library(&tracks, &ids).recordings().unwrap();
    let there: Vec<i64> = (-3..=99).filter(|track| all.copy(*track).is_some_and(|copy| copy.track == *track)).collect();
    assert_eq!(there, ids.map(|id| id as i64 + 1));
    for track in -3..=99 {
        let copies: Vec<i64> = all.copies(all.of(track)).iter().map(|copy| copy.track).collect();
        assert_eq!(copies, match track { 5 | 10 | 41 | 91 => vec![5, 10, 41, 91], 6 | 42 => vec![track], _ => vec![] }, "{track}");
    }
    assert!(all.copy(i64::MIN).is_none() && all.copy(i64::MAX).is_none());
    assert!(Recordings::default().copies(all.of(5)).is_empty());
}

#[test]
fn what_was_written_down_of_a_copy_finds_its_recording() {
    let lib = in_order(&[Track { isrc: CODE_A, ..named("Same", "A", 200_000) }, named("Same", "A", 204_000), named("Else", "A", 200_000)]);
    let all = lib.recordings().unwrap();
    let found = |marks: &Marks| {
        let several = all.marked(marks);
        for track in 1..=3 {
            assert_eq!(lib.recording_of(track).unwrap().unwrap().is_marked(marks), several.contains(&all.of(track)), "both ways say the same");
        }
        let mut tracks: Vec<i64> = several.into_iter().map(|id| all.copies(id)[0].track).collect();
        tracks.sort_unstable();
        tracks
    };
    assert_eq!(found(&Marks::written(None, None, "a", "same", 202_000)), [1, 2], "near both, which are not copies of each other");
    assert_eq!(found(&Marks::written(CODE_A, None, "", "", 209_000)), [1]);
    assert!(found(&Marks::written(CODE_A, None, "", "", 0)).is_empty(), "a code counts with both lengths known");
    assert!(found(&Marks::written(None, None, "", "same", 200_000)).is_empty());
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn of<T: std::marker::Copy>(&mut self, values: &[T]) -> T {
        values[self.below(values.len())]
    }
}

/// The recordings of the whole library, of one track at a time and of any two
/// tracks compared are the same, whatever the order the tracks came in.
#[test]
fn one_track_and_the_whole_library_give_the_same_recordings_in_any_order() {
    let lib = Library::in_memory().unwrap();
    for seed in 1..=500u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let count = 5 + random.below(25);
        let tracks: Vec<Track> = (0..count).map(|_| Track {
            title: random.of(&["One", "ONE", "one ", "Öne", "Two", "Two 07", "Two 7", ""]),
            artist: random.of(&["A", "a", "Á", "B", ""]),
            ms: random.of(&[0, 0, 200_000, 202_500, 205_000, 207_500, 212_000, 1_500]),
            isrc: random.of(&[None, None, CODE_A, Some("gbaaa0000001"), Some("PMEDIA"), Some("USAAA0000002")]),
            mbid: random.of(&[None, None, None, Some("698d6608-3a33-44fd-b475-01500c04678d"), Some("x")]),
            depth: random.of(&[0, 16, 24]),
            server: random.below(3) == 0, gone: random.below(4) == 0, unsettled: random.below(3) == 0,
        }).collect();
        let straight: Vec<usize> = (0..count).collect();
        let mut shuffled = straight.clone();
        for at in (1..count).rev() {
            shuffled.swap(at, random.below(at + 1));
        }
        // The tracks each one is with, by their place in `tracks`.
        let mut answers: Vec<Vec<BTreeSet<usize>>> = Vec::new();
        for order in [&straight, &shuffled] {
            fill(&lib, &tracks, order);
            let place: HashMap<i64, usize> = order.iter().enumerate().map(|(at, id)| (*id as i64 + 1, at)).collect();
            let all = lib.recordings().unwrap();
            let mut with = vec![BTreeSet::new(); count];
            for (id, at) in &place {
                let whole = all.copies(all.of(*id));
                let one = lib.recording_of(*id).unwrap().unwrap();
                assert_eq!((one.id, one.copies.as_slice()), (all.of(*id), whole), "seed {seed}, track {id}");
                with[*at] = whole.iter().map(|copy| place[&copy.track]).collect();
            }
            answers.push(with);
        }
        // Joined by comparing every two.
        let marks: Vec<Marks> = tracks.iter().map(|t| Marks::written(t.isrc, t.mbid, t.artist, t.title, t.ms)).collect();
        let mut joined: Vec<BTreeSet<usize>> = (0..count).map(|at| BTreeSet::from([at])).collect();
        for a in 0..count {
            for b in 0..a {
                if marks[a].shares(&marks[b]) && !joined[a].contains(&b) {
                    let both: BTreeSet<usize> = joined[a].union(&joined[b]).copied().collect();
                    for at in &both {
                        joined[*at] = both.clone();
                    }
                }
            }
        }
        assert_eq!(answers[0], joined, "seed {seed}");
        assert_eq!(answers[1], joined, "seed {seed}, in another order");
    }
}

#[test]
fn one_track_is_answered_from_indexes() {
    let lib = in_order(&[named("One", "A", 1)]);
    let sql = "EXPLAIN QUERY PLAN SELECT id FROM tracks WHERE isrc IS NOT NULL AND upper(replace(replace(isrc, '-', ''), ' ', '')) = 'X'
        UNION SELECT id FROM tracks WHERE recording_mbid IS NOT NULL AND recording_mbid IN ('x', 'X')
        UNION SELECT id FROM tracks WHERE title_key >= 'a' AND title_key < 'b'
        UNION SELECT id FROM tracks WHERE title_key IS NULL AND 'a' IS NOT NULL";
    let mut stmt = lib.db.prepare(sql).unwrap();
    let plan: Vec<String> = stmt.query_map([], |row| row.get::<_, String>(3)).unwrap().map(Result::unwrap).filter(|step| step.contains("tracks")).collect();
    assert_eq!(plan.len(), 4, "{plan:#?}");
    for index in ["tracks_isrc_plain", "tracks_mbid", "tracks_title_key", "tracks_title_key"] {
        assert!(plan.iter().any(|step| step.starts_with("SEARCH") && step.contains(index)), "{index}: {plan:#?}");
    }
    assert!(plan.iter().all(|step| !step.starts_with("SCAN") || step.contains("tracks_title_key_unset")), "{plan:#?}");
}

/// The counts of a copy of a real library: `CHILPA_SCALE_LIBRARY`.
#[test]
#[ignore = "needs a copy of a library; run in release"]
fn the_recordings_of_a_real_library() {
    let path = std::path::PathBuf::from(std::env::var("CHILPA_SCALE_LIBRARY").unwrap());
    crate::schema::upgrade::run(&path, &mut |_| (), &crate::schema::upgrade::Stop::default()).unwrap();
    let lib = Library::open(&path).unwrap();
    let start = std::time::Instant::now();
    let all = lib.recordings().unwrap();
    println!("{} tracks in {} recordings, {:.1} ms, the largest of {}", all.copies.len(), all.groups.len(), start.elapsed().as_secs_f64() * 1000.0,
        all.ids().map(|id| all.copies(id).len()).max().unwrap_or(0));
    let here: Vec<Vec<i64>> = all.ids().map(|id| all.copies(id).iter().filter(|copy| copy.playable_here).map(|copy| copy.track).collect::<Vec<_>>())
        .filter(|tracks| !tracks.is_empty()).collect();
    let several: Vec<&Vec<i64>> = here.iter().filter(|tracks| tracks.len() > 1).collect();
    println!("here: {} recordings, {} with copies, {} tracks in them, the largest of {}", here.len(), several.len(),
        several.iter().map(|tracks| tracks.len()).sum::<usize>(), several.iter().map(|tracks| tracks.len()).max().unwrap_or(0));
    let mut length = lib.db.prepare("SELECT duration_ms FROM tracks WHERE id = ?1").unwrap();
    let spreads: Vec<i64> = several.iter().map(|tracks| {
        let lengths: Vec<i64> = tracks.iter().map(|track| length.query_row([track], |row| row.get(0)).unwrap()).collect();
        lengths.iter().max().unwrap() - lengths.iter().min().unwrap()
    }).collect();
    println!("{} longer than ten seconds apart, {} ms at most", spreads.iter().filter(|ms| **ms > 10_000).count(), spreads.iter().max().unwrap_or(&0));
    let start = std::time::Instant::now();
    let tracks: Vec<i64> = all.tracks.iter().step_by(7).map(|(track, _)| *track).collect();
    for track in &tracks {
        let one = lib.recording_of(*track).unwrap().unwrap();
        assert_eq!((one.id, one.copies.as_slice()), (all.of(*track), all.copies(all.of(*track))));
    }
    println!("{} of them one by one, the same: {:.3} ms each", tracks.len(), start.elapsed().as_secs_f64() * 1000.0 / tracks.len() as f64);
}

/// Two songs of this computer, and a server that says that they are one: its
/// track has the code of one and the names of the other.
#[test]
fn a_source_that_is_off_joins_nothing_until_it_is_on() {
    let song = |title, isrc| Track { isrc, ..named(title, "A", 200_000) };
    let lib = in_order(&[song("One", CODE_A), song("Two", None), Track { server: true, ..song("Two", CODE_A) }, song("One", None)]);
    let of = |id: i64| lib.recording_of(id).unwrap().unwrap().copies.iter().map(|copy| copy.track).collect::<BTreeSet<_>>();
    let sets = |lib: &Library| groups(lib).into_iter().map(BTreeSet::from_iter).collect::<BTreeSet<_>>();
    assert_eq!(sets(&lib), BTreeSet::from([BTreeSet::from([1, 2, 3, 4])]));
    for enabled in [false, true, false] {
        lib.connection().execute("UPDATE sources SET enabled = ?1 WHERE kind = 'server'", [enabled]).unwrap();
        let expected = if enabled { vec![vec![1, 2, 3, 4]] } else { vec![vec![1, 4], vec![2], vec![3]] };
        assert_eq!(sets(&lib), expected.iter().map(|set| set.iter().copied().collect()).collect());
        for set in &expected {
            set.iter().for_each(|id| assert_eq!(of(*id), set.iter().copied().collect(), "{id}, enabled {enabled}"));
        }
    }
}
