use super::*;
use crate::fixtures::{entry, greedy, manifest, network, usual, World, MODELS, PACKAGE};
use crate::ON;
use chilpa::{question, say_yes, Chilpa, Window};
use chilpa_plugin::Capability;

mod any_order;
mod chilpa;
mod closing;
mod turning_off;

fn saving() -> State {
    State::Stopped { why: Why::Saving, detail: "the disk is full".into() }
}

fn failed(why: Why, detail: &str) -> State {
    State::Stopped { why, detail: detail.into() }
}

/// A plugin from a ZIP that nobody approved yet.
fn by_hand(asks: Vec<Capability>) -> Arc<World> {
    let world = World::new();
    world.plugins_install(&manifest("0.1.4", asks));
    world
}

/// A plugin approved in Plugins, off in its own settings, with its models.
fn approved() -> Arc<World> {
    let world = World::new();
    {
        let mut facts = world.facts();
        facts.models = true;
        facts.already_approved(&manifest("0.1.4", usual()));
    }
    world
}

#[test]
fn one_question_and_moods_is_ready() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    let consent = question(chilpa.on());
    assert_eq!((consent.package, consent.models, consent.changed), (PACKAGE, Some(MODELS), false));
    assert!(consent.asks.same_as(&manifest("0.1.4", usual()).asks_for()));
    assert_eq!(consent.notice, "Notice of the catalog");
    assert!(world.facts().done.is_empty(), "asking leaves no trace");

    let mut seen = Vec::new();
    let press = chilpa.window.click();
    assert_eq!(chilpa.accept(press, consent.revision, &mut |state| seen.push(state.clone())), State::Ready);
    seen.dedup();
    assert_eq!(seen, [
        State::Installing { share: None },
        State::Installing { share: Some(0.5) },
        State::Installing { share: Some(1.0) },
        State::Preparing,
        State::Models { share: part(MODELS / 3, MODELS) },
        State::Models { share: part(MODELS / 2, MODELS) },
        State::Models { share: Some(1.0) },
    ]);
    assert_eq!((world.downloads(), world.approvals()), ((1, 1), 1));
}

#[test]
fn a_package_that_asks_for_more_than_the_catalog_said_is_not_approved() {
    let world = World::new();
    world.facts().package = Some(manifest("0.1.4", greedy()));
    let mut chilpa = Chilpa::new(&world);
    let consent = question(say_yes(&mut chilpa));
    assert_eq!(world.approvals(), 0);
    assert!(consent.changed);
    assert!(consent.asks.same_as(&manifest("0.1.4", greedy()).asks_for()), "the question is what it really asks for");
    assert_eq!(consent.package, 0, "it is here already");
    assert_eq!(chilpa.yes(), State::Ready);
    assert_eq!((world.downloads().0, world.approvals()), (1, 1), "what was downloaded is used");
}

#[test]
fn asking_for_less_or_for_another_address_is_not_what_was_shown_either() {
    for capabilities in [vec![Capability::Storage], vec![network("elsewhere.example.org"), Capability::Storage], vec![]] {
        let world = World::new();
        world.facts().package = Some(manifest("0.1.4", capabilities));
        assert!(question(say_yes(&mut Chilpa::new(&world))).changed);
        assert_eq!(world.approvals(), 0);
    }
}

#[test]
fn an_approval_left_from_before_does_not_answer_for_a_package_that_asks_for_more() {
    let world = World::new();
    {
        let mut facts = world.facts();
        facts.package = Some(manifest("0.1.4", greedy()));
        facts.granted = Some(manifest("0.1.3", greedy()).asks_for());
    }
    let mut chilpa = Chilpa::new(&world);
    assert!(question(say_yes(&mut chilpa)).changed);
    assert_eq!(world.alive(), (false, false));
    assert_eq!(chilpa.yes(), State::Ready);
}

