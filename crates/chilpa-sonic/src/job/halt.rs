//! Who stops a pass. It only goes up: what the listener said is not undone by
//! Chilpa closing, or by a folder that goes first, before or after.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum By {
    Nobody,
    /// It leaves to go on another time: something else goes first, or Chilpa
    /// is closing.
    Chilpa,
    /// It waits for them.
    Listener,
}

pub(super) struct Halt(AtomicU8);

impl Halt {
    pub fn new() -> Self {
        Self(AtomicU8::new(By::Nobody as u8))
    }

    pub fn raise(&self, by: By) {
        self.0.fetch_max(by as u8, Ordering::SeqCst);
    }

    pub fn by(&self) -> By {
        match self.0.load(Ordering::SeqCst) {
            0 => By::Nobody,
            1 => By::Chilpa,
            _ => By::Listener,
        }
    }
}
