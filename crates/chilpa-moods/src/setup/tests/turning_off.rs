//! Off wins over whatever was asked before it, whenever that is carried out.

use super::*;

/// Turns Moods off around every call an order makes, one at a time.
fn off_everywhere(world: impl Fn() -> Arc<World>, order: impl Fn(&mut Chilpa) -> State) {
    let whole = world();
    let mut chilpa = Chilpa::new(&whole);
    prepare(&mut chilpa);
    assert_eq!(order(&mut chilpa), State::Ready);
    let calls = whole.facts().calls;
    assert!(calls > 3, "{calls}");
    for number in 1..=calls {
        for before in [true, false] {
            let world = world();
            let mut chilpa = Chilpa::new(&world);
            prepare(&mut chilpa);
            let window = chilpa.window.clone();
            let hit = Arc::new(std::sync::Mutex::new(None));
            let noted = hit.clone();
            world.around(move |moment| {
                // The switch is saved under the lock that turns it off.
                if moment.number == number && moment.before == before && moment.call != "write" && noted.lock().unwrap().is_none() {
                    *noted.lock().unwrap() = Some(moment.call);
                    window.off();
                }
            });
            let state = order(&mut chilpa);
            let Some(call) = *hit.lock().unwrap() else { continue };
            assert_eq!(state, State::Off, "off at call {number}, {call}, before {before}");
            world.undisturbed();
            assert_eq!(chilpa.turned_off(), State::Off);
            assert_eq!(Chilpa::reopen(&world).1, State::Off);
        }
    }
}

/// Puts the question up, where there is one to put.
fn prepare(chilpa: &mut Chilpa) {
    if !chilpa.world.facts().approved() {
        question(chilpa.on());
    }
}

#[test]
fn turning_it_off_during_any_call_leaves_it_off() {
    off_everywhere(World::new, |chilpa| chilpa.yes());
    off_everywhere(|| by_hand(greedy()), |chilpa| chilpa.yes());
    off_everywhere(approved, |chilpa| chilpa.on());
    let in_use = || {
        let world = approved();
        world.facts().enabled = true;
        world
    };
    off_everywhere(in_use, |chilpa| {
        let press = chilpa.window.click();
        chilpa.opened(press)
    });
}

#[test]
fn turning_it_off_as_a_state_is_told_leaves_it_off() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    let revision = question(chilpa.on()).revision;
    let window = chilpa.window.clone();
    let mut told = Vec::new();
    let press = chilpa.window.click();
    let state = chilpa.accept(press, revision, &mut |state| {
        told.push(state.clone());
        if *state == (State::Installing { share: Some(0.5) }) {
            window.off();
        }
    });
    assert_eq!(state, State::Off);
    assert_eq!(told.last(), Some(&State::Installing { share: Some(0.5) }), "nothing is told after it");
    assert_eq!((world.downloads().0, world.approvals()), (0, 0));
}

#[test]
fn a_yes_clicked_twice_and_an_off_during_the_first() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    let revision = question(chilpa.on()).revision;
    let (first, second) = (chilpa.window.click(), chilpa.window.click());
    let window = chilpa.window.clone();
    world.around(move |moment| {
        if moment.call == "wait" && moment.before && window.world.times_off() == 0 {
            window.off();
        }
    });
    assert_eq!(chilpa.accept(first, revision, &mut |_| {}), State::Off);
    assert_eq!(chilpa.accept(second, revision, &mut |_| {}), State::Off);
    assert_eq!(chilpa.turned_off(), State::Off);
}

#[test]
fn a_yes_to_a_question_from_before_the_off_does_nothing() {
    // Clicked before the off or after it, with a plugin approved meanwhile.
    for after in [false, true] {
        let world = by_hand(usual());
        let mut chilpa = Chilpa::new(&world);
        let revision = question(chilpa.on()).revision;
        world.plugins_approve();
        let early = chilpa.window.click();
        assert_eq!(chilpa.off(), State::Off);
        let press = if after { chilpa.window.click() } else { early };
        assert_eq!(chilpa.accept(press, revision, &mut |_| {}), State::Off);
        assert_eq!(world.kept(ON).as_deref(), Some("false"));
        assert!(!world.facts().enabled);
    }
}

#[test]
fn a_click_on_yes_a_click_on_off_and_only_then_the_yes_is_carried_out() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    let revision = question(chilpa.on()).revision;
    let press = chilpa.window.click();
    chilpa.window.off();
    assert_eq!(chilpa.accept(press, revision, &mut |_| {}), State::Off);
    assert_eq!(world.kept(ON).as_deref(), Some("false"));
    assert_eq!(world.downloads().0, 0);
}

#[test]
fn an_off_carried_out_after_a_later_on_does_not_undo_it() {
    let world = approved();
    let mut chilpa = Chilpa::new(&world);
    let early = chilpa.window.click();
    chilpa.window.off();
    let press = chilpa.window.click();
    assert_eq!(chilpa.turn_on(press, &mut |_| {}), State::Ready);
    assert_eq!(chilpa.turned_off(), State::Ready);
    assert_eq!(chilpa.turn_on(early, &mut |_| {}), State::Ready, "nor does a click from before it");
    assert_eq!(world.alive(), (true, true));
}

#[test]
fn off_and_on_again_asks_nothing_and_downloads_nothing() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), State::Ready);
    assert_eq!(chilpa.off(), State::Off);
    {
        let facts = world.facts();
        assert!(!facts.enabled && !facts.running, "nothing of it is left in memory");
        assert!(facts.approved() && facts.models && facts.disk.is_some(), "and everything on disk is");
    }
    assert_eq!(chilpa.on(), State::Ready);
    assert_eq!((world.downloads(), world.approvals()), ((1, 1), 1));
}

#[test]
fn a_plugin_that_is_off_is_not_started_by_loading_the_plugins_again() {
    let world = approved();
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(chilpa.on(), State::Ready);
    assert_eq!(chilpa.off(), State::Off);
    world.plugins_reload();
    assert!(!world.facts().running);
    world.plugins_approve();
    assert!(!world.facts().running);
    assert_eq!(chilpa.on(), State::Ready);
    world.plugins_reload();
    assert!(world.facts().running, "nor is one that is on kept from it");
}

#[test]
fn an_off_that_cannot_be_saved_ends_the_plugin_and_says_so() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), State::Ready);
    world.facts().fail_saving = true;
    assert_eq!(chilpa.off(), saving());
    assert_eq!(world.alive(), (false, false));
    world.facts().fail_saving = false;
    assert_eq!(chilpa.turned_off(), State::Off);
    assert_eq!(world.kept(ON).as_deref(), Some("false"), "it is saved as soon as it can be");
}

#[test]
fn a_plugin_that_hangs_is_ended_without_much_waiting() {
    let world = approved();
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(chilpa.on(), State::Ready);
    world.facts().hung = true;
    let before = world.facts().clock;
    assert_eq!(chilpa.off(), State::Off);
    assert!(world.facts().clock - before <= PARTING);
}