#[test]
fn a_plugin_from_a_zip_is_asked_about_by_its_own_manifest_with_no_catalog_and_no_network() {
    let world = by_hand(greedy());
    {
        let mut facts = world.facts();
        facts.offline = true;
        facts.offer = None;
        facts.models = true;
    }
    let mut chilpa = Chilpa::new(&world);
    let consent = question(chilpa.on());
    assert!(consent.asks.same_as(&manifest("0.1.4", greedy()).asks_for()));
    assert_eq!((consent.package, consent.models, consent.changed), (0, None, false));
    assert_eq!(consent.notice, "Notice of 0.1.4");
    assert_eq!(chilpa.yes(), State::Ready);
    assert_eq!((world.downloads().0, world.approvals()), (0, 1));
    assert_eq!(world.facts().refreshed, 0, "the network was not asked");
}

#[test]
fn what_the_catalog_says_never_stands_for_a_plugin_from_a_zip() {
    let world = by_hand(greedy());
    let consent = question(Chilpa::new(&world).on());
    assert!(consent.asks.capabilities.contains(&Capability::LibraryRead), "the installed one asks for more than the catalog's");
    assert_eq!(consent.models, Some(MODELS), "the catalog knows the size of this very version");
    world.plugins_install(&manifest("0.1.5", greedy()));
    assert_eq!(question(Chilpa::new(&world).on()).models, None, "and not of another");
}

#[test]
fn a_plugin_changed_after_the_question_is_asked_about_again() {
    // Between the question and the answer, with what it asks for or without.
    for (asks, changed) in [(greedy(), true), (usual(), false)] {
        let world = by_hand(usual());
        let mut chilpa = Chilpa::new(&world);
        question(chilpa.on());
        world.plugins_install(&manifest("0.1.5", asks));
        assert_eq!(question(chilpa.yes()).changed, changed);
        assert_eq!(world.approvals(), 0);
        assert_eq!(chilpa.yes(), State::Ready);
    }

    // Between the last look and the approval, unknown to the plugin system.
    let world = by_hand(usual());
    let mut chilpa = Chilpa::new(&world);
    question(chilpa.on());
    let behind = world.clone();
    world.around(move |moment| {
        if moment.call == "approve" && moment.before {
            behind.swap(&manifest("0.1.5", greedy()));
        }
    });
    assert!(question(chilpa.yes()).changed);
    assert_eq!(world.approvals(), 0);
}

#[test]
fn a_catalog_that_changed_after_the_question_is_asked_about_again() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    question(chilpa.on());
    {
        let mut facts = world.facts();
        facts.offer.as_mut().unwrap().permissions = Some(greedy());
        facts.package = Some(manifest("0.1.4", greedy()));
    }
    let consent = question(chilpa.yes());
    assert!(consent.changed && consent.asks.capabilities.contains(&Capability::LibraryRead));
    assert_eq!((world.downloads().0, world.approvals()), (0, 0), "nothing was downloaded for the old answer");
    assert_eq!(chilpa.yes(), State::Ready);
}

#[test]
fn a_yes_to_a_plugin_that_is_gone_is_not_one_to_a_download() {
    let world = by_hand(usual());
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(question(chilpa.on()).package, 0);
    world.plugins_remove();
    assert_eq!(question(chilpa.yes()).package, PACKAGE);
    assert_eq!(world.downloads().0, 0);
    assert_eq!(chilpa.yes(), State::Ready);
}

#[test]
fn an_answer_to_another_question_does_nothing_and_leaves_the_new_one_up() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    let old = question(chilpa.on()).revision;
    let new = question(chilpa.on());
    assert_ne!(old, new.revision);
    let press = chilpa.window.click();
    assert_eq!(chilpa.accept(press, old, &mut |_| {}), State::Confirming(new.clone()));
    assert_eq!(chilpa.not_now(old), State::Confirming(new));
    assert!(world.facts().done.is_empty(), "nothing was saved, downloaded or approved");
    assert_eq!(chilpa.yes(), State::Ready);

    // The same answer twice, as with a double click.
    let press = chilpa.window.click();
    assert_eq!(chilpa.accept(press, old + 1, &mut |_| {}), State::Ready);
    assert_eq!((world.downloads(), world.approvals()), ((1, 1), 1));
}

