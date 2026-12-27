//! What is about to be added to a collection, and where it can go: what the
//! window shows between a menu and the collection picked.

use crate::document;
use crate::model::NewItem;
use crate::{store, words};
use chilpa_library::Library;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Reverse;

/// What was chosen in the window, as it would be kept.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offer {
    items: Vec<NewItem>,
    /// Those that nothing would find another day.
    left_out: usize,
    /// Why none of it can be added.
    error: String,
}

impl Offer {
    /// What `chosen` answered for so many ids.
    pub fn of(asked: usize, read: Result<Vec<NewItem>, String>) -> Self {
        match read {
            Ok(items) => Self { left_out: asked.saturating_sub(items.len()), items, error: String::new() },
            Err(error) => Self { error, ..Self::default() },
        }
    }

    /// Things that were read one by one. One that cannot be kept does not
    /// stop the others; when none can, the first says why.
    pub fn of_each(read: impl IntoIterator<Item = Result<NewItem, String>>) -> Self {
        let (mut offer, mut why) = (Self::default(), String::new());
        for one in read {
            match one {
                Ok(item) => offer.items.push(item),
                Err(error) => {
                    offer.left_out += 1;
                    if why.is_empty() { why = error; }
                }
            }
        }
        if offer.items.is_empty() { offer.error = why; }
        offer
    }

    /// One that crossed the window as JSON.
    pub fn given(text: &str) -> Self { serde_json::from_str(text).unwrap_or_default() }

    /// The items as `write` takes them, and what is told of them: `title` and
    /// `artist` when it is one, `count`, `left_out`, `error`, and the
    /// collections, the last used first, each with `holds` when every one of
    /// the items is there.
    pub fn shown(&self, lib: &Library) -> (String, String) {
        let places = if self.items.is_empty() { Err(self.why()) } else { self.places(lib) };
        let one = match self.items.as_slice() { [one] => Some(one), _ => None };
        let (places, error) = places.map_or_else(|error| (Vec::new(), error), |places| (places, String::new()));
        (json!(self.items).to_string(), json!({ "title": one.map_or("", |one| &one.title), "artist": one.map_or("", |one| &one.artist),
            "count": self.items.len(), "left_out": self.left_out, "collections": places, "error": error }).to_string())
    }

    fn why(&self) -> String { if self.error.is_empty() { words::not_understood() } else { self.error.clone() } }

    fn places(&self, lib: &Library) -> Result<Vec<Value>, String> {
        let mut listed = document::list(lib);
        if let Some(error) = listed["error"].as_str().filter(|error| !error.is_empty()) { return Err(error.into()); }
        let Value::Array(mut places) = listed["collections"].take() else { return Ok(Vec::new()) };
        for place in &mut places {
            let there = store::already(lib, place["id"].as_i64().unwrap_or_default(), &self.items).map_err(|error| words::unread(&error))?;
            place["holds"] = json!(there == self.items.len());
        }
        // Playing one and changing it are both a use of it.
        places.sort_by_key(|place| Reverse(place["last_played_at"].as_i64().max(place["updated_at"].as_i64())));
        Ok(places)
    }
}

#[cfg(test)]
mod tests;
