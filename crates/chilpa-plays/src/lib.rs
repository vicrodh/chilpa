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
    /// From the start or its place, on another output: the track a Next
    /// goes to, asked before the window heard of it, or the one whose output
    /// did not open. A listen on its way goes on if the track is its own,
    /// and what was paused stays paused.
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
    /// How many times the listener pressed Next in it that the window has
    /// seen nothing come of: what is shown is still the track they left.
    pub unanswered: usize,
    pub fate: Fate,
    pub ledger: Ledger<L>,
    /// What names its tracks, as it was when the play was launched.
    pub cards: C,
}

impl<L, C> Play<L, C> {
    /// A track of it started in front of the window. `went_on` is whether
    /// that one is not the first the play was asked for, which the window
    /// shows since then: that one is no answer to a Next. Started `paused`,
    /// the play waits for the listener now.
    pub fn began(&mut self, went_on: bool, paused: bool) {
        if went_on { self.unanswered = self.unanswered.saturating_sub(1); }
        self.started = true;
        self.fresh = true;
        self.sounded = false;
        self.passed = false;
        self.waiting &= !paused;
    }

    /// Audio of it went out in front of the window. Of a track that started
    /// since the listener last asked, it is what they asked for: the player
    /// holds no Next, as two may be taken as one.
    pub fn sounds(&mut self) {
        self.sounded = true;
        self.waiting &= !self.fresh;
        if self.fresh { self.unanswered = 0; }
    }

    /// The player passed over a track of it in front of the window. Going
    /// past it is one of the Next asked for, and the player dropped the
    /// others with it.
    pub fn passed_over(&mut self) {
        self.passed = true;
        self.unanswered = self.unanswered.min(1);
    }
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
            play.unanswered += 1;
        }
    }

    /// The listener left the track in front of the window with a Next, and
    /// the player goes away before it says so: the listen of that track is
    /// not cut short. A play that took the output over and has started
    /// nothing plays the track of the one it took it from.
    pub fn leave_with_next(&mut self) {
        let mut at = self.current().map(|play| play.id);
        while let Some(id) = at {
            let Some(play) = self.get_mut(id) else { return };
            play.unanswered = 0;
            if play.ledger.leave_with_next() { return; }
            at = self.0.iter().find(|play| play.fate == Fate::Replaced(Replaced::Output { by: id })).map(|play| play.id);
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
        self.0.push_back(Play { id, handle: None, epoch, from, started: false, waiting: true, fresh: false, sounded: false, passed: false, unanswered: 0, fate: Fate::Current, ledger: Ledger::default(), cards });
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    struct Listen {
        path: PathBuf,
        left: bool,
    }

    impl Heard for Listen {
        fn path(&self) -> &Path { &self.path }
        fn set_frames(&mut self, _: u64) {}
        fn leave_with_next(&mut self) { self.left = true; }
        fn left_with_next(&self) -> bool { self.left }
    }

    /// Plays with `1` in front, its first track asked for.
    fn asked() -> Plays<Listen, ()> {
        let mut plays = Plays::default();
        plays.push(1, 0, 1, ());
        plays
    }

    /// The same with that track heard.
    fn heard() -> Plays<Listen, ()> {
        let mut plays = asked();
        let play = plays.get_mut(1).unwrap();
        play.began(false, false);
        play.ledger.open(1, listen());
        play.sounds();
        plays
    }

    fn listen() -> Listen {
        Listen { path: "/a".into(), left: false }
    }

    fn unanswered(plays: &Plays<Listen, ()>) -> usize {
        plays.current().unwrap().unanswered
    }

    #[test]
    fn a_next_is_answered_by_the_track_that_starts_and_two_by_its_audio() {
        let mut plays = heard();
        plays.skipped();
        plays.skipped();
        plays.get_mut(1).unwrap().sounds();
        assert_eq!(unanswered(&plays), 2, "what sounds is the track they left");
        plays.get_mut(1).unwrap().began(true, false);
        assert_eq!(unanswered(&plays), 1);
        plays.get_mut(1).unwrap().sounds();
        assert_eq!(unanswered(&plays), 0, "the player took both as one");
        plays.get_mut(1).unwrap().began(true, false);
        assert_eq!(unanswered(&plays), 0, "one that comes by itself answers nothing");
    }

    #[test]
    fn the_first_track_of_a_play_is_no_answer_until_it_sounds() {
        let mut plays = asked();
        plays.skipped();
        plays.get_mut(1).unwrap().began(false, false);
        assert_eq!(unanswered(&plays), 1);
        plays.get_mut(1).unwrap().sounds();
        assert_eq!(unanswered(&plays), 0, "the player dropped it");
    }

    #[test]
    fn a_track_passed_over_leaves_one_next_at_most() {
        let mut plays = asked();
        plays.get_mut(1).unwrap().passed_over();
        assert_eq!(unanswered(&plays), 0, "nobody asked");
        for _ in 0..3 { plays.skipped(); }
        plays.get_mut(1).unwrap().passed_over();
        assert_eq!(unanswered(&plays), 1);
    }

    #[test]
    fn a_next_marks_the_listen_of_the_track_moved_here_and_not_of_one_left_by_choice() {
        for (fate, left) in [(Fate::Replaced(Replaced::Output { by: 2 }), true), (Fate::Replaced(Replaced::Track), false), (Fate::Stopped, false)] {
            let mut plays = heard();
            plays.retire(fate);
            plays.push(2, 0, 1, ());
            plays.skipped();
            plays.leave_with_next();
            assert_eq!(plays.get(1).unwrap().ledger.newest().unwrap().left, left, "{fate:?}");
            assert_eq!(unanswered(&plays), 0);
        }
    }

    #[test]
    fn a_next_marks_the_newest_track_only() {
        let mut plays = heard();
        plays.retire(Fate::Replaced(Replaced::Output { by: 2 }));
        plays.push(2, 0, 1, ());
        plays.get_mut(2).unwrap().ledger.open(1, listen());
        plays.skipped();
        plays.leave_with_next();
        assert!(plays.get(2).unwrap().ledger.newest().unwrap().left);
        assert!(!plays.get(1).unwrap().ledger.newest().unwrap().left);
    }
}
