//! A collection played for real: the queue, the library and a source that
//! answers late, into a file and never a device.
#![cfg(target_os = "linux")]

#[path = "mixtapes/chosen.rs"]
mod chosen;
#[path = "mixtapes/covers.rs"]
mod covers;
#[path = "mixtapes/export.rs"]
mod export;
#[path = "mixtapes/given_up.rs"]
mod given_up;
#[path = "mixtapes/offer.rs"]
mod offer;
#[path = "support/collections.rs"]
mod support;
#[path = "support/sacd.rs"]
mod sacd;

use chilpa_api::navigation::{Route, Screen};
use chilpa_api::FoundRow;
use chilpa_mixtapes::{store, words, Found, Kind, NewItem, Origin, Step, StoreError};
use serde_json::{json, Value};
use std::time::Duration;
use support::{isolated, names_of, ran_out, streamed, streamed_by, World};

const SLOW: [&str; 2] = ["track:slow1", "track:slow2"];
const WHOLE: [&str; 4] = ["one", SLOW[0], SLOW[1], "two"];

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
fn what_arrives_after_a_stop_waits_there_in_silence() {
    isolated("what_arrives_after_a_stop_waits_there_in_silence", true, |mut world| {
        started(&mut world, 60.0);
        world.turn();
        world.api.stop();
        world.tell_in_silence("go");
        assert_eq!(world.names(), WHOLE);
        assert!(world.api.now_playing().error.is_empty());
        world.api.set_paused(false);
        world.api.set_paused(true);
        assert_eq!((world.api.now_playing().playing, world.api.now_playing().index), (true, 0), "Play goes on with all of it");
        assert_eq!(world.names(), WHOLE);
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

/// A record of the source, which waits, and `two` after it.
fn awaiting(world: &mut World, action: &str) -> i64 {
    let id = world.collection(&[streamed(Kind::Album, "album:slow"), world.track("two", "Ana", 60.0)]);
    world.use_it(id, &[], action);
    assert!(world.api.queue_busy());
    id
}

/// Something of the listener's own that plays, paused.
fn playing(world: &mut World, name: &str) {
    world.track(name, "Ana", 60.0);
    world.api.play_list(&[world.path(name)], false);
    world.api.set_paused(true);
    assert_eq!(world.names(), [name]);
}

#[test]
fn what_was_played_while_it_waited_is_not_replaced() {
    isolated("what_was_played_while_it_waited_is_not_replaced", true, |mut world| {
        let id = awaiting(&mut world, "play");
        playing(&mut world, "other");
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["other"]);
        let now = world.api.now_playing();
        assert!(now.playing && now.error.is_empty(), "{now:?}");
        assert_eq!(world.plays(id), 0);
    });
}

#[test]
fn a_stop_while_it_waited_is_the_last_word() {
    isolated("a_stop_while_it_waited_is_the_last_word", true, |mut world| {
        // Each alone, as the second of two would already cancel the first.
        for (action, record, word) in [("play", "album:slow", "go"), ("shuffle", "album:late", "late")] {
            // One item to wait for, which is the first in any order.
            let id = world.collection(&[streamed(Kind::Album, record)]);
            world.use_it(id, &[], action);
            assert!(world.api.queue_busy());
            world.api.stop();
            world.tell_in_silence(word);
            assert!(world.api.now_playing().error.is_empty(), "{:?}", world.api.now_playing());
            assert_eq!((world.names().len(), world.plays(id)), (0, 0), "{action}");
        }
    });
}

#[test]
fn a_track_skipped_to_while_it_waited_is_the_last_word() {
    isolated("a_track_skipped_to_while_it_waited_is_the_last_word", true, |mut world| {
        world.track("a", "Ana", 60.0);
        world.track("b", "Ana", 60.0);
        world.api.play_list(&[world.path("a"), world.path("b")], false);
        world.api.set_paused(true);
        awaiting(&mut world, "play");
        world.api.next_track();
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["a", "b"]);
    });
}

/// The only track of a queue plays, a collection waits, and this is pressed,
/// which has no other track to go to.
fn it_plays_all_the_same_after(mut world: World, press: fn(&mut World)) {
    playing(&mut world, "other");
    let id = awaiting(&mut world, "play");
    press(&mut world);
    world.tell("go");
    world.settle();
    assert_eq!((world.names(), world.plays(id)), (vec![SLOW[0].into(), SLOW[1].into(), "two".into()], 1));
}

#[test]
fn a_next_on_the_last_track_does_not_cancel_a_press() {
    isolated("a_next_on_the_last_track_does_not_cancel_a_press", true, |world| it_plays_all_the_same_after(world, |world| {
        world.api.next_track();
        world.api.set_paused(false);
        world.until(|api| ran_out(api.now_playing()));
    }));
}

#[test]
fn a_previous_on_the_first_track_does_not_cancel_a_press() {
    isolated("a_previous_on_the_first_track_does_not_cancel_a_press", true, |world| it_plays_all_the_same_after(world, |world| world.api.back_pressed("file:capture", false)));
}

#[test]
fn what_is_not_about_what_plays_does_not_cancel_a_press() {
    isolated("what_is_not_about_what_plays_does_not_cancel_a_press", true, |mut world| {
        world.track("mine", "Ana", 0.1);
        playing(&mut world, "other");
        let id = awaiting(&mut world, "play");
        world.api.enqueue_here(&[world.path("mine")]);
        world.api.set_paused(false);
        world.api.move_output("file:capture", false);
        // The capture is faster than sound: both tracks end by themselves.
        world.until(|api| ran_out(api.now_playing()));
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), [SLOW[0], SLOW[1], "two"]);
        assert_eq!(world.plays(id), 1);
    });
}

/// Two are pressed while both wait, and the sources answer in this order.
fn the_last_press_plays(mut world: World, words: [&str; 2]) {
    let first = world.collection(&[streamed(Kind::Album, "album:slow"), world.track("one", "Ana", 60.0)]);
    let second = world.collection(&[streamed(Kind::Album, "album:late"), world.track("two", "Ana", 60.0)]);
    world.use_it(first, &[], "play");
    world.use_it(second, &[], "play");
    for (answer, word) in words.into_iter().enumerate() {
        world.tell(word);
        world.answered(answer + 1);
        if word == "go" && answer == 0 { assert!(world.names().is_empty(), "it was given up for the other"); }
    }
    assert!(!world.api.queue_busy());
    assert_eq!(world.names(), ["track:late1", "track:late2", "two"]);
    assert_eq!((world.plays(first), world.plays(second)), (0, 1));
    assert!(world.api.now_playing().error.starts_with("Skipped"), "nothing is said of the other: {}", world.api.now_playing().error);
}

#[test]
fn of_two_that_wait_the_last_pressed_plays_answered_last() {
    isolated("of_two_that_wait_the_last_pressed_plays_answered_last", true, |world| the_last_press_plays(world, ["go", "late"]));
}

#[test]
fn of_two_that_wait_the_last_pressed_plays_answered_first() {
    isolated("of_two_that_wait_the_last_pressed_plays_answered_first", true, |world| the_last_press_plays(world, ["late", "go"]));
}

