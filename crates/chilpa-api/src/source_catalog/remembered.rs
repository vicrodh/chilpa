//! What a collection is told of the plugins' items it holds.

use super::store::{split_year, CardKind, Format};
use super::Catalog;
use crate::source_opener::{entry_of, of_plugin};
use crate::Chilpa;
use chilpa_mixtapes::{ItemRef, Kind, Now, Shown, Song, Sources};

/// What the catalog remembers of the plugins' items. Nothing here asks a
/// plugin, or fetches a cover.
pub(crate) struct Remembered<'c>(pub(crate) &'c Catalog);

impl Remembered<'_> {
    fn track(&self, path: &str) -> Option<Now> {
        let inner = self.0.lock();
        let track = inner.store.track_named(path)?;
        let (track, art) = (inner.listed(track.clone()), inner.store.art_of(track));
        Some(Now { title: track.title, artist: track.artist, cover: Some(art).filter(|art| !art.is_empty()),
            year: track.metadata["year"].as_i64().and_then(|year| i32::try_from(year).ok()), duration_ms: track.duration_ms as i64,
            quality: track.format.as_ref().map(Format::quality).unwrap_or_default(), refused: !track.playable, ..Now::default() })
    }

    /// What a mix tells these entries by. `None` for one that no plugin
    /// said anything of.
    pub(crate) fn songs(&self, paths: &[String]) -> Vec<Option<Song>> {
        let inner = self.0.lock();
        paths.iter().map(|path| inner.store.track_named(path).map(|track| Song {
            path: path.clone(), title: track.title.clone(), artist: track.artist.clone(), album: track.album.clone(), record: track.album_id,
            length_ms: track.duration_ms, explicit: track.metadata["explicit"] == true, ..Song::default()
        })).collect()
    }

    /// Those of these entries that their source last said cannot be played.
    pub(crate) fn unavailable<'p>(&self, paths: &'p [String]) -> Vec<&'p String> {
        let inner = self.0.lock();
        paths.iter().filter(|path| inner.store.track_named(path).is_some_and(|track| !track.playable)).collect()
    }

    /// The track of an entry as a list shows it, without its cover.
    pub(crate) fn row(&self, path: &str) -> Option<crate::TrackRow> {
        let inner = self.0.lock();
        let track = inner.listed(inner.store.track_named(path)?.clone());
        Some(super::view::row_of(&track, String::new()))
    }

    /// `None` for one that is known only by its reference.
    fn record(&self, id: i64) -> Option<Now> {
        let card = self.0.cards(&[id]).pop().filter(|card| !card.title.is_empty())?;
        let (artist, said) = split_year(&card.artist);
        let tracks = card.tracks.as_ref().map(|tracks| tracks.len() as u64).or_else(|| card.metadata["tracks"].as_u64());
        Some(Now { title: card.title, artist, cover: Some(card.art).filter(|art| !art.is_empty()), year: card.year.or(said), tracks: tracks.map(|count| count as u32),
            duration_ms: 0, release: card.metadata["release_type"].as_str().unwrap_or_default().into(),
            quality: self.0.card_quality(id), refused: card.metadata["available"] == false })
    }
}

