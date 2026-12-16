use super::*;
use chilpa_library::store::versions::album_group;
use serde_json::{json, Value};

/// A facade on its own library, in a folder that goes with the test.
fn with_library() -> (tempfile::TempDir, crate::Chilpa) {
    let directory = tempfile::tempdir().unwrap();
    let library = chilpa_library::Library::open(&directory.path().join("library.sqlite3")).unwrap();
    let mut api = crate::Chilpa::new();
    api.library = Some(library);
    (directory, api)
}

/// The library's file of a facade `with_library` made.
fn library_file(directory: &tempfile::TempDir) -> std::path::PathBuf {
    directory.path().join("library.sqlite3")
}

/// Local tracks as (id, path, artist), with no record.
fn tracks(api: &mut crate::Chilpa, rows: &[(i64, &str, &str)]) {
    let lib = api.library().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    for (id, path, artist) in rows {
        lib.connection()
            .execute(
                "INSERT INTO tracks(id, source_id, external_id, title, artist, added_at) VALUES (?1, ?2, ?3, ?3, ?4, 1)",
                rusqlite::params![id, source, path, artist],
            )
            .unwrap();
    }
}

/// A local record with one track; its id.
fn record(api: &mut crate::Chilpa, title: &str, artist: &str) -> i64 {
    let lib = api.library().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let album = lib
        .source_edition(source, &format!("edition:{title}"), title, artist, None)
        .unwrap();
    lib.connection()
        .execute(
            "INSERT INTO tracks(source_id, external_id, title, artist, album_id, added_at) VALUES (?1, ?2, 'Song', ?3, ?4, 1)",
            rusqlite::params![source, format!("/m/{album}.flac"), artist, album],
        )
        .unwrap();
    album
}

fn hidden(api: &mut crate::Chilpa, ids: &[i64]) -> Vec<i64> {
    let mut found: Vec<i64> = api
        .library()
        .unwrap()
        .blacklist_hidden_tracks(ids)
        .unwrap()
        .into_iter()
        .collect();
    found.sort_unstable();
    found
}

/// The names the library stores, sorted.
fn stored(api: &mut crate::Chilpa) -> Vec<String> {
    let mut names: Vec<String> = api
        .library()
        .unwrap()
        .blacklist_entries()
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    names.sort();
    names
}

/// An artist's entry as the library keeps it.
fn artist_entry(name: &str) -> BlacklistEntry {
    BlacklistEntry {
        kind: BlacklistKind::Artist,
        key: name_key(name),
        name: name.to_string(),
        artist: String::new(),
        artwork: String::new(),
        origin: String::new(),
        added_at: 1,
    }
}

fn parse(text: String) -> Value {
    serde_json::from_str(&text).unwrap()
}

/// Waits for the flights asked to land, as the window's tick collects them.
/// It polls; no assertion depends on how long a flight takes.
fn settle(api: &mut crate::Chilpa) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while api.blacklist.flight.is_some() || api.blacklist.again || !api.blacklist.queued.is_empty()
    {
        assert!(Instant::now() < deadline, "the flights never landed");
        std::thread::sleep(Duration::from_millis(5));
        api.poll_blacklist();
    }
}

fn facts<'a>(artist: &'a str, album_title: &'a str, album_artist: &'a str) -> TrackFacts<'a> {
    TrackFacts {
        artist,
        composers: &[],
        album_title,
        album_artist,
        genres: &[],
    }
}

#[test]
fn an_artist_is_one_key_whatever_the_case_the_accents_and_the_spaces() {
    let photo = Blacklist::of(&["Beyoncé"], &[], &[]);
    for name in ["Beyoncé", "beyonce", "BEYONCÉ", "  Beyonce  "] {
        assert!(photo.hides_artist(name), "{name}");
    }
    assert!(
        !photo.hides_artist("Beyoncé Knowles"),
        "a longer name is someone else"
    );
    assert!(!photo.hides_artist(""));
}

#[test]
fn an_album_goes_with_its_editions_and_its_tracks() {
    let photo = Blacklist::of(&[], &[("Record", "Band")], &[]);
    assert!(photo.hides_album("Record", "Band", &[], &[]));
    assert!(photo.hides_album("Record (Deluxe Edition)", "Band", &[], &[]));
    assert!(
        !photo.hides_album("Record", "Other Band", &[], &[]),
        "the same title by another artist stays"
    );
    assert!(photo.hides_track(&facts("Band", "Record", "Band")));
    assert!(
        photo.hides_track(&facts("Band", "Record (Remastered)", "")),
        "a track without an album artist is its performer's"
    );
    assert!(!photo.hides_track(&facts("Band", "Another Record", "Band")));
}