#[test]
fn not_now_leaves_moods_as_the_question_found_it() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    let revision = question(chilpa.on()).revision;
    assert_eq!(chilpa.not_now(revision), State::Off);
    assert!(world.facts().done.is_empty(), "no trace");

    // The second question of a first time: the switch goes back too.
    world.facts().package = Some(manifest("0.1.4", greedy()));
    let revision = question(say_yes(&mut chilpa)).revision;
    assert_eq!(world.kept(ON).as_deref(), Some("true"));
    assert_eq!(chilpa.not_now(revision), State::Off);
    assert_eq!(Will::new(world.clone()).on(), None, "never touched, as it was");

    // One that had been turned off is off again.
    assert_eq!(chilpa.off(), State::Off);
    world.plugins_remove();
    let revision = question(say_yes(&mut chilpa)).revision;
    assert_eq!(chilpa.not_now(revision), State::Off);
    assert_eq!(world.kept(ON).as_deref(), Some("false"));

    // Moods was on, and its plugin was taken away.
    let world = World::new();
    assert_eq!(say_yes(&mut Chilpa::new(&world)), State::Ready);
    world.plugins_remove();
    let (mut chilpa, state) = Chilpa::reopen(&world);
    assert_eq!(state, State::Missing);
    let revision = question(chilpa.on()).revision;
    assert_eq!(chilpa.not_now(revision), State::Missing, "the mixes it has still play");
    assert_eq!(world.kept(ON).as_deref(), Some("true"));
}

#[test]
fn a_form_that_changed_since_it_was_opened_is_sent_again() {
    let world = World::new();
    world.facts().others = 1;
    assert_eq!(say_yes(&mut Chilpa::new(&world)), State::Ready);
    assert_eq!(world.times("enable"), 2);

    let world = World::new();
    world.facts().others = u32::MAX;
    assert_eq!(say_yes(&mut Chilpa::new(&world)), failed(Why::Plugin, ""), "and not forever");
}

#[test]
fn a_package_that_came_and_is_not_there_is_not_downloaded_forever() {
    let world = World::new();
    world.facts().package = None;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), failed(Why::Package, ""));
    assert_eq!(world.downloads().0, 1);
    question(chilpa.on());
}

#[test]
fn a_plugin_taken_away_on_the_way_is_not_downloaded_again() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    question(chilpa.on());
    let behind = world.clone();
    world.around(move |moment| {
        if moment.call == "wait" && moment.before {
            behind.plugins_remove();
        }
    });
    assert_eq!(chilpa.yes(), State::Missing);
    assert_eq!(world.downloads(), (1, 0));
}

#[test]
fn a_manifest_that_cannot_be_read_is_a_plugin_all_the_same() {
    let world = World::new();
    world.facts().disk = Some("{".into());
    assert_eq!(Chilpa::new(&world).on(), failed(Why::Plugin, "the manifest cannot be read"));
    assert_eq!(world.downloads().0, 0);
}

#[test]
fn offline_with_nothing_installed_says_so_and_keeps_nothing() {
    let world = World::new();
    world.facts().offline = true;
    assert_eq!(Chilpa::new(&world).on(), State::Offline);
    let facts = world.facts();
    assert!(facts.done.is_empty() && facts.refreshed == 0);
}

#[test]
fn going_offline_on_the_way_waits_for_the_network() {
    // Before the package.
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    question(chilpa.on());
    world.facts().offline = true;
    assert_eq!(chilpa.yes(), State::Offline);
    world.facts().offline = false;
    assert_eq!(chilpa.on(), State::Ready, "it was accepted: nothing is asked again");

    // A plugin from a ZIP, before its models.
    let world = by_hand(usual());
    world.facts().offline = true;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), State::Offline);
    world.facts().offline = false;
    assert_eq!(chilpa.on(), State::Ready);
    assert_eq!(world.downloads(), (0, 1));
}

