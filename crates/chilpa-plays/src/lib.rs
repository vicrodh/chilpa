//! What was launched, what was said of it, and the listens it opened.
//!
//! The plays that were asked of the player and not yet seen end.
//!
//! Starting another play does not wait for the old one: it is told to stop
//! and the new one is queued behind it, so what the old play said last -- a
//! track it passed over, a track that started, how it ended -- is often read
//! after the new launch went out. Every event carries the number of the play
//! that said it, and every play ends with one event, the ones that never
//! started too. So each play is kept here from its launch to that event,
//! with what became of it and the listens it opened.
//!
//! Two things follow from what became of a play. What it says reaches the
//! window only while it is the one in front of it: a failure of an old play
//! is not the new one's, its end is not the new queue running out, and a
//! track it started is not what plays now. And the listens it opened are
//! settled by it, whatever plays now: written, or handed to the play that
//! took the output over (`ledger`).
//!
//! Nothing here plays, writes or shows: what a listen is and the cards that
//! name the tracks of a play are whoever keeps the plays to say.

pub mod ledger;

use std::collections::VecDeque;

use chilpa_core::launch::LaunchHandle;

use ledger::{Heard, Ledger};

/// What became of a play. It starts as the one in front of the window and
/// leaves that once, for one of the others.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fate {
    /// The play in front of the window.
    Current,
    /// Another play took its place.
    Replaced(Replaced),
    /// The listener stopped it, or nothing was left to play.
    Stopped,
    /// Its player was handed away with it still playing, to a receiver
    /// that goes on with the track: the listen of the track goes with it.
    Abandoned,
}

/// Why a play was replaced.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Replaced {
    /// Somebody chose another track: what was left was left by choice.
    Track,
    /// The same track goes on at another output, as the play `by`.
    Output { by: u64 },
}

/// Why the player was told to stop, when it was us who told it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Relaunch {
    /// Another track of the same queue: going back is the case. The one that
    /// was interrupted is a skip, because somebody chose to leave it.
    Track,
    /// The same track, on another output. Nobody skipped anything: the music
    /// is where it was and it is coming out somewhere else, so the
    /// interrupted stretch is dropped rather than logged as its own listen.
    Output,
    /// The track a Next went to, on another output: the output changed
    /// before the window heard of that track. The one left is a skip, and
    /// what was paused stays paused.
    Ahead,
}

/// One launch the player was asked for, until its last event is read.
pub struct Play<L, C> {
    pub id: u64,
    /// What reaches it in the player: its seek, its Next, its stop mark,
    /// its queue and its order. `None` for a play no player was asked for.
    pub handle: Option<LaunchHandle>,
    /// The count of the queue's rows it was launched on.
    pub epoch: u64,
    /// Where in the queue it was launched from.
    pub from: usize,
    /// Whether a track of it has started in front of the window.
    pub started: bool,
    /// Whether the listener waits for audio it asked for: from the launch,
    /// and from a Next asked through it, until a track of it that started
    /// after they asked sends audio out, or starts paused. A track the
    /// player starts and then skips for a Next it took late never sounds.
    pub waiting: bool,
    /// Whether a track of it started in front of the window since the
    /// listener last asked: audio before that is the track they left.
    pub fresh: bool,
    /// Whether the last track of it that started there sent audio out.
    pub sounded: bool,
    /// Whether the player passed over a track of it in front of the window
    /// since the last one that started there: it opens another the window
    /// has not heard of.
    pub passed: bool,
    pub fate: Fate,
    pub ledger: Ledger<L>,
    /// What names its tracks, as it was when the play was launched.
    pub cards: C,
}

/// The plays not yet seen to end, oldest first. At most one is in front of
/// the window, and it is the newest.
pub struct Plays<L, C>(VecDeque<Play<L, C>>);

impl<L, C> Default for Plays<L, C> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<L: Heard, C> Plays<L, C> {
    pub fn get(&self, id: u64) -> Option<&Play<L, C>> {
        self.0.iter().find(|play| play.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Play<L, C>> {
        self.0.iter_mut().find(|play| play.id == id)
    }

    /// The play in front of the window.
    pub fn current(&self) -> Option<&Play<L, C>> {
        self.0.back().filter(|play| play.fate == Fate::Current)
    }

    fn current_mut(&mut self) -> Option<&mut Play<L, C>> {
        self.0.back_mut().filter(|play| play.fate == Fate::Current)
    }

    /// The listener skipped ahead in the play in front of the window: it
    /// waits for audio again.
    pub fn skipped(&mut self) {
        if let Some(play) = self.current_mut() {
            play.waiting = true;
            play.fresh = false;
        }
    }

    /// Whether the play in front of the window waits for audio the listener
    /// asked for.
    pub fn waiting(&self) -> bool {
        self.current().is_some_and(|play| play.waiting)
    }

    /// Whether the player passed over a track of the play in front of the
    /// window and opens another the window has not heard of.
    pub fn passing(&self) -> bool {
        self.current().is_some_and(|play| play.passed)
    }

    /// Whether the listener waits for nothing: what they asked for sent
    /// audio out, or nothing plays in front of the window.
    pub fn settled(&self) -> bool {
        self.current().is_none_or(|play| !play.waiting && play.sounded)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether a listen is open, or waits to be picked up.
    pub fn listening(&self) -> bool {
        self.0.iter().any(|play| !play.ledger.is_empty())
    }

    /// The play in front of the window leaves it, as `fate`. What became of
    /// a play is said once: one that already left keeps what it was.
    pub fn retire(&mut self, fate: Fate) -> Option<u64> {
        let play = self.0.back_mut().filter(|play| play.fate == Fate::Current)?;
        play.fate = fate;
        Some(play.id)
    }

    /// A launch went out: it is the play in front of the window.
    pub fn push(&mut self, id: u64, from: usize, epoch: u64, cards: C) {
        self.0.push_back(Play { id, handle: None, epoch, from, started: false, waiting: true, fresh: false, sounded: false, passed: false, fate: Fate::Current, ledger: Ledger::default(), cards });
    }

    /// Takes the play out: it said its last.
    pub fn take(&mut self, id: u64) -> Option<Play<L, C>> {
        let at = self.0.iter().position(|play| play.id == id)?;
        self.0.remove(at)
    }

    /// The oldest play still kept.
    pub fn oldest(&self) -> Option<u64> {
        self.0.front().map(|play| play.id)
    }
}

/// How a player leaves the facade.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Leaving {
    /// It is closed and everything it said is read.
    Drained,
    /// It goes on somewhere else, with what plays still playing.
    Abandoned,
}
