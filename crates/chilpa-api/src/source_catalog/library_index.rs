//! What the listener brought from a source into the library, read for its
//! screens: the records of its saved albums and the tracks of its saved
//! tracks, compact, under one lock and without asking the plugin.

use super::store::{Card, CardKind, Store, Track};
use super::Catalog;
use crate::library_sources::SourceItem;
use serde_json::Value;

/// Names a field holds as a list, or as one text when the list is absent.
pub(super) fn names(metadata: &Value, list: &str, single: &str) -> Vec<String> {
    let clean = |text: &str| Some(text.trim().to_string()).filter(|t| !t.is_empty());
    let found: Vec<String> = match metadata.get(list).and_then(Value::as_array) {
        Some(values) => values.iter().filter_map(Value::as_str).filter_map(clean).collect(),
        None => metadata.get(single).and_then(Value::as_str).and_then(clean).into_iter().collect(),
    };
    let mut seen = std::collections::HashSet::new();
    found.into_iter().filter(|name| seen.insert(name.to_lowercase())).collect()
}

fn text(metadata: &Value, key: &str) -> String {
    metadata.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string()
}

/// A year the item states, or the one its release date starts with.
fn year(metadata: &Value) -> Option<i32> {
    metadata.get("year").and_then(Value::as_i64).and_then(|y| i32::try_from(y).ok())
        .or_else(|| text(metadata, "release_date").get(..4).and_then(|y| y.parse().ok()))
        .filter(|y| *y > 0)
}

/// A genre list without the root some sources put above every genre.
fn genres(metadata: &Value, card_genre: &str) -> Vec<String> {
    let mut found = super::genres::own_genres(metadata, card_genre);
    if found.is_empty() && !card_genre.trim().is_empty() { found.push(card_genre.trim().to_string()); }
    found.retain(|genre| !genre.eq_ignore_ascii_case("music"));
    found
}

pub(super) fn track_groups(track: &Track) -> Option<Box<crate::TrackGroups>> {
    let groups = crate::TrackGroups {
        year: year(&track.metadata),
        genre: chilpa_library::first_name(&genres(&track.metadata, "")),
        label: text(&track.metadata, "label"),
        composer: chilpa_library::first_name(&chilpa_library::classical::canonicalize_composers(super::composers::own_composers(&track.metadata))),
    };
    (groups != crate::TrackGroups::default()).then(|| Box::new(groups))
}

fn release_type(metadata: &Value) -> String {
    chilpa_library::release_kind::normalize(&text(metadata, "release_type")).unwrap_or_default().to_string()
}

/// The library's names for a quality tier and a format.
fn quality(format: Option<&super::store::Format>) -> (&'static str, &'static str) {
    use crate::quality::Tier;
    let Some(format) = format else { return ("unknown", "") };
    let tier = match format.quality().tier {
        Tier::Lossy => "lossy", Tier::Lossless => "lossless", Tier::HiRes => "hires", Tier::Dsd => "dsd", Tier::Unknown => "unknown",
    };
    let key = match format.codec.as_str() {
        "flac" => "flac", "alac" => "alac", "aac" => "aac", "mp3" => "mp3", "vorbis" => "ogg",
        "opus" => "opus", "wav" => "wav", "aiff" => "aiff", "dsd" => "dsd", _ => "",
    };
    (tier, key)
}

fn record(card: &Card, enrichment: &super::genres::State, at: u64) -> SourceItem {
    let (tier, format) = quality(card.format.as_ref());
    let tracks = card.tracks.as_ref().map_or_else(|| card.metadata["tracks"].as_u64().unwrap_or_default() as usize, Vec::len);
    SourceItem {
        album: card.id,
        favorite_album:card.metadata["favorite"].as_bool().unwrap_or(false),
        plugin: card.plugin.clone(),
        identity: card.identity.clone(),
        album_identity: card.identity.clone(),
        album_artist: card.artist.clone(),
        album_title: card.title.clone(),
        title: card.title.clone(),
        artists: [card.artist.clone()].into_iter().filter(|a| !a.trim().is_empty()).collect(),
        year: card.year.or_else(|| year(&card.metadata)),
        genres: enrichment.of_card(card, at).into_iter().filter(|g| !g.eq_ignore_ascii_case("music")).collect(),
        label: text(&card.metadata, "label"),
        composers: chilpa_library::classical::canonicalize_composers(names(&card.metadata, "composers", "composer")).into_iter().filter(|name| !chilpa_library::classical::is_excluded_composer(name)).collect(),
        added_at: card.metadata["added_at"].as_i64().unwrap_or(0),
        release_type: release_type(&card.metadata),
        duration_ms: card.metadata["duration_ms"].as_u64().unwrap_or(0),
        tier, format, tracks,
        bits: card.format.as_ref().and_then(|f| f.bits).map(i64::from), rate: card.format.as_ref().and_then(|f| f.rate).map(i64::from),
        ..SourceItem::default()
    }
}

