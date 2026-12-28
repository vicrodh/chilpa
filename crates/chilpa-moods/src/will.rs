//! Whether the listener wants Moods on, now.
//!
//! What they say is told apart by when they said it, not by when somebody
//! gets to it: every click takes a number at the moment of the click, and
//! turning Moods off takes the word from every number before its own. That is
//! why off wins over whatever was asked before it, in whichever order the two
//! are carried out.

use crate::prefs::{flag, Prefs, Store, ON};
use std::sync::{Arc, Mutex, MutexGuard};

/// One thing the listener did, by when. It is taken where the click lands and
/// goes with the order to whoever carries it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Click(u64);

impl Click {
    /// Before anything was clicked: it never stands.
    pub(crate) const NONE: Click = Click(0);
}

/// The one owner of the switch. One per Chilpa, shared by the window and by
/// `Setup`.
///
/// What the listener wants holds from the click, before the disk knows of it:
/// `click`, `turn_off`, `stands` and `on` wait for nothing, so the window may
/// call them. What it wants last is what ends up saved, whoever saves it.
pub struct Will {
    store: Arc<dyn Store>,
    known: Mutex<Known>,
    /// Whoever writes holds this, and only this, while it waits for the disk.
    writing: Mutex<()>,
}

struct Known {
    clicks: u64,
    /// The last click that turned Moods off. Those up to it no longer stand.
    off: u64,
    /// The last time the listener took back in Plugins what they had said yes
    /// to. A yes from before it is not one any more.
    taken_back: u64,
    /// `None` when the switch was never touched, which is not off: whoever had
    /// the plugin on before Moods had a switch finds it on.
    on: Option<bool>,
    /// What the store says, as far as is known.
    kept: Option<bool>,
}

impl Will {
    pub fn new(store: Arc<dyn Store>) -> Self {
        let on = match store.read(ON).as_deref() {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        };
        Self { store, known: Mutex::new(Known { clicks: 0, off: 0, taken_back: 0, on, kept: on }), writing: Mutex::new(()) }
    }

    pub fn prefs(&self) -> Prefs {
        Prefs::new(self.store.clone())
    }

    /// Whether the switch is on.
    pub fn on(&self) -> Option<bool> {
        self.known().on
    }

    /// Numbers a click that is not for turning Moods off. `Chilpa` opening
    /// takes one too, for `Setup::resume`.
    pub fn click(&self) -> Click {
        let mut known = self.known();
        known.clicks += 1;
        Click(known.clicks)
    }

    /// The listener wants Moods off: the one way to say so. It holds from
    /// here on, saved or not. `save` is to be called after it, off the
    /// window's thread, and `Setup::turned_off` to end what runs.
    pub fn turn_off(&self) {
        let mut known = self.known();
        known.clicks += 1;
        known.off = known.clicks;
        known.on = Some(false);
    }

    /// Whether Moods was not turned off since that click. A state that comes
    /// with its answer is not worth showing otherwise.
    pub fn stands(&self, click: Click) -> bool {
        click.0 > self.known().off
    }

    /// The listener withdrew the plugin's approval or removed it in Plugins:
    /// what they had said yes to before does not count any more.
    pub fn take_back(&self) {
        let mut known = self.known();
        known.clicks += 1;
        known.taken_back = known.clicks;
    }

    /// Whether a yes said with that click still counts.
    pub(crate) fn said(&self, click: Click) -> bool {
        let known = self.known();
        click.0 > known.off.max(known.taken_back)
    }

    /// The switch as it is now is not saved.
    pub fn unsaved(&self) -> bool {
        let known = self.known();
        known.on != known.kept
    }

