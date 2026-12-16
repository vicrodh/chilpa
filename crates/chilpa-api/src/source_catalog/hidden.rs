//! What the blacklist hides among what sources list. A listing leaves it
//! out; a record or a page opened directly still opens.

use super::store::{split_year, Card, CardKind, Store, Track};
use super::{composers, genres, Catalog};
use crate::blacklist::{Blacklist, TrackFacts};
use crate::credits::TrackCredits;
use crate::library_sources::SourceItem;
use serde_json::Value;
use std::sync::Arc;

impl Catalog {
    /// The photo of the list the catalog filters with.
    pub(crate) fn blacklist(&self) -> Arc<Blacklist> {
        self.blacklist
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// A new photo. When it hides something else than the one before, the
    /// integrated index is built again and every listing reads again, and
    /// it says so. One that hides the same (the first read of an empty
    /// list, a change of a list that is off) is kept without a word.
    pub(crate) fn set_blacklist(&self, photo: Arc<Blacklist>) -> bool {
        let moved = {
            let mut kept = self.blacklist.write().unwrap_or_else(|e| e.into_inner());
            let moved = kept.revision != photo.revision;
            *kept = photo;
            moved
        };
        if moved {
            self.clear_integrated_index();
            self.changed();
        }
        moved
    }

    /// Those cards, without the ones the list hides.
    pub(crate) fn shown_cards(&self, ids: &[i64]) -> Vec<Card> {
        let blacklist = self.blacklist();
        let cards = self.cards(ids);
        if !blacklist.active() {
            return cards;
        }
        cards
            .into_iter()
            .filter(|card| !blacklist.hides_card(card))
            .collect()
    }
}

/// Whether `key` is the track list of a record or a playlist opened by
/// itself: its page's own tracks, or the first track shelf of a page whose
/// header is the record or the playlist, the one its header plays. Such a
/// list shows every track, the blocked ones too; playing it skips them
/// (`Chilpa::playable`). Every other listing stays cut.
pub(super) fn opened_record(store: &Store, key: &str) -> bool {
    let (page, shelf) = match key.split_once('|') {
        Some((page, _)) => (page, Some(key)),
        None => (key, None),
    };
    let Some(stored) = store.shelves.get(page) else {
        return false;
    };
    let document = &stored.document;
    let header = if document["header"].is_object() {
        &document["header"]
    } else {
        document
    };
    if !matches!(header["kind"].as_str(), Some("album" | "playlist")) {
        return false;
    }
    let Some(shelf) = shelf else {
        return true;
    };
    document["shelves"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["kind"] == "track")
        .and_then(|row| row["key"].as_str())
        .is_some_and(|own| {
            shelf == own
                || shelf
                    .strip_prefix(own)
                    .is_some_and(|tag| tag.starts_with('#'))
        })
}

fn names(credits: &TrackCredits) -> impl Iterator<Item = &str> {
    credits
        .artists
        .iter()
        .chain(&credits.featured)
        .map(|person| person.name.as_str())
}

impl Blacklist {
    /// An artist card by its name; a record by its artist, its credits and
    /// its own genres. Playlists and labels are never hidden.
    pub(crate) fn hides_card(&self, card: &Card) -> bool {
        if !self.active() {
            return false;
        }
        match card.kind {
            CardKind::Artist => self.hides_artist(&card.title),
            CardKind::Album => self.hides_said_record(
                &card.title,
                &card.artist,
                &card.metadata,
                &card.genre,
                &card.plugin,
            ),
            _ => false,
        }
    }

    /// A source's record by what it says of itself: its title, its artist (a
    /// year may follow it), its credits and its own genres. A listing's card
    /// and a search result are judged the same way.
    pub(crate) fn hides_said_record(
        &self,
        title: &str,
        artist: &str,
        metadata: &Value,
        genre: &str,
        plugin: &str,
    ) -> bool {
        if !self.active() {
            return false;
        }
        let (artist, _) = split_year(artist);
        let credits = TrackCredits::source(&artist, metadata, plugin);
        let credited: Vec<&str> = names(&credits).collect();
        let genres = genres::own_genres(metadata, genre);
        let genres: Vec<&str> = genres.iter().map(String::as_str).collect();
        self.hides_album(title, &artist, &credited, &genres)
    }