#[test]
fn a_guest_hides_only_the_tracks_they_are_on() {
    let photo = Blacklist::of(&["Guest"], &[], &[]);
    assert!(
        !photo.hides_album("Compilation", "Various Artists", &[], &[]),
        "a compilation stays for the others"
    );
    assert!(
        photo.hides_album("Duets", "Band", &["Guest"], &[]),
        "an album that credits them goes"
    );
    assert!(photo.hides_track(&facts("Guest", "Compilation", "Various Artists")));
    let written = TrackFacts {
        artist: "Band",
        composers: &["Guest"],
        album_title: "Compilation",
        album_artist: "Various Artists",
        genres: &[],
    };
    assert!(
        photo.hides_track(&written),
        "a composer counts as the track's"
    );
    assert!(!photo.hides_track(&facts("Band", "Compilation", "Various Artists")));
    assert!(
        photo.hides_track(&facts("Band", "Own Record", "Guest")),
        "their own album takes every track"
    );
}

#[test]
fn a_genre_takes_its_subgenres_and_not_its_parents() {
    let identity = crate::discovery::genre_identity("Rock");
    let children = crate::discovery::genre_subgenres(&identity);
    assert!(!children.is_empty(), "the tree knows subgenres of Rock");
    let rock = Blacklist::of(&[], &[], &["Rock"]);
    assert!(rock.hides_genre("rock"));
    assert!(
        rock.hides_genre(children[0]),
        "{} is under Rock",
        children[0]
    );
    let child = Blacklist::of(&[], &[], &[children[0]]);
    assert!(
        !child.hides_genre("Rock"),
        "blocking {} leaves Rock",
        children[0]
    );
    let reggaeton = Blacklist::of(&[], &[], &["Reggaetón"]);
    for name in ["Reggaeton", "reggaetón", "REGGAETON"] {
        assert!(reggaeton.hides_genre(name), "{name}");
    }
    assert!(
        !reggaeton.hides_genre(""),
        "what carries no genre is not hidden by one"
    );
}

#[test]
fn an_empty_or_disabled_list_hides_nothing() {
    let empty = Blacklist::default();
    assert!(!empty.active());
    assert!(
        !empty.hides_artist("Anyone")
            && !empty.hides_genre("Rock")
            && !empty.hides_album("Record", "Band", &[], &[])
    );
    let (_directory, mut api) = with_library();
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    assert!(api.catalog.blacklist().hides_artist("Band"));
    assert!(api.blacklist_set_enabled(false));
    assert!(
        !api.catalog.blacklist().hides_artist("Band"),
        "off, nothing is hidden"
    );
    assert!(
        api.blacklist_artist_blocked("Band"),
        "off, the list keeps it"
    );
}

