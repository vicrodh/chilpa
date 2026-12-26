//! Hands a record's names and roles to the Details panel's crate.
use super::artist_document;
use crate::{album_roles, Chilpa, Reader, TrackRow};
use chilpa_album_details::{finish, release, Record};
use serde_json::{json, Value};

impl Reader {
    /// The header's names of a library record, and the credits with the
    /// roles they were read from.
    pub(crate) fn album_people(&self, id: i64, artist: &str, rows: &[TrackRow]) -> (Value, Value) {
        let mut info = json!({"track_credits": rows.iter().map(|row| json!({"artist": row.artist})).collect::<Vec<_>>()});
        let (roles, genres, composers) = album_roles::local_inputs(&self.lib, id);
        album_roles::lay(&mut info, &roles, &genres, &composers);
        let people = artist_document(artist, &info, rows,
            |credit| self.lib.credit_names(credit).unwrap_or_else(|_| vec![credit.to_string()]),
            |path| self.catalog.as_ref().and_then(|catalog| catalog.track_by_path(path)).map(|(track, _)| track.metadata).unwrap_or(Value::Null));
        (people, info["credits"].take())
    }

    /// A library record's details, `None` when there is no such record.
    pub fn album_details(&self, id: i64) -> Option<Value> {
        if id <= 0 { return None; }
        self.lib.read_snapshot(|| {
            let album = crate::browse::album_of(self.lib.album(id).ok()??);
            // Only a record of several artists names them by its tracks.
            let rows: Vec<TrackRow> = if chilpa_library::is_various(&album.artist) {
                self.lib.browse_tracks(&crate::Filter { album: Some(id), ..Default::default() }, crate::TrackOrder::Disc, 10_000).ok()?.into_iter().map(crate::browse::row_of).collect()
            } else { Vec::new() };
            let (people, credits) = self.album_people(id, &album.artist, &rows);
            Some(Record { id, title: &album.title, artist: &album.artist, links: &people["artist_links"], credits: &credits }.stored(&self.lib, album_roles::label))
        }).map_err(|error| eprintln!("chilpa-queries: album details failed: {error}")).ok().flatten()
    }

    /// Ends what `Chilpa::source_album_details` began, with the library.
    pub fn finish_album_details(&self, found: &mut Value) {
        finish(&self.lib, found, |id| self.source_index().1.holds(id));
    }

    /// The page MusicBrainz has for that edition, when its files or its
    /// source name it. It reads a file: only a click asks for it.
    pub fn album_release_page(&self, id: i64) -> Option<String> {
        let hint: Value = serde_json::from_str(&self.album_artwork_hint(id)).ok()?;
        release(hint["release_id"].as_str()?)
    }
}

impl Chilpa {
    /// The details of a source's record as its card and its tracks already
    /// read have them, for a reader to finish; `None` for a playlist, which
    /// is a card too. Nothing is asked of the source, not even its cover.
    pub fn source_album_details(&mut self, id: i64) -> Option<Value> {
        let card = self.catalog.cards(&[id]).pop().filter(|card| card.kind == crate::source_catalog::store::CardKind::Album)?;
        let album = crate::source_catalog::view::album_of(&card);
        let read = card.tracks.as_deref().map(|ids| self.catalog.tracks_by_ids(ids)).unwrap_or_default();
        let rows: Vec<TrackRow> = read.into_iter().map(|(track, art)| crate::source_catalog::view::row_of(&track, art)).collect();
        let inputs = (Vec::new(), crate::source_catalog::genres::own_genres(&card.metadata, &card.genre), album_roles::composers_of(&rows));
        let mut info = card.metadata;
        if !info.is_object() { info = json!({}); }
        info["plugin"] = json!(card.plugin);
        let (people, credits) = self.album_people(&album.artist, &info, &rows, &inputs);
        Some(Record { id, title: &album.title, artist: &album.artist, links: &people["artist_links"], credits: &credits }
            .carded(&card.plugin, &info, !self.catalog.turned_off(&card.plugin), album_roles::label))
    }
}

#[cfg(test)]
mod tests;