#[test]
fn a_download_that_fails_says_why_stays_on_and_is_tried_again() {
    let world = World::new();
    world.facts().fail_package = true;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), failed(Why::Package, "the package does not match its checksum"));
    assert_eq!(world.kept(ON).as_deref(), Some("true"));
    world.facts().fail_package = false;
    assert_eq!(chilpa.on(), State::Ready);

    let world = World::new();
    world.facts().fail_models = true;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), failed(Why::Models, "A model failed its size or SHA-256 check."));
    assert_eq!(world.kept(ON).as_deref(), Some("true"));
    world.facts().fail_models = false;
    assert_eq!(chilpa.on(), State::Ready);
    assert_eq!(world.downloads(), (1, 1), "only what failed is downloaded again");
}

#[test]
fn trying_again_asks_again_when_there_is_something_else_to_say_yes_to() {
    // Another plugin was put in meanwhile, by hand.
    let world = World::new();
    world.facts().fail_package = true;
    let mut chilpa = Chilpa::new(&world);
    say_yes(&mut chilpa);
    world.plugins_install(&manifest("0.1.4", usual()));
    assert_eq!(question(chilpa.on()).package, 0);

    // The catalog asks for something else.
    let world = World::new();
    world.facts().fail_package = true;
    let mut chilpa = Chilpa::new(&world);
    say_yes(&mut chilpa);
    world.facts().offer.as_mut().unwrap().permissions = Some(greedy());
    assert!(question(chilpa.on()).changed);

    // It was put in, and approving it failed.
    let world = World::new();
    world.facts().fail_approval = true;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), failed(Why::Plugin, "the approval could not be saved"));
    world.facts().fail_approval = false;
    question(chilpa.on());
    assert_eq!(chilpa.yes(), State::Ready);
    assert_eq!(world.downloads().0, 1);
}

#[test]
fn a_plugin_put_in_by_hand_during_the_download_is_asked_about() {
    let world = World::new();
    world.facts().fail_package = true;
    let mut chilpa = Chilpa::new(&world);
    question(chilpa.on());
    let behind = world.clone();
    world.around(move |moment| {
        if moment.call == "install" && moment.before {
            behind.plugins_install(&manifest("0.1.4", usual()));
        }
    });
    assert_eq!(question(chilpa.yes()).package, 0);
    assert_eq!(world.approvals(), 0);
}

#[test]
fn a_plugin_approved_before_has_nothing_to_ask() {
    let world = approved();
    let (mut chilpa, state) = Chilpa::reopen(&world);
    assert_eq!(state, State::Off, "approved is not in use");
    assert!(world.facts().done.is_empty());
    assert_eq!(chilpa.on(), State::Ready);
    assert_eq!(world.approvals(), 0);
}

#[test]
fn whoever_had_it_in_use_before_the_switch_finds_it_on() {
    let world = approved();
    world.facts().enabled = true;
    let (mut chilpa, state) = Chilpa::reopen(&world);
    assert_eq!(state, State::Ready);
    assert_eq!(world.kept(ON).as_deref(), Some("true"));

    // Off is a choice: it is not undone by a plugin somebody left on.
    assert_eq!(chilpa.off(), State::Off);
    world.facts().enabled = true;
    assert_eq!(Chilpa::reopen(&world).1, State::Off);
}

#[test]
fn a_plugin_cancelled_or_turned_off_on_the_way_is_left_so() {
    // Cancelled in its own settings, whether it says so or not.
    for (mute, detail) in [(false, "Download cancelled."), (true, "")] {
        let world = World::new();
        world.facts().mute = mute;
        let mut chilpa = Chilpa::new(&world);
        question(chilpa.on());
        let behind = world.clone();
        world.around(move |moment| {
            if moment.call == "wait" && moment.before {
                behind.own_form("cancel");
            }
        });
        assert_eq!(chilpa.yes(), failed(Why::Models, detail));
        assert_eq!(world.times("fetch"), 0, "it is not asked for again");
        world.undisturbed();
        assert_eq!(chilpa.on(), State::Ready, "until the listener does");
    }

    // Turned off there, as soon as Moods turned it on or later.
    for (call, before) in [("enable", false), ("wait", true), ("wait", false)] {
        let world = World::new();
        let mut chilpa = Chilpa::new(&world);
        question(chilpa.on());
        let behind = world.clone();
        world.around(move |moment| {
            if moment.call == call && moment.before == before {
                behind.own_form("disable");
            }
        });
        assert_eq!(chilpa.yes(), State::Missing, "off at {call}");
        assert_eq!(world.times("enable"), 1);
    }
}