#[test]
fn the_manager_lists_each_tab_by_name_and_searches_without_accents() {
    let (_directory, mut api) = with_library();
    let album = record(&mut api, "Récord", "Band");
    assert_eq!(api.blacklist_toggle_artist("Zeta", ""), Some(true));
    assert_eq!(
        api.blacklist_toggle_artist("Beyoncé", "fixture native:artist:9"),
        Some(true)
    );
    assert_eq!(
        api.blacklist_album_call(super::menus::BLOCK, album),
        Some(true)
    );
    assert_eq!(api.blacklist_toggle_genre("Rock"), Some(true));
    let document: Value = serde_json::from_str(&api.blacklist_json(0, "")).unwrap();
    assert_eq!(document["tab"], 0);
    assert_eq!(document["enabled"], true);
    let names = |tab: &str, document: &Value| -> Vec<String> {
        document[tab]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(names("artists", &document), ["Beyoncé", "Zeta"]);
    assert_eq!(
        document["artists"]["rows"][0]["origin"],
        "fixture native:artist:9"
    );
    assert_eq!(names("albums", &document), ["Récord"]);
    assert_eq!(document["albums"]["rows"][0]["artist"], "Band");
    assert_eq!(names("genres", &document), ["Rock"]);
    assert!(document["genres"]["rows"][0]["subgenres"].as_u64().unwrap() > 0);
    let searched: Value = serde_json::from_str(&api.blacklist_json(1, "BEYONCE")).unwrap();
    assert_eq!(searched["tab"], 1);
    assert_eq!(names("artists", &searched), ["Beyoncé"]);
    assert_eq!(
        searched["artists"]["count"], 2,
        "the count is the tab's, not the search's"
    );
    assert_eq!(
        names(
            "albums",
            &serde_json::from_str(&api.blacklist_json(1, "record")).unwrap()
        ),
        ["Récord"]
    );
    assert!(api.blacklist_set_enabled(false));
    let off: Value = serde_json::from_str(&api.blacklist_json(2, "")).unwrap();
    assert_eq!(
        (off["enabled"].as_bool(), off["artists"]["count"].as_u64()),
        (Some(false), Some(2)),
        "off, the counts stay"
    );
    let summary: Value = serde_json::from_str(&api.blacklist_summary_json()).unwrap();
    assert_eq!(
        summary,
        json!({"enabled": false, "artists": 2, "albums": 1, "genres": 1})
    );
}

#[test]
fn the_queries_thread_reads_the_window_copy_and_once_it_lands_the_library() {
    let (directory, mut api) = with_library();
    let path = library_file(&directory);
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    let mut reader = crate::Reader::open(&path).unwrap();
    reader.catalog = Some(api.catalog.clone());
    assert_eq!(
        reader.blacklist_json(0, "band"),
        api.blacklist_json(0, "band"),
        "a change not written yet shows on the queries thread too"
    );
    settle(&mut api);
    let plain = crate::Reader::open(&path).unwrap();
    assert_eq!(
        plain.blacklist_json(0, "band"),
        api.blacklist_json(0, "band"),
        "and the library holds it once it lands"
    );
}

#[test]
fn a_row_opens_where_it_was_blocked_and_leaves_the_list() {
    let (_directory, mut api) = with_library();
    let album_id = record(&mut api, "Record", "Band");
    api.blacklist_toggle_artist("Local Band", "");
    api.blacklist_toggle_artist("Source Band", "fixture native:artist:3");
    api.blacklist_album_call(super::menus::BLOCK, album_id);
    api.blacklist_toggle_genre("Rock");
    let open = |api: &mut crate::Chilpa, kind: &str, key: &str| -> Value {
        serde_json::from_str(&api.blacklist_open_json(kind, key)).unwrap()
    };
    assert_eq!(
        open(&mut api, "artist", &name_key("Local Band")),
        json!({"route": "artist", "name": "Local Band"})
    );
    assert_eq!(
        open(&mut api, "artist", &name_key("Source Band")),
        json!({"route": "source", "key": "fixture native:artist:3"})
    );
    let album = album_group("Record", "Band");
    assert_eq!(
        open(&mut api, "album", &album),
        json!({"route": "album", "id": album_id})
    );
    let genre = open(&mut api, "genre", &crate::discovery::genre_identity("Rock"));
    assert_eq!(genre["route"], "genres");
    assert_eq!(
        crate::discovery::Selection::parse(genre["key"].as_str().unwrap())
            .unwrap()
            .name,
        "Rock"
    );
    assert_eq!(open(&mut api, "artist", "nobody"), json!({}));
    assert!(api.blacklist_remove("album", &album));
    assert!(
        api.now.error.contains("Record"),
        "the toast names what came back: {}",
        api.now.error
    );
    assert!(
        !api.blacklist_remove("album", &album),
        "a row already gone says nothing"
    );
    assert_eq!(api.blacklist_clear("artist"), 2);
    assert_eq!(api.blacklist_clear("artist"), 0);
    assert_eq!(api.blacklist_clear("nothing"), 0);
}

#[test]
fn manage_in_settings_asks_once_for_the_manager_and_its_row_counts() {
    let (_directory, mut api) = with_library();
    assert_eq!(api.maintain(MANAGE), Some(String::new()));
    assert_eq!(api.take_route_request(), Some("blacklist"));
    assert_eq!(
        api.take_route_request(),
        None,
        "the manager opens once per press"
    );
    assert_eq!(
        crate::navigation::Screen::from_name("blacklist"),
        Some(crate::navigation::Screen::Blacklist)
    );
    api.blacklist_toggle_artist("Band", "");
    let mut row = crate::SettingsRow {
        key: MANAGE.into(),
        ..Default::default()
    };
    assert!(api.blacklist_row(&mut row));
    assert_eq!(row.description, "1 artist, 0 albums, 0 genres blocked");
    api.blacklist_set_enabled(false);
    assert!(api.blacklist_row(&mut row));
    assert_eq!(
        row.description,
        "1 artist, 0 albums, 0 genres blocked (disabled)"
    );
    let mut other = crate::SettingsRow {
        key: "library.folders".into(),
        ..Default::default()
    };
    assert!(!api.blacklist_row(&mut other));
}

#[test]
fn two_changes_in_a_row_fly_once_and_once_more_and_the_landing_moves_library_changed() {
    let (_directory, mut api) = with_library();
    tracks(&mut api, &[(1, "/m/one.flac", "Band")]);
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    assert_eq!(api.blacklist.flights, 1, "the change asked one flight");
    assert!(
        api.catalog.blacklist().hides_artist("Band"),
        "the photo changed at once"
    );
    assert_eq!(api.blacklist_toggle_artist("Other", ""), Some(true));
    assert!(api.catalog.blacklist().hides_artist("Other"));
    assert_eq!(api.blacklist.flights, 1, "never two at a time");
    assert!(
        api.blacklist.again && api.blacklist.queued.len() == 1,
        "the second waits for the first"
    );
    assert!(!api.library_changed(), "nothing landed yet");
    settle(&mut api);
    assert_eq!(api.blacklist.flights, 2, "and flies when the first lands");
    assert!(
        api.library_changed(),
        "the landing has the window read again"
    );
    assert!(!api.library_changed(), "once");
    assert_eq!(hidden(&mut api, &[1]), [1]);
    assert_eq!(stored(&mut api), ["Band", "Other"]);
}

#[test]
fn what_the_library_gains_is_hidden_once_its_refresh_lands_and_a_scan_pays_one_refresh_at_a_time() {
    let (_directory, mut api) = with_library();
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    settle(&mut api);
    assert!(
        !api.library_changed(),
        "the library holds nothing of Band: its landing has nothing read again"
    );
    tracks(&mut api, &[(1, "/m/one.flac", "Band")]);
    api.mark_library_changed();
    assert!(api.library_changed(), "the window reads the change");
    assert_eq!(api.blacklist.flights, 2, "and the change asked a refresh");
    settle(&mut api);
    assert_eq!(hidden(&mut api, &[1]), [1]);
    assert!(
        api.library_changed(),
        "the landing has the window read again"
    );
    assert!(
        !api.library_changed(),
        "a landing is not a change of the library: no refresh follows it"
    );
    assert_eq!(api.blacklist.flights, 2);
    // The last refresh counts as recent whatever the clock says.
    api.blacklist.settle = Duration::from_secs(3600);
    tracks(&mut api, &[(2, "/m/two.flac", "Band")]);
    api.mark_library_changed();
    assert!(api.library_changed());
    assert_eq!(
        api.blacklist.flights, 2,
        "a change right after a refresh waits"
    );
    assert!(
        !api.library_changed(),
        "and keeps waiting while the last one is recent"
    );
    api.blacklist.settle = Duration::ZERO;
    api.library_changed();
    assert_eq!(api.blacklist.flights, 3, "the refresh that waited is asked");
    settle(&mut api);
    assert_eq!(hidden(&mut api, &[2]), [2]);
}

#[test]
fn a_cold_start_with_an_empty_or_disabled_list_starts_nothing_and_does_not_watch_the_library() {
    let (_directory, mut api) = with_library();
    let revisions = api.catalog.revisions();
    api.refresh_blacklist();
    assert!(api.catalog.blacklist().loaded(), "the list is read");
    assert_eq!(
        api.blacklist.flights, 0,
        "no thread, no connection, no write"
    );
    assert!(api.blacklist.flight.is_none());
    assert_eq!(
        api.catalog.revisions(),
        revisions,
        "the catalog's listings are not told of a change"
    );
    assert!(!api.library_changed(), "nothing landed");
    tracks(&mut api, &[(1, "/m/one.flac", "Band")]);
    api.mark_library_changed();
    assert!(api.library_changed());
    assert!(!api.blacklist.watching && !api.blacklist.stale);
    assert_eq!(
        api.blacklist.flights, 0,
        "no refresh for a list that hides nothing"
    );
    // A list an earlier run switched off, its hidden tables already empty.
    {
        let lib = api.library().unwrap();
        lib.blacklist_add(&artist_entry("Band")).unwrap();
        lib.set_blacklist_enabled(false).unwrap();
    }
    api.refresh_blacklist();
    assert!(api.blacklist_artist_blocked("Band"), "the list is read");
    assert_eq!(api.blacklist.flights, 0, "off, it costs nothing either");
    assert_eq!(api.catalog.revisions(), revisions);
    assert!(!api.library_changed());
}

#[test]
fn a_start_empties_what_an_off_list_left_and_a_landing_that_changes_nothing_reads_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = library_file(&directory);
    {
        let lib = chilpa_library::Library::open(&path).unwrap();
        let source = lib.source_id("local", "default").unwrap();
        lib.connection()
            .execute(
                "INSERT INTO tracks(id, source_id, external_id, title, artist, added_at) VALUES (1, ?1, '/m/one.flac', 'One', 'Band', 1)",
                [source],
            )
            .unwrap();
        lib.blacklist_add(&artist_entry("Band")).unwrap();
        lib.refresh_blacklist(&[]).unwrap();
        // Switched off, and the app closed before the rewrite landed.
        lib.set_blacklist_enabled(false).unwrap();
    }
    let mut api = crate::Chilpa::new();
    api.library = Some(chilpa_library::Library::open(&path).unwrap());
    api.refresh_blacklist();
    assert_eq!(
        api.blacklist.flights, 1,
        "an off list with rows left behind empties them"
    );
    settle(&mut api);
    assert!(hidden(&mut api, &[1]).is_empty());
    assert!(
        api.library_changed(),
        "what was hidden shows again: the window reads"
    );
    assert!(!api.blacklist.watching, "and then the list rests");
    assert!(api.blacklist_set_enabled(true));
    settle(&mut api);
    assert_eq!(hidden(&mut api, &[1]), [1]);
    assert!(api.library_changed());
    // A start with an active list whose hidden tables are already right.
    api.refresh_blacklist();
    assert_eq!(
        api.blacklist.flights, 3,
        "an active list checks what it hides when it starts"
    );
    settle(&mut api);
    assert!(
        !api.library_changed(),
        "a landing that changed nothing has nothing read again"
    );
    assert_eq!(hidden(&mut api, &[1]), [1]);
}

