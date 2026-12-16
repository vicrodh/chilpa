//! What the blacklist hides, as the library's listings show it.
//!
//! Every listing leaves out the tracks and records the blacklist hides, and
//! its totals, counts and A-Z letters count what is left. A record opened by
//! itself still shows all of it.

use chilpa_library::store::versions::album_group;
use chilpa_library::{AlbumSort, ArtistRole, BlacklistEntry, BlacklistKind, Filter, Library, Snapshot, TrackOrder};
use rusqlite::params;

const REGGAETON: &str = "Reggaetón";

/// Five records and a loose track, every track a second long:
///
/// 1. "Hits Of The Year", a compilation of twelve; track 7 is Bad Bunny's.
/// 2. "Un Verano" by Bad Bunny: 13 and 14.
/// 3. "Alpha One" by Alpha: 15 and 16.
/// 4. "Alpha Two" by Alpha: 17 and 18, the record blocked by name.
/// 5. "Perreo" by Cello: 19 and 20, all of it reggaetón.
///
/// And 21, Bad Bunny's, on no record.
fn library() -> Library {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let db = lib.connection();
    for (id, title, artist, year) in [
        (1, "Hits Of The Year", "Various Artists", 2020),
        (2, "Un Verano", "Bad Bunny", 2022),
        (3, "Alpha One", "Alpha", 2001),
        (4, "Alpha Two", "Alpha", 2003),
        (5, "Perreo", "Cello", 2019),
    ] {
        db.execute(
            "INSERT INTO albums (id, title, album_artist, year, folder) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, title, artist, year, format!("/music/{id}")],
        )
        .unwrap();
    }
    let add = |id: i64, album: Option<i64>, artist: &str, genre: &str| {
        db.execute(
            "INSERT INTO tracks (id, source_id, external_id, title, artist, album_id, track_number, duration_ms, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?1, 1000, 1)",
            params![id, source, format!("/music/{id}.flac"), format!("Song {id}"), artist, album],
        )
        .unwrap();
        lib.set_track_genres(id, &[genre.to_string()]).unwrap();
    };
    for id in 1..=12 {
        let artist = if id == 7 {
            "Bad Bunny"
        } else if id % 2 == 0 {
            "Alpha"
        } else {
            "Cello"
        };
        add(id, Some(1), artist, "Pop");
    }
    add(13, Some(2), "Bad Bunny", "Latin");
    add(14, Some(2), "Bad Bunny", "Latin");
    add(15, Some(3), "Alpha", "Rock");
    add(16, Some(3), "Alpha", "Rock");
    add(17, Some(4), "Alpha", "Rock");
    add(18, Some(4), "Alpha", "Rock");
    add(19, Some(5), "Cello", REGGAETON);
    add(20, Some(5), "Cello", REGGAETON);
    add(21, None, "Bad Bunny", "Latin");
    lib
}

fn block(lib: &Library, kind: BlacklistKind, key: &str) {
    let entry = BlacklistEntry {
        kind,
        key: key.to_string(),
        name: key.to_string(),
        artist: String::new(),
        artwork: String::new(),
        origin: String::new(),
        added_at: 1,
    };
    assert!(lib.blacklist_add(&entry).unwrap());
}

/// Bad Bunny, the record "Alpha Two" and reggaetón.
fn block_all_three(lib: &Library) {
    block(lib, BlacklistKind::Artist, "Bad Bunny");
    block(lib, BlacklistKind::Album, &album_group("Alpha Two", "Alpha"));
    block(lib, BlacklistKind::Genre, "known:reggaeton");
    lib.refresh_blacklist(&[REGGAETON.to_string()]).unwrap();
}

fn every_track(lib: &Library) -> Snapshot {
    lib.browse_ids(&Filter::default(), TrackOrder::Artist).unwrap()
}

#[test]
fn a_compilation_with_one_blocked_track_shows_the_other_eleven() {
    let lib = library();
    block(&lib, BlacklistKind::Artist, "Bad Bunny");
    lib.refresh_blacklist(&[]).unwrap();
    assert!(lib.album_ids(AlbumSort::Artist).unwrap().contains(&1), "Albums keeps it");
    let compilation = Filter { albums: vec![1], ..Filter::default() };
    let tracks = lib.browse_ids(&compilation, TrackOrder::Disc).unwrap();
    assert_eq!(tracks.ids.len(), 11, "Tracks shows eleven");
    assert!(!tracks.ids.contains(&7));
    let page = lib.browse_tracks(&Filter { album: Some(1), ..Filter::default() }, TrackOrder::Disc, 100).unwrap();
    assert_eq!(page.len(), 12, "its own page shows all twelve");
}

#[test]
fn a_record_opened_by_itself_shows_all_of_it_under_a_source_filter_too() {
    let lib = library();
    block(&lib, BlacklistKind::Artist, "Bad Bunny");
    lib.refresh_blacklist(&[]).unwrap();
    let record = Filter { album: Some(1), ..Filter::default() };
    let opened = lib.with_browse_candidates(&record, || lib.browse_tracks(&record, TrackOrder::Disc, 100).unwrap().len()).unwrap();
    assert_eq!(opened, 12, "the candidates carry sources, qualities and formats, not the blacklist");
    let listed = lib.with_browse_candidates(&Filter::default(), || every_track(&lib).ids).unwrap();
    assert!(!listed.contains(&7), "a list still hides it");
}

