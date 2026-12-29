mod ideas;
mod page;
mod taken;
mod visit;

use crate::{dismiss, take, undo, Accepted, Given, Idea, Page, Section};
use chilpa_library::store::blacklist::{BlacklistEntry, BlacklistKind};
use chilpa_library::store::sonic::{Model, VECTOR_LENGTH};
use chilpa_library::store::tags::SourceItem;
use chilpa_library::Library;
use std::collections::HashMap;

/// A library to put tracks in, one by one.
pub(super) struct Shelf {
    pub library: Library,
    next: i64,
    moods: HashMap<i64, &'static str>,
}

pub(super) const WITH: Given = Given { moods: true, suggest: true, copies: true, mention: true, seed: 1 };
pub(super) const WITHOUT: Given = Given { moods: false, ..WITH };

impl Shelf {
    pub fn new() -> Self {
        Self::of(Library::in_memory().unwrap())
    }

    pub fn at(path: &std::path::Path) -> Self {
        Self::of(Library::open(path).unwrap())
    }

    fn of(library: Library) -> Self {
        library.source_id("local", "default").unwrap();
        Self { library, next: 1, moods: HashMap::new() }
    }

    pub fn set(&self, sql: &str) {
        self.library.connection().execute_batch(sql).unwrap();
    }

    /// A track like no other, by its own artist.
    pub fn track(&mut self) -> i64 {
        let id = self.next;
        self.next += 1;
        self.set(&format!(
            "INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at)
             SELECT {id}, id, '/m/{id}.flac', 'Track {id}', 'Artist {id}', {id} * 20000, 1 FROM sources WHERE kind = 'local'"));
        id
    }

    /// Another copy of a track, nearly as long.
    pub fn copy(&mut self, of: i64) -> i64 {
        let id = self.track();
        self.set(&format!("UPDATE tracks SET (title, artist, duration_ms) = (SELECT title, artist, duration_ms + 500 FROM tracks WHERE id = {of}) WHERE id = {id}"));
        id
    }

    /// Has it heard as pointing `away` from the first number, by its second.
    pub fn hear(&self, track: i64, away: f32) {
        let mut vector = vec![0.0; VECTOR_LENGTH];
        (vector[0], vector[1]) = (1.0, away);
        assert!(self.library.hear_now(track, &Model::new("model", 1), [0.5; 6], &vector).unwrap());
    }

    /// Puts it in a mood, by its key.
    pub fn put(&mut self, track: i64, mood: &'static str) {
        self.hear(track, 0.5);
        self.moods.insert(track, mood);
        self.library.set_sonic_moods(&Model::new("model", 1), &self.moods, &[]).unwrap();
    }

    pub fn mood(&mut self, mood: &'static str, tracks: usize) -> Vec<i64> {
        (0..tracks).map(|_| { let track = self.track(); self.put(track, mood); track }).collect()
    }

    pub fn tag(&self, name: &str, tracks: &[i64]) -> i64 {
        let tag = self.library.create_tag(name, "mine").unwrap();
        self.library.tag_tracks(tag, tracks, true, "hand").unwrap();
        tag
    }

    /// Six tracks with a tag, all pointing close to `away`.
    pub fn learned(&mut self, name: &str, away: f32) -> i64 {
        let tracks: Vec<i64> = (0..6).map(|at| { let track = self.track(); self.hear(track, away + at as f32 / 100.0); track }).collect();
        self.tag(name, &tracks)
    }

    /// Of a record, each with its number, heard at `at` when it is not 0.
    pub fn album(&mut self, title: &str, tracks: usize, at: i64) -> (i64, Vec<i64>) {
        let tracks: Vec<i64> = (0..tracks).map(|_| self.track()).collect();
        let id = tracks[0];
        self.set(&format!("INSERT INTO albums (id, title, album_artist, artwork_path) VALUES ({id}, '{title}', 'Band', '/{id}.jpg')"));
        for (number, track) in tracks.iter().enumerate() {
            self.set(&format!("UPDATE tracks SET album_id = {id}, track_number = {} WHERE id = {track}", number + 1));
        }
        if at > 0 {
            self.set(&format!("INSERT INTO play_events (track_id, source_id, started_at, played_ms, duration_ms) SELECT id, source_id, {at}, duration_ms, duration_ms FROM tracks WHERE id = {id}"));
        }
        (id, tracks)
    }

    /// A tag on an item of a source, with its code.
    pub fn tag_item(&self, tag: i64, identity: &str, isrc: &str) {
        self.library.tag_source_items(tag, &[SourceItem { source: "p", kind: "track", identity, isrc: Some(isrc) }], true, "hand").unwrap();
    }

    pub fn tagged(&self, tag: i64) -> Vec<i64> {
        let mut tracks: Vec<i64> = self.library.tagged_tracks().unwrap().remove(&tag).unwrap_or_default().into_iter().collect();
        tracks.sort_unstable();
        tracks
    }

    pub fn page(&self, given: Given) -> Page {
        crate::page(&self.library, &given).unwrap()
    }

    /// Has the blacklist hide everything of an artist.
    pub fn block(&self, artist: &str) {
        let (key, text) = (artist.to_lowercase(), String::new);
        self.library.blacklist_add(&BlacklistEntry { kind: BlacklistKind::Artist, name: key.clone(), key, artist: text(), artwork: text(), origin: text(), added_at: 1 }).unwrap();
        self.library.refresh_blacklist(&[]).unwrap();
    }

    /// A better copy of a track, by an artist of its own.
    pub fn better(&mut self, of: i64) -> i64 {
        let id = self.copy(of);
        self.set(&format!("UPDATE tracks SET isrc = 'USAAA{of:07}' WHERE id IN ({of}, {id}); UPDATE tracks SET artist = 'Artist {id}', bit_depth = 24, sample_rate_hz = 96000 WHERE id = {id}"));
        id
    }

    /// `None` when it says that the tag is gone.
    pub fn take(&self, idea: &Idea) -> Option<Accepted> {
        take(&self.library, idea).unwrap()
    }

    /// Whether the tag was still there.
    pub fn undo(&self, taken: &Accepted) -> bool {
        undo(&self.library, taken).unwrap()
    }

    /// Whether the tag was still there.
    pub fn dismiss(&self, idea: &Idea) -> bool {
        dismiss(&self.library, idea).unwrap().is_some()
    }

    pub fn refused(&self) -> usize {
        self.library.dismissed_tracks().unwrap().values().map(|tracks| tracks.len()).sum()
    }

    /// Every idea on the page, whatever its section.
    pub fn ideas(&self, given: Given) -> Vec<Idea> {
        self.page(given).sections.into_iter().flat_map(|section| match section {
            Section::Ready(ideas) | Section::Copies(ideas) | Section::Moods(ideas) => ideas,
            Section::Heard { .. } => Vec::new(),
        }).collect()
    }
}

pub(super) fn sorted(tracks: &[i64]) -> Vec<i64> {
    let mut tracks = tracks.to_vec();
    tracks.sort_unstable();
    tracks
}