#[test]
fn changes_never_write_on_the_window_and_land_in_the_order_they_were_made() {
    let (directory, mut api) = with_library();
    tracks(
        &mut api,
        &[(1, "/m/one.flac", "Band"), (2, "/m/two.flac", "Other")],
    );
    api.refresh_blacklist();
    let window = api.library().unwrap().connection().total_changes();
    // Another writer holds the library, as a scan does: a write on the
    // window would wait for it, and fail after five seconds.
    let writer = rusqlite::Connection::open(library_file(&directory)).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(false));
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    assert_eq!(api.blacklist_toggle_artist("Other", ""), Some(true));
    assert_eq!(api.blacklist_clear("artist"), 2);
    assert_eq!(api.blacklist_toggle_artist("Other", ""), Some(true));
    assert!(
        api.blacklist_artist_blocked("Other") && !api.blacklist_artist_blocked("Band"),
        "the window shows every change before it is written"
    );
    assert!(
        api.now.error.contains("Other"),
        "and says it: {}",
        api.now.error
    );
    assert_eq!(
        api.library().unwrap().connection().total_changes(),
        window,
        "the window wrote nothing"
    );
    assert_eq!(
        api.blacklist.flights, 1,
        "one flight carries the first change; the rest wait for it"
    );
    assert_eq!(api.blacklist.queued.len(), 5);
    writer.execute_batch("COMMIT").unwrap();
    settle(&mut api);
    assert_eq!(
        stored(&mut api),
        ["Other"],
        "the changes landed in the order they were made"
    );
    assert_eq!(hidden(&mut api, &[1, 2]), [2]);
    assert_eq!(api.blacklist.flights, 2);
    assert_eq!(
        api.library().unwrap().connection().total_changes(),
        window,
        "and the window still wrote nothing"
    );
}