#[test]
fn what_was_queued_and_began_to_play_meanwhile_plays_first() {
    isolated("what_was_queued_and_began_to_play_meanwhile_plays_first", true, |mut world| {
        world.track("mine", "Ana", 60.0);
        let id = awaiting(&mut world, "play");
        world.api.enqueue_here(&[world.path("mine")]);
        world.api.set_paused(true);
        assert_eq!(world.names(), ["mine"], "nothing played, so it did");
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["mine", SLOW[0], SLOW[1], "two"], "neither is lost");
        assert_eq!((world.api.now_playing().index, world.plays(id)), (0, 1));
    });
}

#[test]
fn a_stop_after_the_end_leaves_the_rest_there_in_silence() {
    isolated("a_stop_after_the_end_leaves_the_rest_there_in_silence", true, |mut world| {
        started(&mut world, 0.1);
        world.until(|api| ran_out(api.now_playing()));
        world.api.stop();
        world.tell_in_silence("go");
        assert_eq!(world.names(), WHOLE);
    });
}

#[test]
fn the_rest_waits_behind_a_track_that_asks_to_be_played_in_stereo() {
    isolated("the_rest_waits_behind_a_track_that_asks_to_be_played_in_stereo", true, |mut world| {
        let three = world.track_of("one", "Ana", 60.0, 3);
        let id = world.collection(&[three, streamed(Kind::Album, "album:slow"), world.track("two", "Ana", 60.0)]);
        world.use_it(id, &[], "play");
        world.until(|api| api.channel_offer_doc() != "{}");
        let asked = world.api.channel_offer_doc();
        assert!(!world.api.now_playing().playing && world.api.queue_busy());
        world.tell_in_silence("go");
        assert_eq!(world.names(), WHOLE);
        assert_eq!(world.api.channel_offer_doc(), asked, "the question stands");
        let asked: Value = serde_json::from_str(&asked).unwrap();
        assert!(world.api.answer_channel_offer(asked["token"].as_str().unwrap(), true, false));
        world.api.set_paused(true);
        assert_eq!((world.api.now_playing().playing, world.api.now_playing().index), (true, 0));
        assert_eq!(world.names(), WHOLE);
    });
}

#[test]
fn the_rest_waits_in_a_queue_whose_output_failed() {
    isolated("the_rest_waits_in_a_queue_whose_output_failed", true, |mut world| {
        // Nothing can be written there.
        std::fs::create_dir(chilpa_core::capture_path()).unwrap();
        let id = world.collection(&[world.track("one", "Ana", 60.0), streamed(Kind::Album, "album:slow"), world.track("two", "Ana", 60.0)]);
        world.use_it(id, &[], "play");
        world.until(|api| !api.now_playing().playing && !api.now_playing().error.is_empty());
        let failure = world.api.now_playing().error.clone();
        std::fs::remove_dir(chilpa_core::capture_path()).unwrap();
        world.tell_in_silence("go");
        assert_eq!(world.names(), WHOLE);
        assert_eq!(world.api.now_playing().error, failure, "it does not start by itself on an output that failed");
        world.api.set_paused(false);
        world.api.set_paused(true);
        assert_eq!((world.api.now_playing().playing, world.api.now_playing().index), (true, 0));
    });
}

#[test]
fn choosing_another_track_of_it_is_still_the_same_queue() {
    isolated("choosing_another_track_of_it_is_still_the_same_queue", true, |mut world| {
        world.track("mine", "Ana", 60.0);
        started(&mut world, 60.0);
        world.api.enqueue_here(&[world.path("mine")]);
        let mine = world.api.listen_rows(0, "", false).1[1].clone();
        assert!(world.api.listen_play(world.api.listen_selected(), &mine));
        world.until(|api| api.now_playing().playing && api.now_playing().index == 1);
        world.api.set_paused(true);
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["one", "mine", SLOW[0], SLOW[1], "two"]);
        assert_eq!(world.api.now_playing().index, 1);
    });
}

#[test]
fn a_queue_left_and_come_back_to_takes_the_rest() {
    isolated("a_queue_left_and_come_back_to_takes_the_rest", true, |mut world| {
        world.track("other", "Ana", 60.0);
        started(&mut world, 60.0);
        let other = left_and_come_back_to(&mut world, "one");
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), WHOLE);
        assert_eq!(world.api.listen_paths(other), [world.path("other")]);
    });
}

/// Another queue plays, and then again the one that did, at this track.
fn left_and_come_back_to(world: &mut World, track: &str) -> u64 {
    let own = world.api.listen_selected();
    let other = world.api.listen_create("Other", &[world.path("other")]);
    for (queue, name) in [(other, "other"), (own, track)] {
        assert!(world.api.listen_play(queue, ""));
        let path = world.path(name);
        world.until(|api| api.now_playing().playing && api.now_playing().path == path);
        world.api.set_paused(true);
    }
    // What is missing in it is asked for again at the next tick.
    world.turn();
    other
}

/// The first queue of a session that restored none, which something queued
/// began: it is told from others like any.
#[test]
fn the_first_queue_there_was_takes_the_rest_when_it_comes_back() {
    isolated("the_first_queue_there_was_takes_the_rest_when_it_comes_back", true, |mut world| {
        for name in ["mine", "other"] { world.track(name, "Ana", 60.0); }
        let id = world.collection(&[streamed(Kind::Album, "album:late"), streamed(Kind::Album, "album:slow"), world.track("two", "Ana", 60.0)]);
        world.use_it(id, &[], "play");
        world.api.enqueue_here(&[world.path("mine")]);
        world.api.set_paused(true);
        world.tell("late");
        world.answered(1);
        assert_eq!(world.names(), ["mine", "track:late1", "track:late2"]);
        left_and_come_back_to(&mut world, "mine");
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["mine", "track:late1", "track:late2", SLOW[0], SLOW[1], "two"]);
    });
}

#[test]
fn a_timer_the_listener_set_outlives_the_wait_for_the_rest() {
    isolated("a_timer_the_listener_set_outlives_the_wait_for_the_rest", true, |mut world| {
        world.api.set_sleep_timer(Some(Duration::from_secs(3600)));
        started(&mut world, 0.1);
        world.until(|api| ran_out(api.now_playing()));
        assert!(world.api.sleep_timer_remaining().is_some());
        world.tell("go");
        world.settle();
        assert!(world.api.now_playing().playing && world.api.sleep_timer_remaining().is_some());
        world.until(|api| ran_out(api.now_playing()));
        assert!(world.api.sleep_timer_remaining().is_none(), "the end of all of it ends the timer, as ever");
    });
}

#[test]
fn a_timer_whose_moment_comes_during_the_wait_is_a_stop() {
    isolated("a_timer_whose_moment_comes_during_the_wait_is_a_stop", true, |mut world| {
        started(&mut world, 0.1);
        world.until(|api| ran_out(api.now_playing()));
        world.api.set_sleep_timer(Some(Duration::from_millis(100)));
        world.wait(0.3);
        world.tell_in_silence("go");
        assert_eq!(world.names(), WHOLE);
    });
}