    /// A source's track by its own credits and genres, and by its record.
    pub(crate) fn hides_source_track(&self, track: &Track, card: Option<&Card>) -> bool {
        if !self.active() {
            return false;
        }
        if card.is_some_and(|card| self.hides_card(card)) {
            return true;
        }
        let (album_artist, album_title) = match card {
            Some(card) => (split_year(&card.artist).0, card.title.clone()),
            None => (String::new(), track.album.clone()),
        };
        self.hides_said_track(
            &track.artist,
            &track.metadata,
            &track.plugin,
            &album_title,
            &album_artist,
        )
    }

    /// A source's track by what it says of itself: its performer, its
    /// credits, composers and genres, and its record's title and artist. A
    /// listing's track and a search result are judged the same way.
    pub(crate) fn hides_said_track(
        &self,
        artist: &str,
        metadata: &Value,
        plugin: &str,
        album_title: &str,
        album_artist: &str,
    ) -> bool {
        if !self.active() {
            return false;
        }
        let credits = TrackCredits::source(artist, metadata, plugin);
        if names(&credits).any(|name| self.hides_artist(name)) {
            return true;
        }
        let mut composers = composers::own_composers(metadata);
        composers.extend(credits.composers.iter().map(|person| person.name.clone()));
        let composers: Vec<&str> = composers.iter().map(String::as_str).collect();
        let genres = genres::own_genres(metadata, "");
        let genres: Vec<&str> = genres.iter().map(String::as_str).collect();
        self.hides_track(&TrackFacts {
            artist,
            composers: &composers,
            album_title,
            album_artist,
            genres: &genres,
        })
    }

