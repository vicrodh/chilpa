//! The covers a collection shows, for whoever makes a picture out of them.

use super::{cover, is_off, Shelf, Sources, State};
use crate::refs::{self, Why};
use crate::store;
use chilpa_library::Library;
use std::collections::HashSet;
use std::path::Path;

/// How many items are looked at together. Past the last cover asked for, no
/// more than these are read.
const TOGETHER: usize = 50;

/// The covers that the items of a collection show today, as its page does:
/// in their order, each once and `most` at the most.
///
/// All of them are files that are here. A cover that is only an address, or
/// whose file is gone, is left out, and its item gives no other. The cover
/// that an item was kept with is given where the page shows it: when nothing
/// else is known of the item, or its source is off.
///
/// The collection's own cover is not one of them. There are none when it does
/// not exist. Nobody is asked for anything.
pub fn covers(lib: &Library, id: i64, most: usize, sources: &dyn Sources) -> rusqlite::Result<Vec<String>> {
    let mut covers = Vec::new();
    if most == 0 { return Ok(covers); }
    let _snapshot = refs::snapshot(lib)?;
    let mut shelf = Shelf::default();
    let mut looked = HashSet::new();
    for items in store::items(lib, id)?.chunks(TOGETHER) {
        let states = items.iter().map(|item| {
            let off = is_off(lib, &item.item.target, sources)?;
            Ok(State { missing: off.then_some(Why::Off), row: if off { None } else { refs::row_now(lib, &item.item)? } })
        }).collect::<rusqlite::Result<Vec<_>>>()?;
        shelf.add(lib, items, &states)?;
        for (item, state) in items.iter().zip(&states) {
            let now = shelf.seen(lib, &item.item.target, state, sources)?.unwrap_or_default();
            let shown = cover(&item.item, &now);
            if shown.is_empty() || !looked.insert(shown.to_string()) || !Path::new(shown).is_file() { continue; }
            covers.push(shown.to_string());
            if covers.len() == most { return Ok(covers); }
        }
    }
    Ok(covers)
}

#[cfg(test)]
mod tests;