#[test]
fn a_timer_ends_with_the_queue_when_nothing_more_comes() {
    isolated("a_timer_ends_with_the_queue_when_nothing_more_comes", true, |mut world| {
        let id = world.collection(&[world.track("one", "Ana", 0.1), streamed(Kind::Album, "album:slow")]);
        world.api.set_sleep_timer(Some(Duration::from_secs(3600)));
        world.use_it(id, &[], "play");
        world.until(|api| ran_out(api.now_playing()));
        assert!(world.api.sleep_timer_remaining().is_some());
        assert!(manage(&mut world, "uninstall", |world| world.answers > 0));
        assert!(!world.api.queue_busy() && !world.api.now_playing().playing);
        assert!(world.api.sleep_timer_remaining().is_none());
    });
}

#[test]
fn a_timer_the_listener_set_outlives_what_was_queued_and_failed() {
    isolated("a_timer_the_listener_set_outlives_what_was_queued_and_failed", true, |mut world| {
        let id = world.collection(&[streamed(Kind::Album, "album:down")]);
        let fails = |world: &mut World| {
            world.api.set_sleep_timer(Some(Duration::from_secs(3600)));
            world.use_it(id, &[], "queue");
            assert!(world.api.queue_busy());
            world.settle();
            assert_eq!(world.api.now_playing().error, "Nothing in this collection can be played now.");
            world.api.sleep_timer_remaining().is_some()
        };
        assert!(fails(&mut world), "nothing was played yet");
        world.track("one", "Ana", 0.1);
        world.api.play_list(&[world.path("one")], false);
        world.until(|api| ran_out(api.now_playing()));
        assert!(world.api.sleep_timer_remaining().is_none(), "the end of a queue ends its timer");
        assert!(fails(&mut world), "it was set after the queue ended");
    });
}

#[test]
fn what_is_queued_after_a_stop_goes_in_without_a_sound() {
    isolated("what_is_queued_after_a_stop_goes_in_without_a_sound", true, |mut world| {
        world.track("mine", "Ana", 60.0);
        playing(&mut world, "other");
        world.api.enqueue_here(&[world.path("mine")]);
        let id = world.collection(&[streamed(Kind::Album, "album:slow")]);
        for action in ["queue", "next", "later"] { world.use_it(id, &[], action); }
        world.api.stop();
        world.tell_in_silence("go");
        let order: Vec<_> = world.api.listen_paths(world.api.listen_selected()).iter()
            .map(|path| world.names()[world.api.queue_paths().iter().position(|other| other == path).unwrap()].clone()).collect();
        assert_eq!(order, ["other", SLOW[0], SLOW[1], SLOW[0], SLOW[1], "mine", SLOW[0], SLOW[1]], "next, later and at the end");
        assert_eq!(world.api.queue_groups().iter().map(|group| (group.label.as_str(), group.tracks.len())).collect::<Vec<_>>(), [("Road trip", 2)]);
        assert_eq!(world.plays(id), 3);
    });
}

#[test]
fn a_queue_emptied_or_closed_meanwhile_is_filled_without_a_sound() {
    isolated("a_queue_emptied_or_closed_meanwhile_is_filled_without_a_sound", true, |mut world| {
        let after = [SLOW[0], SLOW[1], "two"];
        playing(&mut world, "other");
        awaiting(&mut world, "queue");
        world.api.clear_queue();
        world.tell_in_silence("go");
        assert_eq!(world.names(), after);
        world.api.set_paused(false);
        world.until(|api| api.now_playing().playing && api.now_playing().index == 2);
        world.api.set_paused(true);

        // Closed, no queue is in front: the one in view takes them. The last
        // of them is a file, which would be heard if anything started.
        let id = world.collection(&[streamed(Kind::Album, "album:late"), world.track("three", "Ana", 60.0)]);
        world.use_it(id, &[], "next");
        world.api.listen_close(world.api.listen_selected());
        world.tell_in_silence("late");
        assert_eq!(names_of(&world.api.listen_paths(world.api.listen_selected())), ["track:late1", "track:late2", "three"]);
        assert!(world.names().is_empty() && ran_out(world.api.now_playing()), "none came in front");
    });
}

#[test]
fn what_is_queued_goes_in_the_queue_that_took_the_place_of_the_one_there_was() {
    isolated("what_is_queued_goes_in_the_queue_that_took_the_place_of_the_one_there_was", true, |mut world| {
        playing(&mut world, "other");
        let id = awaiting(&mut world, "queue");
        playing(&mut world, "newer");
        world.tell("go");
        world.settle();
        assert_eq!((world.names(), world.plays(id)), (vec!["newer".into(), SLOW[0].into(), SLOW[1].into(), "two".into()], 1));
        assert_eq!(world.api.now_playing().index, 0);
    });
}

#[test]
fn what_is_queued_with_nothing_playing_starts_when_it_arrives() {
    isolated("what_is_queued_with_nothing_playing_starts_when_it_arrives", true, |mut world| {
        awaiting(&mut world, "queue");
        world.tell("go");
        world.settle();
        world.until(|api| api.now_playing().playing && api.now_playing().index == 2);
        assert_eq!(world.names(), [SLOW[0], SLOW[1], "two"]);
    });
}

#[test]
fn shuffled_by_the_listener_it_starts_once_all_of_it_is_here() {
    isolated("shuffled_by_the_listener_it_starts_once_all_of_it_is_here", true, |mut world| {
        world.api.set_shuffle(true);
        let id = world.collection(&[world.track("one", "Ana", 60.0), streamed(Kind::Album, "album:slow"), world.track("two", "Ana", 60.0)]);
        world.use_it(id, &[], "play");
        world.wait(0.3);
        assert!(world.names().is_empty() && world.api.queue_busy() && !world.api.now_playing().playing);
        world.tell("go");
        world.settle();
        world.api.set_paused(true);
        assert_eq!(world.names(), WHOLE);
        let mut walk = world.api.listen_paths(world.api.listen_selected());
        walk.sort();
        assert_eq!(walk.len(), 4, "one order over all of it");
        assert!(world.api.shuffle() && world.api.now_playing().playing, "and the shuffle stays on");
        assert_eq!(world.plays(id), 1);
    });
}

#[test]
fn the_first_one_answered_starts_without_waiting_for_the_others() {
    isolated("the_first_one_answered_starts_without_waiting_for_the_others", true, |mut world| {
        let id = world.collection(&["album:late", "album:slow", "album:down"].map(|record| streamed(Kind::Album, record)));
        world.use_it(id, &[], "play");
        world.tell("late");
        world.answered(1);
        assert_eq!(world.names(), ["track:late1", "track:late2"]);
        assert!(world.api.queue_busy());
    });
}

#[test]
fn a_source_removed_meanwhile_costs_only_what_was_its_own() {
    isolated("a_source_removed_meanwhile_costs_only_what_was_its_own", true, |mut world| {
        world.with_the_other();
        let other = |record| streamed_by(support::OTHER, Kind::Album, record);
        let id = world.collection(&[world.track("one", "Ana", 60.0), other("album:late"), streamed(Kind::Album, "album:slow"), other("album:slow")]);
        world.use_it(id, &[], "play");
        world.api.set_paused(true);
        assert!(manage(&mut world, "uninstall", |world| world.answers > 0));
        assert!(world.api.queue_busy(), "the other one still answers");
        for word in ["late", "go"] { world.tell_to(support::OTHER, word); }
        world.settle();
        assert_eq!(world.names(), ["one", "track:late1", "track:late2", SLOW[0], SLOW[1]]);
        assert_eq!(world.api.now_playing().error, "1 of 4 items could not be opened: album:slow");
    });
}

