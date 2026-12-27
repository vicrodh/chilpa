//! What the window reads, with a stand-in for what the plugins showed before.

use super::*;
use crate::tests::{library, plugin, Memory, NOW};

fn run(lib: &Library, sql: &str) { lib.connection().execute_batch(sql).unwrap() }

fn kept(lib: &Library, items: &[NewItem]) -> i64 { store::create(lib, "Mix", items, NOW).unwrap() }

fn album(lib: &Library, id: i64) -> NewItem { refs::of(lib, Kind::Album, id).unwrap().unwrap() }

/// The one item of a page.
fn only(lib: &Library, item: NewItem, sources: &dyn Sources) -> Value {
    let id = kept(lib, &[item]);
    let mut page = page(lib, id, sources);
    assert_eq!((page["error"].as_str(), page["count"].as_u64()), (Some(""), Some(1)));
    page["items"][0].take()
}

/// A server with the record "Away" and its track.
fn with_server(lib: &Library) -> NewItem {
    run(lib, "INSERT INTO sources(id, provider, instance, label, kind, icon) VALUES (7, 'server', 'one:8080', 'Home', 'server', 'cloud');
        INSERT INTO albums(id, title, album_artist, version_key) VALUES (7, 'Away', 'Ana', '7:al');
        INSERT INTO tracks(id, source_id, external_id, title, album_id, duration_ms, added_at) VALUES (7, 7, 'away', 'Far', 7, 1000, 1);");
    album(lib, 7)
}

#[test]
fn an_item_is_shown_as_the_library_has_it_now() {
    let lib = library();
    let record = album(&lib, 1);
    run(&lib, "UPDATE albums SET title = 'Renamed', year = 1987, artwork_path = '/new.jpg' WHERE id = 1;");
    let shown = only(&lib, record, &Memory::default());
    assert!(shown["id"].as_i64().unwrap() > 0);
    assert_eq!(shown, json!({ "id": shown["id"], "kind": "album", "label": "Single", "title": "Renamed", "artist": "Ana", "cover": "/new.jpg",
        "year": 1987, "tracks": 1, "quality": { "label": "FLAC", "tier": Quality::of_track("/m/1.flac", None, None, None).tier.rank() },
        "source": { "id": "local:default", "name": "Local library", "icon": "" }, "available": true, "why": "" }));
    let track = only(&lib, refs::of(&lib, Kind::Track, 1).unwrap().unwrap(), &Memory::default());
    assert_eq!((&track["label"], &track["title"], &track["cover"], &track["year"], &track["tracks"]),
        (&json!("Track"), &json!("One"), &json!("/new.jpg"), &json!(1987), &Value::Null));
}

#[test]
fn a_source_that_is_off_shows_what_was_kept() {
    let lib = library();
    let away = with_server(&lib);
    run(&lib, "UPDATE albums SET title = 'Another' WHERE id = 7; UPDATE sources SET enabled = 0 WHERE id = 7;");
    let shown = only(&lib, away, &Memory::default());
    assert_eq!((&shown["title"], &shown["available"], &shown["why"]), (&json!("Away"), &json!(false), &json!("Home is turned off.")));
    assert_eq!(shown["source"], json!({ "id": "server:one:8080", "name": "Home", "icon": "cloud" }));

    let mut memory = Memory::with("album:1", Now { title: "Seen".into(), ..Now::default() });
    memory.off = true;
    let shown = only(&lib, plugin("album:1"), &memory);
    assert_eq!((&shown["title"], &shown["available"], &shown["why"]), (&json!("album:1"), &json!(false), &json!("The radio is turned off.")));
    assert_eq!(memory.looks.get(), 0);
}

#[test]
fn a_plugin_item_is_shown_as_its_source_last_did() {
    let lib = library();
    let mut record = plugin("album:1");
    record.cover = "/kept.jpg".into();
    record.year = Some(1999);
    let seen = Now { title: "Seen".into(), artist: "Bea".into(), tracks: Some(5), release: "ep".into(), ..Now::default() };
    let shown = only(&lib, record.clone(), &Memory::with("album:1", seen.clone()));
    assert_eq!((&shown["title"], &shown["label"], &shown["tracks"], &shown["available"]), (&json!("Seen"), &json!("EP"), &json!(5), &json!(true)));
    assert_eq!((&shown["cover"], &shown["year"]), (&json!("/kept.jpg"), &json!(1999)), "what it does not say now is what was kept");
    assert_eq!(shown["source"], json!({ "id": "plugin:radio", "name": "The radio", "icon": "image://radio" }));

    let shown = only(&lib, record.clone(), &Memory::with("album:1", Now { refused: true, ..seen }));
    assert_eq!((&shown["available"], &shown["why"]), (&json!(false), &json!("It cannot be played now.")));

    let shown = only(&lib, record, &Memory::default());
    assert_eq!((&shown["title"], &shown["available"]), (&json!("album:1"), &json!(true)), "one it never showed may still play");
}

#[test]
fn what_the_library_lost_shows_what_was_kept_and_says_so() {
    let lib = library();
    let record = album(&lib, 1);
    run(&lib, "DELETE FROM tracks WHERE id = 1; DELETE FROM albums WHERE id = 1;");
    let shown = only(&lib, record, &Memory::default());
    assert_eq!((&shown["title"], &shown["available"], &shown["why"]), (&json!("First"), &json!(false), &json!("It is no longer in the library.")));
}

#[test]
fn a_smart_playlist_is_kept_by_its_id_and_shown_by_its_name() {
    let lib = library();
    run(&lib, "INSERT INTO smart_playlists(id, name, definition_json, created_at, updated_at) VALUES (3, 'Loud', '{}', 1, 1);");
    let smart = refs::of(&lib, Kind::Smart, 3).unwrap().unwrap();
    assert_eq!((smart.target.origin, smart.target.reference.as_str(), smart.tracks), (Origin::Chilpa, "3", None));
    assert_eq!(refs::of(&lib, Kind::Smart, -3).unwrap(), None, "a list made for the week has no row");
    run(&lib, "UPDATE smart_playlists SET name = 'Louder';");
    let shown = only(&lib, smart.clone(), &Memory::default());
    assert_eq!((&shown["label"], &shown["title"], &shown["tracks"], &shown["source"]["name"]), (&json!("Smart playlist"), &json!("Louder"), &Value::Null, &json!("Chilpa")));
    run(&lib, "DELETE FROM smart_playlists;");
    let shown = only(&lib, smart, &Memory::default());
    assert_eq!((&shown["title"], &shown["available"]), (&json!("Loud"), &json!(false)));
}

#[test]
fn a_playlist_is_shown_with_its_name_and_count() {
    let lib = library();
    let home = lib.source_id("local", "default").unwrap();
    let list = lib.create_playlist(home, "Evening", "").unwrap();
    let kept = refs::of(&lib, Kind::Playlist, list).unwrap().unwrap();
    run(&lib, "UPDATE playlists SET name = 'Night', artwork_path = '/night.jpg';");
    let shown = only(&lib, kept, &Memory::default());
    assert_eq!((&shown["label"], &shown["title"], &shown["cover"], &shown["tracks"]), (&json!("Playlist"), &json!("Night"), &json!("/night.jpg"), &json!(0)));
    assert_eq!((&shown["available"], &shown["why"]), (&json!(false), &json!("It cannot be played now.")), "it is empty");
}

#[test]
fn a_record_says_what_kind_of_release_it_is() {
    let lib = library();
    let label = |release: &str, tracks| {
        let seen = Now { title: "Record".into(), release: release.into(), tracks: Some(tracks), ..Now::default() };
        only(&lib, plugin("album:1"), &Memory::with("album:1", seen))["label"].take()
    };
    assert_eq!([label("", 12), label("", 1), label("ep", 12), label("live", 12), label("compilation", 2)],
        [json!("Album"), json!("Single"), json!("EP"), json!("Album"), json!("Album")]);
    let mut list = plugin("playlist:1");
    list.target.kind = Kind::Playlist;
    assert_eq!(only(&lib, list, &Memory::default())["label"], "Playlist");
}

#[test]
fn counts_say_items_not_albums() {
    let lib = library();
    let tracks = |id| refs::of(&lib, Kind::Track, id).unwrap().unwrap();
    let mixed = kept(&lib, &[tracks(1), album(&lib, 2)]);
    let one = kept(&lib, &[album(&lib, 1)]);
    let unknown = kept(&lib, &[album(&lib, 1), plugin("album:1")]);
    let none = kept(&lib, &[]);
    let counted = |id| page(&lib, id, &Memory::default())["counted"].take();
    assert_eq!([counted(mixed), counted(one), counted(unknown), counted(none)],
        [json!("2 items · 2 tracks"), json!("1 item · 1 track"), json!("2 items"), json!("0 items")]);
    let list = list(&lib)["collections"].take();
    assert_eq!((&list[0]["count"], &list[0]["counted"], &list[1]["counted"]), (&json!(2), &json!("2 items"), &json!("1 item")));
}

#[test]
fn the_list_has_up_to_four_covers_of_each() {
    let lib = library();
    let with = |reference: &str, cover: &str| NewItem { cover: cover.into(), ..plugin(reference) };
    let id = kept(&lib, &[with("1", "/a"), with("2", ""), with("3", "/a"), with("4", "/b"), with("5", "/c"), with("6", "/d"), with("7", "/e")]);
    kept(&lib, &[]);
    store::set_cover(&lib, id, "/own", NOW).unwrap();
    store::set_visible(&lib, id, false).unwrap();
    store::edit(&lib, id, "Road", "Long ones", NOW + 1).unwrap();
    store::record_play(&lib, id, NOW + 2).unwrap();
    let list = list(&lib)["collections"].take();
    assert_eq!(list[0], json!({ "id": id, "name": "Road", "description": "Long ones", "cover": "/own", "covers": ["/a", "/b", "/c", "/d"], "count": 7,
        "counted": "7 items", "visible": false, "play_count": 1, "last_played_at": NOW + 2, "created_at": NOW, "updated_at": NOW + 1 }));
    assert_eq!((&list[1]["covers"], &list[1]["last_played_at"], list.as_array().unwrap().len()), (&json!([]), &Value::Null, 2));
    assert_eq!(page(&lib, id, &Memory::default())["covers"], json!(["/a", "/b", "/c", "/d"]));
}

#[test]
fn a_list_that_cannot_be_read_is_not_an_empty_one() {
    let lib = library();
    assert_eq!(list(&lib), json!({ "collections": [], "error": "" }));
    kept(&lib, &[]);
    run(&lib, "ALTER TABLE mixtapes RENAME TO moved;");
    let list = list(&lib);
    assert!(list["collections"] == json!([]) && list["error"].as_str().unwrap().starts_with("The collections could not be read: "), "{list}");
}

#[test]
fn a_page_that_is_gone_or_cannot_be_read_says_so() {
    let lib = library();
    assert_eq!(page(&lib, 9, &Memory::default()), json!({ "id": 0, "items": [], "error": "That collection is gone." }));
    let id = kept(&lib, &[plugin("album:1")]);
    run(&lib, "ALTER TABLE mixtape_items RENAME TO moved;");
    let page = page(&lib, id, &Memory::default());
    assert!(page["id"] == 0 && page["error"].as_str().unwrap().starts_with("The collection could not be read: "), "{page}");
}

#[test]
fn each_item_opens_where_it_is_today() {
    let lib = library();
    run(&lib, "INSERT INTO smart_playlists(id, name, definition_json, created_at, updated_at) VALUES (3, 'Loud', '{}', 1, 1);");
    let list = lib.create_playlist(lib.source_id("local", "default").unwrap(), "Evening", "").unwrap();
    let away = with_server(&lib);
    let of = |kind, id| refs::of(&lib, kind, id).unwrap().unwrap();
    let id = kept(&lib, &[of(Kind::Album, 2), of(Kind::Track, 2), of(Kind::Playlist, list), of(Kind::Smart, 3), away, plugin("album:1"), plugin("album:2"), of(Kind::Track, 1)]);
    let items: Vec<i64> = store::items(&lib, id).unwrap().iter().map(|item| item.id).collect();
    let mut memory = Memory { cards: [("album:1".to_string(), -5)].into(), ..Memory::default() };
    let all = |memory: &Memory| items.iter().map(|item| open(&lib, *item, memory)).collect::<Vec<_>>();
    let at = |screen: &str, id: i64| json!({ "screen": screen, "id": id, "key": "", "error": "" });
    let nowhere = |error: &str| json!({ "screen": "", "id": 0, "key": "", "error": error });
    let no_record = nowhere("The album of this track is not known.");
    assert_eq!(all(&memory), [at("album", 2), at("album", 2), at("playlist", list), at("smartPlaylist", 3), at("album", 7), at("album", -5),
        nowhere("It cannot be opened now."), at("album", 1)]);

    run(&lib, "UPDATE tracks SET album_id = NULL WHERE id = 1; UPDATE sources SET enabled = 0 WHERE id = 7; DELETE FROM smart_playlists; DELETE FROM playlists;");
    memory.off = true;
    let gone = nowhere("It is no longer in the library.");
    let off = nowhere("The radio is turned off.");
    assert_eq!(all(&memory), [at("album", 2), at("album", 2), gone.clone(), gone, nowhere("Home is turned off."), off.clone(), off, no_record]);
    assert_eq!(open(&lib, 999, &memory), nowhere("That item is no longer in the collection."));
}

/// What a playlist would play is read from its entries, and then from the
/// disk. With no entries to read, neither can have been needed.
#[test]
fn an_item_opens_without_reading_what_it_would_play() {
    let lib = library();
    let list = lib.create_playlist(lib.source_id("local", "default").unwrap(), "Evening", "").unwrap();
    let id = kept(&lib, &[refs::of(&lib, Kind::Playlist, list).unwrap().unwrap()]);
    let item = store::items(&lib, id).unwrap()[0].id;
    run(&lib, "ALTER TABLE playlist_tracks RENAME TO moved;");
    assert!(lib.playlist_entries(list).is_err());
    assert_eq!(open(&lib, item, &Memory::default()), json!({ "screen": "playlist", "id": list, "key": "", "error": "" }));
}

/// The time goes to whoever runs it with `--nocapture`: a shared machine is
/// no place to assert one.
#[test]
fn a_page_of_a_thousand_items() {
    let lib = library();
    let home = lib.source_id("local", "default").unwrap();
    run(&lib, &format!("BEGIN;
        WITH RECURSIVE n(i) AS (SELECT 100 UNION ALL SELECT i + 1 FROM n WHERE i < 599) INSERT INTO albums(id, title, album_artist) SELECT i, 'Record ' || i, 'Ana' FROM n;
        WITH RECURSIVE n(i) AS (SELECT 1000 UNION ALL SELECT i + 1 FROM n WHERE i < 5999)
            INSERT INTO tracks(id, source_id, external_id, title, album_id, duration_ms, added_at)
            SELECT i, {home}, '/m/' || i || '.flac', 'Song ' || i, 100 + (i - 1000) / 10, 1000, 1 FROM n;
        COMMIT;"));
    let items: Vec<NewItem> = (0..1000).map(|at| match at % 4 {
        0 => plugin(&format!("album:{at}")),
        1 => refs::of(&lib, Kind::Track, 1000 + at).unwrap().unwrap(),
        _ => album(&lib, 100 + at / 2),
    }).collect();
    let id = kept(&lib, &items);
    let start = std::time::Instant::now();
    let page = page(&lib, id, &Memory::default());
    let took = start.elapsed();
    println!("a page of 1000 items: {took:?}, {} bytes", page.to_string().len());
    assert_eq!(page["items"].as_array().unwrap().len(), 1000);
    assert!(page["items"].as_array().unwrap().iter().all(|item| item["available"] == true));
}