#[test]
fn a_change_the_library_refuses_is_said_and_the_window_shows_what_is_stored() {
    let (directory, mut api) = with_library();
    assert_eq!(api.blacklist_toggle_artist("Kept", ""), Some(true));
    settle(&mut api);
    let other = rusqlite::Connection::open(library_file(&directory)).unwrap();
    other
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON blacklist_artists WHEN NEW.name = 'Refused'
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    // Held, so the change made after it is still waiting when it is refused.
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(api.blacklist_toggle_artist("Refused", ""), Some(true));
    assert!(
        api.catalog.blacklist().hides_artist("Refused"),
        "the window hides it at once"
    );
    assert_eq!(api.blacklist_toggle_genre("Jazz"), Some(true));
    other.execute_batch("COMMIT").unwrap();
    settle(&mut api);
    assert_eq!(
        api.now.error,
        chilpa_i18n::t("Failed to update artist visibility")
    );
    assert!(
        !api.blacklist_artist_blocked("Refused"),
        "the copy is what the library stores"
    );
    assert!(!api.catalog.blacklist().hides_artist("Refused"));
    assert!(api.blacklist_artist_blocked("Kept"));
    assert_eq!(
        parse(api.blacklist_genre_json("Jazz"))["blocked"],
        true,
        "the change made after it still lands"
    );
    assert_eq!(stored(&mut api), ["Jazz", "Kept"]);
}