#[test]
fn the_rest_goes_in_after_a_source_took_its_tracks_away() {
    isolated("the_rest_goes_in_after_a_source_took_its_tracks_away", true, |mut world| {
        world.with_the_other();
        let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", support::SOURCE), "track:7").to_entry();
        let id = world.collection(&[world.track("one", "Ana", 60.0), streamed_by(support::OTHER, Kind::Album, "album:slow")]);
        world.use_it(id, &[], "play");
        world.api.set_paused(true);
        world.api.enqueue_here(&[entry]);
        assert_eq!(world.names(), ["one", "track:7"]);
        assert!(manage(&mut world, "uninstall", |world| world.names() == ["one"]));
        world.tell_to(support::OTHER, "go");
        world.settle();
        assert_eq!(world.names(), ["one", SLOW[0], SLOW[1]]);
        assert!(world.api.now_playing().paused);
    });
}

#[test]
fn the_rest_starts_at_its_first_when_the_queue_was_emptied() {
    isolated("the_rest_starts_at_its_first_when_the_queue_was_emptied", true, |mut world| {
        world.with_the_other();
        let id = world.collection(&[streamed(Kind::Track, "track:7"), world.track("one", "Ana", 60.0), streamed_by(support::OTHER, Kind::Album, "album:slow")]);
        world.use_it(id, &[], "play");
        world.until(|api| ran_out(api.now_playing()));
        assert!(manage(&mut world, "uninstall", |world| world.names().is_empty()));
        assert!(world.api.queue_busy());
        world.tell_to(support::OTHER, "go");
        world.until(|api| api.now_playing().playing && api.now_playing().index == 0);
        assert_eq!(world.names(), ["one", SLOW[0], SLOW[1]]);
    });
}

/// What is left of a queue that ended waits at the track that was heard
/// last: the rest is for when Play is pressed, as that one is not repeated.
#[test]
fn what_is_left_of_a_queue_that_ended_is_not_played_again() {
    isolated("what_is_left_of_a_queue_that_ended_is_not_played_again", true, |mut world| {
        world.with_the_other();
        let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", support::SOURCE), "track:7").to_entry();
        let id = world.collection(&[world.track("one", "Ana", 60.0), streamed_by(support::OTHER, Kind::Album, "album:slow")]);
        world.use_it(id, &[], "play");
        world.api.set_paused(true);
        world.api.enqueue_here(&[entry]);
        world.api.set_paused(false);
        world.until(|api| ran_out(api.now_playing()));
        assert!(manage(&mut world, "uninstall", |world| world.names() == ["one"]));
        world.tell_to(support::OTHER, "go");
        world.settle();
        world.wait(0.5);
        assert_eq!(world.names(), ["one", SLOW[0], SLOW[1]]);
        let now = world.api.now_playing();
        assert!(now.playing && now.paused && now.index == 0, "{now:?}");
    });
}

#[test]
fn shuffled_after_the_first_ended_it_goes_on_when_the_rest_arrives() {
    isolated("shuffled_after_the_first_ended_it_goes_on_when_the_rest_arrives", true, |mut world| {
        let record = world.record_of("Pair", &["a", "b"], 60.0);
        let pair = world.api.reader().unwrap().mixtape_items_of("album", &[record]).unwrap().remove(0);
        let id = world.collection(&[pair, streamed(Kind::Album, "album:slow"), world.track("two", "Ana", 60.0)]);
        world.use_it(id, &[], "play");
        world.until(|api| ran_out(api.now_playing()));
        world.api.set_shuffle(true);
        // It waits at the one that was not heard last.
        let waits = |api: &chilpa_api::Chilpa, paused: bool| api.now_playing().playing && api.now_playing().paused == paused && api.now_playing().index == 0;
        assert!(waits(&world.api, true) && world.api.queue_busy());
        world.tell("go");
        world.until(|api| waits(api, false));
        assert_eq!(world.names(), ["a", "b", SLOW[0], SLOW[1], "two"]);
        world.until(|api| api.now_playing().playing && api.now_playing().index == 4);
    });
}

/// `first` cannot play after all, which nobody asked for, and the rest comes.
fn the_rest_goes_on_after(mut world: World, first: impl FnOnce(&World) -> NewItem) {
    let first = first(&world);
    let id = world.collection(&[first, streamed(Kind::Album, "album:slow"), world.track("two", "Ana", 60.0)]);
    world.api.set_sleep_timer(Some(Duration::from_secs(3600)));
    world.use_it(id, &[], "play");
    world.until(|api| ran_out(api.now_playing()));
    assert!(world.api.queue_busy());
    world.tell("go");
    world.settle();
    world.until(|api| api.now_playing().playing && api.now_playing().index == 3);
    assert_eq!(world.names()[1..], [SLOW[0], SLOW[1], "two"]);
    assert!(world.api.sleep_timer_remaining().is_some());
}

#[test]
fn a_first_file_that_is_gone_is_not_a_stop() {
    isolated("a_first_file_that_is_gone_is_not_a_stop", true, |world| the_rest_goes_on_after(world, |world| {
        let one = world.track("one", "Ana", 1.0);
        std::fs::remove_file(world.path("one")).unwrap();
        one
    }));
}

#[test]
fn a_first_track_that_its_source_does_not_give_is_not_a_stop() {
    isolated("a_first_track_that_its_source_does_not_give_is_not_a_stop", true, |world| the_rest_goes_on_after(world, |_| streamed(Kind::Track, "track:7")));
}

#[test]
fn a_stereo_question_declined_does_not_cancel_a_press() {
    isolated("a_stereo_question_declined_does_not_cancel_a_press", true, |mut world| {
        world.track_of("three", "Ana", 60.0, 3);
        world.api.play_list(&[world.path("three")], false);
        world.until(|api| api.channel_offer_doc() != "{}");
        awaiting(&mut world, "play");
        let asked: Value = serde_json::from_str(&world.api.channel_offer_doc()).unwrap();
        assert!(world.api.answer_channel_offer(asked["token"].as_str().unwrap(), false, false));
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), [SLOW[0], SLOW[1], "two"]);
    });
}

#[test]
fn a_source_that_took_its_tracks_away_does_not_cancel_a_press() {
    isolated("a_source_that_took_its_tracks_away_does_not_cancel_a_press", true, |mut world| {
        world.with_the_other();
        let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", support::SOURCE), "track:7").to_entry();
        playing(&mut world, "other");
        world.api.enqueue_here(&[entry]);
        let id = world.collection(&[streamed_by(support::OTHER, Kind::Album, "album:slow")]);
        world.use_it(id, &[], "play");
        assert!(manage(&mut world, "uninstall", |world| world.names() == ["other"]));
        world.tell_to(support::OTHER, "go");
        world.settle();
        assert_eq!(world.names(), SLOW);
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
        let found: Vec<Found> = world.api.reader().unwrap().mixtape_steps(id, &[]).unwrap().into_iter().map(|step| step.found).collect();
        let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", support::SOURCE), "track:7").to_entry();
        assert_eq!(found, [Found::Tracks(vec![world.path("one")]), Found::Missing(chilpa_mixtapes::Why::Gone), Found::Tracks(vec![entry])]);
    });
}