impl Sources for Remembered<'_> {
    fn is_off(&self, plugin: &str) -> bool { self.0.turned_off(plugin) || !Chilpa::plugins_dir().join(plugin).is_dir() }

    fn named(&self, plugin: &str) -> (String, String) {
        let name = self.0.name(plugin).or_else(|| self.0.natives()?.source_name(plugin)).unwrap_or_default();
        (name, crate::plugin_icons::image_url(&Chilpa::plugins_dir(), plugin))
    }

    fn now(&self, target: &ItemRef) -> Option<Now> {
        if target.kind == Kind::Track { return self.track(&entry_of(&target.instance, &target.reference)); }
        let id = self.0.lock().store.card_named(&target.instance, &target.reference)?.id;
        self.record(id)
    }

    fn card(&self, target: &ItemRef) -> i64 {
        if target.kind == Kind::Track {
            return self.0.lock().store.track_named(&entry_of(&target.instance, &target.reference)).map_or(0, |track| track.album_id);
        }
        self.0.natives().map_or(0, |natives| self.0.reference_card(&natives, &target.instance, &target.reference))
    }

    fn shown(&self, kind: Kind, id: i64) -> Option<Shown> {
        if kind == Kind::Track {
            let path = self.0.lock().store.tracks.get(&id)?.path.clone();
            let (plugin, reference) = of_plugin(&path)?;
            return Some(Shown { kind, plugin, reference, now: self.track(&path)? });
        }
        let card = self.0.cards(&[id]).pop()?;
        let kind = match card.kind {
            CardKind::Album => Kind::Album,
            CardKind::Playlist => Kind::Playlist,
            CardKind::Artist | CardKind::Label => return None,
        };
        // Its plugin has to be able to give it by its reference alone.
        if self.0.reference_card(&*self.0.natives()?, &card.plugin, &card.identity) != id { return None; }
        Some(Shown { kind, plugin: card.plugin, reference: card.identity, now: self.record(id)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_mixtapes::Origin;
    use serde_json::json;

    #[test]
    fn what_is_remembered_is_read_without_asking() {
        let app = Chilpa::new();
        let image = "https://example.invalid/never-fetched.jpg";
        {
            let store = &mut app.catalog.lock().store;
            store.take_item("one", &json!({"kind": "album", "ref": "album:1", "title": "Record (Deluxe)", "artist": "Ana (1987)", "tracks": 9, "release_type": "ep", "image": image}), 1).unwrap();
            store.take_item("one", &json!({"kind": "album", "ref": "album:2", "title": ""}), 1).unwrap();
            store.take_item_track("one", &json!({"kind": "track", "ref": "track:1", "title": "Song", "artist": "Ana", "image": image, "duration_ms": 1000, "available": false}), None, 1).unwrap();
            store.take_item_track("one", &json!({"kind": "track", "ref": "track:3", "title": "Other", "artist": "Bea", "duration_ms": 2000, "album": "Record (Deluxe)", "album_ref": "album:1"}), None, 1).unwrap();
        }
        let of = |kind, reference: &str| ItemRef { kind, origin: Origin::Plugin, provider: "plugin".into(), instance: "one".into(), reference: reference.into(), members: Vec::new() };
        let memory = Remembered(&app.catalog);
        let record = memory.now(&of(Kind::Album, "album:1")).unwrap();
        assert_eq!((record.title.as_str(), record.artist.as_str(), record.year, record.tracks, record.release.as_str(), record.cover), ("Record (Deluxe)", "Ana", Some(1987), Some(9), "ep", None));
        let track = memory.now(&of(Kind::Track, "track:1")).unwrap();
        assert_eq!((track.title.as_str(), track.duration_ms, track.refused), ("Song", 1000, true));
        assert_eq!(memory.now(&of(Kind::Album, "album:2")), None, "a name that nothing was said of");
        let songs = memory.songs(&["track:3", "track:never", "track:1"].map(|reference| entry_of("one", reference)));
        assert_eq!(songs[0], Some(Song { path: entry_of("one", "track:3"), title: "Other".into(), artist: "Bea".into(), album: "Record (Deluxe)".into(), length_ms: 2000,
            record: app.catalog.lock().store.card_named("one", "album:1").unwrap().id, ..Song::default() }));
        assert_eq!((&songs[1], songs[2].as_ref().map(|song| song.record)), (&None, Some(0)), "one that no plugin named, and one of no record");
        assert_eq!(memory.now(&of(Kind::Playlist, "playlist:never")), None);
        let file = tempfile::NamedTempFile::new().unwrap();
        let here = Some(file.path().display().to_string());
        let card = app.catalog.lock().store.card_named("one", "album:1").unwrap().id;
        app.catalog.lock().store.cards.get_mut(&card).unwrap().art = here.clone().unwrap();
        assert_eq!((memory.now(&of(Kind::Album, "album:1")).unwrap().cover, memory.now(&of(Kind::Track, "track:3")).unwrap().cover), (here.clone(), here), "one that is on disk");
        let inner = app.catalog.lock();
        assert!(inner.queue.covers.is_empty() && inner.queue.queued.is_empty());
        assert_eq!(inner.store.cards.len(), 2, "looking for one makes none");
    }
}
