//! What the window writes: one command in JSON, and one answer.
//!
//! `add` and `create` take `kind` and `ids`, the window's own, read when they
//! are added; or `items`, as they were given for a row of a search, which has
//! no id. `undo` takes back what `remove` answered.

use crate::document::Sources;
use crate::model::{Item, NewItem};
use crate::store::{self, StoreError};
use crate::words;
use chilpa_library::Library;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::MutexGuard;

/// What a command needs of whoever has the library and the covers.
pub trait Host {
    fn library(&mut self) -> Option<&Library>;
    /// While this is held no picture is removed. It is let go before
    /// `release_cover` is called, which takes it.
    fn hold_covers(&self) -> MutexGuard<'static, ()>;
    /// Copies a picture where the listener's own are.
    fn keep_cover(&mut self, picked: &Path) -> Result<String, String>;
    /// Removes that copy, unless something still shows it.
    fn release_cover(&mut self, path: &str);
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Command {
    Create {
        name: String,
        #[serde(flatten)]
        chosen: Chosen,
    },
    Edit { id: i64, name: String, description: String },
    /// An empty path takes the cover away.
    Cover { id: i64, path: String },
    Visible { id: i64, visible: bool },
    Move { id: i64, step: i64 },
    Delete { id: i64 },
    Add {
        id: i64,
        #[serde(flatten)]
        chosen: Chosen,
        #[serde(default)]
        repeats: bool,
    },
    Remove { id: i64, items: Vec<i64> },
    Undo { id: i64, removed: Vec<Item> },
    MoveItem { id: i64, item: i64, to: usize },
}

/// What is added.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Chosen {
    kind: String,
    ids: Vec<i64>,
    items: Vec<NewItem>,
}

/// What came of a command. `id` is its collection, or 0 when it failed.
#[derive(Default, Serialize)]
struct Answer {
    id: i64,
    added: usize,
    /// Left out because they were there.
    already: usize,
    /// Left out because nothing would find them another day.
    left_out: usize,
    removed: Vec<Item>,
    error: String,
}

/// What a command changed, for whoever shows it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Its collection, or 0 when nothing was done.
    pub id: i64,
    pub deleted: bool,
    /// The command that puts back what it took out, or empty.
    pub undo: String,
}

/// Reads that from the command and what `run` answered to it.
pub fn changed(command: &str, answer: &str) -> Change {
    // Only its name: with it can come thousands of items.
    #[derive(Deserialize)]
    struct Told { #[serde(rename = "do")] act: String }
    let answer: Value = serde_json::from_str(answer).unwrap_or_default();
    let (Ok(Told { act }), Some(id)) = (serde_json::from_str(command), answer["id"].as_i64().filter(|id| *id != 0)) else { return Change::default() };
    let removed = &answer["removed"];
    let taken = act == "remove" && removed.as_array().is_some_and(|removed| !removed.is_empty());
    Change { id, deleted: act == "delete", undo: if taken { json!({ "do": "undo", "id": id, "removed": removed }).to_string() } else { String::new() } }
}

/// Does what `command` says at `now`, in Unix seconds.
pub fn run(host: &mut dyn Host, sources: &dyn Sources, command: &str, now: i64) -> String {
    let done = serde_json::from_str(command).map_err(|error| {
        eprintln!("collections: a command could not be read: {error}");
        words::not_understood()
    }).and_then(|command| perform(host, sources, command, now));
    answered(done.unwrap_or_else(|error| Answer { error, ..Answer::default() }))
}

/// The answer of a command that did nothing, which is no error.
pub fn nothing() -> String { answered(Answer::default()) }

fn answered(answer: Answer) -> String { json!(answer).to_string() }

fn perform(host: &mut dyn Host, sources: &dyn Sources, command: Command, now: i64) -> Result<Answer, String> {
    let done = |id| Answer { id, ..Answer::default() };
    match command {
        Command::Create { name, chosen } => {
            let (items, left_out) = chosen.read(host, sources)?;
            let id = on(host, |lib| store::create(lib, &name, &items, now))?;
            Ok(Answer { added: items.len(), left_out, ..done(id) })
        }
        Command::Add { id, chosen, repeats } => {
            let (items, left_out) = chosen.read(host, sources)?;
            let added = on(host, |lib| store::add(lib, id, &items, repeats, now))?;
            Ok(Answer { added: added.added, already: added.already, left_out, ..done(id) })
        }
        Command::Cover { id, path } => {
            let before = on(host, |lib| store::get(lib, id)?.map(|mixtape| mixtape.cover).ok_or(StoreError::Gone))?;
            // The copy may be a file that was there and that nobody shows yet.
            let held = host.hold_covers();
            let new = if path.is_empty() { String::new() } else { host.keep_cover(Path::new(&path))? };
            let written = on(host, |lib| store::set_cover(lib, id, &new, now));
            drop(held);
            release(host, if written.is_ok() { &before } else { &new });
            written.map(|()| done(id))
        }
        Command::Delete { id } => {
            let covers = on(host, |lib| {
                let own = store::get(lib, id)?.ok_or(StoreError::Gone)?.cover;
                let mut covers = store::covers(lib, id, usize::MAX)?;
                covers.push(own);
                store::delete(lib, id).map(|()| covers)
            })?;
            for cover in covers { release(host, &cover); }
            Ok(done(id))
        }
        // The covers of what is removed stay, as it can come back: `removed`.
        Command::Remove { id, items } => on(host, |lib| store::remove(lib, id, &items, now)).map(|removed| Answer { removed, ..done(id) }),
        Command::Undo { id, removed } => on(host, |lib| store::restore(lib, id, &removed, now)).map(|()| done(id)),
        Command::Edit { id, name, description } => on(host, |lib| store::edit(lib, id, &name, &description, now)).map(|()| done(id)),
        Command::Visible { id, visible } => on(host, |lib| store::set_visible(lib, id, visible)).map(|()| done(id)),
        Command::Move { id, step } => on(host, |lib| store::move_by(lib, id, step)).map(|()| done(id)),
        Command::MoveItem { id, item, to } => on(host, |lib| store::move_item(lib, id, item, to, now)).map(|()| done(id)),
    }
}

impl Chosen {
    /// The items, and how many of what was asked for they leave out.
    fn read(self, host: &mut dyn Host, sources: &dyn Sources) -> Result<(Vec<NewItem>, usize), String> {
        let mut items = self.items;
        if self.ids.is_empty() { return Ok((items, 0)); }
        let read = crate::chosen(host.library().ok_or_else(words::no_library)?, sources, &self.kind, &self.ids)?;
        let left_out = self.ids.len().saturating_sub(read.len());
        items.extend(read);
        Ok((items, left_out))
    }
}

fn on<T>(host: &mut dyn Host, act: impl FnOnce(&Library) -> Result<T, StoreError>) -> Result<T, String> {
    act(host.library().ok_or_else(words::no_library)?).map_err(|error| words::store_error(&error))
}

fn release(host: &mut dyn Host, cover: &str) {
    if !cover.is_empty() { host.release_cover(cover); }
}

#[cfg(test)]
mod tests;