#[test]
fn nothing_happens_while_it_is_off() {
    isolated("nothing_happens_while_it_is_off", false, |mut world| {
        let id = world.collection(&[world.track("one", "Ana", 60.0)]);
        assert!(world.api.reader().unwrap().mixtape_steps(id, &[]).unwrap().is_empty(), "nothing is read");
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
        let kept: Vec<_> = rows.iter().map(|row| kept(&mut world, row)).collect();
        let [record, list, artist, track] = kept.try_into().unwrap();
        let (record, list, track) = (record.unwrap(), list.unwrap(), track.unwrap());
        assert_eq!(artist, Err(words::not_understood()), "an artist is not something to play");
        let expected = |kind, reference: &str| streamed(kind, reference).target;
        assert_eq!([&record.target, &list.target, &track.target],
            [&expected(Kind::Album, "album:one"), &expected(Kind::Playlist, "playlist:one"), &expected(Kind::Track, "track:one")]);
        assert_eq!((record.title.as_str(), record.artist.as_str(), record.year, record.tracks, record.source_name.as_str()), ("Found", "Someone", Some(1999), Some(8), "Slow"));
        let id = card(&world, "album:one");
        assert_eq!(world.api.reader().unwrap().mixtape_items_of("album", &[id]), Ok(vec![record]), "its page and its card add the same");
        assert_eq!(world.api.reader().unwrap().mixtape_items_of("smart", &[id]), Err(no_address()), "a list of the week can have the same id");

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
        assert_eq!(kept(&mut world, &list).unwrap().title, "Listed");
        let id = card(&world, "playlist:one");
        let kept = world.api.reader().unwrap().mixtape_items_of("album", &[id]).unwrap();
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
        assert_eq!(world.api.reader().unwrap().mixtape_items_of("album", &[70]), Err(no_address()), "the source has not shown it");
        let track = world.search().remove(3);
        kept(&mut world, &track).unwrap();
        let kept = world.api.reader().unwrap().mixtape_items_of("album", &[70]).unwrap();
        assert_eq!(kept[0].target, streamed(Kind::Album, "album:one").target);
        let refused = world.tell_it(json!({ "do": "create", "name": "Mine", "kind": "album", "ids": [71] }));
        assert_eq!((&refused["id"], &refused["error"]), (&json!(0), &json!(no_address())));
        assert!(store::list(&lib).unwrap().is_empty());
    });
}

/// Rows of a search as the picker is told of them.
fn found(world: &mut World, rows: &[FoundRow]) -> (String, String) {
    let given = world.api.mixtape_offer_found(rows);
    let held = world.api.mixtape_offer_held();
    world.api.reader().unwrap().mixtape_offer_given(&given, held)
}

/// How one of those rows would be kept, or why it would not be.
fn kept(world: &mut World, row: &FoundRow) -> Result<NewItem, String> {
    let (items, shown) = found(world, std::slice::from_ref(row));
    let item = serde_json::from_str::<Vec<NewItem>>(&items).unwrap().pop();
    item.ok_or_else(|| serde_json::from_str::<Value>(&shown).unwrap()["error"].as_str().unwrap().into())
}

/// What each row of a search offers, by what it does.
fn offered(world: &mut World) -> Vec<Vec<String>> {
    let artist = chilpa_api::Artist { name: "Ana".into(), album_count: 1, track_count: 1, artwork_path: String::new(), sort_key: String::new() };
    let mut rows = world.search();
    rows.extend([FoundRow::Artist(artist.clone()), FoundRow::Top(artist), FoundRow::Header("Songs".into())]);
    let record = world.record("Own", &["own"]);
    rows.push(FoundRow::Album(world.api.albums_by_ids(&[record]).remove(0)));
    rows.iter().map(|row| world.api.found_menu(row).iter().filter_map(|entry| entry["act"].as_str().map(String::from)).collect()).collect()
}

#[test]
fn a_search_offers_a_collection_after_a_playlist() {
    isolated("a_search_offers_a_collection_after_a_playlist", true, |mut world| {
        let after = |menu: &Vec<String>| menu.iter().position(|act| act == "pick").and_then(|at| menu.get(at + 1)).is_some_and(|act| act == "collect");
        let menus = offered(&mut world);
        assert_eq!(menus.iter().map(after).collect::<Vec<_>>(), [true, true, false, true, false, false, false, true], "{menus:?}");
        assert!(menus.iter().all(|menu| menu.iter().filter(|act| *act == "collect").count() <= 1));
    });
}

#[test]
fn a_search_offers_no_collection_while_it_is_off() {
    isolated("a_search_offers_no_collection_while_it_is_off", false, |mut world| {
        let menus = offered(&mut world);
        assert!(menus[0].iter().any(|act| act == "pick") && !menus.iter().flatten().any(|act| act == "collect"), "{menus:?}");
        let rows = world.search();
        let (items, _) = found(&mut world, &rows);
        assert_eq!(items, "[]");
    });
}