#[test]
fn a_catalog_that_does_not_say_is_read_again_and_nothing_is_made_up() {
    let old = CatalogEntry { kind: None, permissions: None, package_bytes: None, extra_bytes: None, ..entry() };
    let world = World::new();
    world.facts().offer = Some(old.clone());
    assert_eq!(question(Chilpa::new(&world).on()).package, PACKAGE);
    assert_eq!(world.facts().refreshed, 1);

    let no_size = CatalogEntry { package_bytes: None, ..entry() };
    for published in [old, no_size] {
        let world = World::new();
        {
            let mut facts = world.facts();
            facts.offer = Some(published.clone());
            facts.published = Some(published);
        }
        assert_eq!(Chilpa::new(&world).on(), failed(Why::Details, ""));
        assert_eq!(world.facts().refreshed, 1, "once");
        assert!(world.facts().done.is_empty());
    }
}

#[test]
fn where_there_is_no_package_or_no_plugin_can_run_it_is_not_available() {
    let world = World::new();
    {
        let mut facts = world.facts();
        facts.offer = None;
        facts.published = None;
    }
    assert_eq!(Chilpa::new(&world).on(), State::Unavailable { detail: String::new() });
    world.facts().no_runtime = true;
    assert_eq!(Chilpa::new(&world).on(), State::Unavailable { detail: "no sandbox".into() });
    assert!(world.facts().done.is_empty());
}

#[test]
fn a_plugin_that_never_answers_is_given_two_minutes_in_all() {
    // It ends as soon as it starts, or it runs and every call to it is waited
    // for to its end.
    for hung in [true, false] {
        let world = World::new();
        {
            let mut facts = world.facts();
            facts.broken = !hung;
            facts.hung = hung;
        }
        let mut chilpa = Chilpa::new(&world);
        assert_eq!(say_yes(&mut chilpa), failed(Why::Plugin, ""));
        let spent = world.facts().clock;
        assert!(spent <= PATIENCE && spent >= PATIENCE - LOOK * 2, "hung {hung}: {spent:?}");
        {
            let mut facts = world.facts();
            facts.broken = false;
            facts.hung = false;
        }
        world.plugins_reload();
        assert_eq!(chilpa.on(), State::Ready);
    }
}

#[test]
fn a_download_that_does_not_move_is_not_waited_for_forever() {
    let world = World::new();
    world.facts().stuck = true;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), failed(Why::Models, ""));
    assert_eq!(world.facts().clock, STALLED);
    world.facts().stuck = false;
    assert_eq!(chilpa.on(), State::Ready, "it goes on with the one there is");
    assert_eq!(world.times("fetch"), 0);
}

#[test]
fn a_choice_that_cannot_be_saved_downloads_nothing() {
    let world = World::new();
    world.facts().fail_saving = true;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), saving());
    assert_eq!((world.downloads().0, world.kept(ON)), (0, None));
}

#[test]
fn a_yes_that_could_not_be_saved_is_not_kept_for_another_plugin() {
    let world = by_hand(usual());
    world.facts().fail_saving = true;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), saving());
    world.facts().fail_saving = false;
    world.plugins_remove();
    assert_eq!(question(chilpa.on()).package, PACKAGE);
    assert!(world.facts().done.is_empty(), "asking leaves no trace");
}

