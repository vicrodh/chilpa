//! A collection played for real: the queue, the library and a source that
//! answers late, into a file and never a device.
#![cfg(target_os = "linux")]

#[path = "support/collections.rs"]
mod support;

use chilpa_api::navigation::{Route, Screen};
use chilpa_api::FoundRow;
use chilpa_mixtapes::{store, words, Found, Kind, Origin, Step, StoreError};
use serde_json::{json, Value};
use support::{isolated, ran_out, streamed, World};

const SLOW: [&str; 2] = ["track:slow1", "track:slow2"];

/// `one`, a record of the source that waits, and `two`. `one` plays, paused
/// when it is long, and the rest is still to come.
fn started(world: &mut World, seconds: f64) -> i64 {
    let id = world.collection(&[world.track("one", "Ana", seconds), streamed(Kind::Album, "album:slow"), world.track("two", "Ana", 0.1)]);
    world.use_it(id, &[], "play");
    if seconds > 1.0 { world.api.set_paused(true); }
    assert_eq!(world.names(), ["one"]);
    assert!(world.api.now_playing().playing && world.api.queue_busy());
    id
}

#[test]
fn the_first_item_plays_while_a_slow_source_answers() {
    isolated("the_first_item_plays_while_a_slow_source_answers", true, |mut world| {
        let id = started(&mut world, 60.0);
        for _ in 0..20 { world.turn(); }
        assert_eq!((world.names(), world.api.queue_busy()), (vec!["one".into()], true));
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["one", SLOW[0], SLOW[1], "two"]);
        let now = world.api.now_playing();
        assert!(now.playing && now.index == 0 && now.error.is_empty(), "{now:?}");
        assert_eq!(world.plays(id), 1);
    });
}

#[test]
fn what_arrives_after_a_stop_does_not_play() {
    isolated("what_arrives_after_a_stop_does_not_play", true, |mut world| {
        started(&mut world, 60.0);
        world.turn();
        world.api.stop();
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["one"]);
        assert!(!world.api.now_playing().playing && world.api.now_playing().error.is_empty());
    });
}

#[test]
fn what_arrives_after_another_queue_stays_out() {
    isolated("what_arrives_after_another_queue_stays_out", true, |mut world| {
        world.track("other", "Ana", 60.0);
        let other = [world.path("other")];
        started(&mut world, 60.0);
        world.api.play_list(&other, false);
        world.api.set_paused(true);
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["other"]);
    });
}

#[test]
fn what_arrives_after_another_queue_is_made_active_stays_out() {
    isolated("what_arrives_after_another_queue_is_made_active_stays_out", true, |mut world| {
        world.track("other", "Ana", 60.0);
        let queue = world.api.listen_create("Other", &[world.path("other")]);
        started(&mut world, 0.1);
        world.until(|api| ran_out(api.now_playing()));
        world.tell("go");
        assert!(world.api.listen_play(queue, ""));
        world.settle();
        world.api.set_paused(true);
        assert_eq!(world.names(), ["other"]);
    });
}

#[test]
fn a_first_item_that_ends_early_goes_on_when_the_rest_arrives() {
    isolated("a_first_item_that_ends_early_goes_on_when_the_rest_arrives", true, |mut world| {
        let id = started(&mut world, 0.1);
        world.until(|api| ran_out(api.now_playing()));
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["one", SLOW[0], SLOW[1], "two"]);
        assert!(world.api.now_playing().playing && world.api.now_playing().index >= 1);
        assert_eq!(world.api.playing_origin().map(|origin| origin.id), Some(id), "what comes later is of the same page");
        assert_eq!(world.plays(id), 1, "one use of it");
    });
}

#[test]
fn what_was_queued_meanwhile_stays() {
    isolated("what_was_queued_meanwhile_stays", true, |mut world| {
        world.track("mine", "Ana", 60.0);
        let mine = [world.path("mine")];
        started(&mut world, 60.0);
        world.api.enqueue_here(&mine);
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["one", "mine", SLOW[0], SLOW[1], "two"]);
        assert_eq!(world.api.now_playing().index, 0);
    });
}

#[test]
fn what_was_queued_after_the_end_stays_too() {
    isolated("what_was_queued_after_the_end_stays_too", true, |mut world| {
        world.track("mine", "Ana", 60.0);
        let mine = [world.path("mine")];
        started(&mut world, 0.1);
        world.until(|api| ran_out(api.now_playing()));
        world.api.enqueue_here(&mine);
        world.api.set_paused(true);
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["mine", SLOW[0], SLOW[1], "two"], "it started, and the rest goes behind it");
        assert_eq!(world.api.now_playing().index, 0);
    });
}

