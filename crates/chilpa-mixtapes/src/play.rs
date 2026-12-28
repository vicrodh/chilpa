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

/// Where in a queue some tracks go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    End,
    /// Right after what plays.
    Next,
    /// After what was queued next, as a group of this name.
    Later(&'a str),
}

/// What is heard of the queue in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// It plays or is paused, here or on a receiver.
    On,
    /// It played to its end by itself, and nothing since says that it should
    /// stay silent.
    RanOut,
    /// Nothing, for any other reason: it was stopped, its output or its
    /// receiver went or was changed, it waits for an answer, or nothing was
    /// played yet.
    Off,
}

/// How things stand with whoever holds the queue. Two of these tell what
/// happened between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    /// What tells the queue in front from any other there will be: what is
    /// added to one leaves it the same. None while another was chosen and is
    /// not in front yet.
    pub queue: Option<u64>,
    /// Counts what the listener asked for about what plays: a list or a track
    /// started, a stop, a mixtape pressed. What ends or fails by itself, what
    /// is queued, a pause, and an output or a receiver chosen count nothing.
    pub wishes: u64,
    /// Counts the times something that was queued began to play, because
    /// nothing else did.
    pub begun: u64,
    pub sound: Sound,
}

/// What a use of a mixtape needs of whoever holds the queue. Each of these
/// returns at once.
pub trait Player {
    /// What of these cannot go in a queue. It says nothing to the listener.
    fn sift(&mut self, paths: &[String]) -> Sifted;
    /// Whether everything that plays is shuffled.
    fn shuffles(&self) -> bool;
    fn stop_shuffling(&mut self);
    fn standing(&self) -> Standing;
    /// Whether that queue is kept, though another is in front.
    fn keeps(&self, queue: u64) -> bool;
    /// The listener wants something to play from now on, though it may take a
    /// while to start: one more of `Standing::wishes`.
    fn wish(&mut self);
    /// Starts these as the queue, from the first, and tells which it is.
    /// With `more` it awaits more, from before the first of them is tried.
    fn start(&mut self, paths: &[String], more: bool) -> u64;
    /// Queues these with nothing playing, which starts them.
    fn queue(&mut self, paths: &[String], place: Place);
    /// Puts these in the queue in front, or in the one chosen to be. It
    /// starts nothing.
    fn add(&mut self, paths: &[String], place: Place);
    /// Puts these at the end of a queue that ran out and plays on from there.
    fn go_on(&mut self, paths: &[String]);
    /// More is to come to that queue, until as many `no_more` are told.
    fn await_more(&mut self, queue: u64);
    fn no_more(&mut self, queue: u64);
    /// What the listener is being told now, by playback or by anyone.
    fn error(&self) -> String;
    /// Tells this instead.
    fn say(&mut self, notice: &str);
    fn count_play(&mut self, mixtape: i64);
}

/// Whether what a use still asks for is of use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Now,
    /// Its queue is not the one in front, but can be again.
    Later,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Nothing went in yet.
    Waiting,
    /// The first item was started, in this queue.
    Started(Option<u64>),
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
    /// How things stood at the press.
    pressed: Standing,
    /// The queue that was told to await more.
    awaited: Option<u64>,
    stage: Stage,
}

impl Playing {
    /// Does what can be done now. It answers with what must be asked for, a
    /// question for what is asked together: each thing once, with the place
    /// `answered` takes.
    pub fn begin(
        mixtape: i64, name: String, action: Action, mut steps: Vec<Step>, rng: &mut impl rand::Rng, player: &mut dyn Player,
    ) -> (Self, Vec<Vec<(usize, ItemRef)>>) {
        sift_known(&mut steps, player);
        let run = if action == Action::Shuffle { Run::shuffled(steps, rng) } else { Run::new(steps) };
        // Shuffled by the player, tracks of every item mix: it needs them all.
        let whole = match action {
            Action::Play => player.shuffles(),
            Action::Shuffle => false,
            Action::Queue | Action::Next | Action::Later => true,
        };
        // The last press is the one that counts, also among those that wait.
        let starts = matches!(action, Action::Play | Action::Shuffle);
        if starts { player.wish(); }
        let (before, pressed) = (player.error(), player.standing());
        let mut playing = Self { mixtape, name, action, run, whole, before, pressed, awaited: None, stage: Stage::Waiting };
        playing.advance(player);
        if !starts && playing.stage == Stage::Waiting { playing.await_in(pressed.queue, player); }
        let questions = questions(playing.run.asks());
        (playing, questions)
    }