#[test]
fn what_a_search_found_goes_in_as_it_is_kept() {
    isolated("what_a_search_found_goes_in_as_it_is_kept", true, |mut world| {
        let id = world.collection(&[]);
        let rows = world.search();
        let (items, shown) = found(&mut world, &rows);
        let shown: Value = serde_json::from_str(&shown).unwrap();
        assert_eq!((&shown["count"], &shown["left_out"], &shown["error"]), (&json!(3), &json!(1), &json!("")), "all but the artist");
        assert_eq!((&shown["collections"][0]["id"], &shown["collections"][0]["holds"]), (&json!(id), &json!(false)));
        // As the window writes it: the items go in the middle, unread.
        let command = format!(r#"{{"do":"add","id":{id},"repeats":false,"items":{items}}}"#);
        let answer: Value = serde_json::from_str(&world.api.write_mixtape(&command)).unwrap();
        assert_eq!((&answer["added"], &answer["error"]), (&json!(3), &json!("")));
        let kept: Vec<String> = store::items(&world.library(), id).unwrap().into_iter().map(|item| item.item.target.reference).collect();
        assert_eq!(kept, ["album:one", "playlist:one", "track:one"], "no id of this run");
        let card = card(&world, "album:one");
        let (_, shown) = world.api.reader().unwrap().mixtape_offer("album", &[card]);
        let shown: Value = serde_json::from_str(&shown).unwrap();
        assert_eq!((&shown["title"], &shown["collections"][0]["holds"]), (&json!("Found"), &json!(true)), "the same record from its menu");
        let (items, shown) = world.api.reader().unwrap().mixtape_offer("album", &[-99_999]);
        assert_eq!((items.as_str(), serde_json::from_str::<Value>(&shown).unwrap()["error"].as_str()), ("[]", Some(no_address().as_str())));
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
        assert_eq!(kept(&mut world, &FoundRow::Track(row)).unwrap().title, "one");
        let record = world.record("Two", &["two"]);
        let album = world.api.albums_by_ids(&[record]).remove(0);
        let given = json!(kept(&mut world, &FoundRow::Album(album)).unwrap());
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
        let seen = kept(&mut world, &found).unwrap();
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
        let mut kept = kept(&mut world, &found).unwrap();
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
        let (list, track) = (kept(&mut world, &rows[1]).unwrap(), kept(&mut world, &rows[3]).unwrap());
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

/// `chilpa_mixtapes::document::covers` has the rules. Here it meets the
/// library, the memory of the sources and the choices of the listener.
#[test]
fn the_covers_of_today_are_the_ones_its_rows_show() {
    isolated("the_covers_of_today_are_the_ones_its_rows_show", true, |mut world| {
        let rows = world.search();
        let mut found: Vec<NewItem> = [0, 1, 3].map(|at| kept(&mut world, &rows[at]).unwrap()).into();
        assert!(found.iter().all(|item| item.cover.is_empty()), "its image has not come");
        let old = world.image("old.png", 1).display().to_string();
        found[1].cover = old.clone();
        let own = world.record("One", &["one"]);
        world.library().connection().execute("UPDATE albums SET artwork_path = ?1", [&old]).unwrap();
        let mut items = vec![chilpa_mixtapes::refs::of_album(&world.library(), own).unwrap().unwrap(), streamed(Kind::Album, "album:never")];
        items.append(&mut found);
        let id = world.collection(&items);
        assert_eq!(world.api.mixtape_covers(id, 20), std::slice::from_ref(&old));

        let picked = [2, 3, 4].map(|side| world.image(&format!("{side}.png"), side));
        let list = card(&world, "playlist:one");
        let record = card(&world, "album:one");
        assert!(world.api.choose_album_art(own, Some(&picked[0])) && world.api.choose_album_art(record, Some(&picked[1])) && world.api.choose_album_art(list, Some(&picked[2])));
        let before = world.asked();
        let shown: Vec<String> = world.page(id)["items"].as_array().unwrap().iter().map(|item| item["cover"].as_str().unwrap().to_string()).collect();
        assert_eq!((shown[1].as_str(), &shown[4]), ("", &shown[2]), "the track shows its record's");
        let covers = [shown[0].clone(), shown[2].clone(), shown[3].clone()];
        assert_eq!(world.api.mixtape_covers(id, 20), covers);
        assert!(covers.iter().all(|cover| *cover != old && std::path::Path::new(cover).is_file()));
        assert_eq!(world.api.mixtape_covers(id, 2), covers[..2]);
        assert!(world.api.mixtape_covers(id, 0).is_empty() && world.api.mixtape_covers(id + 1, 20).is_empty());
        for _ in 0..50 { world.turn(); std::thread::sleep(Duration::from_millis(10)); }
        assert_eq!(world.asked(), before, "no source is asked");
        assert_eq!(world.tell_it(json!({ "do": "delete", "id": id }))["error"], "");
        assert!(world.api.mixtape_covers(id, 20).is_empty());
        assert_eq!(world.api.now_playing().error, "");
    });
}

#[test]
fn off_answers_nothing() {
    isolated("off_answers_nothing", false, |mut world| {
        let record = world.record("One", &["one"]);
        let lib = world.library();
        let picture = world.image("one.png", 1);
        lib.set_album_artwork(record, picture.to_str()).unwrap();
        let own = chilpa_mixtapes::refs::of_album(&lib, record).unwrap().unwrap();
        let id = world.collection(std::slice::from_ref(&own));
        let item = store::items(&lib, id).unwrap()[0].id;
        assert_eq!(serde_json::from_str::<Value>(&world.api.mixtapes_json()).unwrap(), json!({ "collections": [], "error": "" }));
        assert_eq!(world.page(id), json!({ "id": 0, "items": [], "error": "" }));
        assert_eq!(world.api.reader().unwrap().mixtape_items_of("album", &[record]), Ok(Vec::new()));
        assert!(world.api.mixtape_covers(id, 20).is_empty());
        let album = world.api.albums_by_ids(&[record]).remove(0);
        assert_eq!(kept(&mut world, &FoundRow::Album(album)), Err(words::not_understood()));
        assert_eq!(serde_json::from_str::<Value>(&world.api.mixtape_open(item)).unwrap(), json!({ "screen": "", "id": 0, "key": "", "error": "" }));
        for command in [json!({ "do": "create", "name": "New" }), json!({ "do": "delete", "id": id }), json!({ "do": "add", "id": id, "items": [own], "repeats": true })] {
            assert_eq!(world.tell_it(command), json!({ "id": 0, "added": 0, "already": 0, "left_out": 0, "removed": [], "error": "" }));
        }
        assert_eq!((store::list(&lib).unwrap().len(), store::items(&lib, id).unwrap().len()), (1, 1));
    });
}

/// Opens a mix of a collection that has something to wait for.
fn mix(world: &mut World, id: i64) -> u64 {
    let (steps, post) = (world.api.reader().unwrap().mixtape_steps(id, &[]).unwrap(), world.post());
    let ticket = world.api.mixtape_mix(id, steps, post);
    assert!(world.api.queue_busy() && world.api.mix_answer().is_empty());
    ticket
}

/// Opens one, and tells what the window reads when it is counted.
fn counted(world: &mut World, id: i64) -> (u64, Value) {
    let (steps, post) = (world.api.reader().unwrap().mixtape_steps(id, &[]).unwrap(), world.post());
    let ticket = world.api.mixtape_mix(id, steps, post);
    let before = world.answers;
    let limit = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        world.turn();
        let answer = if world.answers > before { world.api.mix_answer() } else { String::new() };
        if !answer.is_empty() {
            assert_eq!(world.api.mix_answer(), "", "once");
            return (ticket, serde_json::from_str(&answer).unwrap());
        }
        assert!(std::time::Instant::now() < limit, "it was not counted");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// So many short files, each in the library under its name.
fn files(world: &World, prefix: &str, count: usize) -> Vec<NewItem> { (0..count).map(|at| world.track(&format!("{prefix}{at}"), "Ana", 0.1)).collect() }

#[test]
fn the_size_asked_is_the_size_queued() {
    isolated("the_size_asked_is_the_size_queued", true, |mut world| {
        let mut items = files(&world, "n", 57);
        items.push(streamed(Kind::Album, "album:slow"));
        items.push(streamed(Kind::Album, "album:down"));
        // Again, and by two files of the same song.
        items.push(streamed(Kind::Track, SLOW[0]));
        for title in ["Same", "Same (2011 Remaster)"] {
            items.push(world.track(title, "Ana", 0.1));
        }
        let id = world.collection(&items);
        world.tell("go");
        playing(&mut world, "other");
        world.api.set_shuffle(true);
        let (ticket, answer) = counted(&mut world, id);
        assert_eq!(answer, json!({ "ticket": ticket, "distinct": 60, "sizes": [50, 60], "missed": 1, "error": "" }));
        assert!(!world.api.queue_busy());
        assert_eq!((world.names(), world.plays(id)), (vec!["other".into()], 0), "counting is not playing");
        assert!(world.api.now_playing().error.is_empty(), "the window says what is missing");
        assert_eq!(world.api.play_mixtape_mix(ticket, 50), 50);
        world.api.set_paused(true);
        assert_eq!(world.names().len(), 50);
        assert_eq!(world.names().iter().collect::<std::collections::HashSet<_>>().len(), 50);
        assert!(!world.api.shuffle() && world.api.now_playing().playing && world.plays(id) == 1);
        assert_eq!(world.api.playing_origin().map(|origin| origin.id), Some(id));
        let queued = world.names();
        assert_eq!(world.api.play_mixtape_mix(ticket, 50), 0, "it is over");
        assert_eq!((world.names(), world.plays(id)), (queued, 1));
        let (ticket, _) = counted(&mut world, id);
        assert_eq!((world.api.play_mixtape_mix(ticket, 60), world.names().len(), world.plays(id)), (60, 60, 2));
    });
}

#[test]
fn a_closed_mix_does_not_replace_the_queue() {
    isolated("a_closed_mix_does_not_replace_the_queue", true, |mut world| {
        let id = world.collection(&files(&world, "n", 3));
        playing(&mut world, "other");
        let (ticket, answer) = counted(&mut world, id);
        assert_eq!(answer["sizes"], json!([3]));
        world.api.close_mix(ticket);
        assert_eq!(world.api.play_mixtape_mix(ticket, 3), 0);
        // A newer one ends the older.
        let (older, _) = counted(&mut world, id);
        let (newer, _) = counted(&mut world, id);
        assert_eq!(world.api.play_mixtape_mix(older, 3), 0);
        world.api.close_mix(older);
        assert_eq!((world.names(), world.plays(id)), (vec!["other".into()], 0));
        assert_eq!(world.api.play_mixtape_mix(newer, 3), 3);
        assert_eq!((world.names().len(), world.plays(id)), (3, 1));
    });
}

#[test]
fn a_mix_closed_while_it_is_counted_ends_with_its_wait() {
    isolated("a_mix_closed_while_it_is_counted_ends_with_its_wait", true, |mut world| {
        let id = world.collection(&[streamed(Kind::Album, "album:slow"), world.track("one", "Ana", 0.1)]);
        playing(&mut world, "other");
        let ticket = mix(&mut world, id);
        world.wait(0.3);
        assert!(world.api.queue_busy() && world.api.mix_answer().is_empty());
        world.api.close_mix(ticket);
        assert!(!world.api.queue_busy(), "the busy cursor goes with it");
        world.tell("go");
        world.answered(1);
        assert_eq!((world.api.mix_answer(), world.api.play_mixtape_mix(ticket, 3)), (String::new(), 0));
        assert_eq!((world.names(), world.plays(id)), (vec!["other".into()], 0));
        // What answers late is not the answer of the one there is now.
        let late = world.collection(&[streamed(Kind::Album, "album:late")]);
        let older = mix(&mut world, late);
        let (newer, answer) = counted(&mut world, id);
        assert_eq!((&answer["distinct"], &answer["ticket"]), (&json!(3), &json!(newer)));
        world.tell("late");
        world.wait(0.3);
        world.api.close_mix(older);
        assert_eq!(world.api.play_mixtape_mix(newer, 3), 3);
    });
}

/// The answer is given once, to whoever asks first. What an older mix was
/// waiting for comes after a newer one is open, and before the window hears
/// of the newer: who is told of the older must not ask.
#[test]
fn an_older_mix_is_heard_of_after_a_newer_one_was_counted() {
    isolated("an_older_mix_is_heard_of_after_a_newer_one_was_counted", true, |mut world| {
        type Job = Box<dyn FnOnce(&mut chilpa_api::Chilpa) + Send>;
        let late = world.collection(&[streamed(Kind::Album, "album:late")]);
        let id = world.collection(&files(&world, "n", 3));
        let (jobs, came) = std::sync::mpsc::channel::<Job>();
        let open = |world: &mut World, id: i64| {
            let (steps, jobs) = (world.api.reader().unwrap().mixtape_steps(id, &[]).unwrap(), jobs.clone());
            world.api.mixtape_mix(id, steps, std::sync::Arc::new(move |job| jobs.send(job).unwrap()))
        };
        let older = open(&mut world, late);
        world.wait(0.3);
        world.api.close_mix(older);
        let limit = std::time::Instant::now() + Duration::from_secs(20);
        let of_the_older = loop {
            world.api.poll();
            if let Ok(job) = came.try_recv() { break job; }
            assert!(std::time::Instant::now() < limit, "nothing came of the older one");
            std::thread::sleep(Duration::from_millis(10));
        };
        let newer = open(&mut world, id);
        of_the_older(&mut world.api);
        let answer: Value = serde_json::from_str(&world.api.mix_answer()).unwrap();
        assert_eq!((&answer["ticket"], &answer["distinct"]), (&json!(newer), &json!(3)), "it is the newer one's");
        came.try_recv().unwrap()(&mut world.api);
        assert_eq!(world.api.mix_answer(), "", "and it was taken from who waits for it");
    });
}

#[test]
fn a_mix_is_newer_than_a_collection_that_waits() {
    isolated("a_mix_is_newer_than_a_collection_that_waits", true, |mut world| {
        let waits = awaiting(&mut world, "play");
        let id = world.collection(&files(&world, "n", 3));
        let (ticket, _) = counted(&mut world, id);
        assert_eq!(world.api.play_mixtape_mix(ticket, 3), 3);
        world.tell("go");
        world.settle();
        assert_eq!((world.names().len(), world.plays(waits), world.plays(id)), (3, 0, 1));
    });
}

#[test]
fn opening_a_mix_does_not_cancel_a_press() {
    isolated("opening_a_mix_does_not_cancel_a_press", true, |mut world| {
        let waits = awaiting(&mut world, "play");
        let id = world.collection(&files(&world, "n", 3));
        counted(&mut world, id);
        world.tell("go");
        world.settle();
        assert_eq!((world.names().len(), world.plays(waits)), (3, 1));
        assert_eq!(world.names()[2], "two");
    });
}

#[test]
fn a_hidden_song_is_not_counted() {
    isolated("a_hidden_song_is_not_counted", true, |mut world| {
        let id = world.collection(&[world.track("one", "Blocked", 0.1), world.track("two", "Ana", 0.1), world.track("three", "Ana", 0.1)]);
        assert_eq!(world.api.blacklist_toggle_artist("Blocked", "local"), Some(true));
        let file = world.library();
        world.until(|_| file.blacklist_hides_anything().unwrap());
        let (ticket, answer) = counted(&mut world, id);
        assert_eq!(answer, json!({ "ticket": ticket, "distinct": 2, "sizes": [2], "missed": 0, "error": "" }));
        // Gone since: it is left out, and with nothing left the queue stays.
        file.connection().execute("UPDATE tracks SET reachable = 0 WHERE external_id = ?1", [world.path("two")]).unwrap();
        assert_eq!((world.api.play_mixtape_mix(ticket, 2), world.names()), (1, vec!["three".into()]));
        let (ticket, _) = counted(&mut world, id);
        file.connection().execute("UPDATE tracks SET reachable = 0", []).unwrap();
        assert_eq!((world.api.play_mixtape_mix(ticket, 1), world.names(), world.plays(id)), (0, vec!["three".into()], 1));
        assert_eq!(world.api.now_playing().error, "Nothing in this collection can be played now.");
        let (ticket, answer) = counted(&mut world, id);
        assert_eq!(answer, json!({ "ticket": ticket, "distinct": 0, "sizes": [], "missed": 3, "error": "Nothing in this collection can be played now." }));
    });
}

#[test]
fn a_record_is_told_from_another_of_its_name() {
    isolated("a_record_is_told_from_another_of_its_name", true, |mut world| {
        // Each in its folder: the library joins a record that is in one.
        let records = ["Ana", "Bea"].map(|artist| {
            std::fs::create_dir(std::path::Path::new(&world.path(artist)).with_extension("")).unwrap();
            let names: Vec<_> = (0..20).map(|at| format!("{artist}/{at}")).collect();
            let record = world.record(artist, &names.iter().map(String::as_str).collect::<Vec<_>>());
            let lib = world.library();
            lib.connection().execute("UPDATE albums SET title = 'Greatest Hits', album_artist = ?1 WHERE id = ?2", (artist, record)).unwrap();
            chilpa_mixtapes::refs::of_album(&lib, record).unwrap().unwrap()
        });
        // Fifteen of each record at the most, which with fifteen others do
        // not make fifty, and with twenty do.
        let files = files(&world, "n", 20);
        let few = world.collection(&[&records[..], &files[..15]].concat());
        assert_eq!(counted(&mut world, few).1["sizes"], json!([55]));
        let id = world.collection(&[&records[..], &files[..]].concat());
        let (ticket, answer) = counted(&mut world, id);
        assert_eq!(answer["sizes"], json!([50, 60]));
        assert_eq!(world.api.play_mixtape_mix(ticket, 50), 50);
        let queued = world.api.queue_paths();
        for folder in ["/Ana/", "/Bea/"] {
            assert_eq!(queued.iter().filter(|path| path.contains(folder)).count(), 15, "{folder}");
        }
    });
}

/// Two works by one orchestra, whose movements have the same names; and two
/// settings of one text that last the same.
#[test]
fn what_the_library_knows_of_a_work_tells_its_songs() {
    isolated("what_the_library_knows_of_a_work_tells_its_songs", true, |mut world| {
        let names = ["a1", "a2", "b1", "b2", "ave", "maria", "waltz", "again"];
        let mut items: Vec<NewItem> = names.iter().map(|name| world.track(name, "Orchestra", 0.1)).collect();
        let longer = world.track("longer", "Orchestra", 2.0);
        let lib = world.library();
        let tell = |name: &str, title: &str, work: &str, composer: &str| {
            let path = world.path(name);
            lib.connection().execute("UPDATE tracks SET title = ?1, work = ?2 WHERE external_id = ?3", (title, work, &path)).unwrap();
            let id = lib.connection().query_row("SELECT id FROM tracks WHERE external_id = ?1", [&path], |row| row.get(0)).unwrap();
            lib.set_track_composers(id, &[composer.to_string()]).unwrap();
        };
        for (name, title, work, composer) in [
            ("a1", "Menuet", "Symphony in D", "Cleo"), ("a2", "Slow and sad", "Symphony in D", "Cleo"),
            ("b1", "Menuet", "Symphony in G", "Cleo"), ("b2", "Slow and sad", "Symphony in G", "Cleo"),
            ("ave", "Ave Maria", "", "Cleo"), ("maria", "Ave Maria", "", "Dan"),
            ("waltz", "The Long Waltz", "", "Cleo"), ("again", "The Long Waltz", "", "Cleo"),
            ("longer", "The Long Waltz", "", "Cleo"),
        ] { tell(name, title, work, composer); }
        let id = world.collection(&items);
        assert_eq!(counted(&mut world, id).1["distinct"], 7, "only the waltz is there twice");
        items.push(longer);
        let id = world.collection(&items);
        assert_eq!(counted(&mut world, id).1["distinct"], 9, "one that lasts longer says that there are several by that name");
    });
}

#[test]
fn what_its_source_does_not_have_is_not_counted_or_played() {
    isolated("what_its_source_does_not_have_is_not_counted_or_played", true, |mut world| {
        // What the source says of its tracks is known once it was asked.
        let record = world.collection(&[streamed(Kind::Album, "album:part")]);
        assert_eq!(counted(&mut world, record).1["distinct"], 1);
        let id = world.collection(&[world.track("one", "Ana", 0.1), streamed(Kind::Track, "track:part1"), streamed(Kind::Track, "track:part2")]);
        let (ticket, answer) = counted(&mut world, id);
        assert_eq!(answer, json!({ "ticket": ticket, "distinct": 2, "sizes": [2], "missed": 1, "error": "" }));
        world.use_it(id, &[], "play");
        world.api.set_paused(true);
        assert_eq!(world.names(), ["one", "track:part1"]);
    });
}

/// The image is one the library does not have.
#[test]
fn a_disc_image_counts_as_its_tracks() {
    isolated("a_disc_image_counts_as_its_tracks", true, |mut world| {
        let image = std::path::PathBuf::from(world.path("disc")).with_extension("iso");
        sacd::image(&image);
        let id = world.collection(&[world.track("one", "Ana", 0.1)]);
        let steps = vec![Step { title: "Disc".into(), found: Found::Tracks(vec![image.display().to_string(), world.path("one")]) }];
        let post = world.post();
        let ticket = world.api.mixtape_mix(id, steps, post);
        let answer: Value = serde_json::from_str(&world.api.mix_answer()).unwrap();
        assert_eq!((&answer["distinct"], &answer["sizes"]), (&json!(3), &json!([3])));
        assert_eq!((world.api.play_mixtape_mix(ticket, 3), world.api.queue_paths().len()), (3, 3));
    });
}

#[test]
fn counting_asks_a_source_for_nothing_it_was_not_asked_for() {
    isolated("counting_asks_a_source_for_nothing_it_was_not_asked_for", true, |mut world| {
        let id = world.collection(&[streamed(Kind::Track, "track:7"), streamed(Kind::Track, "track:8"), streamed(Kind::Album, "album:slow")]);
        world.tell("go");
        world.wait(0.3);
        let asked = world.asked();
        let (_, answer) = counted(&mut world, id);
        assert_eq!(answer["distinct"], 4, "nobody named the first two, and neither repeats the other");
        world.wait(0.5);
        assert_eq!(world.asked() - asked, 1, "only for the record");
    });
}

#[test]
fn off_there_is_no_mix() {
    isolated("off_there_is_no_mix", false, |mut world| {
        let id = world.collection(&[world.track("one", "Ana", 0.1)]);
        let steps = vec![Step { title: "one".into(), found: Found::Tracks(vec![world.path("one")]) }];
        let post = world.post();
        assert_eq!(world.api.mixtape_mix(id, steps, post), 0);
        world.wait(0.2);
        assert!(world.answers == 0 && !world.api.queue_busy());
        assert_eq!((world.api.mix_answer(), world.api.play_mixtape_mix(0, 50), world.api.play_mixtape_mix(1, 50)), (String::new(), 0, 0));
        world.api.close_mix(0);
        assert_eq!((world.names().len(), world.plays(id)), (0, 0));
    });
}