#[test]
fn what_was_put_in_a_queue_that_ended_plays_before_the_rest() {
    isolated("what_was_put_in_a_queue_that_ended_plays_before_the_rest", true, |mut world| {
        world.track("mine", "Ana", 60.0);
        let mine = [world.path("mine")];
        started(&mut world, 0.1);
        world.until(|api| ran_out(api.now_playing()));
        world.api.listen_add(world.api.listen_selected(), &mine);
        assert!(ran_out(world.api.now_playing()), "it is put there and not started");
        world.tell("go");
        world.settle();
        world.api.set_paused(true);
        assert_eq!(world.names(), ["one", "mine", SLOW[0], SLOW[1], "two"]);
        assert_eq!((world.api.now_playing().playing, world.api.now_playing().index), (true, 1));
    });
}

/// Tells the plugin manager to do this to the source, and whether `done`
/// comes of it in ten seconds. The manager takes one thing at a time, and is
/// read as an open window reads it.
fn manage(world: &mut World, action: &str, done: impl Fn(&World) -> bool) -> bool {
    let mut asked = false;
    for _ in 0..1000 {
        let manager: Value = serde_json::from_str(&world.api.plugin_center_json()).unwrap();
        if !asked && manager["busy"] == false {
            world.api.plugin_center_command(action, &json!({ "id": support::SOURCE }).to_string());
            asked = true;
        }
        world.turn();
        if asked && done(world) { return true; }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

#[test]
fn a_source_removed_meanwhile_is_not_waited_for() {
    isolated("a_source_removed_meanwhile_is_not_waited_for", true, |mut world| {
        started(&mut world, 60.0);
        // A source that only says nothing is waited for a minute, so ten
        // seconds tell the two apart.
        assert!(manage(&mut world, "uninstall", |world| !world.api.queue_busy()), "it was waited for");
        assert_eq!(world.names(), ["one", "two"]);
        assert_eq!(world.api.now_playing().error, "1 of 3 items could not be opened: album:slow");
    });
}

#[test]
fn one_source_down_plays_the_others_and_names_it() {
    isolated("one_source_down_plays_the_others_and_names_it", true, |mut world| {
        let id = world.collection(&[streamed(Kind::Album, "album:down"), world.track("one", "Ana", 60.0)]);
        world.use_it(id, &[], "play");
        assert!(world.names().is_empty(), "the one that would play first may still answer");
        world.settle();
        world.api.set_paused(true);
        assert_eq!(world.names(), ["one"]);
        assert_eq!(world.api.now_playing().error, "1 of 2 items could not be opened: album:down");
        world.tell("up");
        world.use_it(id, &[], "queue");
        world.settle();
        assert_eq!(world.names(), ["one", "track:down1", "track:down2", "one"], "asked again, it is asked for again");
    });
}

#[test]
fn a_second_press_is_answered_as_the_first() {
    isolated("a_second_press_is_answered_as_the_first", true, |mut world| {
        started(&mut world, 60.0);
        let id = world.collection(&[streamed(Kind::Album, "album:slow")]);
        world.use_it(id, &[], "queue");
        world.use_it(id, &[], "queue");
        world.tell("go");
        world.settle();
        assert_eq!(world.plays(id), 2);
        assert_eq!(world.names().iter().filter(|name| *name == SLOW[0]).count(), 3);
    });
}

#[test]
fn a_blacklisted_track_stays_out() {
    isolated("a_blacklisted_track_stays_out", true, |mut world| {
        let id = world.collection(&[world.track("one", "Blocked", 0.1), world.track("two", "Ana", 60.0)]);
        assert_eq!(world.api.blacklist_toggle_artist("Blocked", "local"), Some(true));
        let file = world.library();
        world.until(|_| file.blacklist_hides_anything().unwrap());
        world.use_it(id, &[], "play");
        world.api.set_paused(true);
        assert_eq!(world.names(), ["two"]);
        assert!(world.api.now_playing().error.is_empty() && !world.api.queue_busy());
        let hidden = chilpa_mixtapes::store::items(&world.library(), id).unwrap()[0].id;
        world.use_it(id, &[hidden], "queue");
        assert_eq!((world.names(), world.plays(id)), (vec!["two".into()], 1));
        assert_eq!(world.api.now_playing().error, "Nothing in this collection can be played now.");
    });
}

#[test]
fn a_row_plays_only_its_item() {
    isolated("a_row_plays_only_its_item", true, |mut world| {
        let id = world.collection(&[world.track("one", "Ana", 0.1), world.track("two", "Ana", 60.0), world.track("three", "Ana", 0.1)]);
        let two = chilpa_mixtapes::store::items(&world.library(), id).unwrap()[1].id;
        world.api.set_browse_route(&Route { screen: Screen::Mixtapes, id: 0, key: String::new() });
        assert!(world.api.browse_origin().is_none(), "the list of collections is where nothing comes from");
        world.api.set_shuffle(true);
        world.use_it(id, &[two], "shuffle");
        world.api.set_paused(true);
        assert_eq!(world.names(), ["two"]);
        assert!(!world.api.shuffle(), "the next play is in order");
        world.use_it(id, &[two], "later");
        assert_eq!(world.names(), ["two", "two"]);
        assert_eq!(world.api.playing_origin().map(|origin| origin.id), Some(id), "from its page, wherever it was pressed");
    });
}

#[test]
fn a_smart_playlist_and_a_track_of_a_source_are_known_without_asking() {
    isolated("a_smart_playlist_and_a_track_of_a_source_are_known_without_asking", true, |mut world| {
        world.track("one", "Ana", 0.1);
        let rules = r#"{"version":1,"root":{"match_mode":"all","rules":[]},"sort":{"field":"title"}}"#;
        let kept: serde_json::Value = serde_json::from_str(&world.api.save_smart_list(0, "All", "", rules)).unwrap();
        let mut smart = streamed(Kind::Smart, &kept["id"].to_string());
        smart.target.origin = chilpa_mixtapes::Origin::Chilpa;
        smart.target.provider = String::new();
        smart.target.instance = String::new();
        let mut gone = smart.clone();
        gone.target.reference = "99".into();
        let id = world.collection(&[smart, gone, streamed(Kind::Track, "track:7")]);
        let found: Vec<Found> = world.api.reader().unwrap().mixtape_steps(id, &[]).into_iter().map(|step| step.found).collect();
        let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", support::SOURCE), "track:7").to_entry();
        assert_eq!(found, [Found::Tracks(vec![world.path("one")]), Found::Missing(chilpa_mixtapes::Why::Gone), Found::Tracks(vec![entry])]);
    });
}

#[test]
fn nothing_happens_while_it_is_off() {
    isolated("nothing_happens_while_it_is_off", false, |mut world| {
        let id = world.collection(&[world.track("one", "Ana", 60.0)]);
        assert!(world.api.reader().unwrap().mixtape_steps(id, &[]).is_empty(), "nothing is read");
        for action in ["play", "shuffle", "queue", "next", "later"] {
            let steps = vec![Step { title: "one".into(), found: Found::Tracks(vec![world.path("one")]) }];
            let post = world.post();
            world.api.use_mixtape(id, action, steps, post);
        }
        let now = world.api.now_playing();
        assert!(!now.playing && now.error.is_empty() && !world.api.queue_busy());
        assert_eq!((world.names().len(), world.plays(id)), (0, 0));
    });
}

#[test]
fn a_cover_a_collection_shows_outlives_the_choice_for_its_record() {
    isolated("a_cover_a_collection_shows_outlives_the_choice_for_its_record", true, |mut world| {
        let (own, item) = (world.record("One", &["one"]), world.record("Two", &["two"]));
        let (first, second) = (world.image("first.png", 1), world.image("second.png", 2));
        assert!(world.api.choose_album_art(own, Some(&first)) && world.api.choose_album_art(item, Some(&second)));
        let shown = |world: &mut World, record| std::path::PathBuf::from(world.api.album(record).unwrap().artwork_path);
        let (first, second) = (shown(&mut world, own), shown(&mut world, item));
        let lib = world.library();
        let id = world.collection(&[chilpa_mixtapes::refs::of_album(&lib, item).unwrap().unwrap()]);
        chilpa_mixtapes::store::set_cover(&lib, id, &first.display().to_string(), 0).unwrap();
        assert!(world.api.choose_album_art(own, None) && world.api.choose_album_art(item, None));
        assert!(first.is_file(), "its own cover");
        assert!(second.is_file(), "the one an item was kept with");
    });
}

/// The card of something of the source, as the window knows it.
fn card(world: &World, reference: &str) -> i64 {
    let id = world.api.native_reference_card(support::SOURCE, reference);
    assert!(id < 0, "{reference}");
    id
}

fn no_address() -> String { words::store_error(&StoreError::NoLastingReference) }

#[test]
fn a_plugin_album_is_kept_by_its_reference_not_its_id() {
    isolated("a_plugin_album_is_kept_by_its_reference_not_its_id", true, |mut world| {
        let rows = world.search();
        let kept: Vec<_> = rows.iter().map(|row| world.api.mixtape_item_found(row)).collect();
        let [record, list, artist, track] = kept.try_into().unwrap();
        let (record, list, track) = (record.unwrap(), list.unwrap(), track.unwrap());
        assert_eq!(artist, Err(words::not_understood()), "an artist is not something to play");
        let expected = |kind, reference: &str| streamed(kind, reference).target;
        assert_eq!([&record.target, &list.target, &track.target],
            [&expected(Kind::Album, "album:one"), &expected(Kind::Playlist, "playlist:one"), &expected(Kind::Track, "track:one")]);
        assert_eq!((record.title.as_str(), record.artist.as_str(), record.year, record.tracks, record.source_name.as_str()), ("Found", "Someone", Some(1999), Some(8), "Slow"));
        let id = card(&world, "album:one");
        assert_eq!(world.api.mixtape_items_of("album", &[id]), Ok(vec![record]), "its page and its card add the same");
        assert_eq!(world.api.mixtape_items_of("smart", &[id]), Err(no_address()), "a list of the week can have the same id");

        let answer = world.tell_it(json!({ "do": "create", "name": "Mine", "kind": "album", "ids": [id] }));
        assert_eq!((&answer["added"], &answer["error"]), (&json!(1), &json!("")));
        let stored = store::items(&world.library(), answer["id"].as_i64().unwrap()).unwrap();
        assert_eq!((stored[0].item.target.origin, stored[0].item.target.reference.as_str()), (Origin::Plugin, "album:one"));
        let shown = &world.page(answer["id"].as_i64().unwrap())["items"][0];
        assert_eq!((&shown["title"], &shown["label"], &shown["tracks"], &shown["source"]["name"], &shown["available"]),
            (&json!("Found"), &json!("Album"), &json!(8), &json!("Slow"), &json!(true)));
    });
}

#[test]
fn a_plugin_playlist_from_the_album_menu_is_a_playlist() {
    isolated("a_plugin_playlist_from_the_album_menu_is_a_playlist", true, |mut world| {
        let list = world.search().remove(1);
        assert_eq!(world.api.mixtape_item_found(&list).unwrap().title, "Listed");
        let id = card(&world, "playlist:one");
        let kept = world.api.mixtape_items_of("album", &[id]).unwrap();
        assert_eq!((kept[0].target.kind, kept[0].tracks), (Kind::Playlist, Some(30)));
        let id = world.collection(&kept);
        assert_eq!(world.page(id)["items"][0]["label"], "Playlist");
    });
}

#[test]
fn a_plugin_record_with_a_library_id_is_kept_by_its_card_or_refused() {
    isolated("a_plugin_record_with_a_library_id_is_kept_by_its_card_or_refused", true, |mut world| {
        let lib = world.library();
        let source = lib.source_id("plugin", support::SOURCE).unwrap();
        for (id, title, track) in [(70, "Found", "track:one"), (71, "Unseen", "track:other")] {
            let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", support::SOURCE), track).to_entry();
            lib.connection().execute("INSERT INTO albums(id, title, album_artist, version_key) VALUES (?1, ?2, 'Ana', ?3 || ':' || ?2 || char(31) || 'Ana')", rusqlite::params![id, title, source]).unwrap();
            lib.connection().execute("INSERT INTO tracks(source_id, external_id, title, album_id, duration_ms, added_at) VALUES (?1, ?2, 'Song', ?3, 1000, 1)", rusqlite::params![source, entry, id]).unwrap();
        }
        assert_eq!(world.api.mixtape_items_of("album", &[70]), Err(no_address()), "the source has not shown it");
        let track = world.search().remove(3);
        world.api.mixtape_item_found(&track).unwrap();
        let kept = world.api.mixtape_items_of("album", &[70]).unwrap();
        assert_eq!(kept[0].target, streamed(Kind::Album, "album:one").target);
        let refused = world.tell_it(json!({ "do": "create", "name": "Mine", "kind": "album", "ids": [71] }));
        assert_eq!((&refused["id"], &refused["error"]), (&json!(0), &json!(no_address())));
        assert!(store::list(&lib).unwrap().is_empty());
    });
}

#[test]
fn some_tracks_that_cannot_be_kept_are_counted() {
    isolated("some_tracks_that_cannot_be_kept_are_counted", true, |mut world| {
        world.track("one", "Ana", 0.1);
        let local = world.library().connection().query_row("SELECT id FROM tracks", [], |row| row.get::<_, i64>(0)).unwrap();
        let id = world.collection(&[]);
        let answer = world.tell_it(json!({ "do": "add", "id": id, "kind": "tracks", "ids": [local, 999, -999] }));
        assert_eq!((&answer["added"], &answer["already"], &answer["left_out"], &answer["error"]), (&json!(1), &json!(0), &json!(2), &json!("")));
        let answer = world.tell_it(json!({ "do": "add", "id": id, "kind": "tracks", "ids": [999] }));
        assert_eq!((&answer["id"], &answer["error"]), (&json!(0), &json!(no_address())));
        let row = world.api.track_rows(&[local]).remove(0).unwrap();
        assert_eq!(world.api.mixtape_item_found(&FoundRow::Track(row)).unwrap().title, "one");
        let record = world.record("Two", &["two"]);
        let album = world.api.albums_by_ids(&[record]).remove(0);
        let given = json!(world.api.mixtape_item_found(&FoundRow::Album(album)).unwrap());
        assert_eq!(given["title"], "Two");
        assert!(given["target"]["members"].is_string(), "the window keeps no number of 64 bits: {given}");
        assert_eq!(world.tell_it(json!({ "do": "add", "id": id, "items": [given] }))["added"], 1);
        assert_eq!(world.page(id)["items"][1]["available"], true);
    });
}

#[test]
fn opening_the_page_asks_no_source() {
    isolated("opening_the_page_asks_no_source", true, |mut world| {
        let found = world.search().remove(0);
        let seen = world.api.mixtape_item_found(&found).unwrap();
        let id = world.collection(&[seen, streamed(Kind::Album, "album:never"), streamed(Kind::Playlist, "playlist:never"), streamed(Kind::Track, "track:never")]);
        for _ in 0..20 { world.turn(); std::thread::sleep(std::time::Duration::from_millis(10)); }
        let before = world.asked();
        let page = world.page(id);
        assert_eq!(page["items"].as_array().unwrap().iter().filter(|item| item["available"] == true).count(), 4);
        assert_eq!(serde_json::from_str::<Value>(&world.api.mixtapes_json()).unwrap()["collections"][0]["count"], 4);
        for _ in 0..50 { world.turn(); std::thread::sleep(std::time::Duration::from_millis(10)); }
        assert_eq!(world.asked(), before);
    });
}

#[test]
fn a_source_that_is_off_shows_what_was_kept() {
    isolated("a_source_that_is_off_shows_what_was_kept", true, |mut world| {
        let found = world.search().remove(0);
        let mut kept = world.api.mixtape_item_found(&found).unwrap();
        kept.title = "As it was".into();
        let id = world.collection(&[kept, streamed(Kind::Track, "track:7")]);
        assert_eq!(world.page(id)["items"][0]["title"], "Found");
        assert!(manage(&mut world, "disable", |world| world.page(id)["items"][0]["available"] == false));
        let page = world.page(id);
        assert_eq!((&page["items"][0]["title"], &page["items"][0]["why"]), (&json!("As it was"), &json!("Slow is turned off.")));
        assert_eq!(page["items"][1]["available"], false);
        let item = page["items"][0]["id"].as_i64().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&world.api.mixtape_open(item)).unwrap()["error"], "Slow is turned off.");
    });
}

