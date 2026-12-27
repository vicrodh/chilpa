//! How what the listener chose in the window is kept: read when it is added,
//! never from what a page had on it.

use crate::document::{Shown, Sources};
use crate::model::{ItemRef, Kind, NewItem, Origin};
use crate::refs::{self, PLUGIN};
use crate::store::{self, lasts, StoreError};
use crate::words;
use chilpa_library::Library;
use chilpa_models::RemoteEntry;

/// How these of the window's are kept: "tracks", "album", "playlist" or
/// "smart", and their ids, below zero for what a plugin showed. Those that
/// nothing would find another day are left out, and it is an error when that
/// is all of them. "items" are those of a collection by the ids they have in
/// it, and are kept as they were there.
pub fn chosen(lib: &Library, sources: &dyn Sources, kind: &str, ids: &[i64]) -> Result<Vec<NewItem>, String> {
    if kind == "items" {
        let items = store::those(lib, ids).map_err(|error| words::unread(&error))?;
        return if items.is_empty() && !ids.is_empty() { Err(words::store_error(&StoreError::ItemGone)) } else { Ok(items) };
    }
    let kind = Kind::from_name(kind.trim_end_matches('s')).ok_or_else(words::not_understood)?;
    let read = || -> rusqlite::Result<Vec<NewItem>> {
        let _snapshot = refs::snapshot(lib)?;
        ids.iter().filter_map(|id| one(lib, sources, kind, *id).transpose()).collect()
    };
    let items = read().map_err(|error| words::unread(&error))?;
    if items.is_empty() && !ids.is_empty() { Err(words::store_error(&StoreError::NoLastingReference)) } else { Ok(items) }
}

fn one(lib: &Library, sources: &dyn Sources, kind: Kind, id: i64) -> rusqlite::Result<Option<NewItem>> {
    // A list made for the week has no row to be kept by, and its id is also
    // that of some card.
    if id < 0 && kind == Kind::Smart { return Ok(None); }
    if id < 0 { return Ok(sources.shown(kind, id).and_then(|shown| of_shown(sources, shown))); }
    let kept = refs::of(lib, kind, id)?;
    if kept.is_some() || kind != Kind::Album { return Ok(kept); }
    // A plugin's record that the library knows by its names alone. The
    // plugin's own, which its tracks lead to, has a reference.
    let entries = lib.playable_album_paths(&[id])?.remove(&id).unwrap_or_default();
    let card = entries.iter().filter_map(|entry| RemoteEntry::parse(entry)).filter(|entry| entry.source.provider == PLUGIN)
        .map(|entry| sources.card(&of_a_plugin(Kind::Track, entry.source.instance, entry.external_id))).find(|card| *card != 0);
    Ok(card.and_then(|card| sources.shown(kind, card)).and_then(|shown| of_shown(sources, shown)))
}

/// `None` when what the plugin calls it is only for this run.
fn of_shown(sources: &dyn Sources, Shown { kind, plugin, reference, now }: Shown) -> Option<NewItem> {
    let source_name = sources.named(&plugin).0;
    let target = of_a_plugin(kind, plugin, reference);
    lasts(&target).then(|| NewItem {
        target, title: now.title, artist: now.artist, cover: now.cover.unwrap_or_default(), year: now.year, tracks: now.tracks, source_name })
}

fn of_a_plugin(kind: Kind, plugin: String, reference: String) -> ItemRef {
    ItemRef { kind, origin: Origin::Plugin, provider: PLUGIN.into(), instance: plugin, reference, members: Vec::new() }
}

#[cfg(test)]
mod tests;
