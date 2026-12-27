//! Whether the listener wants Moods on, now.
//!
//! What they say is told apart by when they said it, not by when somebody
//! gets to it: every click takes a number at the moment of the click, and
//! turning Moods off takes the word from every number before its own. That is
//! why off wins over whatever was asked before it, in whichever order the two
//! are carried out.

use crate::prefs::{flag, Store, ON};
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
/// `Setup`. Nothing here waits for the plugin or the network, so the window
/// may call it.
pub struct Will {
    store: Arc<dyn Store>,
    known: Mutex<Known>,
}

struct Known {
    clicks: u64,
    /// The last click that turned Moods off. Those up to it no longer stand.
    off: u64,
    /// `None` when the switch was never touched, which is not off: whoever had
    /// the plugin on before Moods had a switch finds it on.
    on: Option<bool>,
    /// It is off, and the store may still say on.
    unsaved: bool,
}

impl Will {
    pub fn new(store: Arc<dyn Store>) -> Self {
        let on = match store.read(ON).as_deref() {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        };
        Self { store, known: Mutex::new(Known { clicks: 0, off: 0, on, unsaved: false }) }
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
    /// here on, even when it could not be saved. What is running is ended by
    /// `Setup::turned_off`, to be called after this one.
    pub fn turn_off(&self) -> Result<(), String> {
        let mut known = self.known();
        known.clicks += 1;
        known.off = known.clicks;
        self.save_off(&mut known)
    }

    /// Whether Moods was not turned off since that click. A state that comes
    /// with its answer is not worth showing otherwise.
    pub fn stands(&self, click: Click) -> bool {
        click.0 > self.known().off
    }

    /// Turns the switch on for a click that still stands, or answers `false`.
    pub(crate) fn turn_on(&self, click: Click) -> Result<bool, String> {
        let mut known = self.known();
        if click.0 <= known.off {
            return Ok(false);
        }
        if known.on != Some(true) {
            self.store.write(ON, flag(true))?;
            known.on = Some(true);
            known.unsaved = false;
        }
        Ok(true)
    }

    /// Has the switch off without a click for it, so that one waiting to be
    /// carried out still stands: when a question is declined, and to save an
    /// off that could not be saved. One never touched stays untouched.
    pub(crate) fn leave_off(&self) -> Result<(), String> {
        let mut known = self.known();
        if known.on != Some(true) && !known.unsaved {
            return Ok(());
        }
        self.save_off(&mut known)
    }

    fn save_off(&self, known: &mut Known) -> Result<(), String> {
        known.on = Some(false);
        known.unsaved = true;
        self.store.write(ON, flag(false))?;
        known.unsaved = false;
        Ok(())
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::World;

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
        will.turn_off().unwrap();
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
        assert!(will.turn_off().is_err());
        assert_eq!(will.on(), Some(false), "it is off all the same");
        assert!(will.leave_off().is_err());
        world.facts().fail_saving = false;
        will.leave_off().unwrap();
        assert_eq!(world.kept(ON).as_deref(), Some("false"));
    }

    #[test]
    fn what_a_question_turned_on_is_taken_back_without_silencing_a_later_click() {
        let world = World::new();
        let will = will(&world);
        will.leave_off().unwrap();
        assert_eq!(world.kept(ON), None, "nothing to take back leaves no trace");
        will.turn_on(will.click()).unwrap();
        let waiting = will.click();
        will.leave_off().unwrap();
        assert_eq!(will.on(), Some(false));
        assert!(will.stands(waiting));
    }
}
