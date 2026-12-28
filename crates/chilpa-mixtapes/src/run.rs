//! What a mixtape plays first and what follows, while some of its items are
//! still being asked for. It only decides: it reads no library and touches no
//! queue.

use crate::model::ItemRef;
use crate::refs::{Found, Why};
use rand::seq::SliceRandom;
use std::collections::HashMap;

/// An item of a mixtape, with what the library found of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub title: String,
    pub found: Found,
}

/// One playing of a mixtape. Its items keep their order however late each is
/// answered, and one that cannot be played gives its place to the next.
///
/// Playback starts with `head` as soon as nothing before it is pending, and
/// `rest` goes after it once nothing is.
#[derive(Debug)]
pub struct Run {
    /// In the order they play. One still to be answered is a `Found::Ask`.
    steps: Vec<Step>,
    /// Where each thing to be asked for is, in the order of the steps.
    places: HashMap<ItemRef, Vec<usize>>,
    /// The step `head` gave.
    head: Option<usize>,
    /// `rest` was given.
    over: bool,
}

impl Run {
    pub fn new(steps: Vec<Step>) -> Self {
        let mut places = HashMap::<ItemRef, Vec<usize>>::new();
        for (at, step) in steps.iter().enumerate() {
            if let Found::Ask(target) = &step.found { places.entry(target.clone()).or_default().push(at); }
        }
        Self { steps, places, head: None, over: false }
    }

    /// The items in another order. The tracks of each stay together and in
    /// theirs.
    pub fn shuffled(mut steps: Vec<Step>, rng: &mut impl rand::Rng) -> Self {
        steps.shuffle(rng);
        Self::new(steps)
    }

    /// What is still to be answered, in the order it plays, each with the
    /// place `settle` takes.
    pub fn asks(&self) -> Vec<(usize, ItemRef)> {
        self.steps.iter().enumerate().filter_map(|(at, step)| match &step.found {
            Found::Ask(target) => Some((at, target.clone())),
            _ => None,
        }).collect()
    }

    /// Whether the item at `at` is still to be answered.
    pub fn waits(&self, at: usize) -> bool {
        self.steps.get(at).is_some_and(|step| matches!(step.found, Found::Ask(_)))
    }

    /// Whether any item is still to be answered.
    pub fn pending(&self) -> bool { self.steps.iter().any(|step| matches!(step.found, Found::Ask(_))) }

    /// Takes the answer for the item at `at`. Only the first counts: one that
    /// comes late or twice, or for what nobody asked, changes nothing.
    pub fn settle(&mut self, at: usize, answer: Result<Vec<String>, Why>) {
        let Some(Step { found: found @ Found::Ask(_), .. }) = self.steps.get_mut(at) else { return };
        *found = Found::of(answer);
    }

    /// The same for every item that is what the one at `at` is: a mixtape may
    /// keep something twice, and it is asked for once.
    pub fn settle_alike(&mut self, at: usize, answer: Result<Vec<String>, Why>) {
        let Some(Step { found: Found::Ask(target), .. }) = self.steps.get(at) else { return };
        let mut places = self.places.remove(target).unwrap_or_default();
        let last = places.pop();
        for at in places { self.settle(at, answer.clone()); }
        if let Some(last) = last { self.settle(last, answer); }
    }

    /// The tracks of the first item that has any, once everything before it
    /// was answered. Given once, and never if nothing can be played.
    pub fn head(&mut self) -> Option<Vec<String>> {
        if self.head.is_some() { return None; }
        let at = self.steps.iter().position(|step| !matches!(step.found, Found::Missing(_)))?;
        let Found::Tracks(paths) = &mut self.steps[at].found else { return None };
        self.head = Some(at);
        Some(std::mem::take(paths))
    }

    /// The tracks of everything after `head`, once all was answered. Given
    /// once, and empty when nothing follows: with it the run is over.
    pub fn rest(&mut self) -> Option<Vec<String>> {
        let head = self.head?;
        if self.over || self.pending() { return None; }
        self.over = true;
        Some(self.steps[head + 1..].iter_mut().flat_map(|step| match &mut step.found {
            Found::Tracks(paths) => std::mem::take(paths),
            _ => Vec::new(),
        }).collect())
    }

    /// The items that cannot be played, in the order of the run, by title.
    pub fn missed(&self) -> Vec<(String, Why)> {
        self.steps.iter().filter_map(|step| match &step.found {
            Found::Missing(why) => Some((step.title.clone(), why.clone())),
            _ => None,
        }).collect()
    }

    /// How many items it has, those that cannot be played included.
    pub fn total(&self) -> usize { self.steps.len() }
}

#[cfg(test)]
mod tests;