/// What each album's record credits its tracks with, read once per album
/// while the listing is built.
#[derive(Default)]
struct AlbumCredits(std::collections::HashMap<i64, chilpa_library::classical::Attribution>);

impl AlbumCredits {
    /// The composers `card` credits `track` with, independent of whether
    /// `card.tracks` is loaded.
    fn of(&mut self, card: &Card, track: &Track) -> Vec<String> {
        let attribution = self.0.entry(card.id).or_insert_with(|| {
            chilpa_library::classical::Attribution::new(&card.title, &names(&card.metadata, "composers", "composer"))
        });
        attribution.of_track(&track.title)
    }
}

/// A track, with what its record says of what the track does not.
/// `album_credit`: the composers its record credits it with.
fn song(track: &Track, card: Option<&Card>, saved: bool, enrichment: &super::genres::State, credits: &super::composers::State, album_credit: Vec<String>, at: u64) -> SourceItem {
    let album = card.map(|card| record(card, enrichment, at));
    let measured = track.format.as_ref().or(card.and_then(|c| c.format.as_ref()));
    let (tier, format) = quality(measured);
    let mut artists: Vec<String> = [track.artist.clone()].into_iter().filter(|a| !a.trim().is_empty()).collect();
    if let Some(owner) = album.as_ref().map(|a| a.album_artist.clone()).filter(|a| !a.trim().is_empty() && !artists.iter().any(|seen| seen.eq_ignore_ascii_case(a))) {
        artists.push(owner);
    }
    let own_genres = genres(&track.metadata, "");
    let own_label = text(&track.metadata, "label");
    let identity = track.metadata["ref"].as_str().filter(|_| track.metadata["kind"] == "track")
        .map(|reference| super::song_of(reference).to_string())
        .unwrap_or_else(|| track.path.clone());
    let raw_composers = credits.of_track(track, at);
    let had_placeholder = !raw_composers.is_empty() && raw_composers.iter().all(|name| chilpa_library::classical::is_placeholder_composer(name));
    let work = { let raw = text(&track.metadata, "work"); if chilpa_library::work_titles::suppress_track_work(&track.title, &raw, &raw_composers) { String::new() } else { raw } };
    let mut composers = chilpa_library::classical::canonicalize_composers(raw_composers);
    if composers.is_empty() && !had_placeholder && !chilpa_library::work_titles::is_non_musical_title(&track.title) { composers = album_credit; }
    let album_title = album.as_ref().map(|a| a.album_title.clone()).unwrap_or_else(|| track.album.clone());
    let track_names = (artists.first().map(String::as_str).unwrap_or("") != track.artist || album_title != track.album)
        .then(|| Box::new((track.artist.clone(), track.album.clone())));
    SourceItem {
        track_names,
        track: track.id,
        favorite_album:album.as_ref().is_some_and(|record|record.favorite_album),
        plays: track.metadata["plays"].as_i64().filter(|n| *n >= 0),
        album: if track.album_id < 0 { track.album_id } else { 0 },
        plugin: track.plugin.clone(),
        identity,
        album_identity: card.map(|c| c.identity.clone()).unwrap_or_default(),
        album_artist: album.as_ref().map(|a| a.album_artist.clone()).unwrap_or_else(|| track.artist.clone()),
        album_title,
        title: track.title.clone(),
        artists,
        year: album.as_ref().and_then(|a| a.year).filter(|y| *y > 0).or_else(|| year(&track.metadata)),
        genres: if own_genres.is_empty() { album.as_ref().map(|a| a.genres.clone()).unwrap_or_default() } else { own_genres },
        label: if own_label.is_empty() { album.as_ref().map(|a| a.label.clone()).unwrap_or_default() } else { own_label },
        composers,
        work,
        added_at: track.metadata["added_at"].as_i64().or(album.as_ref().map(|a| a.added_at)).unwrap_or(0),
        release_type: album.as_ref().map(|a| a.release_type.clone()).unwrap_or_default(),
        disc: (track.disc > 0).then_some(track.disc as i64),
        number: (track.number > 0).then_some(track.number as i64),
        duration_ms: track.duration_ms,
        tier, format,
        bits: measured.and_then(|f| f.bits).map(i64::from), rate: measured.and_then(|f| f.rate).map(i64::from),
        saved_track: saved,
        tracks: 1,
        playable: track.playable,
        ..SourceItem::default()
    }
}