#[test]
fn closing_writes_the_changes_still_waiting() {
    let (directory, mut api) = with_library();
    let path = library_file(&directory);
    api.blacklist.exit_wait = Duration::from_secs(60);
    let writer = rusqlite::Connection::open(&path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(api.blacklist_toggle_artist("First", ""), Some(true));
    assert_eq!(api.blacklist_toggle_artist("Second", ""), Some(true));
    assert_eq!(
        api.blacklist.queued.len(),
        1,
        "the second waits for the first"
    );
    writer.execute_batch("COMMIT").unwrap();
    drop(api);
    let mut names: Vec<String> = chilpa_library::Library::open(&path)
        .unwrap()
        .blacklist_entries()
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["First", "Second"],
        "nothing the listener did is lost"
    );
}

#[test]
fn turning_the_list_off_and_on_refreshes_the_library() {
    let (_directory, mut api) = with_library();
    tracks(&mut api, &[(1, "/m/one.flac", "Band")]);
    api.blacklist_toggle_artist("Band", "");
    settle(&mut api);
    assert_eq!(hidden(&mut api, &[1]), [1]);
    assert!(api.blacklist_set_enabled(false));
    settle(&mut api);
    assert!(
        hidden(&mut api, &[1]).is_empty(),
        "off, the library hides nothing"
    );
    assert!(api.blacklist_set_enabled(true));
    settle(&mut api);
    assert_eq!(hidden(&mut api, &[1]), [1]);
}

#[test]
fn an_album_menu_offers_to_block_then_to_unblock_and_nothing_without_a_title() {
    let (_directory, mut api) = with_library();
    let id = record(&mut api, "Record", "Band");
    let block = json!([{"separator": true}, {"act": super::menus::BLOCK, "text": chilpa_i18n::t("Block this album")}]);
    let unblock = json!([{"separator": true}, {"act": super::menus::UNBLOCK, "text": chilpa_i18n::t("Unblock album")}]);
    assert_eq!(parse(api.blacklist_album_menu_json(id)), block);
    assert_eq!(
        api.blacklist_album_call(super::menus::BLOCK, id),
        Some(true)
    );
    assert_eq!(
        parse(api.blacklist_album_menu_json(id)),
        unblock,
        "blocked, the entry takes it back"
    );
    let card = |api: &mut crate::Chilpa, reference: &str, title: &str, artist: &str| -> i64 {
        api.catalog.adopt(
            "fixture",
            None,
            &crate::source_search::RemoteFound {
                source: "fixture".into(),
                id: reference.into(),
                title: title.into(),
                entity: "album".into(),
                collection: true,
                item: Some(
                    json!({"kind": "album", "ref": reference, "title": title, "artist": artist}),
                ),
                ..Default::default()
            },
        )
    };
    let twin = card(&mut api, "album:1", "Record", "Band");
    assert!(twin < 0, "a source's record has a catalog id");
    assert_eq!(
        parse(api.blacklist_album_menu_json(twin)),
        unblock,
        "a source's copy of the record is the same album"
    );
    let other = card(&mut api, "album:2", "Other Record", "Band");
    assert_eq!(parse(api.blacklist_album_menu_json(other)), block);
    let untitled = card(&mut api, "album:3", "", "Band");
    assert_eq!(
        api.blacklist_album_menu_json(untitled),
        "[]",
        "a record without a title offers nothing"
    );
    assert_eq!(
        api.blacklist_album_menu_json(i64::MAX),
        "[]",
        "nor one nobody holds"
    );
    assert_eq!(
        api.blacklist_album_call(super::menus::UNBLOCK, twin),
        Some(false),
        "unblocking one copy unblocks every copy"
    );
    assert_eq!(parse(api.blacklist_album_menu_json(id)), block);
    assert_eq!(
        api.blacklist_album_call("open", id),
        None,
        "an act that is not the list's"
    );
}

