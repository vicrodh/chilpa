use super::*;
use chilpa_library::store::mood::{ANALYZER, VECTOR_LENGTH};
use rusqlite::params;
use std::collections::BTreeMap;

/// A library to put analyzed tracks in, one by one.
struct Shelf {
    library: Library,
    local: i64,
    next: i64,
}

impl Shelf {
    fn new() -> Self {
        let library = Library::in_memory().unwrap();
        let local = library.source_id("local", "default").unwrap();
        Self { library, local, next: 1 }
    }

    /// A track by `artist` with these scores; its title and its length are
    /// like no other's.
    fn add(&mut self, artist: &str, scores: [f32; 6]) -> i64 {
        let id = self.next;
        self.next += 1;
        self.library
            .connection()
            .execute(
                "INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1 * 10000, 1)",
                params![id, self.local, format!("/m/{id}.flac"), format!("Track {id}"), artist],
            )
            .unwrap();
        let mut vector = vec![0.0; VECTOR_LENGTH];
        vector[0] = 1.0;
        vector[1] = id as f32 / 100.0;
        self.library.save_mood_features(id, 1, scores, &vector).unwrap();
        id
    }

    /// `count` tracks that stand out in one score, each by its own artist.
    fn stand_out(&mut self, score: usize, count: usize) -> Vec<i64> {
        (0..count)
            .map(|at| {
                let mut scores = [0.1; 6];
                scores[score] = 0.9 - at as f32 / 1_000.0;
                // Party is party and danceability together.
                if score == 4 {
                    scores[5] = scores[4];
                }
                self.add(&format!("Artist {}", self.next), scores)
            })
            .collect()
    }

    fn set(&self, sql: &str) {
        self.library.connection().execute_batch(sql).unwrap();
    }