pub(super) fn items_of(store: &Store, albums: &[String], tracks: &[String], enrichment: &super::genres::State, credits: &super::composers::State, now: u64) -> Vec<SourceItem> {
    let mut items = Vec::new();
    let mut at = std::collections::HashMap::new();
    let mut album_credits = AlbumCredits::default();
    for plugin in albums {
        let Some(shelf) = store.shelves.get(&format!("{plugin} section:albums")) else { continue };
        for card in shelf.cards.iter().filter_map(|id| store.cards.get(id)).filter(|c| c.kind == CardKind::Album) {
            match &card.tracks {
                Some(ids) if !ids.is_empty() => {
                    for track in ids.iter().filter_map(|id| store.tracks.get(id)) {
                        if at.contains_key(&track.id) { continue; }
                        at.insert(track.id, items.len());
                        let album_credit = album_credits.of(card, track);
                        items.push(SourceItem { saved_album: card.metadata["in_library"] != false, ..song(track, Some(card), false, enrichment, credits, album_credit, now) });
                    }
                }
                _ => items.push(SourceItem { saved_album: card.metadata["in_library"] != false, ..record(card, enrichment, now) }),
            }
        }
    }
    for plugin in tracks {
        let Some(shelf) = store.shelves.get(&format!("{plugin} section:tracks")) else { continue };
        for track in shelf.tracks.iter().filter_map(|id| store.tracks.get(id)) {
            if let Some(&known) = at.get(&track.id) {
                items[known].saved_track = true;
                continue;
            }
            at.insert(track.id, items.len());
            let card = store.cards.get(&track.album_id).filter(|c| c.kind == CardKind::Album);
            let album_credit = card.map(|card| album_credits.of(card, track)).unwrap_or_default();
            items.push(song(track, card, true, enrichment, credits, album_credit, now));
        }
    }
    items
}

/// A record an integrated listing keeps, as a version among the library's:
/// what its page's version choice says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceRecord {
    pub id: i64,
    pub plugin: String,
    pub identity: String,
    pub group: String,
    pub title: String,
    pub quality: crate::quality::Quality,
    /// What the source says: explicit, clean, or nothing.
    pub explicit: Option<bool>,
    pub ai_generated: Option<bool>,
    pub tracks: usize,
}

impl SourceRecord {
    pub(crate) fn version(&self) -> crate::library_sources::SourceVersion {
        crate::library_sources::SourceVersion {
            group: self.group.clone(), edition: crate::library_sources::words(&self.title), tracks: self.tracks,
            explicit: self.explicit, ai_generated: self.ai_generated, tier: self.quality.tier.rank().clamp(0, 4) as u8, plugin: self.plugin.clone(),
            key: crate::library_sources::SourceVersion::key_of(&self.plugin, &self.identity),
        }
    }
}

fn source_record(store: &Store, card: &Card) -> SourceRecord {
    let read = card.tracks.iter().flatten().filter_map(|id| store.tracks.get(id)).filter_map(|t| t.format.as_ref()).map(|f| f.quality());
    let quality = read.chain(card.format.as_ref().map(|f| f.quality()))
        .max_by_key(|q| (q.tier.rank(), q.bits, q.rate_hz)).unwrap_or_default();
    SourceRecord {
        id: card.id, plugin: card.plugin.clone(), identity: card.identity.clone(),
        group: chilpa_library::store::versions::album_group(&card.title, &card.artist),
        title: card.title.clone(), quality,
        explicit: card.metadata["explicit"].as_bool(),
        ai_generated: card.metadata["ai_generated"].as_bool(),
        tracks: card.tracks.as_ref().map_or_else(|| card.metadata["tracks"].as_u64().unwrap_or_default() as usize, Vec::len),
    }
}

pub(super) fn records_of(store: &Store, chosen: &[(String, bool, bool)]) -> Vec<SourceRecord> {
    let mut seen = std::collections::HashSet::new();
    let mut records = Vec::new();
    for (plugin, albums, tracks) in chosen {
        let cards: Vec<i64> = [albums.then_some("albums"), tracks.then_some("tracks")].into_iter().flatten()
            .filter_map(|section| store.shelves.get(&format!("{plugin} section:{section}")))
            .flat_map(|shelf| shelf.cards.iter().copied().chain(shelf.tracks.iter().filter_map(|id| store.tracks.get(id)).map(|t| t.album_id)))
            .collect();
        for card in cards.into_iter().filter_map(|id| store.cards.get(&id)).filter(|c| c.kind == CardKind::Album) {
            if seen.insert(card.id) { records.push(source_record(store, card)); }
        }
    }
    records
}

impl Catalog {
    /// The records the integrated listings keep, saved ones and those of
    /// saved tracks, each once.
    pub(crate) fn integrated_records(&self, chosen: &[(String, bool, bool)]) -> Vec<SourceRecord> {
        let inner = self.lock();
        let store = &inner.store;
        records_of(store, chosen)
    }

