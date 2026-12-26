//! One use of a mixtape, from the press to the last of its items: what starts,
//! what goes in behind it, and what the listener is told.
//!
//! It holds no thread, no lock and no queue. Whoever has them is its `Player`,
//! which does what it is told and decides nothing.

use crate::model::ItemRef;
use crate::refs::{Found, Why};
use crate::run::{Run, Step};
use crate::words;
use std::collections::HashSet;

/// What was asked of a mixtape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    /// Its items in another order, each whole and in its own. It is of this
    /// use alone: neither the mixtape nor the player keeps it.
    Shuffle,
    Queue,
    Next,
    Later,
}

impl Action {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "play" => Self::Play,
            "shuffle" => Self::Shuffle,
            "queue" => Self::Queue,
            "next" => Self::Next,
            "later" => Self::Later,
            _ => return None,
        })
    }
}

/// What of some tracks stays out of a queue.
#[derive(Clone, Debug, Default)]
pub struct Sifted {
    /// What cannot be played now.
    pub refused: HashSet<String>,
    /// What the blacklist hides.
    pub hidden: HashSet<String>,
}

/// What became of a queue since it was marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It plays or is paused, here or on a receiver.
    Plays,
    /// It played to its end.
    RanOut,
    /// It was stopped, or another took its place.
    Left,
}

/// What a use of a mixtape needs of whoever holds the queue. Each of these
/// returns at once.
pub trait Player {
    /// What of these cannot go in a queue. It says nothing to the listener.
    fn sift(&mut self, paths: &[String]) -> Sifted;
    /// Whether everything that plays is shuffled.
    fn shuffles(&self) -> bool;
    fn stop_shuffling(&mut self);
    /// Starts these as the queue, from the first.
    fn start(&mut self, paths: &[String]);
    /// These three start what they are given when nothing plays.
    fn queue(&mut self, paths: &[String]);
    fn next(&mut self, paths: &[String]);
    fn later(&mut self, paths: &[String], name: &str);
    /// What tells the queue that plays from any other there will be. What is
    /// added to a queue leaves it the same one.
    fn mark(&self) -> u64;
    fn standing(&self, mark: u64) -> Standing;
    /// Puts these at the end of the queue that plays.
    fn append(&mut self, paths: &[String]);
    /// Puts these at the end of a queue that ran out and plays on from there.
    fn go_on(&mut self, paths: &[String]);
    /// What the listener is being told now, by playback or by anyone.
    fn error(&self) -> String;
    /// Tells this instead.
    fn say(&mut self, notice: &str);
    fn count_play(&mut self, mixtape: i64);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Nothing went in yet.
    Waiting,
    /// The first item plays, in the queue of this mark.
    Started(u64),
    Over,
}

/// One use of a mixtape.
#[derive(Debug)]
pub struct Playing {
    mixtape: i64,
    name: String,
    action: Action,
    run: Run,
    /// Everything goes in with one call, once all of it is known.
    whole: bool,
    /// What the listener was being told at the press, which is old news.
    before: String,
    stage: Stage,
}

impl Playing {
    /// Does what can be done now. It answers with what must be asked for,
    /// each thing once, in the order it plays and with the place `answered`
    /// takes: the first is the one that may keep the sound waiting.
    pub fn begin(
        mixtape: i64, name: String, action: Action, mut steps: Vec<Step>, rng: &mut impl rand::Rng, player: &mut dyn Player,
    ) -> (Self, Vec<(usize, ItemRef)>) {
        sift_known(&mut steps, player);
        let run = if action == Action::Shuffle { Run::shuffled(steps, rng) } else { Run::new(steps) };
        // Shuffled by the player, tracks of every item mix: it needs them all.
        let whole = match action {
            Action::Play => player.shuffles(),
            Action::Shuffle => false,
            Action::Queue | Action::Next | Action::Later => true,
        };
        let mut playing = Self { mixtape, name, action, run, whole, before: player.error(), stage: Stage::Waiting };
        playing.advance(player);
        let mut seen = HashSet::new();
        let mut asks = playing.run.asks();
        asks.retain(|(_, target)| seen.insert(target.clone()));
        (playing, asks)
    }