/// A yes is for one question, even when what led to it failed.
#[test]
fn a_yes_does_not_outlive_the_question_that_took_its_place() {
    let world = World::new();
    world.facts().fail_package = true;
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), failed(Why::Package, "the package does not match its checksum"));
    world.facts().fail_package = false;
    world.plugins_install(&manifest("0.1.4", usual()));
    let revision = question(chilpa.on()).revision;
    chilpa.not_now(revision);
    // Its folder goes, and nobody says so.
    world.facts().disk = None;
    assert_eq!(question(chilpa.on()).package, PACKAGE);
    assert_eq!((world.downloads().0, world.approvals()), (0, 0));
}

#[test]
fn a_yes_does_not_outlive_the_plugin_being_removed_or_its_approval_withdrawn() {
    for revoke in [true, false] {
        let world = World::new();
        world.facts().fail_package = true;
        let mut chilpa = Chilpa::new(&world);
        say_yes(&mut chilpa);
        world.facts().fail_package = false;
        world.plugins_install(&manifest("0.1.4", usual()));
        world.plugins_approve();
        if revoke {
            world.plugins_revoke();
            world.facts().disk = None;
        } else {
            world.plugins_remove();
        }
        question(chilpa.on());
        assert_eq!((world.downloads().0, world.approvals()), (0, 0));
    }
}

#[test]
fn not_now_does_not_touch_a_plugin_the_listener_uses() {
    for before in [None, Some("false")] {
        let world = by_hand(usual());
        if let Some(off) = before {
            world.facts().kept.insert(ON.into(), off.into());
        }
        let mut chilpa = Chilpa::reopen(&world).0;
        let revision = question(chilpa.on()).revision;
        // In Plugins, with the question on screen.
        world.plugins_approve();
        world.own_form("enable");
        assert_eq!(world.alive(), (before.is_none(), before.is_none()), "one that is off waits for Moods");
        assert_eq!(chilpa.not_now(revision), State::Off);
        assert_eq!(world.alive(), (before.is_none(), before.is_none()));
        assert!(!world.facts().done.contains(&"disable"));
    }
}

#[test]
fn a_yes_is_to_all_that_was_shown() {
    let changes: [fn(&mut CatalogEntry); 3] =
        [|offer| offer.package_bytes = Some(PACKAGE * 2), |offer| offer.extra_bytes = Some(MODELS * 9), |offer| offer.description = "Sells your music".into()];
    for change in changes {
        let world = World::new();
        let mut chilpa = Chilpa::new(&world);
        let first = question(chilpa.on());
        change(world.facts().offer.as_mut().unwrap());
        let second = question(chilpa.yes());
        assert_ne!((first.notice, first.package, first.models), (second.notice.clone(), second.package, second.models));
        assert!(!second.changed, "it asks for the same");
        assert_eq!((world.downloads().0, world.approvals()), (0, 0));
        assert_eq!(chilpa.yes(), State::Ready);
    }

    // Of a plugin from a ZIP, the size of the models.
    let world = by_hand(usual());
    let mut chilpa = Chilpa::new(&world);
    question(chilpa.on());
    world.facts().offer.as_mut().unwrap().extra_bytes = Some(MODELS * 9);
    assert_eq!(question(chilpa.yes()).models, Some(MODELS * 9));
    assert_eq!(world.approvals(), 0);
}

#[test]
fn the_order_of_what_is_asked_for_is_not_a_change() {
    let domains = |names: [&str; 2]| Capability::Network { domains: names.map(str::to_owned).to_vec() };
    let world = World::new();
    {
        let mut facts = world.facts();
        facts.offer.as_mut().unwrap().permissions = Some(vec![domains(["a.example.org", "b.example.org"]), Capability::Storage]);
        facts.package = Some(manifest("0.1.4", vec![Capability::Storage, domains(["b.example.org", "a.example.org"])]));
    }
    assert_eq!(say_yes(&mut Chilpa::new(&world)), State::Ready);
}

/// The plugin before the one Moods is made for, on and with its models.
fn old() -> Arc<World> {
    let world = World::new();
    {
        let mut facts = world.facts();
        facts.models = true;
        facts.enabled = true;
        facts.already_approved(&manifest("0.1.3", usual()));
    }
    world
}

