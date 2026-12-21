//! The lists, the switch, and what a refresh hides.

use super::*;
use crate::store::versions::album_group;
use crate::store::Library;
use rusqlite::params;

fn entry(kind: BlacklistKind, key: &str) -> BlacklistEntry {
    BlacklistEntry {
        kind,
        key: key.to_string(),
        name: key.to_string(),
        artist: String::new(),
        artwork: String::new(),
        origin: String::new(),
        added_at: 1,
    }
}

fn library() -> (Library, i64) {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    (lib, source)
}

fn album(lib: &Library, id: i64, title: &str, artist: &str) {
    lib.db
        .execute(
            "INSERT INTO albums (id, title, album_artist, folder) VALUES (?1, ?2, ?3, ?4)",
            params![id, title, artist, format!("/music/{id}")],
        )
        .unwrap();
}

fn track(lib: &Library, source: i64, id: i64, album: Option<i64>, artist: &str) {
    lib.db
        .execute(
            "INSERT INTO tracks (id, source_id, external_id, title, artist, album_id, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
            params![id, source, format!("/music/{id}.flac"), format!("Track {id}"), artist, album],
        )
        .unwrap();
}

fn ids(lib: &Library, sql: &str) -> Vec<i64> {
    let mut stmt = lib.db.prepare(sql).unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn hidden_tracks(lib: &Library) -> Vec<i64> {
    ids(lib, "SELECT track_id FROM blacklist_hidden_tracks ORDER BY track_id")
}

fn hidden_albums(lib: &Library) -> Vec<i64> {
    ids(lib, "SELECT album_id FROM blacklist_hidden_albums ORDER BY album_id")
}

#[test]
fn a_name_in_any_case_accent_or_spacing_is_one_key() {
    assert_eq!(name_key("Reggaetón"), "reggaeton");
    assert_eq!(name_key("REGGAETON"), "reggaeton");
    assert_eq!(name_key("Beyoncé"), name_key("Beyonce"));
    assert_eq!(name_key("  Bad   Bunny "), "bad bunny");
}

#[test]
fn every_spelling_of_a_blocked_artist_is_hidden_and_no_other_artist() {
    let (lib, source) = library();
    for (id, artist) in [(1, "Beyoncé"), (2, "BEYONCE"), (3, " beyonce "), (4, "Beyoncé  Knowles"), (5, "Solange")] {
        track(&lib, source, id, None, artist);
    }
    lib.blacklist_add(&entry(BlacklistKind::Artist, "Beyonce")).unwrap();
    lib.refresh_blacklist(&[]).unwrap();
    assert_eq!(hidden_tracks(&lib), [1, 2, 3], "a longer name that holds it is someone else");
}

#[test]
fn a_list_keeps_one_entry_per_key_the_latest_first() {
    let (lib, _) = library();
    assert!(lib.blacklist_add(&entry(BlacklistKind::Artist, "Beyoncé")).unwrap());
    assert!(!lib.blacklist_add(&entry(BlacklistKind::Artist, "BEYONCE")).unwrap(), "the same artist");
    assert!(lib.blacklist_add(&entry(BlacklistKind::Album, &album_group("IV", "Led Zeppelin"))).unwrap());
    assert!(lib.blacklist_add(&entry(BlacklistKind::Genre, "known:reggaeton")).unwrap());
    assert!(!lib.blacklist_add(&entry(BlacklistKind::Genre, "  ")).unwrap(), "no key, no entry");
    let later = BlacklistEntry { added_at: 2, ..entry(BlacklistKind::Artist, "Solange") };
    assert!(lib.blacklist_add(&later).unwrap());
    let listed: Vec<(BlacklistKind, String)> =
        lib.blacklist_entries().unwrap().into_iter().map(|e| (e.kind, e.key)).collect();
    assert_eq!(
        listed,
        [
            (BlacklistKind::Artist, "solange".to_string()),
            (BlacklistKind::Artist, "beyonce".to_string()),
            (BlacklistKind::Album, album_group("IV", "Led Zeppelin")),
            (BlacklistKind::Genre, "known:reggaeton".to_string()),
        ]
    );
    assert_eq!(lib.blacklist_entries().unwrap()[1].name, "Beyoncé", "the name as it was blocked");
    assert!(lib.blacklist_remove(BlacklistKind::Artist, "BEYONCÉ").unwrap());
    assert!(!lib.blacklist_remove(BlacklistKind::Artist, "Beyoncé").unwrap(), "already gone");
    assert_eq!(lib.blacklist_clear(BlacklistKind::Genre).unwrap(), 1);
    assert_eq!(lib.blacklist_entries().unwrap().len(), 2);
    assert_eq!(BlacklistKind::from_name("genre"), Some(BlacklistKind::Genre));
    assert_eq!(BlacklistKind::from_name("label"), None);
}

#[test]
fn the_switch_starts_on_and_keeps_what_it_is_told() {
    let (lib, _) = library();
    assert!(lib.blacklist_enabled().unwrap());
    lib.set_blacklist_enabled(false).unwrap();
    assert!(!lib.blacklist_enabled().unwrap());
    lib.set_blacklist_enabled(true).unwrap();
    assert!(lib.blacklist_enabled().unwrap());
}

#[test]
fn off_or_empty_nothing_is_hidden_and_turning_it_on_reads_the_library_again() {
    let (lib, source) = library();
    album(&lib, 1, "Hits", "Band");
    track(&lib, source, 1, Some(1), "Bad Bunny");
    track(&lib, source, 2, Some(1), "Band");
    assert_eq!(lib.refresh_blacklist(&[]).unwrap(), HiddenCounts::default(), "an empty list hides nothing");
    lib.blacklist_add(&entry(BlacklistKind::Artist, "Bad Bunny")).unwrap();
    assert_eq!(lib.refresh_blacklist(&[]).unwrap().tracks, 1);
    lib.set_blacklist_enabled(false).unwrap();
    assert_eq!(lib.refresh_blacklist(&["Rock".to_string()]).unwrap(), HiddenCounts::default());
    assert!(hidden_tracks(&lib).is_empty() && hidden_albums(&lib).is_empty());
    assert!(lib.blacklist_hidden_tracks(&[1, 2]).unwrap().is_empty());
    // A rescan while it is off: nothing old is left over, and the new track
    // is found the moment it comes back on.
    track(&lib, source, 3, Some(1), "Bad Bunny");
    lib.set_blacklist_enabled(true).unwrap();
    assert_eq!(lib.refresh_blacklist(&[]).unwrap().tracks, 2);
    assert_eq!(hidden_tracks(&lib), [1, 3]);
    assert!(hidden_albums(&lib).is_empty(), "the record still has a track to show");
}

#[test]
fn a_blocked_artist_hides_every_track_credited_to_them_and_only_records_of_theirs() {
    let (lib, source) = library();
    let duet = "Alpha & Bad Bunny";
    lib.state_credit(duet, &["Alpha".to_string(), "Bad Bunny".to_string()]).unwrap();
    album(&lib, 1, "Compilation", "Various Artists");
    for id in 1..=3 {
        track(&lib, source, id, Some(1), "Alpha");
    }
    track(&lib, source, 4, Some(1), "Bad Bunny");
    track(&lib, source, 5, Some(1), duet);
    track(&lib, source, 6, Some(1), "Alpha");
    lib.set_track_composers(6, &["Bad Bunny".to_string()]).unwrap();
    lib.rebuild_composers().unwrap();
    album(&lib, 2, "Debut", "Bad Bunny");
    track(&lib, source, 7, Some(2), "Bad Bunny");
    track(&lib, source, 8, Some(2), "Guest");
    album(&lib, 3, "Duets", duet);
    track(&lib, source, 9, Some(3), "Alpha");
    track(&lib, source, 10, None, duet);
    track(&lib, source, 11, None, "  bad bunny ");
    track(&lib, source, 12, None, "Alpha & Bad Bunny Band");
    lib.blacklist_add(&entry(BlacklistKind::Artist, "Bad Bunny")).unwrap();
    let counts = lib.refresh_blacklist(&[]).unwrap();
    // 4 performs, 5 and 10 are a credit the library split, 6 is composed,
    // 7 to 9 are on records credited to them, 11 is another spelling.
    assert_eq!(hidden_tracks(&lib), [4, 5, 6, 7, 8, 9, 10, 11]);
    assert_eq!(hidden_albums(&lib), [2, 3], "the compilation stays with its other tracks");
    assert_eq!((counts.tracks, counts.albums), (8, 2));
    assert_eq!(lib.blacklist_hidden_tracks(&[1, 4, 12, 99]).unwrap(), HashSet::from([4]));
}

#[test]
fn a_blocked_record_hides_every_copy_and_edition_of_it() {
    let (lib, source) = library();
    let server = lib.source_id("server", "home").unwrap();
    album(&lib, 1, "IV", "Led Zeppelin");
    album(&lib, 2, "IV (Deluxe Edition)", "Led Zeppelin");
    album(&lib, 3, "IV", "Led Zeppelin");
    album(&lib, 4, "III", "Led Zeppelin");
    track(&lib, source, 1, Some(1), "Led Zeppelin");
    track(&lib, source, 2, Some(2), "Led Zeppelin");
    track(&lib, server, 3, Some(3), "Led Zeppelin");
    track(&lib, source, 4, Some(4), "Led Zeppelin");
    lib.blacklist_add(&entry(BlacklistKind::Album, &album_group("IV", "Led Zeppelin"))).unwrap();
    lib.refresh_blacklist(&[]).unwrap();
    assert_eq!(hidden_albums(&lib), [1, 2, 3]);
    assert_eq!(hidden_tracks(&lib), [1, 2, 3]);
}

#[test]
fn a_blocked_genre_hides_its_tracks_and_a_record_left_with_none() {
    let (lib, source) = library();
    album(&lib, 1, "Mixed", "Band");
    album(&lib, 2, "Perreo", "Other");
    for (id, record, genre) in [(1, 1, "Reggaetón"), (2, 1, "Rock"), (3, 2, "REGGAETON"), (4, 2, "reggaetón")] {
        track(&lib, source, id, Some(record), "Someone");
        lib.set_track_genres(id, &[genre.to_string()]).unwrap();
    }
    track(&lib, source, 5, Some(1), "Someone");
    let counts = lib.refresh_blacklist(&["Reggaetón".to_string(), "REGGAETON".to_string()]).unwrap();
    assert_eq!(hidden_tracks(&lib), [1, 3, 4]);
    assert_eq!(hidden_albums(&lib), [2], "a record keeps its tracks of other genres");
    assert_eq!(counts.names, 0, "a genre hides no artist");
}

#[test]
fn every_way_of_opening_a_library_knows_the_two_functions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let ask = |lib: &Library| -> (String, String) {
        lib.db
            .query_row(
                "SELECT chilpa_name_key(' Beyoncé  Knowles '), chilpa_album_group('IV (Deluxe Edition)', 'Led Zeppelin')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    let expected = ("beyonce knowles".to_string(), album_group("IV", "Led Zeppelin"));
    let writer = Library::open(&path).unwrap();
    assert_eq!(ask(&writer), expected);
    assert_eq!(ask(&Library::open_existing(&path).unwrap()), expected);
    assert_eq!(ask(&Library::open_read_only(&path).unwrap()), expected);
    assert_eq!(ask(&Library::in_memory().unwrap()), expected);
}

#[test]
fn a_fragment_is_written_only_when_its_table_holds_a_row() {
    let none = Shown::default();
    assert_eq!((none.track("t"), none.album("a"), none.name("m.artist")), (String::new(), String::new(), String::new()));
    let all = Shown { tracks: true, albums: true, names: true };
    assert_eq!(all.track("t"), " AND t.id NOT IN (SELECT track_id FROM blacklist_hidden_tracks)");
    assert_eq!(all.album("a"), " AND a.id NOT IN (SELECT album_id FROM blacklist_hidden_albums)");
    assert_eq!(all.name("m.artist"), " AND m.artist NOT IN (SELECT name FROM blacklist_hidden_names)");
}

#[test]
fn an_empty_blacklist_leaves_the_browse_clause_as_it_was() {
    let (clause, args) = crate::store::browse::clause(&crate::store::Filter::default(), Shown::default());
    assert_eq!(clause, "WHERE t.present = 1 AND t.source_id IN (SELECT id FROM sources WHERE enabled = 1)");
    assert!(args.is_empty());
}

#[test]
fn a_reader_sees_what_a_refresh_on_another_connection_hides() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let writer = Library::open(&path).unwrap();
    let reader = Library::open_read_only(&path).unwrap();
    let source = writer.source_id("local", "default").unwrap();
    album(&writer, 1, "Hits", "Band");
    track(&writer, source, 1, Some(1), "Bad Bunny");
    track(&writer, source, 2, Some(1), "Band");
    assert_eq!(reader.blacklist_shown().unwrap(), Shown::default());
    writer.blacklist_add(&entry(BlacklistKind::Artist, "Bad Bunny")).unwrap();
    writer.refresh_blacklist(&[]).unwrap();
    assert_eq!(reader.blacklist_shown().unwrap(), Shown { tracks: true, albums: false, names: true }, "the record keeps a track");
    writer.blacklist_clear(BlacklistKind::Artist).unwrap();
    writer.refresh_blacklist(&[]).unwrap();
    assert_eq!(reader.blacklist_shown().unwrap(), Shown::default(), "nothing is kept between calls");
}

#[test]
fn a_refresh_goes_through_rows_that_point_at_nothing() {
    let (lib, source) = library();
    album(&lib, 1, "Hits", "Band");
    track(&lib, source, 1, Some(1), "Bad Bunny");
    track(&lib, source, 2, Some(1), "Band");
    track(&lib, source, 3, Some(1), "Band");
    lib.set_track_genres(3, &["Reggaetón".to_string()]).unwrap();
    lib.set_track_composers(2, &["Bad Bunny".to_string()]).unwrap();
    lib.rebuild_composers().unwrap();
    // A track whose record is gone, and rows that name tracks that are gone.
    lib.db.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    track(&lib, source, 4, Some(777), "Bad Bunny");
    let genre: i64 = lib.db.query_row("SELECT id FROM genres WHERE name = 'Reggaetón'", [], |r| r.get(0)).unwrap();
    let composer: i64 = lib.db.query_row("SELECT id FROM composers WHERE name = 'Bad Bunny'", [], |r| r.get(0)).unwrap();
    lib.db.execute("INSERT INTO track_genres (track_id, genre_id) VALUES (998, ?1)", [genre]).unwrap();
    lib.db.execute("INSERT INTO track_composers (track_id, composer_id) VALUES (999, ?1)", [composer]).unwrap();
    lib.db
        .execute("INSERT INTO album_members (album_id, track_id, artist) VALUES (1, 997, 'Bad Bunny')", [])
        .unwrap();
    lib.db.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    lib.blacklist_add(&entry(BlacklistKind::Artist, "Bad Bunny")).unwrap();
    lib.refresh_blacklist(&["Reggaetón".to_string()]).expect("a row pointing at nothing must not stop the refresh");
    assert_eq!(hidden_tracks(&lib), [1, 2, 3, 4]);
    assert_eq!(hidden_albums(&lib), [1], "the real record has nothing left to show; the missing one is not a row");
}

#[test]
fn the_digest_of_what_is_hidden_moves_only_when_a_refresh_changes_it() {
    let (lib, source) = library();
    track(&lib, source, 1, None, "Band");
    track(&lib, source, 2, None, "Other");
    assert_eq!(lib.blacklist_hidden_digest().unwrap(), None, "nothing hidden is no number");
    assert!(!lib.blacklist_hides_anything().unwrap());
    lib.blacklist_add(&entry(BlacklistKind::Artist, "Band")).unwrap();
    lib.refresh_blacklist(&[]).unwrap();
    let first = lib.blacklist_hidden_digest().unwrap();
    assert!(first.is_some());
    assert!(lib.blacklist_hides_anything().unwrap());
    lib.refresh_blacklist(&[]).unwrap();
    assert_eq!(lib.blacklist_hidden_digest().unwrap(), first, "the same list over the same library hides the same");
    lib.blacklist_add(&entry(BlacklistKind::Artist, "Other")).unwrap();
    lib.refresh_blacklist(&[]).unwrap();
    assert_ne!(lib.blacklist_hidden_digest().unwrap(), first);
    lib.set_blacklist_enabled(false).unwrap();
    lib.refresh_blacklist(&[]).unwrap();
    assert_eq!(lib.blacklist_hidden_digest().unwrap(), None, "off, the tables empty");
    assert!(!lib.blacklist_hides_anything().unwrap());
    assert_eq!(BlacklistKind::Artist.stored("  BEYONCÉ "), name_key("Beyoncé"), "a copy keys an artist as the library does");
}

#[test]
fn a_lookup_answers_what_is_hidden_and_nothing_while_no_track_is() {
    let (lib, source) = library();
    album(&lib, 1, "Record", "Band");
    for (id, artist) in [(1, "Band"), (2, "Blocked"), (3, "Band")] {
        track(&lib, source, id, Some(1), artist);
    }
    let ids: Vec<i64> = (1..=1_200).collect();
    assert!(lib.blacklist_hidden_tracks(&ids).unwrap().is_empty(), "an empty list");
    lib.blacklist_add(&entry(BlacklistKind::Artist, "Blocked")).unwrap();
    lib.refresh_blacklist(&[]).unwrap();
    assert_eq!(lib.blacklist_hidden_tracks(&ids).unwrap(), HashSet::from([2]), "past the first 500 ids too");
    assert!(lib.blacklist_hidden_tracks(&[]).unwrap().is_empty(), "no ids");
    lib.set_blacklist_enabled(false).unwrap();
    lib.refresh_blacklist(&[]).unwrap();
    assert!(lib.blacklist_hidden_tracks(&ids).unwrap().is_empty(), "a list switched off");
}
