//! A collection played for real: the queue, the library and a source that
//! answers late, into a file and never a device.
#![cfg(target_os = "linux")]

#[path = "support/collections.rs"]
mod support;

use chilpa_api::navigation::{Route, Screen};
use chilpa_mixtapes::{Found, Kind, Step};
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

#[test]
fn a_source_removed_meanwhile_is_not_waited_for() {
    isolated("a_source_removed_meanwhile_is_not_waited_for", true, |mut world| {
        started(&mut world, 60.0);
        // The manager takes one thing at a time, and is read as an open
        // window reads it. A source that only says nothing is waited for a
        // minute, so ten seconds tell the two apart.
        let mut asked = false;
        for _ in 0..1000 {
            if !world.api.queue_busy() { break; }
            let manager: serde_json::Value = serde_json::from_str(&world.api.plugin_center_json()).unwrap();
            if !asked && manager["busy"] == false {
                world.api.plugin_center_command("uninstall", &format!(r#"{{"id":"{}"}}"#, support::SOURCE));
                asked = true;
            }
            world.turn();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(asked && !world.api.queue_busy(), "it was waited for");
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