    /// Saves the switch as it is now, where it is not saved. It waits for the
    /// disk, and for whoever is writing already.
    pub fn save(&self) -> Result<(), String> {
        let _writing = self.writing.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            let on = {
                let known = self.known();
                if known.on == known.kept {
                    return Ok(());
                }
                known.on
            };
            // One that is as if it was never touched is kept empty.
            self.store.write(ON, on.map_or("", flag))?;
            self.known().kept = on;
        }
    }

    /// Turns the switch on for a click that still stands, or answers `false`.
    /// One that could not be saved is not on.
    pub(crate) fn turn_on(&self, click: Click) -> Result<bool, String> {
        let before = {
            let mut known = self.known();
            if click.0 <= known.off {
                return Ok(false);
            }
            std::mem::replace(&mut known.on, Some(true))
        };
        let saved = self.save();
        let mut known = self.known();
        if click.0 <= known.off {
            return Ok(false);
        }
        if saved.is_err() {
            known.on = before;
        }
        saved.map(|()| true)
    }

    /// Has the switch as a declined question found it, without silencing a
    /// click that waits to be carried out. One turned off since stays off.
    pub(crate) fn put_back(&self, before: Option<bool>) -> Result<(), String> {
        {
            let mut known = self.known();
            if known.on == Some(true) {
                known.on = before;
            }
        }
        self.save()
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::World;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::time::Duration;

    fn will(world: &Arc<World>) -> Will {
        Will::new(world.clone())
    }

    #[test]
    fn off_takes_the_word_from_every_click_before_it_and_from_none_after() {
        let world = World::new();
        let will = will(&world);
        assert_eq!(will.on(), None, "never touched is not off");
        let before = will.click();
        assert!(will.stands(before));
        will.turn_off();
        will.save().unwrap();
        let after = will.click();
        assert!(!will.stands(before) && will.stands(after));
        assert_eq!(will.turn_on(before), Ok(false));
        assert_eq!((will.on(), world.kept(ON).as_deref()), (Some(false), Some("false")));
        assert_eq!(will.turn_on(after), Ok(true));
        assert_eq!((will.on(), world.kept(ON).as_deref()), (Some(true), Some("true")));
        assert!(!will.stands(Click::NONE));
    }

    #[test]
    fn an_off_that_could_not_be_saved_holds_and_is_saved_later() {
        let world = World::new();
        let will = will(&world);
        assert_eq!(will.turn_on(will.click()), Ok(true));
        world.facts().fail_saving = true;
        will.turn_off();
        assert!(will.save().is_err() && will.unsaved());
        assert_eq!(will.on(), Some(false), "it is off all the same");
        world.facts().fail_saving = false;
        will.save().unwrap();
        assert!(!will.unsaved());
        assert_eq!(world.kept(ON).as_deref(), Some("false"));
    }

    #[test]
    fn an_on_that_could_not_be_saved_leaves_the_switch_as_it_was() {
        let world = World::new();
        let will = will(&world);
        world.facts().fail_saving = true;
        assert!(will.turn_on(will.click()).is_err());
        assert_eq!((will.on(), will.unsaved()), (None, false));
        will.turn_off();
        assert!(will.turn_on(will.click()).is_err());
        assert_eq!((will.on(), will.unsaved()), (Some(false), true), "the off is still to be saved");
    }

    #[test]
    fn what_a_question_turned_on_is_taken_back_without_silencing_a_later_click() {
        let world = World::new();
        let will = will(&world);
        will.put_back(None).unwrap();
        assert_eq!(world.kept(ON), None, "nothing to take back leaves no trace");
        will.turn_on(will.click()).unwrap();
        let waiting = will.click();
        will.put_back(None).unwrap();
        assert_eq!((will.on(), Will::new(world.clone()).on()), (None, None), "never touched, not off");
        assert!(will.stands(waiting));
        will.turn_on(waiting).unwrap();
        will.turn_off();
        will.put_back(None).unwrap();
        assert_eq!(will.on(), Some(false), "an off since then is not undone");
    }

    /// A store whose writes wait to be let through.
    struct Slow {
        kept: Mutex<Vec<String>>,
        begun: Mutex<Sender<()>>,
        let_through: Mutex<Receiver<()>>,
    }

    impl Store for Slow {
        fn read(&self, _: &str) -> Option<String> {
            None
        }

        fn write(&self, _: &str, value: &str) -> Result<(), String> {
            self.begun.lock().unwrap().send(()).unwrap();
            self.let_through.lock().unwrap().recv().unwrap();
            self.kept.lock().unwrap().push(value.into());
            Ok(())
        }
    }

    #[test]
    fn a_click_waits_for_no_disk_and_the_last_order_is_the_one_saved() {
        const LONG: Duration = Duration::from_secs(10);
        let (begun, begins) = channel();
        let (go, let_through) = channel();
        let store = Arc::new(Slow { kept: Mutex::default(), begun: Mutex::new(begun), let_through: Mutex::new(let_through) });
        let will = Arc::new(Will::new(store.clone()));
        let on = std::thread::spawn({
            let will = will.clone();
            move || will.turn_on(will.click())
        });
        begins.recv_timeout(LONG).unwrap();
        let (done, answered) = channel();
        std::thread::spawn({
            let will = will.clone();
            move || {
                let click = will.click();
                will.turn_off();
                done.send((will.stands(click), will.on())).unwrap();
            }
        });
        let answer = answered.recv_timeout(LONG);
        let saver = std::thread::spawn({
            let will = will.clone();
            move || will.save()
        });
        go.send(()).unwrap();
        go.send(()).unwrap();
        assert_eq!(answer.expect("a click waited for the disk"), (false, Some(false)));
        assert_eq!(on.join().unwrap(), Ok(false), "it was turned off meanwhile");
        saver.join().unwrap().unwrap();
        assert_eq!(*store.kept.lock().unwrap(), ["true", "false"]);
        assert!(!will.unsaved());
    }
}
