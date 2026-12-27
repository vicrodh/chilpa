//! The items of a mixtape as they are today, read to be played, mixed or
//! written to a file.

use crate::model::{ItemRef, Kind, Origin};
use crate::refs::{self, Found, Why};
use crate::run::Step;
use crate::store;
use chilpa_library::Library;

/// Its items, or only these of them, in its order. `smart` gives the tracks
/// of a smart playlist, whose rules another crate reads. What only a plugin
/// can answer for is left to be asked.
pub fn steps(lib: &Library, id: i64, only: &[i64], smart: impl Fn(i64) -> Result<Vec<String>, Why>) -> rusqlite::Result<Vec<Step>> {
    Ok(store::items(lib, id)?.into_iter().filter(|item| only.is_empty() || only.contains(&item.id)).map(|item| {
        let found = match refs::find(lib, &item.item) {
            Ok(Found::Ask(target)) => here(target, &smart),
            Ok(found) => found,
            Err(error) => Found::Missing(Why::Failed(error.to_string())),
        };
        Step { title: item.item.title, found }
    }).collect())
}

/// What the library leaves to others and nobody has to be asked for.
fn here(target: ItemRef, smart: &impl Fn(i64) -> Result<Vec<String>, Why>) -> Found {
    match (target.kind, target.origin) {
        (Kind::Track, Origin::Plugin) => Found::Tracks(vec![refs::entry_of(&target)]),
        (Kind::Smart, _) => Found::of(smart(target.reference.parse().unwrap_or_default())),
        _ => Found::Ask(target),
    }
}

#[cfg(test)]
mod tests;
