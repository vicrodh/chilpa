//! Clicks, closings, changes in Plugins and faults in any order, before,
//! between and during what `Setup` does. What has to hold is in `World`,
//! which notes what was done without a yes, and in `Chilpa::check`, which has
//! nothing alive after an off.

use super::*;
use crate::fixtures::{Closed, Moment};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::Mutex;

/// Always the same, so that one that fails can be run again.
const SEEDS: std::ops::Range<u64> = 0..4000;
const STEPS: u32 = 14;

/// Numbers that look like chance: SplitMix64.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, sides: u64) -> u64 {
        self.next() % sides
    }

    fn once_in(&mut self, times: u64) -> bool {
        self.below(times) == 0
    }
}

/// What the window sent and nobody carried out yet.
#[derive(Clone, Copy, Debug)]
enum Order {
    On(chilpa::Press),
    /// With the number of the question, counted back from the last one.
    Yes(chilpa::Press, u64),
    NotNow(u64),
    Off,
}

type Queue = Arc<Mutex<Vec<Order>>>;

/// One thing the listener does, in Moods or around it.
fn happen(chance: &mut Chance, window: &chilpa::Window, queue: &Queue, last_question: u64, log: &mut Vec<String>) {
    let world = &window.world;
    let send = |order: Order| queue.lock().unwrap().push(order);
    let asks = |chance: &mut Chance| if chance.once_in(3) { greedy() } else { usual() };
    let picked = chance.below(26);
    log.push(format!("  happens {picked}"));
    match picked {
        0..=3 => send(Order::On(window.click())),
        4..=8 => {
            let back = if chance.once_in(4) { 1 } else { 0 };
            send(Order::Yes(window.click(), last_question.saturating_sub(back)));
        }
        9 => send(Order::NotNow(last_question)),
        10..=12 => {
            window.off();
            send(Order::Off);
        }
        13 => {
            let asks = asks(chance);
            world.plugins_install(&manifest(["0.1.3", "0.1.4", "0.1.5"][chance.below(3) as usize], asks));
        }
        14 => world.plugins_approve(),
        15 => world.plugins_revoke(),
        16 => world.plugins_remove(),
        17 => world.plugins_reload(),
        18 => {
            let asks = asks(chance);
            if world.facts().disk.is_some() {
                world.swap(&manifest("0.1.6", asks));
            }
        }
        19 => world.own_form(["disable", "cancel", "delete"][chance.below(3) as usize]),
        20 => {
            let asks = asks(chance);
            let mut facts = world.facts();
            facts.offer.as_mut().unwrap().permissions = Some(asks);
        }
        21 => {
            let asks = asks(chance);
            world.facts().package = (!chance.once_in(4)).then(|| manifest("0.1.4", asks));
        }
        _ => {
            let mut facts = world.facts();
            let on = chance.once_in(2);
            match chance.below(9) {
                0 => facts.offline = on,
                1 => facts.fail_package = on,
                2 => facts.fail_approval = on,
                3 => facts.fail_models = on,
                4 => facts.broken = on,
                5 => facts.hung = on,
                6 => facts.mute = on,
                7 => facts.stuck = on,
                _ => facts.others = chance.below(4) as u32,
            }
        }
    }
}

#[derive(Default, Debug)]
struct Seen {
    ready: u32,
    approved: u32,
    asked: u32,
    late: u32,
    closed: u32,
    missing: u32,
}

fn play(seed: u64, seen: &mut Seen, log: &Arc<Mutex<Vec<String>>>) {
    let mut chance = Chance(seed);
    let world = if chance.once_in(4) { by_hand(usual()) } else { World::new() };
    let queue = Queue::default();
    let mut chilpa = Chilpa::reopen(&world).0;
    let mut last_question = 0;
    for _ in 0..STEPS {
        if chance.once_in(12) {
            let on = chance.once_in(2);
            world.facts().fail_saving = on;
        }
        if chance.once_in(2) {
            happen(&mut chance, &chilpa.window, &queue, last_question, &mut log.lock().unwrap());
            continue;
        }
        let order = {
            let mut queue = queue.lock().unwrap();
            match queue.len() as u64 {
                0 => {
                    let press = chilpa.window.click();
                    if chilpa.question.is_some() { Order::Yes(press, last_question) } else { Order::On(press) }
                }
                // Late now and then, and not in the order it was clicked.
                waiting => queue.remove(if chance.once_in(4) { chance.below(waiting) as usize } else { 0 }),
            }
        };
        log.lock().unwrap().push(format!("carried out: {order:?}"));

        let (window, sent, told) = (chilpa.window.clone(), queue.clone(), log.clone());
        let mut inner = Chance(chance.next());
        let often = 8 + inner.below(60);
        world.around(move |moment: Moment| {
            if inner.once_in(often * 8) {
                told.lock().unwrap().push(format!("  closed: {moment:?}"));
                resume_unwind(Box::new(Closed));
            }
            if inner.once_in(often) {
                told.lock().unwrap().push(format!("  during {moment:?}"));
                happen(&mut inner, &window, &sent, last_question, &mut told.lock().unwrap());
            }
        });
        let times_off = world.times_off();
        let approvals = world.approvals();
        let done = catch_unwind(AssertUnwindSafe(|| match order {
            Order::On(press) => chilpa.turn_on(press, &mut |_| {}),
            Order::Yes(press, revision) => chilpa.accept(press, revision, &mut |_| {}),
            Order::NotNow(revision) => chilpa.not_now(revision),
            Order::Off => chilpa.turned_off(),
        }));
        let state = match done {
            Ok(state) => state,
            Err(why) if why.is::<Closed>() => {
                seen.closed += 1;
                queue.lock().unwrap().clear();
                let (opened, state) = Chilpa::reopen(&world);
                assert!(!matches!(state, State::Confirming(_)), "it asked by itself");
                chilpa = opened;
                last_question = 0;
                state
            }
            Err(why) => resume_unwind(why),
        };
        world.undisturbed();
        log.lock().unwrap().push(format!("answered: {state:?}"));
        seen.late += u32::from(world.times_off() != times_off);
        seen.approved += world.approvals() - approvals;
        match state {
            State::Ready => seen.ready += 1,
            State::Missing => seen.missing += 1,
            State::Confirming(consent) => {
                seen.asked += 1;
                last_question = consent.revision;
            }
            _ => {}
        }
    }
    // With everything mended, one click and a yes are enough, whatever came
    // before.
    world.mend();
    let mut state = chilpa.on();
    if let State::Confirming(consent) = &state {
        last_question = consent.revision;
        let press = chilpa.window.click();
        state = chilpa.accept(press, last_question, &mut |_| {});
    }
    assert_eq!(state, State::Ready, "with nothing wrong any more");
    assert_eq!(chilpa.off(), State::Off);
    assert_eq!(Chilpa::reopen(&world).1, State::Off);
}

#[test]
fn whatever_the_order_nothing_is_done_without_a_yes_and_nothing_outlives_an_off() {
    let mut seen = Seen::default();
    for seed in SEEDS {
        let log = Arc::default();
        if let Err(why) = catch_unwind(AssertUnwindSafe(|| play(seed, &mut seen, &log))) {
            let log = log.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            eprintln!("seed {seed}:\n{}", log.join("\n"));
            resume_unwind(why);
        }
    }
    // It says nothing if hardly anything happened.
    assert!(seen.ready > 1000 && seen.approved > 500 && seen.asked > 1000 && seen.late > 500 && seen.closed > 200 && seen.missing > 100, "{seen:?}");
}
