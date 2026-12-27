//! A library to put analyzed tracks in, one by one.

use chilpa_library::store::sonic::{Model, VECTOR_LENGTH};
use chilpa_library::Library;
use rusqlite::params;

pub(crate) struct Shelf {
    pub(crate) library: Library,
    local: i64,
    next: i64,
}

pub(crate) fn model(version: i64) -> Model {
    Model::new("model", version)
}

/// One that points `away` from the first number, by its second.
pub(crate) fn towards(away: f32) -> Vec<f32> {
    let mut vector = vec![0.0; VECTOR_LENGTH];
    (vector[0], vector[1]) = (1.0, away);
    vector
}

impl Shelf {
    pub(crate) fn new() -> Self {
        let library = Library::in_memory().unwrap();
        let local = library.source_id("local", "default").unwrap();
        Self { library, local, next: 1 }
    }

    /// A track by `artist` that nobody has heard; its title and its length
    /// are like no other's.
    pub(crate) fn track(&mut self, artist: &str) -> i64 {
        let id = self.next;
        self.next += 1;
        self.library
            .connection()
            .execute(
                "INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1 * 20000, 1)",
                params![id, self.local, format!("/m/{id}.flac"), format!("Track {id}"), artist],
            )
            .unwrap();
        id
    }

    pub(crate) fn hear(&self, track: i64, version: i64, scores: [f32; 6]) {
        assert!(self.library.hear_now(track, &model(version), scores, &towards(track as f32 / 100.0)).unwrap());
    }

    /// The same, heard by version 1.
    pub(crate) fn add(&mut self, artist: &str, scores: [f32; 6]) -> i64 {
        let id = self.track(artist);
        self.hear(id, 1, scores);
        id
    }

    /// `count` tracks that stand out in one score, each by its own artist.
    pub(crate) fn stand_out(&mut self, score: usize, count: usize) -> Vec<i64> {
        (0..count).map(|at| self.add(&format!("Artist {}", self.next), high_in(score, at))).collect()
    }

    pub(crate) fn set(&self, sql: &str) {
        self.library.connection().execute_batch(sql).unwrap();
    }

    /// Another copy of a track: the same names and nearly the same length.
    pub(crate) fn copy(&mut self, of: i64) -> i64 {
        let id = self.track("");
        self.set(&format!("UPDATE tracks SET (title, artist, duration_ms) = (SELECT title, artist, duration_ms + 500 FROM tracks WHERE id = {of}) WHERE id = {id}"));
        id
    }

    pub(crate) fn number(&self, sql: &str) -> i64 {
        self.library.connection().query_row(sql, [], |row| row.get(0)).unwrap()
    }
}

/// Scores high in one, a little less for each `at`.
pub(crate) fn high_in(score: usize, at: usize) -> [f32; 6] {
    let mut scores = [0.1; 6];
    scores[score] = 0.9 - at as f32 / 1_000.0;
    // Party is party and danceability together.
    if score == 4 {
        scores[5] = scores[4];
    }
    scores
}