#[test]
fn an_item_of_a_plugin_opens_by_its_card() {
    isolated("an_item_of_a_plugin_opens_by_its_card", true, |mut world| {
        let rows = world.search();
        let (list, track) = (world.api.mixtape_item_found(&rows[1]).unwrap(), world.api.mixtape_item_found(&rows[3]).unwrap());
        // The library keeps a row of the playlist, and the page is the plugin's.
        let lib = world.library();
        let source = lib.source_id("plugin", support::SOURCE).unwrap();
        lib.create_playlist(source, "Listed", "").unwrap();
        lib.connection().execute("UPDATE playlists SET external_id = 'playlist:one'", []).unwrap();
        let record = world.record("Mine", &["mine"]);
        let own = chilpa_mixtapes::refs::of_album(&lib, record).unwrap().unwrap();
        let id = world.collection(&[list, track, own, streamed(Kind::Album, "album:never")]);
        let items = store::items(&lib, id).unwrap();
        let opened: Vec<Value> = items.iter().map(|item| serde_json::from_str(&world.api.mixtape_open(item.id)).unwrap()).collect();
        let at = |id: i64| json!({ "screen": "album", "id": id, "key": "", "error": "" });
        assert_eq!(opened, [at(card(&world, "playlist:one")), at(card(&world, "album:one")), at(record), at(card(&world, "album:never"))]);
    });
}