#[test]
fn a_plugin_that_would_delete_its_models_is_only_ended() {
    let world = old();
    let mut chilpa = Chilpa::reopen(&world).0;
    assert_eq!(chilpa.off(), State::Off);
    assert_eq!(world.times("disable"), 0);
    let facts = world.facts();
    assert!(facts.models && !facts.running);
}

#[test]
fn turning_moods_on_offers_the_plugin_it_is_made_for_in_the_place_of_an_old_one() {
    let world = old();
    let (mut chilpa, state) = Chilpa::reopen(&world);
    assert_eq!(state, State::Ready, "it is used as it was, and not replaced by itself");
    assert_eq!(chilpa.off(), State::Off);
    let consent = question(chilpa.on());
    assert_eq!((consent.replaces.as_deref(), consent.package), (Some("0.1.3"), PACKAGE));
    assert_eq!(world.downloads().0, 0);
    assert_eq!(chilpa.not_now(consent.revision), State::Off);
    assert_eq!(world.downloads().0, 0);

    question(chilpa.on());
    world.facts().fail_package = true;
    assert_eq!(chilpa.yes(), failed(Why::Package, "the package does not match its checksum"));
    world.facts().fail_package = false;
    assert_eq!(chilpa.on(), State::Ready, "it was accepted: nothing is asked again");
    assert_eq!((world.downloads().0, world.approvals()), (1, 0), "what was approved before covers it");
    assert_eq!(world.facts().disk.as_deref().map(|disk| disk.contains("0.1.4")), Some(true));
}

#[test]
fn an_old_plugin_nobody_has_a_newer_one_for_is_used() {
    let offline: fn(&mut crate::fixtures::Facts) = |facts| facts.offline = true;
    let same: fn(&mut crate::fixtures::Facts) = |facts| {
        facts.offer.as_mut().unwrap().version = "0.1.3".into();
        facts.published = facts.offer.clone();
    };
    for nothing_newer in [offline, same] {
        let world = old();
        let mut chilpa = Chilpa::reopen(&world).0;
        assert_eq!(chilpa.off(), State::Off);
        nothing_newer(&mut world.facts());
        assert_eq!(chilpa.on(), State::Ready);
        assert_eq!((world.downloads().0, world.approvals()), (0, 0));
    }
}

#[test]
fn a_plugin_nobody_uses_moods_with_is_left_to_its_owner() {
    let world = approved();
    let (mut chilpa, state) = Chilpa::reopen(&world);
    assert_eq!((state, world.alive()), (State::Off, (false, true)), "its settings can be opened in Plugins");
    // A click that comes to nothing does not end it either.
    let revision = 99;
    chilpa.not_now(revision);
    assert_eq!(world.alive(), (false, true));
    assert_eq!(world.facts().stops, 0);
    assert_eq!(chilpa.off(), State::Off);
    assert_eq!(world.alive(), (false, false), "one that is turned off is");
}

#[test]
fn what_happens_in_plugins_is_looked_over() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), State::Ready);
    world.plugins_remove();
    assert_eq!(chilpa.look_over(), State::Missing);
    world.facts().models = true;
    world.plugins_install(&manifest("0.1.4", usual()));
    assert_eq!(chilpa.look_over(), State::Missing, "nothing is approved by itself");
    world.plugins_approve();
    assert_eq!(chilpa.look_over(), State::Missing, "nor turned on");
    world.own_form("enable");
    assert_eq!(chilpa.look_over(), State::Ready);

    // Over a question nothing is done, nor for whoever has Moods off.
    world.plugins_revoke();
    let up = chilpa.on();
    question(up.clone());
    assert_eq!(chilpa.look_over(), up);
    assert_eq!(chilpa.off(), State::Off);
    assert_eq!(chilpa.look_over(), State::Off);
}

