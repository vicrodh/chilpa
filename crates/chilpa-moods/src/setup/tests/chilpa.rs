//! Chilpa around a `Setup`: the window, where the listener clicks, and the
//! thread that carries out what they clicked, which may come to it late.

use super::*;
use crate::fixtures::World;

/// The window's side, which a hook can hold while `Setup` works.
#[derive(Clone)]
pub(super) struct Window {
    pub(super) world: Arc<World>,
    pub(super) will: Arc<Will>,
}

/// A click that waits to be carried out.
#[derive(Clone, Copy, Debug)]
pub(super) struct Press {
    click: Click,
    times_off: usize,
}

impl Window {
    pub(super) fn click(&self) -> Press {
        Press { click: self.will.click(), times_off: self.world.times_off() }
    }

    /// Clicks the switch off. Nothing carries it out yet.
    pub(super) fn off(&self) {
        self.will.turn_off();
        // Off the window's thread, unless somebody holds the disk now.
        if !self.world.writing() {
            let _ = self.will.save();
        }
        self.world.heard_off();
    }
}

pub(super) struct Chilpa {
    pub(super) window: Window,
    pub(super) world: Arc<World>,
    setup: Setup,
    /// The question on screen: its number, what it says, and how many times
    /// Moods had been turned off when it was asked for.
    pub(super) question: Option<(u64, Asked, usize)>,
    /// How many times Moods had been turned off when the last order for it to
    /// be on was carried out.
    wanted: usize,
}

impl Chilpa {
    /// Chilpa open, with nothing carried out yet.
    pub(super) fn new(world: &Arc<World>) -> Self {
        let will = Arc::new(Will::new(world.clone()));
        world.hears(&will);
        let setup = Setup::new(world.clone(), will.clone());
        Self { window: Window { world: world.clone(), will }, world: world.clone(), setup, question: None, wanted: 0 }
    }

    /// Chilpa closed, wherever it was, and opened again.
    pub(super) fn reopen(world: &Arc<World>) -> (Self, State) {
        world.reopen();
        let mut chilpa = Self::new(world);
        let press = chilpa.window.click();
        let state = chilpa.opened(press);
        (chilpa, state)
    }

    pub(super) fn opened(&mut self, press: Press) -> State {
        self.world.order_begins();
        let state = self.setup.resume(press.click, &mut heard(&self.world, press, &mut |_| {}));
        self.check(press, state)
    }

    pub(super) fn on(&mut self) -> State {
        let press = self.window.click();
        self.turn_on(press, &mut |_| {})
    }

    pub(super) fn turn_on(&mut self, press: Press, tell: &mut dyn FnMut(&State)) -> State {
        self.world.order_begins();
        if press.times_off == self.world.times_off() {
            self.wanted = press.times_off;
            self.world.heard_on(None);
        }
        let state = self.setup.turn_on(press.click, &mut heard(&self.world, press, tell));
        self.check(press, state)
    }

    /// Yes to the question on screen.
    pub(super) fn yes(&mut self) -> State {
        let press = self.window.click();
        let revision = self.question.as_ref().expect("a question is up").0;
        self.accept(press, revision, &mut |_| {})
    }

    pub(super) fn accept(&mut self, press: Press, revision: u64, tell: &mut dyn FnMut(&State)) -> State {
        self.world.order_begins();
        let times_off = self.world.times_off();
        let answered = self.question.take_if(|(number, _, asked)| *number == revision && *asked == times_off && press.times_off == times_off);
        if let Some((_, asks, _)) = answered {
            self.wanted = times_off;
            self.world.heard_on(Some(asks));
        }
        let state = self.setup.accept(press.click, revision, &mut heard(&self.world, press, tell));
        self.check(press, state)
    }

    pub(super) fn not_now(&mut self, revision: u64) -> State {
        self.world.order_begins();
        let press = Press { click: Click::NONE, times_off: self.world.times_off() };
        let answered = self.question.as_ref().is_some_and(|(number, _, asked)| *number == revision && *asked == press.times_off);
        if answered {
            self.world.unasked();
        }
        let before = self.around();
        let state = self.setup.decline(revision);
        if answered && self.world.times_off() == press.times_off && !self.world.disturbed() {
            assert_eq!(self.around(), before, "it did something with the plugin");
        }
        self.check(press, state)
    }

    /// What "Not now" leaves alone: the plugin, on and running or not, and
    /// how many times it was ended.
    fn around(&self) -> (bool, bool, u32, usize) {
        let facts = self.world.facts();
        (facts.enabled, facts.running, facts.stops, facts.done.iter().filter(|done| **done != "write").count())
    }

    pub(super) fn look_over(&mut self) -> State {
        let press = self.window.click();
        self.world.order_begins();
        let state = self.setup.look_over(press.click, &mut heard(&self.world, press, &mut |_| {}));
        self.check(press, state)
    }

    pub(super) fn erase(&mut self) -> Result<(), String> {
        self.world.order_begins();
        self.setup.erase()
    }

    /// The switch off, and carried out.
    pub(super) fn off(&mut self) -> State {
        self.window.off();
        self.turned_off()
    }

    pub(super) fn turned_off(&mut self) -> State {
        self.world.order_begins();
        let press = Press { click: Click::NONE, times_off: self.world.times_off() };
        let state = self.setup.turned_off();
        self.check(press, state)
    }

    /// Nothing was done without a word, and nothing lives on after an off
    /// that came before or during the order.
    fn check(&mut self, press: Press, state: State) -> State {
        let times_off = self.world.times_off();
        self.question = match &state {
            State::Confirming(consent) => {
                if self.question.as_ref().is_none_or(|(number, ..)| *number != consent.revision) {
                    self.world.unasked();
                }
                let up = self.question.take().filter(|(number, ..)| *number == consent.revision).map(|(.., asked)| asked);
                Some((consent.revision, consent.asks.clone(), up.unwrap_or(press.times_off)))
            }
            _ => None,
        };
        let facts = self.world.facts();
        assert!(facts.wrong.is_empty(), "{:?} after {:?}", facts.wrong, facts.done);
        let on = facts.kept.get(crate::ON).is_some_and(|kept| kept == "true");
        // Late for an off, and nobody wanted Moods again since.
        let late = press.times_off != times_off && self.wanted != times_off;
        if late {
            assert!(!on || facts.fail_saving, "the switch is on after an off: {state:?} after {:?}", facts.done);
            assert!(matches!(state, State::Off | State::Stopped { why: Why::Saving, .. }), "{state:?} was handed over after an off: {:?}", facts.done);
        }
        // Nobody turned off what was never on: that plugin is the listener's.
        if late || state == State::Off && self.window.will.on() == Some(false) {
            assert!(!facts.running, "it was left running: {state:?} after {:?}", facts.done);
            assert!(facts.download.is_none(), "its download goes on: {:?}", facts.done);
        }
        drop(facts);
        state
    }
}

/// What the window hears on the way: nothing, once the click is late.
fn heard<'a>(world: &'a World, press: Press, tell: &'a mut dyn FnMut(&State)) -> impl FnMut(&State) + 'a {
    move |state| {
        assert_eq!(press.times_off, world.times_off(), "{state:?} was told after an off");
        tell(state);
    }
}

pub(super) fn question(state: State) -> Consent {
    match state {
        State::Confirming(consent) => consent,
        other => panic!("nothing was asked: {other:?}"),
    }
}

/// Turns Moods on, saying yes to what is asked.
pub(super) fn say_yes(chilpa: &mut Chilpa) -> State {
    question(chilpa.on());
    chilpa.yes()
}
