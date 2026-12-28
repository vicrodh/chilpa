//! What the threads behind Moods leave for the window, which only looks: no
//! lock here is held while anybody waits for a disk, a plugin or the network.

use crate::setup::State;
use crate::will::Click;
use chilpa_sonic::{Pace, Scope, Standing, State as Pass};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// What the thread that sets Moods up has the window do with the passes,
/// which are the window's. Each comes with the scope and the speed chosen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Want {
    /// Moods was turned on: everything goes on, and what turning it off
    /// stopped as well.
    Begin,
    /// Goes on with what was left, and with nothing the listener stopped.
    GoOn,
    /// The plugin is back: what stopped for want of it goes on, and what
    /// failed is left alone. `more` when there is something nobody asked to
    /// hear yet.
    Back { more: bool },
    /// Something was added to the library.
    Grew,
    /// Another scope was chosen: what runs gives way to it.
    Scope,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Order {
    pub(crate) want: Want,
    pub(crate) scope: Scope,
    pub(crate) pace: Pace,
    /// The listener has stopped the passes this many times. One from before
    /// they last did is not carried out.
    pub(crate) stops: u64,
}

/// What was read in the library.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Read {
    pub(crate) standing: Standing,
    pub(crate) bytes: u64,
}

#[derive(Default)]
pub(crate) struct Seen {
    pub(crate) setup: Option<(Click, State)>,
    pub(crate) read: Option<Read>,
    /// The library could not be read the last time.
    pub(crate) unread: bool,
    pub(crate) orders: Vec<Order>,
    /// Moods is ready for the first time since a question, and what that one
    /// promised is to be done.
    pub(crate) began: bool,
    /// Times the listener stopped the passes, or had them go on.
    pub(crate) stops: u64,
    /// What they did last with the passes: `Some(true)` had them go on,
    /// `Some(false)` stopped them. The library is told on a thread, and may be
    /// read before it knows.
    pub(crate) goes: Option<bool>,
    /// Everything learned is being deleted.
    pub(crate) forgetting: bool,
    /// Why what was asked last could not be done, until something else is.
    pub(crate) trouble: String,
    /// A pass has the library open.
    pub(crate) open: bool,
    /// How many times any of this changed.
    pub(crate) revision: u64,
    /// What was read is not what the library says now.
    pub(crate) stale: bool,
}

impl Seen {
    /// Shows at once what the listener did, before the library says it.
    pub(crate) fn told(&mut self, goes: bool) {
        self.goes = Some(goes);
        self.stale = true;
        if let Some(read) = &mut self.read {
            read.standing.state = if goes { Pass::Interrupted } else { Pass::Paused };
        }
    }

    /// What turning Moods off paused goes on. It leaves alone whatever is not
    /// paused, for there may be nothing left to hear.
    pub(crate) fn freed(&mut self) {
        self.goes = Some(true);
        self.stale = true;
        if let Some(read) = self.read.as_mut().filter(|read| read.standing.state == Pass::Paused) {
            read.standing.state = Pass::Interrupted;
        }
    }

    /// Takes what was read, but for what the library does not know yet.
    pub(crate) fn take(&mut self, mut read: Read) {
        let behind = match self.goes {
            Some(true) => read.standing.state == Pass::Paused,
            Some(false) => !matches!(read.standing.state, Pass::Paused | Pass::Finished),
            None => false,
        };
        if behind {
            read.standing.state = if self.goes == Some(true) { Pass::Interrupted } else { Pass::Paused };
            self.stale = true;
        }
        self.read = Some(read);
    }
}

#[derive(Default)]
pub(crate) struct Board {
    seen: Mutex<Seen>,
    closed: Condvar,
}

impl Board {
    pub(crate) fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn change(&self, change: impl FnOnce(&mut Seen)) {
        let mut seen = self.seen();
        change(&mut seen);
        seen.revision += 1;
    }

    pub(crate) fn set_open(&self, open: bool) {
        let mut seen = self.seen();
        if seen.open != open {
            seen.open = open;
            self.closed.notify_all();
        }
    }

    /// Waits until no pass has the library open. `false` when one still does
    /// after `limit`.
    pub(crate) fn wait_closed(&self, limit: Duration) -> bool {
        let seen = self.closed.wait_timeout_while(self.seen(), limit, |seen| seen.open).unwrap_or_else(|poisoned| poisoned.into_inner());
        !seen.0.open
    }
}
