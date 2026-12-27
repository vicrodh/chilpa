//! One opening of the page: the ideas it showed, and what was answered to
//! each. An answer goes by what was on the screen and not by what would be
//! found now.

use crate::{dismiss, offer_again, page, take, undo, Accepted, Given, Idea, Page, Result, Section, State, TurnedDown};
use chilpa_library::Library;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the listener may say to an idea.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Take,
    Dismiss,
    /// Takes either back.
    Undo,
}

enum Done {
    Taken(Accepted),
    Refused(TurnedDown),
}

/// The ideas a visit showed.
pub struct Shown {
    visit: i32,
    ideas: HashMap<String, Idea>,
    /// What each was answered, kept locked while it is written: one at a time.
    done: Mutex<HashMap<String, Done>>,
}

impl Shown {
    /// The tracks of an idea, in the order they play.
    pub fn tracks(&self, key: &str) -> Vec<i64> {
        self.ideas.get(key).map(|idea| idea.tracks.clone()).unwrap_or_default()
    }

    /// Writes an answer, on a thread that may wait, and says how the idea is
    /// left: `{"key", "state": "taken" | "refused" | "offered" | "gone",
    /// "count"}`. It is gone when its tag is, and nothing was written; and as
    /// it was, with an `error`, when nothing could be.
    pub fn answer(&self, path: &Path, key: &str, answer: Answer) -> Value {
        let mut done = held(&self.done);
        Library::open(path).and_then(|library| self.write(&library, &mut done, key, answer)).unwrap_or_else(|error| {
            let mut left = told(key, done.get(key), false);
            left["error"] = json!(error.to_string());
            left
        })
    }

    fn write(&self, library: &Library, done: &mut HashMap<String, Done>, key: &str, answer: Answer) -> Result<Value> {
        let Some(idea) = self.ideas.get(key) else { return Ok(json!({"key": key, "state": "gone", "count": 0})) };
        // A second press of what is done changes nothing.
        let left = match (answer, done.get(key)) {
            (Answer::Take, None) => take(library, idea)?.map(Done::Taken),
            (Answer::Dismiss, None) => dismiss(library, idea)?.map(Done::Refused),
            (Answer::Undo, Some(before)) => {
                let back = match before {
                    Done::Taken(taken) => undo(library, taken)?,
                    Done::Refused(refused) => offer_again(library, refused)?,
                };
                done.remove(key);
                return Ok(told(key, None, !back));
            }
            (_, before) => return Ok(told(key, before, false)),
        };
        let gone = left.is_none();
        if let Some(left) = left {
            done.insert(key.to_string(), left);
        }
        Ok(told(key, done.get(key), gone))
    }
}

fn told(key: &str, done: Option<&Done>, gone: bool) -> Value {
    let (state, count) = match done {
        _ if gone => ("gone", 0),
        Some(Done::Taken(taken)) => ("taken", taken.tracks.len()),
        Some(Done::Refused(refused)) => ("refused", refused.tracks.len()),
        None => ("offered", 0),
    };
    json!({"key": key, "state": state, "count": count})
}

/// The openings of the page, by number. What comes for one that is over is
/// dropped.
#[derive(Clone, Default)]
pub struct Visits(Arc<Mutex<(i32, Option<Arc<Shown>>)>>);

impl Visits {
    /// Another one begins, and the ideas of the last are let go.
    pub fn open(&self) -> i32 {
        let mut now = held(&self.0);
        *now = (now.0.wrapping_add(1), None);
        now.0
    }

    pub fn is_open(&self, visit: i32) -> bool {
        held(&self.0).0 == visit
    }

    /// The ideas on the screen, if the visit is the one that goes on.
    pub fn shown(&self, visit: i32) -> Option<Arc<Shown>> {
        held(&self.0).1.clone().filter(|shown| shown.visit == visit)
    }

    /// The visit is over, unless another began already.
    pub fn leave(&self, visit: i32) {
        if self.is_open(visit) {
            self.open();
        }
    }

    /// Works the ideas out, on a thread that may wait, keeps them for the
    /// answers and tells them. `None` when the visit was over by then.
    pub fn ideas(&self, path: &Path, given: &Given, visit: i32) -> Result<Option<Value>> {
        if !self.is_open(visit) {
            return Ok(None);
        }
        let page = page(&Library::open_read_only(path)?, given)?;
        let told = describe(&page);
        let ideas = page.sections.into_iter().flat_map(|section| match section {
            Section::Ready(ideas) | Section::Copies(ideas) | Section::Moods(ideas) => ideas,
            Section::Heard { .. } => Vec::new(),
        });
        let shown = Shown { visit, ideas: ideas.map(|idea| (idea.key.clone(), idea)).collect(), done: Mutex::default() };
        let mut now = held(&self.0);
        if now.0 != visit {
            return Ok(None);
        }
        now.1 = Some(Arc::new(shown));
        Ok(Some(told))
    }
}

fn describe(page: &Page) -> Value {
    let ideas = |ideas: &[Idea]| ideas.iter().map(|idea| json!({
        "key": idea.key, "label": idea.label(), "tag": idea.tag.is_some(), "reason": idea.reason.key(), "count": idea.tracks.len(), "covers": idea.covers,
    })).collect::<Vec<_>>();
    let sections: Vec<Value> = page.sections.iter().map(|section| match section {
        Section::Ready(of) => json!({"kind": "ready", "ideas": ideas(of)}),
        Section::Copies(of) => json!({"kind": "copies", "ideas": ideas(of)}),
        Section::Moods(of) => json!({"kind": "moods", "ideas": ideas(of)}),
        Section::Heard { albums, first } => json!({"kind": "heard", "first": first, "albums": albums.iter().map(|album| json!({
            "id": album.id, "title": album.title, "artist": album.artist, "covers": album.cover.iter().collect::<Vec<_>>(),
        })).collect::<Vec<_>>()}),
    }).collect();
    json!({"tags": page.state.has_tags(), "moods": matches!(page.state, State::TagsWithMoods | State::NewWithMoods), "sections": sections, "mention": page.mention_moods})
}