    /// What was answered together: each for the item at that place, and for
    /// any other that is the same.
    pub fn answered(&mut self, answers: Vec<(usize, Result<Vec<String>, Why>)>, player: &mut dyn Player) {
        if self.over() { return; }
        if self.given_up(player.standing()) { return self.leave(player); }
        settle(&mut self.run, answers, player);
        self.advance(player);
    }

    /// What it still has to ask for, as `begin` tells it.
    pub fn asks(&self) -> Vec<Vec<(usize, ItemRef)>> { questions(self.run.asks()) }

    /// Whether that is wanted, as things stand.
    pub fn wanted(&self, player: &dyn Player) -> Wanted {
        let now = player.standing();
        match self.stage {
            Stage::Waiting if !self.given_up(now) => Wanted::Now,
            Stage::Started(Some(queue)) if now.queue == Some(queue) => Wanted::Now,
            Stage::Started(Some(queue)) if player.keeps(queue) => Wanted::Later,
            _ => Wanted::Never,
        }
    }

    /// Whether nothing more will come of it.
    pub fn over(&self) -> bool { self.stage == Stage::Over }

    /// Whether the listener asked for something else to play, or for silence,
    /// before this one had started.
    fn given_up(&self, now: Standing) -> bool {
        self.stage == Stage::Waiting && self.starts() && now.wishes != self.pressed.wishes
    }

    fn advance(&mut self, player: &mut dyn Player) {
        match self.stage {
            Stage::Waiting => {
                let pending = self.run.pending();
                if self.whole && pending { return; }
                match self.run.head() {
                    Some(mut paths) => {
                        paths.extend(self.run.rest().unwrap_or_default());
                        let queue = self.put_in(&paths, pending, player);
                        if pending { self.stage = Stage::Started(queue); } else { self.end(true, player); }
                    }
                    None if pending => {}
                    None => self.end(false, player),
                }
            }
            Stage::Started(queue) => {
                let Some(rest) = self.run.rest() else { return };
                let now = player.standing();
                // Whoever left it does not want the rest, nor to hear of it.
                if queue.is_none() || now.queue != queue { return self.leave(player); }
                if !rest.is_empty() {
                    // Only a queue that ended by itself goes on by itself. Any
                    // other keeps the rest for when it plays.
                    if now.sound == Sound::RanOut { player.go_on(&rest); } else { player.add(&rest, Place::End); }
                }
                self.end(true, player);
            }
            Stage::Over => {}
        }
    }

    /// Puts in the first tracks, or all of them, and tells in which queue.
    /// `more` will follow.
    fn put_in(&mut self, paths: &[String], more: bool, player: &mut dyn Player) -> Option<u64> {
        let now = player.standing();
        let mut queue = now.queue;
        let begun = now.begun != self.pressed.begun;
        if self.starts() {
            if self.action == Action::Shuffle { player.stop_shuffling(); }
            if begun && now.sound == Sound::On {
                // Nothing played, and what the listener queued meanwhile
                // began to. It is not cut off: this goes after it.
                player.add(paths, Place::End);
                if more { self.await_in(queue, player); }
            } else {
                queue = Some(player.start(paths, more));
                // A start clears what was said, so whatever is said next is new.
                self.before.clear();
                if more { self.awaited = queue; }
            }
        } else {
            let place = match self.action {
                Action::Next => Place::Next,
                Action::Later => Place::Later(&self.name),
                _ => Place::End,
            };
            // Queued with nothing playing it starts, unless what silenced the
            // queue came after the press.
            let since = begun || now.wishes != self.pressed.wishes || self.pressed.sound != Sound::Off;
            if now.sound == Sound::On || now.sound == Sound::Off && since { player.add(paths, place); } else { player.queue(paths, place); }
        }
        player.count_play(self.mixtape);
        queue
    }