    /// An item of an integrated library: a record by its own facts, a track
    /// by its own and its record's.
    pub(crate) fn hides_source_item(&self, item: &SourceItem) -> bool {
        if !self.active() {
            return false;
        }
        let artists: Vec<&str> = item.artists.iter().map(String::as_str).collect();
        let genres: Vec<&str> = item.genres.iter().map(String::as_str).collect();
        if item.track == 0 {
            return self.hides_album(&item.album_title, &item.album_artist, &artists, &genres);
        }
        let artist = item
            .track_names
            .as_ref()
            .map(|names| names.0.as_str())
            .or(artists.first().copied())
            .unwrap_or_default();
        let composers: Vec<&str> = item.composers.iter().map(String::as_str).collect();
        artists.iter().any(|name| self.hides_artist(name))
            || self.hides_track(&TrackFacts {
                artist,
                composers: &composers,
                album_title: &item.album_title,
                album_artist: &item.album_artist,
                genres: &genres,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::super::store::Shelf;
    use super::*;
    use serde_json::json;

    fn seeded(key: &str, cards: Vec<Card>, tracks: Vec<Track>) -> Arc<Catalog> {
        let catalog = Catalog::new();
        {
            let mut inner = catalog.lock();
            inner.loaded = true;
            let shelf = Shelf {
                cards: cards.iter().map(|card| card.id).collect(),
                tracks: tracks.iter().map(|track| track.id).collect(),
                epoch: 1,
                read_at: super::super::now(),
                ..Default::default()
            };
            for card in cards {
                inner.store.cards.insert(card.id, card);
            }
            for track in tracks {
                inner.store.tracks.insert(track.id, track);
            }
            inner.store.shelves.insert(key.into(), shelf);
            inner.queue.queued.clear();
        }
        catalog
    }

    fn record(id: i64, title: &str, artist: &str) -> Card {
        Card {
            id,
            plugin: "fixture".into(),
            kind: CardKind::Album,
            title: title.into(),
            artist: artist.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_blocked_record_leaves_a_listing_whatever_id_the_catalog_gave_it() {
        // The same record read in two runs carries two ids: the key is its
        // title and artist, so both copies go.
        let key = "fixture route:discover:0";
        let catalog = seeded(
            key,
            vec![
                record(-1, "Record", "Band"),
                record(-50, "Record (Deluxe Edition)", "Band"),
                record(-2, "Other", "Band"),
                Card {
                    id: -3,
                    kind: CardKind::Artist,
                    title: "Blocked Singer".into(),
                    ..Default::default()
                },
            ],
            Vec::new(),
        );
        assert_eq!(
            catalog.shelf_snapshot(key, "").0.len(),
            4,
            "an empty list hides nothing"
        );
        catalog.set_blacklist(Arc::new(Blacklist::of(
            &["Blocked Singer"],
            &[("Record", "Band")],
            &[],
        )));
        let shown: Vec<i64> = catalog
            .shelf_snapshot(key, "")
            .0
            .iter()
            .map(|card| card.id)
            .collect();
        assert_eq!(shown, [-2]);
        assert_eq!(
            catalog
                .shown_cards(&[-1, -2, -3, -50])
                .iter()
                .map(|card| card.id)
                .collect::<Vec<_>>(),
            [-2]
        );
        assert!(catalog.card(-1).is_some(), "the record itself still opens");
    }

    #[test]
    fn a_featured_artist_takes_only_the_track_and_the_count_follows() {
        let key = "fixture route:discover:1";
        let track = |id: i64, artist: &str, metadata| Track {
            id,
            path: format!("fixture:{id}"),
            plugin: "fixture".into(),
            title: format!("Song {id}"),
            artist: artist.into(),
            album: "Shared".into(),
            metadata,
            playable: true,
            ..Default::default()
        };
        let guest = json!({"artists": [{"name": "Band", "roles": ["MainArtist"]}, {"name": "Guest", "roles": ["FeaturedArtist"]}]});
        let catalog = seeded(
            key,
            Vec::new(),
            vec![
                track(-11, "Band", json!({})),
                track(-12, "Band", guest),
                track(-13, "Band", json!({})),
            ],
        );
        catalog.set_blacklist(Arc::new(Blacklist::of(&["Guest"], &[], &[])));
        let shown: Vec<i64> = catalog
            .shelf_tracks(key)
            .iter()
            .map(|(track, _)| track.id)
            .collect();
        assert_eq!(shown, [-11, -13]);
        assert_eq!(
            catalog.shelf_snapshot(key, "").1,
            2,
            "the listing's track count says what it shows"
        );
        catalog.set_blacklist(Arc::new(Blacklist::default()));
        assert_eq!(
            catalog.shelf_tracks(key).len(),
            3,
            "off or empty, everything is back"
        );
    }

    #[test]
    fn a_record_carrying_a_blocked_genre_goes_with_its_tracks() {
        let photo = Blacklist::of(&[], &[], &["Reggaeton"]);
        let mut card = record(-1, "Calle", "Someone");
        card.metadata = json!({"genres": ["Reggaetón"]});
        assert!(photo.hides_card(&card));
        let track = Track {
            id: -2,
            artist: "Someone".into(),
            album_id: -1,
            ..Default::default()
        };
        assert!(photo.hides_source_track(&track, Some(&card)));
        assert!(
            !photo.hides_source_track(&track, None),
            "a track that carries no genre is not hidden by one"
        );
    }

    #[test]
    fn more_from_leaves_out_the_blocked_copies_of_a_source() {
        let artist = "Band";
        let key = format!("fixture matching-artist-v3:{artist}");
        let catalog = seeded(
            &key,
            vec![record(-1, "Kept", artist), record(-2, "Blocked", artist)],
            Vec::new(),
        );
        catalog.set_blacklist(Arc::new(Blacklist::of(&[], &[("Blocked", artist)], &[])));
        let album = crate::Album {
            id: 9,
            title: "Current".into(),
            artist: artist.into(),
            year: None,
            track_count: 0,
            artwork_path: String::new(),
            play_count: 0,
            explicit: None,
            ai_generated: None,
        };
        let shelf = crate::album_shelves::same_artist(
            &album,
            Vec::new(),
            Some(catalog.as_ref()),
            vec!["fixture".into()],
            8,
        );
        assert_eq!(shelf.iter().map(|album| album.id).collect::<Vec<_>>(), [-1]);
    }

    fn shelf_ids(catalog: &Catalog, key: &str) -> Vec<i64> {
        catalog
            .shelf_tracks(key)
            .iter()
            .map(|(track, _)| track.id)
            .collect()
    }

    #[test]
    fn a_record_or_a_playlist_opened_by_itself_shows_every_track_and_playing_skips_the_blocked() {
        let mut api = crate::Chilpa::new();
        api.library = Some(chilpa_library::Library::in_memory().unwrap());
        let guest = json!({"artists": [{"name": "Band", "roles": ["MainArtist"]}, {"name": "Guest", "roles": ["FeaturedArtist"]}]});
        let track = |id: i64, album_id: i64, album: &str, metadata: serde_json::Value| Track {
            id,
            path: crate::source_opener::entry_of("fixture", &format!("track:{}", -id)),
            plugin: "fixture".into(),
            title: format!("Song {id}"),
            artist: "Band".into(),
            album: album.into(),
            album_id,
            metadata,
            playable: true,
            ..Default::default()
        };
        let (record_page, list_page) = ("fixture native:album:7", "fixture native:playlist:9");
        let record_tracks = format!("{record_page}|tracks");
        let list_tracks = format!("{list_page}|tracks");
        let listing = "fixture route:discover:0";
        {
            let mut inner = api.catalog.lock();
            inner.loaded = true;
            inner.store.cards.insert(-1, record(-1, "Record", "Band"));
            for row in [
                track(-11, -1, "Record", json!({})),
                track(-12, -1, "Record", json!({})),
                track(-21, 0, "Mix", json!({})),
                track(-22, 0, "Mix", guest),
            ] {
                inner.store.tracks.insert(row.id, row);
            }
            let shelf = |tracks: Vec<i64>, document: serde_json::Value| Shelf {
                tracks,
                document,
                epoch: 1,
                read_at: super::super::now(),
                ..Default::default()
            };
            inner.queue.queued.clear();
            let shelves = &mut inner.store.shelves;
            for (page, kind, own) in [
                (record_page, "album", &record_tracks),
                (list_page, "playlist", &list_tracks),
            ] {
                let document = json!({"header": {"kind": kind}, "shelves": [
                    {"id": "more", "kind": "album", "key": format!("{page}|more")},
                    {"id": "tracks", "kind": "track", "key": own},
                ]});
                shelves.insert(page.into(), shelf(Vec::new(), document));
            }
            shelves.insert(record_tracks.clone(), shelf(vec![-11, -12], json!({})));
            shelves.insert(list_tracks.clone(), shelf(vec![-21, -22], json!({})));
            shelves.insert(listing.into(), shelf(vec![-11, -12, -21, -22], json!({})));
        }
        api.catalog.set_blacklist(Arc::new(Blacklist::of(
            &["Guest"],
            &[("Record", "Band")],
            &[],
        )));
        assert_eq!(
            shelf_ids(&api.catalog, &record_tracks),
            [-11, -12],
            "a blocked record opened by itself shows its tracks"
        );
        assert_eq!(
            shelf_ids(&api.catalog, &list_tracks),
            [-21, -22],
            "a playlist shows the track of a blocked guest"
        );
        assert_eq!(
            shelf_ids(&api.catalog, listing),
            [-21],
            "a listing still leaves them out"
        );
        assert_eq!(
            api.catalog.shelf_snapshot(&record_tracks, "").1,
            2,
            "the record's count says what it shows"
        );
        let paths: Vec<String> = [-11, -12, -21, -22]
            .into_iter()
            .map(|id: i64| crate::source_opener::entry_of("fixture", &format!("track:{}", -id)))
            .collect();
        assert_eq!(
            api.playable(&paths),
            [paths[2].clone()],
            "playing them skips what the list hides"
        );
    }
}
