//! Chilpa closed anywhere and opened again: it goes on with what was approved
//! and on, and does nothing else by itself.

use super::*;
use crate::fixtures::Closed;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

/// Closes Chilpa around every call an order makes, opens it, and goes on.
fn close_everywhere(world: impl Fn() -> Arc<World>, packages: u32) {
    let whole = world();
    let mut chilpa = Chilpa::new(&whole);
    question(chilpa.on());
    assert_eq!(chilpa.yes(), State::Ready);
    let calls = whole.facts().calls;
    for number in 1..=calls {
        for before in [true, false] {
            let world = world();
            let mut chilpa = Chilpa::new(&world);
            question(chilpa.on());
            world.around(move |moment| {
                if moment.number == number && moment.before == before {
                    resume_unwind(Box::new(Closed));
                }
            });
            let closed = catch_unwind(AssertUnwindSafe(|| chilpa.yes()));
            assert!(closed.err().is_some_and(|why| why.is::<Closed>()), "it closed at call {number}");
            drop(chilpa);

            let (approvals, came, enabled) = {
                let facts = world.facts();
                (facts.approvals, facts.packages, facts.enabled)
            };
            let on = world.kept(ON).is_some();
            let (mut chilpa, state) = Chilpa::reopen(&world);
            let at = format!("closed at call {number}, before {before}: {:?}", world.facts().done);
            assert_eq!(state, if !on { State::Off } else if approvals == 1 && enabled { State::Ready } else { State::Missing }, "{at}");
            assert_eq!((world.approvals(), world.downloads().0), (approvals, came), "opening does neither, {at}");

            // One click, and one question where nobody approved it yet.
            let state = chilpa.on();
            let state = if approvals == 0 { question(state); chilpa.yes() } else { state };
            assert_eq!(state, State::Ready, "{at}");
            assert_eq!((world.downloads(), world.approvals()), ((packages, 1), 1), "what came is not downloaded again, {at}");
        }
    }
}

#[test]
fn closing_during_any_call_asks_nothing_when_it_opens_and_downloads_nothing_twice() {
    close_everywhere(World::new, 1);
}

#[test]
fn closing_during_any_call_does_the_same_with_a_plugin_from_a_zip() {
    close_everywhere(|| by_hand(greedy()), 0);
}

/// Accepted, and the package never came.
fn accepted_and_failed() -> Arc<World> {
    let world = World::new();
    world.facts().fail_package = true;
    assert!(matches!(say_yes(&mut Chilpa::new(&world)), State::Stopped { why: Why::Package, .. }));
    world.facts().fail_package = false;
    world
}

#[test]
fn a_plugin_installed_and_revoked_in_plugins_after_a_yes_is_not_approved_on_opening() {
    let world = accepted_and_failed();
    world.plugins_install(&manifest("0.1.4", usual()));
    world.plugins_approve();
    world.plugins_revoke();
    let (mut chilpa, state) = Chilpa::reopen(&world);
    assert_eq!(state, State::Missing);
    assert!(!world.facts().approved());
    question(chilpa.on());
}

#[test]
fn a_plugin_removed_in_plugins_after_a_yes_is_not_downloaded_on_opening() {
    let world = accepted_and_failed();
    world.plugins_install(&manifest("0.1.4", usual()));
    world.plugins_remove();
    assert_eq!(Chilpa::reopen(&world).1, State::Missing);
    assert_eq!((world.downloads().0, world.approvals()), (0, 0));
}

#[test]
fn a_plugin_moods_put_in_and_the_listener_removed_is_not_put_in_again() {
    let world = World::new();
    world.facts().fail_approval = true;
    assert!(matches!(say_yes(&mut Chilpa::new(&world)), State::Stopped { why: Why::Plugin, .. }));
    world.facts().fail_approval = false;
    world.plugins_remove();
    assert_eq!(Chilpa::reopen(&world).1, State::Missing);
    assert_eq!((world.downloads().0, world.approvals()), (1, 0));
}

#[test]
fn a_plugin_taken_away_after_it_worked_is_missing_until_the_listener_asks() {
    let world = World::new();
    assert_eq!(say_yes(&mut Chilpa::new(&world)), State::Ready);
    world.plugins_revoke();
    assert_eq!(Chilpa::reopen(&world).1, State::Missing);
    world.plugins_remove();
    let (mut chilpa, state) = Chilpa::reopen(&world);
    assert_eq!(state, State::Missing);
    assert_eq!((world.downloads().0, world.approvals()), (1, 1));
    assert_eq!(question(chilpa.on()).package, PACKAGE);
}

#[test]
fn a_plugin_turned_off_in_its_own_settings_stays_off_on_opening() {
    for action in ["disable", "delete"] {
        let world = World::new();
        assert_eq!(say_yes(&mut Chilpa::new(&world)), State::Ready);
        world.own_form(action);
        assert!(!world.facts().enabled);
        let (mut chilpa, state) = Chilpa::reopen(&world);
        assert_eq!(state, State::Missing, "after {action}");
        assert!(!world.facts().enabled);
        assert_eq!((world.times("enable"), world.downloads()), (1, (1, 1)));
        assert_eq!(chilpa.on(), State::Ready, "one click, and nothing to ask");
    }
}

#[test]
fn models_cut_short_are_asked_for_once_on_opening() {
    let world = approved();
    {
        let mut facts = world.facts();
        facts.models = false;
        facts.enabled = true;
        facts.kept.insert(ON.into(), "true".into());
        facts.fail_models = true;
    }
    assert_eq!(Chilpa::reopen(&world).1, failed(Why::Models, "A model failed its size or SHA-256 check."));
    assert_eq!(world.times("fetch"), 1);
    world.facts().fail_models = false;
    assert_eq!(Chilpa::reopen(&world).1, State::Ready);
}

#[test]
fn models_the_listener_cancelled_are_not_asked_for_on_opening() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    question(chilpa.on());
    let behind = world.clone();
    world.around(move |moment| {
        if moment.call == "wait" && moment.before {
            behind.own_form("cancel");
        }
    });
    assert!(matches!(chilpa.yes(), State::Stopped { why: Why::Models, .. }));
    let (_, state) = Chilpa::reopen(&world);
    assert_eq!((state, world.times("fetch")), (State::Missing, 0));
    // One click asks for them, and closing Chilpa then is no cancelling.
    let mut chilpa = Chilpa::reopen(&world).0;
    world.facts().fail_models = true;
    assert!(matches!(chilpa.on(), State::Stopped { why: Why::Models, .. }));
    world.facts().fail_models = false;
    assert_eq!(Chilpa::reopen(&world).1, State::Ready);
}
