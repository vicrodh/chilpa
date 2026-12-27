//! The tracks of a mixtape that goes to a file: its items are resolved as
//! `play` does, and the file is written once every one was answered.
//!
//! Like `play`, it holds no thread, lock or queue: `asked` has what waits for
//! the answers.

use crate::model::{ItemRef, Kind, Origin};
use crate::play::{not_opened, questions, settle, sift_known, Player};
use crate::refs::{self, Why};
use crate::run::{Run, Step};
use crate::store::{self, StoreError};
use crate::words;
use chilpa_library::Library;
use std::collections::HashMap;
use std::path::Path;

/// What a mixtape has today.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolved {
    /// Its tracks, in its order. A file or an entry, as in a queue.
    pub paths: Vec<String>,
    /// What the listener is told of the items that did not open, or empty.
    pub missed: String,
}

#[derive(Debug)]
pub struct Export {
    /// `None` once its tracks were given.
    run: Option<Run>,
}

impl Export {
    /// Begins one, and answers with what must be asked for, as
    /// `Playing::begin` does.
    pub fn begin(mut steps: Vec<Step>, player: &mut dyn Player) -> (Self, Vec<Vec<(usize, ItemRef)>>) {
        sift_known(&mut steps, player);
        let run = Run::new(steps);
        let questions = questions(run.asks());
        (Self { run: Some(run) }, questions)
    }

    /// What was answered together.
    pub fn answered(&mut self, answers: Vec<(usize, Result<Vec<String>, Why>)>, player: &mut dyn Player) {
        if let Some(run) = &mut self.run { settle(run, answers, player); }
    }

    /// Its tracks, given once, when nothing is left to be answered.
    pub fn resolved(&mut self) -> Option<Resolved> {
        let mut run = self.run.take_if(|run| !run.pending())?;
        let mut paths = run.head().unwrap_or_default();
        paths.extend(run.rest().unwrap_or_default());
        let missed = not_opened(&run);
        let missed = if missed.is_empty() { String::new() } else { words::not_opened(&missed, run.total()) };
        Some(Resolved { paths, missed })
    }
}

/// The name the save dialog suggests for a mixtape.
pub fn file_name(lib: Option<&Library>, id: i64, plain: bool) -> String {
    let name = lib.and_then(|lib| store::get(lib, id).ok().flatten()).map(|mixtape| mixtape.name)
        .unwrap_or_else(|| chilpa_i18n::t("Collection"));
    format!("{}.{}", name.replace(char::is_control, " "), if plain { "json" } else { "m3u8" })
}

/// What the file says of a mixtape besides its tracks.
#[derive(Debug)]
pub struct Sheet {
    pub name: String,
    pub description: String,
    /// The title and the artist kept with each track of a source, by its queue
    /// entry.
    kept: HashMap<String, (String, String)>,
}

impl Sheet {
    /// What was kept of a track goes in only where nobody has a title for it
    /// any more.
    pub fn named(&self, entry: &str, title: &str) -> Option<&(String, String)> { self.kept.get(entry).filter(|_| title.is_empty()) }
}

/// That of the mixtape `tracks` are of, or why it cannot be written.
pub fn sheet(lib: &Library, id: i64, tracks: &[String]) -> Result<Sheet, String> {
    if !crate::on() { return Err(words::nothing_plays()); }
    let mixtape = store::get(lib, id).map_err(|error| words::unread(&error))?.ok_or_else(|| words::store_error(&StoreError::Gone))?;
    let kept = store::items(lib, id).map_err(|error| words::unread(&error))?.into_iter().map(|item| item.item)
        .filter(|item| item.target.kind == Kind::Track && item.target.origin == Origin::Plugin)
        .map(|item| (refs::entry_of(&item.target), (item.title, item.artist))).collect();
    // Only now: one that is gone has no tracks either.
    if tracks.is_empty() { return Err(words::nothing_plays()); }
    Ok(Sheet { name: mixtape.name, description: mixtape.description, kept })
}

/// The dialog asked about the file it was told, `asked`, and not about the one
/// an extension makes of it: that one is not replaced.
pub fn in_the_way(asked: &Path, target: &Path) -> Option<String> {
    (target != asked && target.exists()).then(|| words::in_the_way(&target.file_name().unwrap_or_default().to_string_lossy()))
}

#[cfg(test)]
mod tests;
