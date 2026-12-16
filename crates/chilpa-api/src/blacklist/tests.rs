use super::*;
use serde_json::{json, Value};

/// A facade on its own library, in a folder that goes with the test.
fn with_library() -> (tempfile::TempDir, crate::Chilpa) {
    let directory = tempfile::tempdir().unwrap();
    let library = chilpa_library::Library::open(&directory.path().join("library.sqlite3")).unwrap();
    let mut api = crate::Chilpa::new();
    api.library = Some(library);
    (directory, api)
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

/// Waits for the refreshes asked to land, as the window's tick collects them.
fn settle(api: &mut crate::Chilpa) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while api.blacklist.flight.is_some() || api.blacklist.again {
        assert!(Instant::now() < deadline, "the refresh never landed");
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
fn the_queries_thread_reads_the_same_document() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.sqlite3");
    let mut api = crate::Chilpa::new();
    api.library = Some(chilpa_library::Library::open(&path).unwrap());
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    let reader = crate::Reader::open(&path).unwrap();
    assert_eq!(
        reader.blacklist_json(0, "band"),
        api.blacklist_json(0, "band")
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
    let album = chilpa_library::store::versions::album_group("Record", "Band");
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
    assert_eq!(row.description, "1 artists, 0 albums, 0 genres blocked");
    api.blacklist_set_enabled(false);
    assert!(api.blacklist_row(&mut row));
    assert_eq!(
        row.description,
        "1 artists, 0 albums, 0 genres blocked (disabled)"
    );
    let mut other = crate::SettingsRow {
        key: "library.folders".into(),
        ..Default::default()
    };
    assert!(!api.blacklist_row(&mut other));
}

#[test]
fn two_asks_in_a_row_run_once_and_once_more_and_the_landing_moves_library_changed() {
    let (_directory, mut api) = with_library();
    tracks(&mut api, &[(1, "/m/one.flac", "Band")]);
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    assert_eq!(api.blacklist.flights, 1, "the change asked one refresh");
    assert!(
        api.catalog.blacklist().hides_artist("Band"),
        "the photo changed at once"
    );
    api.refresh_blacklist();
    assert_eq!(api.blacklist.flights, 1, "never two at a time");
    assert!(api.blacklist.again, "the second waits for the first");
    assert!(!api.library_changed(), "nothing landed yet");
    settle(&mut api);
    assert_eq!(api.blacklist.flights, 2, "and runs once more when it lands");
    assert!(
        api.library_changed(),
        "the landing has the window read again"
    );
    assert!(!api.library_changed(), "once");
    assert_eq!(hidden(&mut api, &[1]), [1]);
}

#[test]
fn what_the_library_gains_is_hidden_once_its_refresh_lands_and_a_scan_pays_one_refresh_at_a_time() {
    let (_directory, mut api) = with_library();
    assert_eq!(api.blacklist_toggle_artist("Band", ""), Some(true));
    settle(&mut api);
    assert!(api.library_changed());
    assert!(!api.library_changed(), "at rest, nothing runs");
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
    api.blacklist.asked_at = Some(Instant::now() - Duration::from_secs(3));
    api.library_changed();
    assert_eq!(api.blacklist.flights, 3, "the refresh that waited is asked");
    settle(&mut api);
    assert_eq!(hidden(&mut api, &[2]), [2]);
}

#[test]
fn an_empty_list_does_not_watch_the_library() {
    let (_directory, mut api) = with_library();
    api.refresh_blacklist();
    settle(&mut api);
    assert!(api.library_changed());
    tracks(&mut api, &[(1, "/m/one.flac", "Band")]);
    api.mark_library_changed();
    assert!(api.library_changed());
    assert!(!api.blacklist.watching && !api.blacklist.stale);
    assert_eq!(
        api.blacklist.flights, 1,
        "no refresh for a list that hides nothing"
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
