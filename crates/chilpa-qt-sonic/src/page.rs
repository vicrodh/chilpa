//! What the pages hold, read off the window's thread.

use chilpa_api::{MoodCard, Reader, TrackRow};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Tracks that sound like one, on its page.
pub(crate) const ALIKE: usize = 50;

/// The shelves of the page: the moods, and tracks to offer more like.
pub(crate) struct Shelves {
    pub(crate) moods: Vec<MoodCard>,
    pub(crate) seeds: Vec<i64>,
    /// The rows of the seeds, for their names and covers.
    rows: Vec<TrackRow>,
}

impl Shelves {
    pub(crate) fn read(reader: &Reader) -> Result<Self, String> {
        let (moods, seeds) = (reader.moods()?, reader.like_seeds()?);
        let rows = reader.tracks_in_order(&seeds)?;
        Ok(Self { moods, seeds, rows })
    }

    pub(crate) fn moods_document(cards: &[MoodCard]) -> Value {
        cards.iter().map(|card| json!({"key": card.key, "name": card.name, "tracks": card.tracks, "enough": card.enough, "covers": card.covers})).collect()
    }

    pub(crate) fn seeds_document(&self, seeds: &[i64]) -> Value {
        self.rows.iter().filter(|row| seeds.contains(&row.id))
            .map(|row| json!({"id": row.id, "title": row.title, "artist": row.artist, "cover": row.artwork_path})).collect()
    }
}

/// A mood opened, or what sounds like a track.
#[derive(Default)]
pub(crate) struct Page {
    /// The track it sounds like is not in the library any more.
    pub(crate) gone: bool,
    pub(crate) title: String,
    pub(crate) rows: Vec<TrackRow>,
    /// The copies that can play of the tracks that have more than one.
    pub(crate) copies: HashMap<i64, usize>,
    /// The order Play takes them in.
    pub(crate) play: Vec<String>,
}

impl Page {
    pub(crate) fn read(reader: &Reader, track: i64, key: &str, seed: u64) -> Result<Self, String> {
        if track > 0 { Self::alike(reader, track) } else { Self::mood(reader, key, seed) }
    }

    fn mood(reader: &Reader, key: &str, seed: u64) -> Result<Self, String> {
        let mood = reader.mood(key, seed)?;
        let rows = reader.tracks_in_order(&mood.tracks.iter().map(|entry| entry.track).collect::<Vec<_>>())?;
        let paths: HashMap<i64, &String> = rows.iter().map(|row| (row.id, &row.path)).collect();
        let play = mood.play.iter().filter_map(|id| paths.get(id).map(|path| (*path).clone())).collect();
        let title = chilpa_api::MOOD_NAMES.iter().find(|(known, _)| *known == key).map(|(_, name)| (*name).to_owned()).unwrap_or_default();
        Ok(Self { title, copies: more_than_one(mood.tracks.iter().map(|entry| (entry.track, entry.copies))), play, rows, ..Self::default() })
    }

    /// It plays the track itself first, and then what sounds like it.
    fn alike(reader: &Reader, track: i64) -> Result<Self, String> {
        let Some(itself) = reader.tracks_in_order(&[track])?.pop() else { return Ok(Self { gone: true, ..Self::default() }) };
        let found: Vec<_> = reader.sounds_like(track, ALIKE)?.unwrap_or_default().into_iter().filter(|alike| alike.near).collect();
        let rows = reader.tracks_in_order(&found.iter().map(|alike| alike.track).collect::<Vec<_>>())?;
        let play = std::iter::once(&itself).chain(&rows).map(|row| row.path.clone()).collect();
        Ok(Self { gone: false, title: itself.title, copies: more_than_one(found.iter().map(|alike| (alike.track, alike.copies))), play, rows })
    }

    /// What its head says.
    pub(crate) fn document(&self) -> Value {
        let mut covers: Vec<&str> = Vec::new();
        for art in self.rows.iter().map(|row| row.artwork_path.as_str()).filter(|art| !art.is_empty()) {
            if !covers.contains(&art) { covers.push(art); }
            if covers.len() == 4 { break; }
        }
        let artists: std::collections::HashSet<&str> = self.rows.iter().map(|row| row.artist.as_str()).collect();
        json!({
            "gone": self.gone, "title": self.title, "count": self.rows.len(), "artists": artists.len(),
            "covers": covers.into_iter().map(chilpa_qt_kit::format::art_address).collect::<Vec<_>>(),
        })
    }

    /// Takes a row out, and says where it was, so it can go back.
    pub(crate) fn take(&mut self, row: usize) -> Option<Taken> {
        if row >= self.rows.len() { return None; }
        let track = self.rows.remove(row);
        let turn = self.play.iter().position(|path| *path == track.path);
        if let Some(turn) = turn { self.play.remove(turn); }
        Some(Taken { row, turn, track })
    }

    pub(crate) fn put_back(&mut self, taken: Taken) {
        if let Some(turn) = taken.turn { self.play.insert(turn.min(self.play.len()), taken.track.path.clone()); }
        self.rows.insert(taken.row.min(self.rows.len()), taken.track);
    }
}

#[derive(Clone)]
pub(crate) struct Taken {
    row: usize,
    turn: Option<usize>,
    pub(crate) track: TrackRow,
}

fn more_than_one(tracks: impl Iterator<Item = (i64, usize)>) -> HashMap<i64, usize> {
    tracks.filter(|(_, copies)| *copies > 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Page {
        let row = |id: i64| TrackRow {
            id, path: format!("/m/{id}.flac"), title: format!("T{id}"), artist: "A".into(), album: String::new(), album_id: 0, disc: 0, number: 0,
            position: String::new(), duration_ms: 0, plays: 0, quality: Default::default(), bit_depth: None, artwork_path: String::new(), available: true,
            composer: String::new(), disc_subtitle: String::new(), work: String::new(), section: String::new(), root_work_id: 0,
            composer_target: String::new(), groups: None, explicit: None, ai_generated: None, credits: None,
        };
        Page { rows: (1..=4).map(row).collect(), play: [3, 1, 4, 2].map(|id| format!("/m/{id}.flac")).to_vec(), ..Page::default() }
    }

    fn ids(page: &Page) -> Vec<i64> {
        page.rows.iter().map(|row| row.id).collect()
    }

    #[test]
    fn what_was_taken_out_goes_back_where_it_was() {
        let mut page = page();
        let before = page.play.clone();
        let taken = page.take(2).unwrap();
        assert_eq!((taken.track.id, ids(&page)), (3, vec![1, 2, 4]));
        assert_eq!(page.play, ["/m/1.flac", "/m/4.flac", "/m/2.flac"], "Play leaves it out as well");
        page.put_back(taken);
        assert_eq!((ids(&page), page.play), (vec![1, 2, 3, 4], before));
    }

    #[test]
    fn a_row_that_is_not_there_takes_nothing() {
        let mut page = page();
        assert!(page.take(4).is_none());
        assert_eq!(ids(&page), [1, 2, 3, 4]);
    }

    #[test]
    fn only_tracks_with_more_copies_are_told_of() {
        assert_eq!(more_than_one([(1, 1), (2, 3)].into_iter()), HashMap::from([(2, 3)]));
    }
}