#[test]
fn a_blocked_artist_leaves_albums_artists_tracks_and_search() {
    let lib = library();
    block(&lib, BlacklistKind::Artist, "Bad Bunny");
    lib.refresh_blacklist(&[]).unwrap();
    assert!(!lib.album_ids(AlbumSort::Artist).unwrap().contains(&2));
    // A lookup by id does not filter: the ids come from a list that already did.
    assert_eq!(lib.albums_by_ids(&[2]).unwrap().len(), 1);
    for role in [ArtistRole::Album, ArtistRole::Any] {
        let names: Vec<String> = lib.artists_by_role(role).unwrap().into_iter().map(|a| a.name).collect();
        assert!(!names.iter().any(|n| n == "Bad Bunny"), "{role:?}: {names:?}");
        assert!(names.iter().any(|n| n == "Alpha"), "{role:?}: {names:?}");
    }
    assert!(lib.artists(500, 0).unwrap().iter().all(|a| a.name != "Bad Bunny"));
    let shown = every_track(&lib).ids;
    for id in [7, 13, 14, 21] {
        assert!(!shown.contains(&id), "track {id}");
    }
    let found = lib.find("bunny", 20).unwrap();
    assert!(found.artists.is_empty(), "{:?}", found.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>());
    assert!(found.albums.is_empty(), "not the compilation either: its member is hidden, {:?}", found.albums);
    assert!(found.tracks.is_empty());
    assert!(lib.search("bunny", 20).unwrap().is_empty());
}

#[test]
fn totals_counts_and_letters_count_only_what_shows() {
    let lib = library();
    let before = every_track(&lib);
    assert_eq!((before.totals.tracks, before.totals.albums), (21, 5));
    assert!(lib.letters(&before.ids, "artist").unwrap().iter().any(|(letter, _)| letter == "B"));
    block_all_three(&lib);
    // 21, less Bad Bunny's four (7, 13, 14, 21), the blocked record's two
    // (17, 18) and the reggaetón record's two (19, 20).
    let after = every_track(&lib);
    assert_eq!((after.totals.tracks, after.totals.albums, after.totals.duration_ms), (13, 2, 13_000));
    let letters: Vec<String> = lib.letters(&after.ids, "artist").unwrap().into_iter().map(|(letter, _)| letter).collect();
    assert_eq!(letters, ["A", "C"]);
    let mut albums = lib.album_ids(AlbumSort::Artist).unwrap();
    albums.sort();
    assert_eq!(albums, [1, 3]);
    assert_eq!(lib.facet_albums(&Filter::default()).unwrap().len(), 2);
    assert_eq!(lib.query_count(&Filter::default()).unwrap(), 13);
    assert_eq!(lib.query_counts(&[&Filter::default()]).unwrap(), [13]);
}

#[test]
fn a_blocked_genre_leaves_every_genre_list_but_the_one_that_resolves_it() {
    let lib = library();
    lib.refresh_blacklist(&[REGGAETON.to_string()]).unwrap();
    assert!(!lib.genre_names().unwrap().iter().any(|g| g == REGGAETON), "Discovery");
    assert!(lib.genre_names().unwrap().iter().any(|g| g == "Pop"));
    assert!(!lib.genres().unwrap().iter().any(|(g, _)| g == REGGAETON));
    assert!(!lib.facet_genres(&Filter::default()).unwrap().iter().any(|e| e.key == REGGAETON));
    assert!(lib.all_genre_names().unwrap().iter().any(|g| g == REGGAETON), "what a blocked genre resolves against");
    assert!(!lib.album_ids(AlbumSort::Artist).unwrap().contains(&5), "a record left with nothing to show");
}

#[test]
fn an_artist_page_and_more_from_lose_a_blocked_record() {
    let lib = library();
    block(&lib, BlacklistKind::Album, &album_group("Alpha Two", "Alpha"));
    lib.refresh_blacklist(&[]).unwrap();
    // "More from" and the artist's own records read the same query.
    let records: Vec<i64> = lib
        .albums_filtered(AlbumSort::Year, Some("Alpha"), 100, 0)
        .unwrap()
        .into_iter()
        .map(|(album, _)| album.id)
        .collect();
    assert_eq!(records, [3]);
    let theirs = lib
        .browse_ids(&Filter { performer: Some("Alpha".into()), ..Filter::default() }, TrackOrder::Artist)
        .unwrap();
    assert!(!theirs.ids.contains(&17) && !theirs.ids.contains(&18));
    assert!(theirs.ids.contains(&15) && theirs.ids.contains(&2), "their own record and the compilation");
    let appearing: Vec<i64> = lib.albums_appearing("Alpha").unwrap().into_iter().map(|(album, _)| album.id).collect();
    assert_eq!(appearing, [1]);
    let page = lib.browse_tracks(&Filter { album: Some(4), ..Filter::default() }, TrackOrder::Disc, 100).unwrap();
    assert_eq!(page.len(), 2, "the blocked record still opens with its tracks");
}

#[test]
fn with_the_switch_off_everything_comes_back() {
    let lib = library();
    block_all_three(&lib);
    lib.set_blacklist_enabled(false).unwrap();
    lib.refresh_blacklist(&[REGGAETON.to_string()]).unwrap();
    let all = every_track(&lib);
    assert_eq!((all.totals.tracks, all.totals.albums), (21, 5));
    assert_eq!(lib.album_ids(AlbumSort::Artist).unwrap().len(), 5);
    assert!(lib.artists_by_role(ArtistRole::Album).unwrap().iter().any(|a| a.name == "Bad Bunny"));
    assert!(lib.genre_names().unwrap().iter().any(|g| g == REGGAETON));
    assert_eq!(lib.blacklist_entries().unwrap().len(), 3, "the lists are kept");
}