    /// What changes when an integrated listing or one of its records is read
    /// again, and nothing else: a source browsed elsewhere leaves it alone.
    pub(crate) fn integrated_signature(&self, chosen: &[(String, bool, bool)]) -> u64 {
        use std::hash::{Hash, Hasher};
        let inner = self.lock();
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        inner.genres.revision.hash(&mut hash);
        inner.composers.revision.hash(&mut hash);
        for (plugin, albums, tracks) in chosen {
            for section in [albums.then_some("albums"), tracks.then_some("tracks")].into_iter().flatten() {
                let Some(shelf) = inner.store.shelves.get(&format!("{plugin} section:{section}")) else { 0_u8.hash(&mut hash); continue };
                (shelf.read_at, &shelf.cards, &shelf.tracks).hash(&mut hash);
                for card in shelf.cards.iter().copied().chain(shelf.tracks.iter().filter_map(|id|inner.store.tracks.get(id)).map(|track|track.album_id)).filter_map(|id| inner.store.cards.get(&id)) {
                    (card.read_at, card.tracks.as_ref().map(Vec::len),card.metadata["favorite"]==true,card.metadata["in_library"]!=false).hash(&mut hash);
                }
                // Work edits can arrive within the same timestamp tick. Hash
                // borrowed fields, without cloning tracks or serializing JSON.
                let album_tracks = shelf.cards.iter().filter_map(|id| inner.store.cards.get(id))
                    .flat_map(|card| card.tracks.iter().flatten());
                for track in shelf.tracks.iter().chain(album_tracks).filter_map(|id| inner.store.tracks.get(id)) {
                    (track.id, track.metadata["work"].as_str(), track.metadata["composer"].as_str()).hash(&mut hash);
                    for name in track.metadata["composers"].as_array().into_iter().flatten().filter_map(Value::as_str) { name.hash(&mut hash); }
                }
            }
        }
        hash.finish()
    }

