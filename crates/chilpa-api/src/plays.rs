//! The plays the facade has asked of the player and not yet seen end.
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
//! took the output over (`ledger.rs`).

pub(crate) mod face;
pub(crate) mod ledger;

use std::collections::VecDeque;

use chilpa_core::launch::{LaunchHandle, LaunchSpec};

use face::{Cards, Face};
use ledger::{Ledger, Written};

use crate::{Chilpa, InProgress};

/// What became of a play. It starts as the one in front of the window and
/// leaves that once, for one of the others.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fate {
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
pub(crate) enum Replaced {
    /// Somebody chose another track: what was left was left by choice.
    Track,
    /// The same track goes on at another output, as the play `by`.
    Output { by: u64 },
}

/// Why the player was told to stop, when it was us who told it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Relaunch {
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
pub(crate) struct Play {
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
    /// How many times the listener asked for the next track and no track it
    /// went to is known of: an output that changes now starts that far on.
    pub ahead: usize,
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
    pub ledger: Ledger<InProgress>,
    /// What names its tracks, as it was when the play was launched.
    pub cards: Cards,
}

/// The plays not yet seen to end, oldest first. At most one is in front of
/// the window, and it is the newest.
#[derive(Default)]
pub(crate) struct Plays(VecDeque<Play>);