#[test]
fn a_cover_of_a_collection_goes_when_nothing_shows_it() {
    isolated("a_cover_of_a_collection_goes_when_nothing_shows_it", true, |mut world| {
        let record = world.record("One", &["one"]);
        let (first, second) = (world.image("first.png", 1), world.image("second.png", 2));
        let id = world.collection(&[]);
        let shown = |world: &World| std::path::PathBuf::from(store::get(&world.library(), id).unwrap().unwrap().cover);
        let cover = |world: &mut World, path: &std::path::Path| assert_eq!(world.tell_it(json!({ "do": "cover", "id": id, "path": path }))["error"], "");
        cover(&mut world, &first);
        let one = shown(&world);
        assert!(one.is_file() && one != first, "a copy of the one picked");
        cover(&mut world, &second);
        let two = shown(&world);
        assert!(two.is_file() && !one.exists() && first.is_file());

        assert!(world.api.choose_album_art(record, Some(&first)));
        assert_eq!(world.tell_it(json!({ "do": "add", "id": id, "kind": "album", "ids": [record] }))["added"], 1);
        assert!(world.api.choose_album_art(record, None) && one.is_file(), "the item shows it");
        let item = store::items(&world.library(), id).unwrap()[0].id;
        let removed = world.tell_it(json!({ "do": "remove", "id": id, "items": [item] }))["removed"].take();
        assert!(one.is_file());
        assert_eq!(world.tell_it(json!({ "do": "undo", "id": id, "removed": removed }))["error"], "");
        assert_eq!(store::items(&world.library(), id).unwrap()[0].item.cover, one.display().to_string());

        assert!(world.api.choose_album_art(record, Some(&second)));
        assert_eq!(world.tell_it(json!({ "do": "delete", "id": id }))["error"], "");
        assert!(!one.exists() && two.is_file(), "the record still shows the other");
    });
}