    /// The saved records of `albums` and the saved tracks of `tracks`, by
    /// plugin id. Read in place: a listing that is stale is queued by the
    /// caller, never here.
    pub(crate) fn integrated_items(&self, albums: &[String], tracks: &[String]) -> Vec<SourceItem> {
        let inner = self.lock();
        items_of(&inner.store, albums, tracks, &inner.genres, &inner.composers, super::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn work_and_composer_edits_invalidate_integrated_tracks_without_a_timestamp_change() {
        let catalog = Catalog::new();
        let track = {
            let mut inner = catalog.lock();
            let track = inner.store.track_id("plugin:fixture:track:1");
            inner.store.shelves.insert("fixture section:tracks".into(), super::super::store::Shelf { tracks:vec![track], ..Default::default() });
            track
        };
        let chosen = vec![("fixture".into(),false,true)];
        let empty = catalog.integrated_signature(&chosen);
        catalog.lock().store.tracks.get_mut(&track).unwrap().metadata = json!({"work":"Suite","composers":["Writer"]});
        let first = catalog.integrated_signature(&chosen);
        assert_ne!(first, empty);
        catalog.lock().store.tracks.get_mut(&track).unwrap().metadata = json!({"work":"Suite","composers":["Writer"]});
        assert_eq!(first, catalog.integrated_signature(&chosen));
        catalog.lock().store.tracks.get_mut(&track).unwrap().metadata["composers"] = json!(["Other writer"]);
        assert_ne!(first, catalog.integrated_signature(&chosen));
    }

    #[test]
    fn album_hearts_refresh_the_index_without_changing_library_membership(){
        let catalog=Catalog::new();
        let (saved,loose)={
            let mut inner=catalog.lock();
            let saved=inner.store.take_item("fixture",&json!({"kind":"album","ref":"album:1","title":"Saved","favorite":false,"in_library":true}),1).unwrap();
            let loose=inner.store.take_item("fixture",&json!({"kind":"album","ref":"album:2","title":"Track album","favorite":false,"in_library":false}),1).unwrap();
            let track=inner.store.track_id("plugin:fixture:track:1");
            inner.store.tracks.get_mut(&track).unwrap().album_id=loose;
            inner.store.shelves.insert("fixture section:albums".into(),super::super::store::Shelf{cards:vec![saved],..Default::default()});
            inner.store.shelves.insert("fixture section:tracks".into(),super::super::store::Shelf{tracks:vec![track],..Default::default()});
            (saved,loose)
        };
        let chosen=vec![("fixture".into(),true,true)];
        let before=catalog.integrated_signature(&chosen);
        catalog.mark_native_favorite("fixture","album:1",true);
        let loved=catalog.integrated_signature(&chosen);
        assert_ne!(before,loved);
        let items=catalog.integrated_items(&["fixture".into()],&["fixture".into()]);
        assert!(items.iter().any(|item|item.album==saved && item.favorite_album && item.saved_album));
        catalog.mark_native_favorite("fixture","album:2",true);
        assert_ne!(loved,catalog.integrated_signature(&chosen));
        assert!(catalog.integrated_items(&["fixture".into()],&["fixture".into()]).iter().any(|item|item.album==loose && item.favorite_album && !item.saved_album));
    }

    #[test]
    fn source_play_counts_are_optional_and_belong_to_tracks() {
        for (metadata, expected) in [(json!({"plays": 0}), Some(0)), (json!({"plays": 12}), Some(12)),
            (json!({"plays": -1}), None), (json!({}), None)] {
            let track = Track { metadata, ..Default::default() };
            let card = Card { metadata: json!({"plays": 99}), ..Default::default() };
            assert_eq!(song(&track, Some(&card), true, &Default::default(), &Default::default(), Vec::new(), 100).plays, expected);
            assert_eq!(record(&card, &Default::default(), 100).plays, None);
        }
        assert_eq!(release_type(&json!({"release_type": " Soundtrack "})), "soundtrack");
    }

    #[test]
    fn a_track_takes_from_its_record_what_it_does_not_say_and_a_record_without_tracks_stands_alone() {
        let mut store = Store::default();
        let read = store.card_id("guest", "album:1");
        let unread = store.card_id("guest", "album:2");
        for (id, title, genres) in [(read, "Read", json!(["Jazz", "Music"])), (unread, "Unread", json!(["Soul"]))] {
            let card = store.cards.get_mut(&id).unwrap();
            card.kind = CardKind::Album;
            card.title = title.into();
            card.artist = "Band".into();
            card.metadata = json!({"genres": genres, "label": "House", "release_date": "1971-05-01", "added_at": 9, "release_type": "EP", "tracks": 7});
        }
        let song_id = store.track_id("plugin:guest:track:1");
        {
            let track = store.tracks.get_mut(&song_id).unwrap();
            track.plugin = "guest".into();
            track.album_id = read;
            track.title = "Song".into();
            track.metadata = json!({"kind": "track", "ref": "track:1@playlist:9", "composers": ["Writer"], "work":"Suite", "year": 2005});
        }
        store.cards.get_mut(&read).unwrap().tracks = Some(vec![song_id]);
        store.shelves.insert("guest section:albums".into(), super::super::store::Shelf { cards: vec![read, unread], ..Default::default() });
        let items = items_of(&store, &["guest".into()], &[], &Default::default(), &Default::default(), super::super::now());
        assert_eq!(items.len(), 2);
        let song = &items[0];
        assert!(song.saved_album);
        assert_eq!(song.work, "Suite");
        assert_eq!((song.track, song.album, song.title.as_str(), song.identity.as_str()), (song_id, read, "Song", "track:1"));
        assert_eq!(song.genres, ["Jazz"], "the root genre is not a genre");
        assert_eq!((song.label.as_str(), song.year, song.added_at, song.release_type.as_str()), ("House", Some(1971), 9, "ep"));
        assert_eq!((song.composers.clone(), song.artists.clone(), song.saved_track), (vec!["Writer".to_string()], vec!["Band".to_string()], false));
        let alone = &items[1];
        assert_eq!((alone.track, alone.album, alone.tracks, alone.genres.clone()), (0, unread, 7, vec!["Soul".to_string()]));
    }

    #[test]
    fn a_saved_track_without_a_record_keeps_its_catalog_id_and_queue_path() {
        let catalog = Catalog::new();
        let path = "plugin:guest:track:loose";
        let id = {
            let mut inner = catalog.lock();
            let id = inner.store.track_id(path);
            let track = inner.store.tracks.get_mut(&id).unwrap();
            track.plugin = "guest".into();
            track.title = "Loose song".into();
            track.artist = "Solo".into();
            track.playable = true;
            track.metadata = json!({"kind":"track", "ref":"track:loose", "year":1997});
            inner.store.shelves.insert("guest section:tracks".into(), super::super::store::Shelf {
                tracks: vec![id], ..Default::default()
            });
            id
        };
        let items = catalog.integrated_items(&[], &["guest".into()]);
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].track, items[0].album), (id, 0));
        let index = std::sync::Arc::new(crate::library_sources::SourceIndex::new(items, Vec::new()));
        let mut reader = crate::Reader::of(chilpa_library::Library::in_memory().unwrap());
        reader.catalog = Some(catalog.clone());
        let filter = crate::Filter { albumless: true, ..Default::default() };
        let (facets, snapshot) = reader.refresh_using(&filter, crate::TrackOrder::Title, || true,
            ((1, vec![("guest".into(), false, true)]), index)).unwrap();
        assert_eq!(snapshot.ids, [id]);
        assert_eq!(snapshot.totals.albums, 0);
        assert!(facets.albums.is_empty());
        assert_eq!(reader.paths(&snapshot.ids), [path]);
        let tracks = catalog.tracks_by_ids(&snapshot.ids);
        let row = super::super::view::row_of(&tracks[0].0, tracks[0].1.clone());
        assert_eq!((row.id, row.album_id, row.path.as_str(), row.available), (id, 0, path, true));
        assert!(!crate::track_can_go(&row, "library", "", "album"));
    }

    #[test]
    fn a_saved_track_on_a_saved_record_is_read_once() {
        let mut store = Store::default();
        let album = store.card_id("guest", "album:1");
        store.cards.get_mut(&album).unwrap().kind = CardKind::Album;
        let id = store.track_id("plugin:guest:track:1");
        store.tracks.get_mut(&id).unwrap().album_id = album;
        store.cards.get_mut(&album).unwrap().tracks = Some(vec![id]);
        store.shelves.insert("guest section:albums".into(), super::super::store::Shelf { cards: vec![album], ..Default::default() });
        store.shelves.insert("guest section:tracks".into(), super::super::store::Shelf { tracks: vec![id], ..Default::default() });
        let items = items_of(&store, &["guest".into()], &["guest".into()], &Default::default(), &Default::default(), super::super::now());
        assert_eq!(items.len(), 1);
        assert!(items[0].saved_track && items[0].saved_album, "Tracks shows it, and Albums its record");
    }

    #[test]
    fn a_track_uses_its_record_year_then_its_own() {
        let track = Track { metadata: json!({"year": 1999}), ..Default::default() };
        let card = Card { year: Some(1985), ..Default::default() };
        assert_eq!(song(&track, Some(&card), true, &Default::default(), &Default::default(), Vec::new(), 100).year, Some(1985));
        assert_eq!(song(&track, Some(&Card::default()), true, &Default::default(), &Default::default(), Vec::new(), 100).year, Some(1999));
        assert_eq!(song(&track, None, true, &Default::default(), &Default::default(), Vec::new(), 100).year, Some(1999));
    }

    #[test]
    fn loaded_source_rows_name_the_same_metadata_groups_as_the_index() {
        let track = Track { metadata: json!({"year":1999, "genres":["Zulu", "alpha"], "label":"House", "composers":["Writer, Z", "author"]}), ..Default::default() };
        let row = super::super::view::row_of(&track, String::new());
        for (group, label) in [("year", "1999"), ("decade", "1990s"), ("genre", "alpha"), ("label", "House"), ("composer", "author")] {
            assert_eq!(crate::group_of(group, &row), label);
        }
        let row = super::super::view::row_of(&Track::default(), String::new());
        assert!(row.groups.is_none());
        for (group, label) in [("year", "Unknown year"), ("decade", "Unknown year"), ("genre", "No genre"), ("label", "No label"), ("composer", "No composer")] {
            assert_eq!(crate::group_of(group, &row), chilpa_i18n::t(label));
        }
    }

    #[test]
    fn multi_composer_albums_resolve_per_track_and_keep_the_album_credit_when_no_title_names_one() {
        let mut store = Store::default();
        let prefix_album = store.card_id("guest", "album:prefix");
        let catalogue_album = store.card_id("guest", "album:cat");
        let alias_album = store.card_id("guest", "album:alias");
        let mixed_album = store.card_id("guest", "album:mixed");
        let split_album = store.card_id("guest", "album:split");
        for (id, title, composers) in [
            (prefix_album, "", json!(["Sergei Rachmaninoff", "Pyotr Ilyich Tchaikovsky"])),
            (catalogue_album, "", json!(["Carl Philipp Emanuel Bach", "Wilhelm Friedemann Bach"])),
            (alias_album, "", json!(["Dmitri Shostakovich", "Dmitry Shostakovich"])),
            (mixed_album, "", json!(["Sergei Rachmaninoff", "Pyotr Ilyich Tchaikovsky"])),
            (split_album, "Shostakovich: Chamber Symphony, Op. 110a: Strauss: Metamorphosen for 23 Strings", json!(["Dmitri Shostakovich", "Richard Strauss"])),
        ] {
            let card = store.cards.get_mut(&id).unwrap();
            card.kind = CardKind::Album;
            card.title = title.into();
            card.metadata = json!({"composers": composers});
        }

        let make_track = |store: &mut Store, key: &str, album_id: i64, title: &str, metadata: serde_json::Value| {
            let id = store.track_id(&format!("plugin:guest:{key}"));
            let track = store.tracks.get_mut(&id).unwrap();
            track.plugin = "guest".into();
            track.album_id = album_id;
            track.title = title.into();
            track.metadata = metadata;
            id
        };

        let first_concerto = make_track(&mut store, "track:1", prefix_album, "Rachmaninov: Piano Concerto No. 3 in D Minor, Op. 30: I. Allegro", json!({"isrc":"NLA509414101"}));
        let second_concerto = make_track(&mut store, "track:2", prefix_album, "Tchaikovsky: Piano Concerto No. 1 in B-Flat Minor, Op. 23: I. Allegro", json!({}));
        let first_symphony = make_track(&mut store, "track:3", catalogue_album, "Sinfonia in D Major, Wq. 183/1, H. 663: I. Allegro di molto", json!({}));
        let second_symphony = make_track(&mut store, "track:4", catalogue_album, "Sinfonia in F Major, Fk. 67: I. Vivace", json!({}));
        let single_work = make_track(&mut store, "track:5", alias_album, "Piano Concerto No. 1: I. Allegretto", json!({}));
        let unknown = make_track(&mut store, "track:6", mixed_album, "Sonata in D Major, Op. 10", json!({}));
        let overridden = make_track(&mut store, "track:7", mixed_album, "Sonata in G Minor, Op. 12", json!({"composers": ["Sergei Rachmaninoff"]}));
        let first_split = make_track(&mut store, "track:8", split_album, "Chamber Symphony in C Minor, Op. 110a: I. Largo (Arr. for String Quartet)", json!({}));
        let second_split = make_track(&mut store, "track:9", split_album, "Metamorphosen for 23 Solo Strings", json!({}));

        store.cards.get_mut(&prefix_album).unwrap().tracks = Some(vec![first_concerto, second_concerto]);
        store.cards.get_mut(&catalogue_album).unwrap().tracks = Some(vec![first_symphony, second_symphony]);
        store.cards.get_mut(&alias_album).unwrap().tracks = Some(vec![single_work]);
        store.cards.get_mut(&mixed_album).unwrap().tracks = Some(vec![unknown, overridden]);
        store.cards.get_mut(&split_album).unwrap().tracks = Some(vec![first_split, second_split]);
        store.shelves.insert("guest section:albums".into(), super::super::store::Shelf {
            cards: vec![prefix_album, catalogue_album, alias_album, mixed_album, split_album], ..Default::default()
        });

        let credits = super::super::composers::State::fixture("guest", "NLA509414101", vec!["Händel".into()], 100);
        let items = items_of(&store, &["guest".into()], &[], &Default::default(), &credits, 100);
        let by_id: std::collections::HashMap<_, _> = items.into_iter().map(|item| (item.track, item.composers)).collect();
        assert_eq!(by_id[&first_concerto], vec!["George Frideric Handel"], "cached track credit takes precedence and is canonicalized");
        assert_eq!(by_id[&second_concerto], vec!["Pyotr Ilyich Tchaikovsky"]);
        assert_eq!(by_id[&first_symphony], vec!["Carl Philipp Emanuel Bach"]);
        assert_eq!(by_id[&second_symphony], vec!["Wilhelm Friedemann Bach"]);
        assert_eq!(by_id[&single_work], vec!["Dmitri Shostakovich"]);
        assert_eq!(by_id[&unknown], ["Sergei Rachmaninoff", "Pyotr Ilyich Tchaikovsky"], "no title of its album names a composer: it keeps both");
        assert_eq!(by_id[&overridden], vec!["Sergei Rachmaninoff"]);
        assert_eq!(by_id[&first_split], vec!["Dmitri Shostakovich"]);
        assert_eq!(by_id[&second_split], vec!["Richard Strauss"]);
    }

    #[test]
    fn an_unattributed_track_keeps_every_album_composer() {
        let mut store = Store::default();
        let album = |store: &mut Store, key: &str, title: &str, composers: serde_json::Value, tracks: &[(&str, &str)]| {
            let card = store.card_id("guest", key);
            {
                let record = store.cards.get_mut(&card).unwrap();
                record.kind = CardKind::Album;
                record.title = title.into();
                record.metadata = json!({"composers": composers});
            }
            let ids: Vec<i64> = tracks.iter().map(|(reference, title)| {
                let id = store.track_id(&format!("plugin:guest:{reference}"));
                let track = store.tracks.get_mut(&id).unwrap();
                track.plugin = "guest".into();
                track.album_id = card;
                track.title = (*title).into();
                track.metadata = json!({});
                id
            }).collect();
            store.cards.get_mut(&card).unwrap().tracks = Some(ids.clone());
            (card, ids)
        };
        let (songs, songs_tracks) = album(&mut store, "album:songs", "Songbook", json!(["John Lennon", "Paul McCartney"]),
            &[("track:help", "Help!"), ("track:yesterday", "Yesterday")]);
        let (requiem, requiem_tracks) = album(&mut store, "album:requiem", "Requiem in D Minor", json!(["Wolfgang Amadeus Mozart", "Franz Xaver Süssmayr"]),
            &[("track:introitus", "Requiem in D Minor: I. Introitus"), ("track:lacrimosa", "Requiem in D Minor: II. Kyrie")]);
        let (split, split_tracks) = album(&mut store, "album:split", "Concertos", json!(["Johann Sebastian Bach", "Antonio Vivaldi"]),
            &[("track:named", "Bach: Concerto in A Minor: I. Allegro"), ("track:unnamed", "Concerto in D Major: II. Largo")]);
        store.shelves.insert("guest section:albums".into(), super::super::store::Shelf { cards: vec![songs, requiem, split], ..Default::default() });
        let items = items_of(&store, &["guest".into()], &[], &Default::default(), &Default::default(), super::super::now());
        let by_id: std::collections::HashMap<_, _> = items.into_iter().map(|item| (item.track, item.composers)).collect();
        for id in songs_tracks {
            assert_eq!(by_id[&id], ["John Lennon", "Paul McCartney"], "no title names one writer: both stay");
        }
        for id in requiem_tracks {
            assert_eq!(by_id[&id], ["Wolfgang Amadeus Mozart", "Franz Xaver Süssmayr"], "a part without a catalogue number keeps both");
        }
        assert_eq!(by_id[&split_tracks[0]], ["Johann Sebastian Bach"]);
        assert_eq!(by_id[&split_tracks[1]], ["Johann Sebastian Bach", "Antonio Vivaldi"], "an unnamed track keeps every album composer");
    }

    #[test]
    fn saved_track_attribution_is_independent_of_whether_album_tracks_are_loaded() {
        let mut store = Store::default();
        let card = store.card_id("guest", "album:concertos");
        {
            let record = store.cards.get_mut(&card).unwrap();
            record.kind = CardKind::Album;
            record.title = "Concertos".into();
            record.metadata = json!({"composers": ["Johann Sebastian Bach", "Antonio Vivaldi"]});
        }
        let make = |store: &mut Store, reference: &str, title: &str| {
            let id = store.track_id(&format!("plugin:guest:{reference}"));
            let track = store.tracks.get_mut(&id).unwrap();
            track.plugin = "guest".into();
            track.album_id = card;
            track.title = title.into();
            track.metadata = json!({});
            id
        };
        let numbered = make(&mut store, "track:rv580", "Concerto in B Minor, RV 580: I. Allegro");
        let unnamed = make(&mut store, "track:largo", "Concerto in D Major: II. Largo");
        store.shelves.insert("guest section:tracks".into(), super::super::store::Shelf {
            tracks: vec![unnamed, numbered], ..Default::default()
        });

        let before: std::collections::HashMap<_, _> = items_of(&store, &[], &["guest".into()], &Default::default(), &Default::default(), super::super::now())
            .into_iter().map(|item| (item.track, item.composers)).collect();
        assert_eq!(before[&numbered], ["Antonio Vivaldi"]);
        assert_eq!(before[&unnamed], ["Johann Sebastian Bach", "Antonio Vivaldi"]);

        store.cards.get_mut(&card).unwrap().tracks = Some(vec![numbered, unnamed]);
        store.shelves.insert("guest section:albums".into(), super::super::store::Shelf {
            cards: vec![card], ..Default::default()
        });
        let after: std::collections::HashMap<_, _> = items_of(&store, &["guest".into()], &["guest".into()], &Default::default(), &Default::default(), super::super::now())
            .into_iter().map(|item| (item.track, item.composers)).collect();
        assert_eq!(after[&numbered], before[&numbered], "named track keeps the same composer once the album loads");
        assert_eq!(after[&unnamed], before[&unnamed], "unnamed track keeps the same album composers once the album loads");
    }

    #[test]
    fn placeholder_composers_and_applause_tracks_never_inherit_album_composers() {
        let mut store = Store::default();
        let album = |s: &mut Store, r: &str, t: &str, c: Value| { let id = s.card_id("guest", r); let card = s.cards.get_mut(&id).unwrap(); (card.kind, card.title, card.metadata) = (CardKind::Album, t.into(), json!({"composers": c})); id };
        let make = |s: &mut Store, a: i64, r: &str, t: &str, m: Value| { let id = s.track_id(&format!("plugin:guest:{r}")); let tr = s.tracks.get_mut(&id).unwrap(); (tr.plugin, tr.album_id, tr.title, tr.metadata) = ("guest".into(), a, t.into(), m); id };
        let (mahler_berg, mahler_six, compilation) = (album(&mut store, "album:mb", "Mahler: Symphonie No.4; Berg: 7 frühe Lieder (Live)", json!(["Gustav Mahler", "Alban Berg"])), album(&mut store, "album:m6", "Mahler : Symphony No. 6 \"Tragic\" (Live, Berlin 2004)", json!(["Gustav Mahler"])), album(&mut store, "album:va", "Classical Sampler", json!(["Various Composers"])));
        let app4 = make(&mut store, mahler_berg, "track:a4", "Applause (Live From Philharmonie, Berlin 2005)", json!({"work":"Non-Royalty Bearing: Applause","composers":["Non-applicable"]}));
        let app6 = make(&mut store, mahler_six, "track:a6", "Applause", json!({"work":"コウキョウキョクダイ６バン","composers":["Not Applicable"]}));
        let movement = make(&mut store, mahler_six, "track:m1", "Symphony No. 6 in A minor: I. Allegro energico", json!({}));
        let sampler = make(&mut store, compilation, "track:s1", "Track 1", json!({"composers":["Various Composers"]}));
        store.cards.get_mut(&mahler_berg).unwrap().tracks = Some(vec![app4]);
        store.cards.get_mut(&mahler_six).unwrap().tracks = Some(vec![movement, app6]);
        store.shelves.insert("guest section:albums".into(), super::super::store::Shelf { cards: vec![mahler_berg, mahler_six, compilation], ..Default::default() });
        store.shelves.insert("guest section:tracks".into(), super::super::store::Shelf { tracks: vec![sampler], ..Default::default() });
        let items = items_of(&store, &["guest".into()], &["guest".into()], &Default::default(), &Default::default(), super::super::now());
        let of = |id: i64| items.iter().find(|item| item.track == id).unwrap();
        assert!(of(app4).composers.is_empty() && of(app4).work.is_empty() && of(app6).composers.is_empty() && of(app6).work.is_empty());
        assert_eq!(of(movement).composers, ["Gustav Mahler"]);
        assert!(of(sampler).composers.is_empty() && items.iter().find(|item| item.track == 0 && item.album == compilation).unwrap().composers.is_empty());
    }
}