#[test]
fn erasing_leaves_no_models_and_nothing_running() {
    let world = World::new();
    let mut chilpa = Chilpa::new(&world);
    assert_eq!(say_yes(&mut chilpa), State::Ready);
    assert_eq!(chilpa.off(), State::Off);
    assert!(world.facts().models);
    assert_eq!(chilpa.erase(), Ok(()));
    assert!(!world.facts().models);
    assert_eq!(world.alive(), (false, false));
    assert_eq!(chilpa.erase(), Ok(()), "again, with nothing left");
    assert!(question_or_ready(chilpa.on()), "it can be turned on again");

    let world = approved();
    let mut chilpa = Chilpa::reopen(&world).0;
    chilpa.off();
    world.facts().hung = true;
    assert!(chilpa.erase().is_err(), "it does not say it did what it did not");
    let facts = world.facts();
    assert!(facts.models && !facts.running, "and nothing is left running");
}

fn question_or_ready(state: State) -> bool {
    matches!(state, State::Confirming(_) | State::Ready)
}

/// The old plugin with Moods on, a yes to the newer one, and `meanwhile` once
/// it was downloaded and before it is put in place.
fn replaced(meanwhile: impl Fn(&World, &Window) + Send + 'static) -> (Arc<World>, Chilpa, State) {
    let world = old();
    let mut chilpa = Chilpa::reopen(&world).0;
    question(chilpa.on());
    let window = chilpa.window.clone();
    world.around(move |moment| if moment.call == "place" { meanwhile(&window.world, &window) });
    let state = chilpa.yes();
    world.undisturbed();
    (world, chilpa, state)
}

fn version_of(world: &World) -> Option<String> {
    world.facts().disk.as_deref().map(|disk| serde_json::from_str::<Value>(disk).unwrap()["version"].as_str().unwrap().into())
}

#[test]
fn what_was_taken_back_during_the_download_replaces_nothing() {
    let (world, mut chilpa, state) = replaced(|world, _| world.plugins_revoke());
    assert_eq!((state, version_of(&world).as_deref()), (State::Missing, Some("0.1.3")));
    question(chilpa.on());
    let (world, mut chilpa, state) = replaced(|world, _| world.plugins_remove());
    assert_eq!((state, version_of(&world)), (State::Missing, None), "nor puts it back");
    assert_eq!(question(chilpa.on()).replaces, None);
    let (world, _, state) = replaced(|_, window| window.off());
    assert_eq!((state, version_of(&world).as_deref()), (State::Off, Some("0.1.3")));
}

#[test]
fn a_yes_to_replace_one_plugin_replaces_no_other() {
    let (world, _, state) = replaced(|world, _| world.plugins_install(&manifest("0.1.9", usual())));
    assert_eq!((state, version_of(&world).as_deref()), (State::Ready, Some("0.1.9")), "approved as it is, it is used");
    let (world, _, state) = replaced(|world, _| world.plugins_install(&manifest("0.1.9", greedy())));
    let asked = question(state);
    assert_eq!((asked.package, version_of(&world).as_deref()), (0, Some("0.1.9")));
    assert!(asked.changed);
    // Its folder is gone, and nobody said so: that is another question.
    let (world, _, state) = replaced(|world, _| world.facts().disk = None);
    assert_eq!((question(state).replaces, version_of(&world)), (None, None));
}

#[test]
fn a_package_that_asks_for_more_leaves_the_old_plugin_working_and_asks_once() {
    let (world, mut chilpa, state) = replaced(|world, _| world.facts().package = Some(manifest("0.1.4", greedy())));
    let asked = question(state);
    assert!(asked.changed && asked.asks.same_as(&manifest("0.1.4", greedy()).asks_for()));
    assert_eq!(asked.replaces.as_deref(), Some("0.1.3"));
    assert_eq!((version_of(&world).as_deref(), world.alive()), (Some("0.1.3"), (true, true)));
    assert_eq!(chilpa.not_now(asked.revision), State::Ready, "it goes on as it was");
    assert!(question(chilpa.on()).asks.capabilities.contains(&Capability::LibraryRead), "and is asked about as what it is");
    assert_eq!(chilpa.yes(), State::Ready);
    assert_eq!(version_of(&world).as_deref(), Some("0.1.4"));
}