    /// The answer for the item at `at`, and for any other that is the same.
    pub fn answered(&mut self, at: usize, answer: Result<Vec<String>, Why>, player: &mut dyn Player) {
        if self.over() || !self.run.waits(at) { return; }
        let answer = answer.and_then(|paths| {
            let sifted = player.sift(&paths);
            left_in(paths, &sifted)
        });
        self.run.settle_alike(at, answer);
        self.advance(player);
    }

    /// Whether nothing more will come of it.
    pub fn over(&self) -> bool { self.stage == Stage::Over }

    fn advance(&mut self, player: &mut dyn Player) {
        match self.stage {
            Stage::Waiting => {
                let pending = self.run.pending();
                if self.whole && pending { return; }
                match self.run.head() {
                    Some(mut paths) => {
                        paths.extend(self.run.rest().unwrap_or_default());
                        self.put_in(&paths, player);
                        if pending { self.stage = Stage::Started(player.mark()); } else { self.end(true, player); }
                    }
                    None if pending => {}
                    None => self.end(false, player),
                }
            }
            Stage::Started(mark) => {
                let Some(rest) = self.run.rest() else { return };
                match player.standing(mark) {
                    // Whoever left it does not want the rest, nor to hear of it.
                    Standing::Left => { self.stage = Stage::Over; return; }
                    _ if rest.is_empty() => {}
                    Standing::Plays => player.append(&rest),
                    Standing::RanOut => player.go_on(&rest),
                }
                self.end(true, player);
            }
            Stage::Over => {}
        }
    }

    fn put_in(&mut self, paths: &[String], player: &mut dyn Player) {
        match self.action {
            Action::Play => player.start(paths),
            Action::Shuffle => {
                player.stop_shuffling();
                player.start(paths);
            }
            Action::Queue => player.queue(paths),
            Action::Next => player.next(paths),
            Action::Later => player.later(paths, &self.name),
        }
        // A start clears what was said, so whatever is said next is new.
        if matches!(self.action, Action::Play | Action::Shuffle) { self.before.clear(); }
        player.count_play(self.mixtape);
    }

    /// Everything was answered: says what is missing.
    fn end(&mut self, went_in: bool, player: &mut dyn Player) {
        self.stage = Stage::Over;
        let missed: Vec<String> = self.run.missed().into_iter().filter(|(_, why)| *why != Why::Hidden).map(|(title, _)| title).collect();
        if went_in && missed.is_empty() { return; }
        // What playback said since is more than a notice.
        let said = player.error();
        if !said.is_empty() && said != self.before { return; }
        player.say(&if went_in { words::not_opened(&missed, self.run.total()) } else { words::nothing_plays() });
    }
}

/// Takes out of the items that are known what stays out of a queue, all of
/// them with one question.
fn sift_known(steps: &mut [Step], player: &mut dyn Player) {
    let known: Vec<String> = steps.iter().flat_map(|step| match &step.found {
        Found::Tracks(paths) => paths.as_slice(),
        _ => &[],
    }).cloned().collect();
    if known.is_empty() { return; }
    let sifted = player.sift(&known);
    for step in steps {
        if let Found::Tracks(paths) = &mut step.found { step.found = Found::of(left_in(std::mem::take(paths), &sifted)); }
    }
}

/// What is left of an item. One with nothing left is hidden only if the
/// blacklist alone emptied it.
fn left_in(paths: Vec<String>, sifted: &Sifted) -> Result<Vec<String>, Why> {
    let hidden = paths.iter().any(|path| sifted.hidden.contains(path)) && !paths.iter().any(|path| sifted.refused.contains(path));
    let left: Vec<String> = paths.into_iter().filter(|path| !sifted.refused.contains(path) && !sifted.hidden.contains(path)).collect();
    if left.is_empty() && hidden { Err(Why::Hidden) } else { Ok(left) }
}

#[cfg(test)]
mod tests;