impl Plays {
    pub fn get(&self, id: u64) -> Option<&Play> {
        self.0.iter().find(|play| play.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Play> {
        self.0.iter_mut().find(|play| play.id == id)
    }

    /// The play in front of the window.
    pub fn current(&self) -> Option<&Play> {
        self.0.back().filter(|play| play.fate == Fate::Current)
    }

    fn current_mut(&mut self) -> Option<&mut Play> {
        self.0.back_mut().filter(|play| play.fate == Fate::Current)
    }

    /// The listener skipped ahead in the play in front of the window: it
    /// waits for audio again.
    pub fn skipped(&mut self) {
        if let Some(play) = self.current_mut() {
            play.waiting = true;
            play.fresh = false;
            play.ahead += 1;
        }
    }

    /// How many tracks on the listener asked to be, past the one in front of
    /// the window.
    pub fn ahead(&self) -> usize {
        self.current().map_or(0, |play| play.ahead)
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
    pub fn push(&mut self, id: u64, from: usize, epoch: u64, cards: Cards) {
        self.0.push_back(Play { id, handle: None, epoch, from, started: false, waiting: true, ahead: 0, fresh: false, sounded: false, passed: false, fate: Fate::Current, ledger: Ledger::default(), cards });
    }

    fn take(&mut self, id: u64) -> Option<Play> {
        let at = self.0.iter().position(|play| play.id == id)?;
        self.0.remove(at)
    }

    fn oldest(&self) -> Option<u64> {
        self.0.front().map(|play| play.id)
    }
}

impl Chilpa {
    /// A launch went out as the play `id`, from `from` in the queue. The
    /// play that was in front of the window leaves it for this one.
    pub(crate) fn launched(&mut self, id: u64, from: usize, why: Relaunch) {
        let replaced = match why {
            Relaunch::Output => Replaced::Output { by: id },
            Relaunch::Track | Relaunch::Ahead => Replaced::Track,
        };
        self.plays.retire(Fate::Replaced(replaced));
        // The cards in front of the window now are this play's from here on.
        let cards = Cards { search: self.search.playing.clone(), entry: self.sounding_card() };
        self.plays.push(id, from, self.rows.epoch, cards);
        self.launch_counted();
    }

    /// Asks the player for a play and puts it in front of the window. The
    /// player tells every play before it to stop for this one.
    pub(crate) fn launch(&mut self, spec: LaunchSpec, from: usize, why: Relaunch) {
        let Some(player) = &self.player else { return };
        // Before the player hears of it: its first open is the listener's.
        if let Some(openers) = &self.sources.openers { openers.listener_asked(true); }
        let handle = player.launch(spec);
        let id = handle.id().get();
        self.launched(id, from, why);
        if let Some(play) = self.plays.get_mut(id) {
            play.handle = Some(handle);
        }
    }

    /// The play in front of the window, as the player holds it: what is
    /// asked through it reaches that play and no other.
    pub(crate) fn current_launch(&self) -> Option<&LaunchHandle> {
        self.plays.current().and_then(|play| play.handle.as_ref())
    }

    /// Whether the play is in front of the window, launched on the rows that
    /// stand: what it says of a position is about the track the window has
    /// there.
    pub(crate) fn play_shown(&self, id: u64) -> bool {
        self.plays.get(id).is_some_and(|play| play.fate == Fate::Current && play.epoch == self.rows.epoch)
    }

    /// How a track of the play `id` is shown and logged: by its file and by
    /// the cards of its own play.
    pub(crate) fn face_of(&mut self, id: u64, path: &std::path::Path, tags: Option<&chilpa_tags::Tags>, artwork: Option<&std::path::Path>) -> Face {
        let address = path.display().to_string();
        let shelved = self.library().and_then(|lib| lib.shelved(&address).ok().flatten());
        let none = Cards::default();
        let cards = self.plays.get(id).map_or(&none, |play| &play.cards);
        face::face(path, tags, artwork, shelved.as_ref(), cards, &self.catalog)
    }

    /// Writes a listen the ledger closed. `shown` is whether its play is in
    /// front of the window: only then is a failure to save it said there.
    pub(crate) fn record(&mut self, written: Written<InProgress>, shown: bool) {
        let Written { mut listen, skipped } = written;
        // The count it was closed with may be the one that makes it count.
        crate::scrobble::if_heard(self.scrobbler.as_ref(), &mut listen);
        crate::servers::report::if_heard(self.servers.reporter.as_ref(), &mut listen);
        self.record_listen(listen, skipped, shown);
    }

    /// The play said its last: what it still holds is written, or handed to
    /// the play that took its output over, or to the receiver its player
    /// was handed to, and it is forgotten.
    pub(crate) fn settle_play(&mut self, id: u64, shown: bool) {
        let Some(mut play) = self.plays.take(id) else { return };
        let heir = match play.fate {
            Fate::Replaced(Replaced::Output { by }) => self.plays.get(by).map(|_| by),
            _ => None,
        };
        let receiver = play.fate == Fate::Abandoned;
        let settled = play.ledger.terminal(play.fate, heir.is_some() || receiver);
        for written in settled.written {
            self.record(written, shown);
        }
        match (settled.handed, heir) {
            (Some(listen), Some(by)) => {
                let left = self.plays.get_mut(by).and_then(|heir| heir.ledger.carry(listen));
                if let Some(left) = left {
                    self.record(left, false);
                }
            }
            // Picked up if the receiver takes the same track, and written
            // otherwise as a transfer, the music having gone on there.
            (Some(listen), None) => self.carry_to_receiver(Written { listen, skipped: false }),
            (None, _) => {}
        }
    }

    /// Settles every play that is left, oldest first, as if each had said
    /// its last: nothing more will be read from the player.
    pub(crate) fn settle_plays(&mut self) {
        while let Some(id) = self.plays.oldest() {
            self.settle_play(id, false);
        }
    }

    /// Takes the player out of the facade, which nothing else does, with
    /// every play settled as it returns: nothing is read from it afterwards.
    ///
    /// Drained, the player is closed first, so each of its plays has said
    /// how it ended and all of it is read. Abandoned, the player goes on to
    /// whoever takes it: the play in front of the window leaves as abandoned,
    /// the player is told to stop, and what it has said so far is read once
    /// more. That read is the cut. What a play still holds after it is
    /// settled with what is known: the listen of a track stopped there, or
    /// nobody closed, goes to the receiver with the count of its last
    /// progress, unless it was already known to have broken. The receiver
    /// picks it up if it takes the same track, and writes it as a transfer
    /// otherwise. Whatever the player says after the cut is lost: a track
    /// that breaks or a device that fails in that last moment is a transfer
    /// too.
    pub(crate) fn retire_player(&mut self, how: Leaving) -> Option<chilpa_core::player::Player> {
        let mut player = self.player.take()?;
        match how {
            Leaving::Drained => {
                self.listen.pending = None;
                player.shutdown();
            }
            Leaving::Abandoned => {
                self.plays.retire(Fate::Abandoned);
                player.stop();
            }
        }
        self.leave_plays(player.poll_tagged());
        (how == Leaving::Abandoned).then_some(player)
    }

    /// The last a player says of its plays, and then whatever they still
    /// hold, oldest first, as if each had said how it ended.
    pub(crate) fn leave_plays(&mut self, last: Vec<(u64, chilpa_core::player::PlayerEvent)>) {
        for (play, event) in last {
            self.apply_player_event(play, event, &mut false);
        }
        self.settle_plays();
    }
}

/// How a player leaves the facade.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Leaving {
    /// It is closed and everything it said is read.
    Drained,
    /// It goes on somewhere else, with what plays still playing.
    Abandoned,
}
