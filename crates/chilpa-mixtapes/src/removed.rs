//! The covers of the items that were removed. An item can come back while the
//! window that removed it is there, and its cover has to be there too, so
//! each is kept, by the item it was of, until Chilpa starts again.
//!
//! These rows only name files, for `Library::artwork_in_use`. Whether one
//! goes is decided by who has the files.

use crate::model::Item;
use chilpa_library::Library;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::collections::HashSet;

/// Keeps the cover of an item, in the transaction that takes it out.
pub(crate) fn keep(db: &Connection, item: &Item) -> rusqlite::Result<()> {
    if item.item.cover.is_empty() { return Ok(()); }
    db.prepare_cached("INSERT OR REPLACE INTO mixtape_removed_covers (item_id, cover) VALUES (?1, ?2)")?
        .execute(params![item.id, item.item.cover]).map(drop)
}

/// The item is back, and names its cover itself.
pub(crate) fn came_back(db: &Connection, item: i64) -> rusqlite::Result<()> {
    db.prepare_cached("DELETE FROM mixtape_removed_covers WHERE item_id = ?1")?.execute([item]).map(drop)
}

/// The removed items whose covers are kept, the first added first. No id is
/// given out twice: one read at a start is never that of an item removed
/// after it.
pub fn items(lib: &Library) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = lib.connection().prepare("SELECT item_id FROM mixtape_removed_covers ORDER BY item_id")?;
    let rows = stmt.query_map([], |row| row.get(0))?;
    rows.collect()
}

/// Forgets these items, which can no longer come back, and then hands each of
/// their covers to `let_go`, once. While a row is there its file is in use,
/// so in the other order none would go. Cut short in between, a file stays
/// that nobody shows; one that is shown is never missing.
pub fn release(lib: &Library, items: &[i64], mut let_go: impl FnMut(&str)) -> rusqlite::Result<()> {
    let tx = Transaction::new_unchecked(lib.connection(), TransactionBehavior::Immediate)?;
    let (mut seen, mut covers) = (HashSet::new(), Vec::new());
    {
        let mut take = tx.prepare("DELETE FROM mixtape_removed_covers WHERE item_id = ?1 RETURNING cover")?;
        for item in items {
            let cover: Option<String> = take.query_row([item], |row| row.get(0)).optional()?;
            if let Some(cover) = cover.filter(|cover| seen.insert(cover.clone())) { covers.push(cover); }
        }
    }
    tx.commit()?;
    for cover in covers { let_go(&cover); }
    Ok(())
}

#[cfg(test)]
mod tests;
