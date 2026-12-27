//! The tracks of a pass. Each one is in a single place: waiting its turn,
//! with the analyzer, or fallen with it. What is with the analyzer remembers
//! the model it was handed to, whatever the pass is for by the time it comes
//! back.

use chilpa_library::store::sonic::pending::Waiting;
use chilpa_library::store::sonic::Model;
use std::collections::{HashMap, HashSet, VecDeque};

/// A track that came back, and the model it had been handed to.
pub(super) struct Handed {
    pub track: Waiting,
    pub model: Model,
}

#[derive(Default)]
pub(super) struct Line {
    waiting: VecDeque<i64>,
    /// Tracks that may have ended the analyzer. They are heard with no other
    /// beside them, whatever model it is by then.
    suspects: HashSet<i64>,
    out: HashMap<i64, Model>,
    fallen: Vec<Handed>,
}

impl Line {
    pub fn new(pending: Vec<i64>) -> Self {
        Self { waiting: pending.into(), ..Self::default() }
    }

    /// The next one to be handed out, `at_once` at the most. `None` until
    /// something comes back, or when none is left.
    pub fn next(&mut self, at_once: usize) -> Option<i64> {
        let first = self.waiting.front()?;
        let apart = self.suspects.contains(first) || self.out.keys().any(|track| self.suspects.contains(track));
        if !self.fallen.is_empty() || self.out.len() >= if apart { 1 } else { at_once } {
            return None;
        }
        self.waiting.pop_front()
    }

    pub fn give(&mut self, track: i64, model: &Model) {
        self.out.insert(track, model.clone());
    }

    /// Takes a track back, and says the model it was handed to.
    pub fn back(&mut self, track: Waiting) -> Option<Handed> {
        let model = self.out.remove(&track.id)?;
        Some(Handed { track, model })
    }

    /// The analyzer ended on this one, or on another that was beside it.
    pub fn fell(&mut self, handed: Handed) {
        self.fallen.push(handed);
    }

    /// The ones that fell, once nothing else is with the analyzer: until then
    /// there may be more.
    pub fn take_fallen(&mut self) -> Vec<Handed> {
        if self.out.is_empty() { std::mem::take(&mut self.fallen) } else { Vec::new() }
    }

    /// What is pending is another list now. What is not waiting stays where it
    /// is.
    pub fn turn(&mut self, pending: Vec<i64>) {
        let held = |track: &i64| self.out.contains_key(track) || self.fallen.iter().any(|fallen| fallen.track.id == *track);
        self.waiting = pending.into_iter().filter(|track| !held(track)).collect();
    }

    /// More tracks, that it does not hold.
    pub fn add(&mut self, tracks: Vec<i64>) {
        self.waiting.extend(tracks);
    }

    /// Back in the line, at its end.
    pub fn again(&mut self, track: i64) {
        if !self.waiting.contains(&track) {
            self.waiting.push_back(track);
        }
    }

    /// Back in the line, first and on its own.
    pub fn suspect(&mut self, track: i64) {
        self.suspects.insert(track);
        self.waiting.retain(|waiting| *waiting != track);
        self.waiting.push_front(track);
    }

    /// It was heard, so it ended nothing.
    pub fn cleared(&mut self, track: i64) {
        self.suspects.remove(&track);
    }

    pub fn len(&self) -> usize {
        self.waiting.len() + self.out.len() + self.fallen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_out(&self) -> bool {
        !self.out.is_empty()
    }
}
