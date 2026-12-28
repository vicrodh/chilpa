//! What a source is still asked for once the listener wants something else.

use super::support::{isolated, streamed, World};
use chilpa_mixtapes::{Kind, NewItem};

/// How many records of the source each of these has: more than are asked for
/// at a time.
const RECORDS: usize = 40;
/// What was asked for already when it is given up: the first alone, and then
/// a window of 16.
const UNDER_WAY: usize = 17;

fn records(name: &str) -> Vec<NewItem> { (0..RECORDS).map(|at| streamed(Kind::Album, &format!("album:{name}{at}"))).collect() }

/// `one`, which plays, and then all of those.
fn started(world: &mut World) {
    let mut items = vec![world.track("one", "Ana", 60.0)];
    items.extend(records("late"));
    let id = world.collection(&items);
    world.use_it(id, &[], "play");
    world.until(|api| api.now_playing().playing);
    world.api.set_paused(true);
    world.wait(0.3);
    assert!(world.api.queue_busy());
}

fn plays(world: &mut World, name: &str) {
    world.track(name, "Ana", 60.0);
    let path = world.path(name);
    world.api.play_tracks(&[path.clone()], "file:capture", false);
    world.until(|api| api.now_playing().playing && api.now_playing().path == path);
    world.api.set_paused(true);
}

/// The source answers, and is asked for no more than what was under way.
#[track_caller]
fn asks_no_more(world: &mut World) {
    world.turn();
    assert!(!world.api.queue_busy(), "the busy cursor goes with it");
    world.tell("late");
    world.wait(2.0);
    // The first line it was sent is not a question.
    let asked = world.asked() - 1;
    assert!(asked <= UNDER_WAY, "{asked} of {RECORDS} were asked for");
}

fn given_up(mut world: World, press: impl FnOnce(&mut World), queue: &[&str]) {
    let id = world.collection(&records("late"));
    world.use_it(id, &[], "play");
    world.wait(0.3);
    assert!(world.api.queue_busy());
    press(&mut world);
    asks_no_more(&mut world);
    assert_eq!((world.names(), world.plays(id)), (queue.iter().map(|name| name.to_string()).collect(), 0));
}

#[test]
fn a_play_that_was_stopped_asks_for_no_more() {
    isolated("given_up::a_play_that_was_stopped_asks_for_no_more", true, |world| given_up(world, |world| world.api.stop(), &[]));
}

#[test]
fn a_play_that_gave_way_to_another_asks_for_no_more() {
    isolated("given_up::a_play_that_gave_way_to_another_asks_for_no_more", true, |world| given_up(world, |world| plays(world, "other"), &["other"]));
}

#[test]
fn a_queue_whose_place_was_taken_asks_for_no_more() {
    isolated("given_up::a_queue_whose_place_was_taken_asks_for_no_more", true, |mut world| {
        started(&mut world);
        plays(&mut world, "other");
        asks_no_more(&mut world);
        assert_eq!(world.names(), ["other"]);
    });
}

/// It is still there, beside the one that plays, and gets the rest if the
/// listener goes back to it.
#[test]
fn a_queue_set_aside_asks_for_the_rest_when_it_comes_back() {
    isolated("given_up::a_queue_set_aside_asks_for_the_rest_when_it_comes_back", true, |mut world| {
        world.track("other", "Ana", 60.0);
        started(&mut world);
        let own = world.api.listen_selected();
        let other = world.api.listen_create("Other", &[world.path("other")]);
        assert!(world.api.listen_play(other, ""));
        asks_no_more(&mut world);
        assert_eq!(world.names(), ["other"]);
        assert!(world.api.listen_play(own, ""));
        world.until(|api| api.queue_paths().len() == 1 + 2 * RECORDS);
        world.settle();
        let names = world.names();
        assert_eq!((names[0].as_str(), names[1].as_str(), names[2 * RECORDS].as_str()), ("one", "track:late1", "track:late2"));
        assert_eq!((world.asked() - 1, world.api.listen_paths(other)), (RECORDS, vec![world.path("other")]));
    });
}

/// Stopped, its queue is still the one in front, and is filled in silence.
#[test]
fn a_queue_that_was_stopped_goes_on_asking() {
    isolated("given_up::a_queue_that_was_stopped_goes_on_asking", true, |mut world| {
        started(&mut world);
        world.api.stop();
        world.wait(0.3);
        assert!(world.api.queue_busy());
        world.tell_in_silence("late");
        assert_eq!((world.names().len(), world.asked() - 1), (1 + 2 * RECORDS, RECORDS));
    });
}

/// They are asked for again as if for the first time, and no more of them
/// than of any others.
#[test]
fn what_failed_before_is_not_all_asked_for_at_once() {
    isolated("given_up::what_failed_before_is_not_all_asked_for_at_once", true, |mut world| {
        let id = world.collection(&records("none"));
        world.use_it(id, &[], "play");
        world.settle();
        assert_eq!((world.asked() - 1, world.names().len()), (RECORDS, 0));
        world.use_it(id, &[], "play");
        world.api.stop();
        world.wait(2.0);
        let again = world.asked() - 1 - RECORDS;
        assert!((1..=UNDER_WAY).contains(&again), "{again} of {RECORDS} were asked for");
        // Wanted, all of them are.
        let before = world.asked();
        world.use_it(id, &[], "play");
        world.settle();
        assert_eq!(world.asked() - before, RECORDS);
    });
}
