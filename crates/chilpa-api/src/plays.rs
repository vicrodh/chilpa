//! The facade's side of the plays it asked of the player (`chilpa-plays`):
//! how one goes out, what of it reaches the window, the library and the
//! services, and how a player leaves with the plays it had.

pub(crate) mod face;

pub(crate) use chilpa_plays::{ledger, Fate, Leaving, Relaunch, Replaced};

use chilpa_core::launch::{LaunchHandle, LaunchSpec};

use face::{Cards, Face};
use ledger::Written;

use crate::{Chilpa, InProgress};

/// The plays not yet seen to end, with their listens and their cards.
pub(crate) type Plays = chilpa_plays::Plays<InProgress, Cards>;

impl Chilpa {
    /// A launch went out as the play `id`, from `from` in the queue. The
    /// play that was in front of the window leaves it for this one.
    pub(crate) fn launched(&mut self, id: u64, from: usize, why: Relaunch) {
        let replaced = match why {
            // The track a Next went to may have started there unread: its
            // listen goes on in this one, and that of the track that was
            // left is written as this one starts another.
            Relaunch::Output | Relaunch::Ahead => Replaced::Output { by: id },
            Relaunch::Track => Replaced::Track,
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

    /// The player is about to be taken away. The track the listener asked
    /// for with Next and the window has not heard of, or none: what goes on
    /// is that one, and the one in front was left with that Next, so an
    /// episode keeps its place and the listen is not cut short.
    pub(crate) fn leave_for_next(&mut self) -> Option<usize> {
        let target = self.track_asked_for()?;
        self.keep_place(true);
        self.plays.leave_with_next();
        Some(target)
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