    /// Whether it plays in the place of what there was.
    fn starts(&self) -> bool { matches!(self.action, Action::Play | Action::Shuffle) }

    fn await_in(&mut self, queue: Option<u64>, player: &mut dyn Player) {
        self.awaited = queue;
        if let Some(queue) = queue { player.await_more(queue); }
    }

    /// It is over, without a word.
    pub fn leave(&mut self, player: &mut dyn Player) {
        self.stage = Stage::Over;
        if let Some(queue) = self.awaited.take() { player.no_more(queue); }
    }

    /// Everything was answered: says what is missing.
    fn end(&mut self, went_in: bool, player: &mut dyn Player) {
        self.leave(player);
        let missed = not_opened(&self.run);
        if went_in && missed.is_empty() { return; }
        // What playback said since is more than a notice.
        let said = player.error();
        if !said.is_empty() && said != self.before { return; }
        player.say(&if went_in { words::not_opened(&missed, self.run.total()) } else { words::nothing_plays() });
    }
}

/// Each thing once, a question for what is asked together: the item that keeps
/// the sound waiting goes ahead alone, and then the others of each plugin,
/// which costs only its own when it goes away.
pub(crate) fn questions(asks: Vec<(usize, ItemRef)>) -> Vec<Vec<(usize, ItemRef)>> {
    let (mut seen, mut questions) = (HashSet::new(), Vec::<Vec<(usize, ItemRef)>>::new());
    for ask in asks {
        if !seen.insert(ask.1.clone()) { continue; }
        match questions.iter_mut().skip(1).find(|question| question[0].1.instance == ask.1.instance) {
            Some(question) => question.push(ask),
            None => questions.push(vec![ask]),
        }
    }
    questions
}

/// Takes out of the items that are known what stays out of a queue, all of
/// them with one question.
pub(crate) fn sift_known(steps: &mut [Step], player: &mut dyn Player) {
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

/// Puts in a run what was answered together, without what stays out of a
/// queue, which is one question too.
pub(crate) fn settle(run: &mut Run, answers: Vec<(usize, Result<Vec<String>, Why>)>, player: &mut dyn Player) {
    let answers: Vec<_> = answers.into_iter().filter(|(at, _)| run.waits(*at)).collect();
    let paths: Vec<String> = answers.iter().filter_map(|(_, answer)| answer.as_ref().ok()).flatten().cloned().collect();
    let sifted = if paths.is_empty() { Sifted::default() } else { player.sift(&paths) };
    for (at, answer) in answers { run.settle_alike(at, answer.and_then(|paths| left_in(paths, &sifted))); }
}

/// The items the listener is told did not play, by title. Of one the
/// blacklist hides nothing is said.
pub(crate) fn not_opened(run: &Run) -> Vec<String> {
    run.missed().into_iter().filter(|(_, why)| *why != Why::Hidden).map(|(title, _)| title).collect()
}

/// What is left of an item. One with nothing left is hidden only if the
/// blacklist alone emptied it.
fn left_in(paths: Vec<String>, sifted: &Sifted) -> Result<Vec<String>, Why> {
    let hidden = paths.iter().any(|path| sifted.hidden.contains(path)) && !paths.iter().any(|path| sifted.refused.contains(path));
    let left: Vec<String> = paths.into_iter().filter(|path| !sifted.refused.contains(path) && !sifted.hidden.contains(path)).collect();
    if left.is_empty() && hidden { Err(Why::Hidden) } else { Ok(left) }
}

#[cfg(test)]
pub(crate) mod tests;
