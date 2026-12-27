//! The random mix of a mixtape the window has open: its songs are counted
//! while the listener chooses how many, and then so many of them play.
//!
//! There is one at a time. Like `play`, it holds no thread, lock or queue.

use crate::mix::{distinct, sample, sizes, Song};
use crate::model::ItemRef;
use crate::play::{not_opened, questions, settle, sift_known, Player};
use crate::refs::{Found, Why};
use crate::run::{Run, Step};
use crate::words;
use serde_json::{json, Value};

/// What a mix needs besides a queue. Neither of these asks a source.
pub trait Mixer: Player {
    /// The tracks these are: those of a disc image, or the very same.
    fn tracks(&self, paths: &[String]) -> Vec<String>;
    /// What is known of each of these, in their order.
    fn songs(&mut self, paths: Vec<String>) -> Vec<Song>;
}

#[derive(Debug)]
enum Stage {
    /// Some of its items are still being asked for.
    Counting(Run),
    Counted { songs: Vec<Song>, answer: Option<Value> },
}

#[derive(Debug)]
struct Mix {
    ticket: u64,
    mixtape: i64,
    stage: Stage,
}

/// The mix that is open, if there is one, and the tickets given so far.
#[derive(Debug, Default)]
pub struct Mixes {
    last: u64,
    open: Option<Mix>,
}

impl Mixes {
    /// Opens one, which ends the one there was. It answers with its ticket
    /// and what must be asked for, as `Playing::begin` does.
    pub fn open(&mut self, mixtape: i64, mut steps: Vec<Step>, rng: &mut impl rand::Rng, mixer: &mut dyn Mixer) -> (u64, Vec<Vec<(usize, ItemRef)>>) {
        for step in &mut steps {
            if let Found::Tracks(paths) = &mut step.found { *paths = mixer.tracks(paths); }
        }
        sift_known(&mut steps, mixer);
        let run = Run::new(steps);
        let questions = questions(run.asks());
        self.last += 1;
        self.open = Some(Mix { ticket: self.last, mixtape, stage: Stage::Counting(run) });
        self.count(rng, mixer);
        (self.last, questions)
    }

    /// What was answered together for that mix. Nothing, once it is over.
    pub fn answered(&mut self, ticket: u64, answers: Vec<(usize, Result<Vec<String>, Why>)>, rng: &mut impl rand::Rng, mixer: &mut dyn Mixer) {
        let Some(Mix { stage: Stage::Counting(run), .. }) = self.open.as_mut().filter(|mix| mix.ticket == ticket) else { return };
        settle(run, answers, mixer);
        self.count(rng, mixer);
    }

    /// Whether the open one still waits for some of its items.
    pub fn counting(&self) -> bool { matches!(&self.open, Some(Mix { stage: Stage::Counting(_), .. })) }

    /// Counts the songs once every item was answered.
    fn count(&mut self, rng: &mut impl rand::Rng, mixer: &mut dyn Mixer) {
        let Some(mix) = &mut self.open else { return };
        let Stage::Counting(run) = &mut mix.stage else { return };
        if run.pending() { return; }
        let mut paths = run.head().unwrap_or_default();
        paths.extend(run.rest().unwrap_or_default());
        let songs = distinct(mixer.songs(paths), rng);
        let error = if songs.is_empty() { words::nothing_plays() } else { String::new() };
        let answer = json!({ "ticket": mix.ticket, "distinct": songs.len(), "sizes": sizes(songs.len()), "missed": not_opened(run).len(), "error": error });
        mix.stage = Stage::Counted { songs, answer: Some(answer) };
    }

    /// What the window is told of the open one, given once:
    /// `{ticket, distinct, sizes, missed, error}`. Empty until it is known.
    pub fn answer(&mut self) -> String {
        match &mut self.open {
            Some(Mix { stage: Stage::Counted { answer, .. }, .. }) => answer.take().map(|answer| answer.to_string()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Plays so many songs of that mix in the place of what there was, in the
    /// order they come, and ends it. It answers how many went in.
    pub fn play(&mut self, ticket: u64, size: usize, rng: &mut impl rand::Rng, mixer: &mut dyn Mixer) -> usize {
        let chosen = self.open.take_if(|mix| size > 0 && mix.ticket == ticket && matches!(mix.stage, Stage::Counted { .. }));
        let Some(Mix { mixtape, stage: Stage::Counted { mut songs, .. }, .. }) = chosen else { return 0 };
        let known: Vec<String> = songs.iter().map(|song| song.path.clone()).collect();
        let sifted = mixer.sift(&known);
        songs.retain(|song| !sifted.refused.contains(&song.path) && !sifted.hidden.contains(&song.path));
        let paths: Vec<String> = sample(songs, size, rng).into_iter().map(|song| song.path).collect();
        // The last press is the one that counts, whatever comes of it.
        mixer.wish();
        if paths.is_empty() {
            mixer.say(&words::nothing_plays());
            return 0;
        }
        mixer.stop_shuffling();
        mixer.start(&paths, false);
        mixer.count_play(mixtape);
        paths.len()
    }

    /// Ends that mix. One that is over already stays so.
    pub fn close(&mut self, ticket: u64) { self.open.take_if(|mix| mix.ticket == ticket); }
}

#[cfg(test)]
mod tests;