#[test]
fn off_answers_nothing() {
    isolated("off_answers_nothing", false, |mut world| {
        let record = world.record("One", &["one"]);
        let lib = world.library();
        let own = chilpa_mixtapes::refs::of_album(&lib, record).unwrap().unwrap();
        let id = world.collection(std::slice::from_ref(&own));
        let item = store::items(&lib, id).unwrap()[0].id;
        assert_eq!(serde_json::from_str::<Value>(&world.api.mixtapes_json()).unwrap(), json!({ "collections": [], "error": "" }));
        assert_eq!(world.page(id), json!({ "id": 0, "items": [], "error": "" }));
        assert_eq!(world.api.mixtape_items_of("album", &[record]), Ok(Vec::new()));
        let album = world.api.albums_by_ids(&[record]).remove(0);
        assert_eq!(world.api.mixtape_item_found(&FoundRow::Album(album)), Err(String::new()));
        assert_eq!(serde_json::from_str::<Value>(&world.api.mixtape_open(item)).unwrap(), json!({ "screen": "", "id": 0, "key": "", "error": "" }));
        for command in [json!({ "do": "create", "name": "New" }), json!({ "do": "delete", "id": id }), json!({ "do": "add", "id": id, "items": [own], "repeats": true })] {
            assert_eq!(world.tell_it(command), json!({ "id": 0, "added": 0, "already": 0, "left_out": 0, "removed": [], "error": "" }));
        }
        assert_eq!((store::list(&lib).unwrap().len(), store::items(&lib, id).unwrap().len()), (1, 1));
    });
}