    /// The tracks of each generated list, by its key, with its id.
    fn lists(&self) -> BTreeMap<String, (i64, Vec<i64>)> {
        let mut stmt = self.library.connection().prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position").unwrap();
        let lists = self.library.playlists().unwrap().into_iter().filter(|list| list.external_id.starts_with(ANALYZER));
        lists
            .map(|list| {
                let tracks = stmt.query_map([list.id], |row| row.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
                (list.external_id[ANALYZER.len() + 1..].to_string(), (list.id, tracks))
            })
            .collect()
    }
}

#[test]
fn each_track_goes_to_the_one_mood_it_stands_out_in() {
    let mut shelf = Shelf::new();
    let moods = [("happy", 0), ("melancholy", 1), ("calm", 2), ("aggressive", 3), ("party", 4)];
    let expected: Vec<(&str, Vec<i64>)> = moods.iter().map(|(key, score)| (*key, shelf.stand_out(*score, 22))).collect();
    // As sad as it is calm: high in both, and in neither list twice.
    shelf.add("Both", [0.1, 0.95, 0.95, 0.1, 0.1, 0.1]);
    assert_eq!(rebuild(&shelf.library, 1).unwrap(), Rebuilt { lists: 5, changed: true });
    let lists = shelf.lists();
    for (key, tracks) in expected {
        let held = &lists[key].1;
        assert!(tracks.iter().all(|track| held.contains(track)), "{key}: {held:?}");
    }
    let all: Vec<i64> = lists.values().flat_map(|(_, tracks)| tracks.clone()).collect();
    let distinct: HashSet<i64> = all.iter().copied().collect();
    assert_eq!((all.len(), distinct.len()), (111, 111), "no track is in two moods");
}

#[test]
fn a_track_that_stands_out_in_nothing_is_in_no_mood() {
    let mut shelf = Shelf::new();
    let ids: Vec<i64> = (0..100).map(|at| shelf.add(&format!("Artist {at}"), [0.5 + at as f32 / 1_000.0; 6])).collect();
    let tracks = shelf.library.mood_scored(1).unwrap();
    let moods = by_mood(&tracks, &tracks.iter().collect::<Vec<_>>());
    let placed: Vec<i64> = moods.iter().flatten().map(|track| track.id).collect();
    assert_eq!(placed, ids[70..], "the 0.70 and above, by rank and not by score");
}

#[test]
fn the_percentile_is_the_share_of_the_others_below() {
    let ladder = [0.1, 0.2, 0.2, 0.2, 0.9];
    assert_eq!(ladder.map(|value| percentile(&ladder, value)), [0.0, 0.5, 0.5, 0.5, 1.0]);
    assert_eq!(percentile(&[0.4], 0.4), 0.0, "one track stands out from nothing");
}

#[test]
fn a_mood_with_too_few_tracks_has_no_list_and_one_that_shrinks_is_emptied_under_its_id() {
    let mut shelf = Shelf::new();
    let happy = shelf.stand_out(0, 20);
    shelf.stand_out(1, 30);
    shelf.stand_out(3, 19);
    let manual = shelf.library.create_playlist(shelf.local, "Aggressive", "").unwrap();
    rebuild(&shelf.library, 1).unwrap();
    let before = shelf.lists();
    assert_eq!(before.keys().collect::<Vec<_>>(), ["happy", "melancholy"], "nineteen are not a list");
    shelf.set(&format!("UPDATE tracks SET present = 0 WHERE id = {}", happy[0]));
    assert_eq!(rebuild(&shelf.library, 1).unwrap(), Rebuilt { lists: 1, changed: true });
    let after = shelf.lists();
    assert_eq!(after["happy"], (before["happy"].0, Vec::new()));
    assert_eq!(after["melancholy"].0, before["melancholy"].0);
    assert!(shelf.library.playlists().unwrap().iter().any(|list| list.id == manual && list.name == "Aggressive"));
    assert!(!rebuild(&shelf.library, 1).unwrap().changed, "the same tracks make the same lists");
}

#[test]
fn a_list_holds_four_tracks_of_an_artist_and_twenty_five_in_all() {
    let mut shelf = Shelf::new();
    let happy = shelf.stand_out(0, 40);
    shelf.stand_out(1, 60);
    shelf.stand_out(3, 40);
    shelf.set(&format!("UPDATE tracks SET artist = CASE id % 2 WHEN 0 THEN 'One' ELSE ' one ' END WHERE id < {}", happy[10]));
    rebuild(&shelf.library, 1).unwrap();
    let held = shelf.lists().remove("happy").unwrap().1;
    assert_eq!(held.len(), 25);
    assert_eq!(held.iter().filter(|id| **id < happy[10]).collect::<Vec<_>>(), [&happy[0], &happy[1], &happy[2], &happy[3]]);
}

#[test]
fn a_recording_is_in_one_list_once_and_the_best_copy_stays() {
    let mut shelf = Shelf::new();
    let happy = shelf.stand_out(0, 26);
    shelf.stand_out(1, 40);
    shelf.stand_out(3, 40);
    shelf.set(&format!(
        "UPDATE tracks SET isrc = 'X1' WHERE id IN ({a}, {b});
         UPDATE tracks SET bit_depth = 24, sample_rate_hz = 96000 WHERE id = {b};
         UPDATE tracks SET recording_mbid = 'm' WHERE id IN ({c}, {d});
         UPDATE tracks SET title = 'Same', artist = 'Same', duration_ms = 200000 WHERE id = {e};
         UPDATE tracks SET title = 'same ', artist = 'SAME', duration_ms = 203000 WHERE id = {f};
         UPDATE tracks SET title = 'Same', artist = 'Same', duration_ms = 290000 WHERE id = {g};",
        a = happy[0], b = happy[1], c = happy[2], d = happy[3], e = happy[4], f = happy[5], g = happy[6]
    ));
    rebuild(&shelf.library, 1).unwrap();
    let held = shelf.lists().remove("happy").unwrap().1;
    let mut expected = happy.clone();
    expected.retain(|id| ![happy[0], happy[3], happy[5]].contains(id));
    assert_eq!(held, expected, "one of each recording; a longer take of the same song is another");
}

#[test]
fn a_list_grows_out_of_each_of_the_two_most_played_tracks() {
    let mut shelf = Shelf::new();
    for at in 0..30 {
        shelf.add(&format!("Artist {at}"), [0.5; 6]);
    }
    shelf.set("INSERT INTO track_rollup (track_id, plays) VALUES (10, 3), (20, 9), (5, 1)");
    assert_eq!(rebuild(&shelf.library, 1).unwrap().lists, 2);
    let lists = shelf.lists();
    assert_eq!(lists["like-1"].1[..3], [20, 21, 19], "the seed, then the nearest");
    assert_eq!(lists["like-2"].1[..3], [10, 11, 9]);
    assert_eq!(lists["like-1"].1.len(), 25);
}