#[test]
fn a_genre_entry_names_three_subgenres_and_how_many_more() {
    let (_directory, mut api) = with_library();
    let identity = crate::discovery::genre_identity("Rock");
    let children = crate::discovery::genre_subgenres(&identity);
    assert!(children.len() > 3, "Rock has more than three subgenres");
    let named: Vec<_> = children.iter().take(3).collect();
    assert_eq!(
        parse(api.blacklist_genre_json("Rock")),
        json!({"blocked": false, "name": "Rock", "identity": identity,
            "subgenres": named, "more": children.len() - 3})
    );
    let route = super::menus::genre_route("Rock");
    assert_eq!(
        parse(api.blacklist_genre_json(&route))["name"],
        "Rock",
        "the key a Discovery tile carries names the same genre"
    );
    assert_eq!(api.blacklist_toggle_genre(&route), Some(true));
    assert_eq!(parse(api.blacklist_genre_json("Rock"))["blocked"], true);
    let artist = serde_json::to_string(&crate::discovery::Selection {
        kind: "artist".into(),
        name: "Band".into(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        api.blacklist_genre_json(&artist),
        "{}",
        "a selection that is not a genre"
    );
    assert_eq!(api.blacklist_genre_json("  "), "{}");
}

#[test]
fn a_search_result_blocks_and_unblocks_its_record_through_the_facade() {
    let (_directory, mut api) = with_library();
    let id = record(&mut api, "Record", "Band");
    let local = [crate::FoundRow::Album(api.album(id).unwrap())];
    let key = album_group("Record", "Band");
    api.act_on_found(&local, 0, super::menus::BLOCK);
    assert!(
        api.catalog.blacklist().lists(BlacklistKind::Album, &key),
        "the library's record is blocked"
    );
    api.act_on_found(&local, 0, super::menus::UNBLOCK);
    assert!(
        !api.catalog.blacklist().lists(BlacklistKind::Album, &key),
        "and unblocked"
    );
    let found = [crate::FoundRow::Remote(crate::source_search::RemoteFound {
        source: "fixture".into(),
        name: "Fixture".into(),
        id: "album:7".into(),
        title: "Found Record".into(),
        entity: "album".into(),
        collection: true,
        item: Some(
            json!({"kind": "album", "ref": "album:7", "title": "Found Record", "artist": "Found Band"}),
        ),
        ..Default::default()
    })];
    api.act_on_found(&found, 0, super::menus::BLOCK);
    assert!(
        api.catalog
            .blacklist()
            .hides_album("Found Record", "Found Band", &[], &[]),
        "a source's record found is blocked by its title and artist"
    );
    assert_eq!(
        parse(api.blacklist_open_json("album", &album_group("Found Record", "Found Band"))),
        json!({"route": "source", "key": "fixture native:album:7"}),
        "and opens again where it was found"
    );
}

#[test]
fn search_leaves_out_what_the_list_hides_and_its_totals_follow() {
    let (_directory, mut api) = with_library();
    api.blacklist_toggle_artist("Blocked Band", "");
    api.search.replies.push(crate::search::SourceReply {
        source: "source-a".into(),
        source_name: "A".into(),
        delivers_audio: true,
        results: Default::default(),
        problem: String::new(),
        entities: vec![
            json!({"kind": "artist", "ref": "artist:1", "title": "Blocked Band"}),
            json!({"kind": "album", "ref": "album:1", "title": "Record", "artist": "Blocked Band"}),
            json!({"kind": "track", "ref": "track:1", "title": "Song", "artist": "Blocked Band", "album": "Record"}),
            json!({"kind": "track", "ref": "track:2", "title": "Song", "artist": "Other", "album": "Record", "album_artist": "Blocked Band"}),
            json!({"kind": "track", "ref": "track:3", "title": "Kept", "artist": "Other", "album": "Kept"}),
        ],
    });
    let ids: Vec<String> = api
        .source_found_rows("all")
        .into_iter()
        .filter_map(|row| match row {
            crate::FoundRow::Remote(row) => Some(row.id),
            _ => None,
        })
        .collect();
    assert_eq!(ids, ["track:3"]);
    api.blacklist_set_enabled(false);
    assert_eq!(
        api.source_found_rows("all").len(),
        5,
        "off, the source's results come back whole"
    );
}

#[test]
fn the_scene_leaves_out_blocked_artists() {
    let document =
        json!({"state": "ready", "artists": [{"title": "Blocked"}, {"title": "Kept"}]}).to_string();
    let shown: Value = serde_json::from_str(&shown_scene(
        document.clone(),
        &Blacklist::of(&["blocked"], &[], &[]),
    ))
    .unwrap();
    assert_eq!(shown["artists"], json!([{"title": "Kept"}]));
    assert_eq!(
        shown_scene(document.clone(), &Blacklist::default()),
        document
    );
}

#[test]
fn playing_skips_what_the_list_hides_without_a_word_and_the_start_moves_on() {
    let (_directory, mut api) = with_library();
    tracks(
        &mut api,
        &[
            (1, "/m/a.flac", "Band"),
            (2, "/m/b.flac", "Blocked"),
            (3, "/m/c.flac", "Band"),
        ],
    );
    let paths: Vec<String> = ["/m/a.flac", "/m/b.flac", "/m/c.flac"]
        .map(String::from)
        .to_vec();
    api.queue = paths.clone();
    api.blacklist_toggle_artist("Blocked", "");
    settle(&mut api);
    api.now.error.clear();
    let kept = api.playable(&paths);
    assert_eq!(kept, ["/m/a.flac", "/m/c.flac"]);
    assert!(api.now.error.is_empty(), "skipping is silent");
    assert_eq!(
        crate::browse::kept_start(&paths, 1, &kept),
        Some(1),
        "the start asked for moves to the next that plays"
    );
    assert_eq!(crate::browse::kept_start(&paths, 0, &kept), Some(0));
    assert!(api.playable(&paths[1..2]).is_empty());
    assert!(!api.now.error.is_empty(), "nothing left to play is said");
    assert_eq!(
        api.queue_paths(),
        paths,
        "what was queued before stays queued"
    );
    api.blacklist_set_enabled(false);
    settle(&mut api);
    assert_eq!(api.playable(&paths), paths, "off, nothing is skipped");
}

#[test]
fn an_album_call_that_changes_nothing_says_nothing() {
    let (_directory, mut api) = with_library();
    let id = record(&mut api, "Record", "Band");
    assert_eq!(
        api.blacklist_album_call(super::menus::BLOCK, id),
        Some(true)
    );
    api.blacklist_set_enabled(false);
    api.now.error.clear();
    assert_eq!(
        api.blacklist_album_call(super::menus::BLOCK, id),
        Some(true),
        "off, a listed record still offers to be blocked"
    );
    assert!(
        api.now.error.is_empty(),
        "nothing changed, nothing is said: {}",
        api.now.error
    );
    assert_eq!(
        api.blacklist_album_call(super::menus::UNBLOCK, id),
        Some(false)
    );
    assert!(!api.now.error.is_empty(), "taking it off the list is said");
    api.now.error.clear();
    assert_eq!(
        api.blacklist_album_call(super::menus::UNBLOCK, id),
        Some(false)
    );
    assert!(
        api.now.error.is_empty(),
        "nor is unblocking a record not listed"
    );
}

#[test]
fn a_search_result_is_judged_as_a_listing_judges_it() {
    let photo = Blacklist::of(&["Guest", "Writer"], &[], &[]);
    let guest = json!([
        {"name": "Band", "roles": ["MainArtist"]},
        {"name": "Guest", "roles": ["FeaturedArtist"]}
    ]);
    let credited = json!({"kind": "album", "title": "Record", "artist": "Band", "artists": guest});
    assert!(
        photo.hides_item(&credited),
        "a record that credits a blocked guest"
    );
    assert!(
        photo.hides_item(&json!({"kind": "track", "title": "Song", "artist": "Band", "album": "Record", "artists": guest})),
        "a track with a blocked guest"
    );
    assert!(
        photo.hides_item(&json!({"kind": "track", "title": "Song", "artist": "Band", "album": "Record", "composers": ["Writer"]})),
        "a track a blocked composer wrote"
    );
    assert!(
        !photo.hides_item(&json!({"kind": "album", "title": "Record", "artist": "Band"})),
        "the record without them stays"
    );
    assert!(
        !Blacklist::default().hides_item(&credited),
        "an empty list hides nothing"
    );
}
