//! What the blacklist hides among what sources list. A listing leaves it
//! out; a record or a page opened directly still opens.

use super::store::{split_year, Card, CardKind, Track};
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
}
