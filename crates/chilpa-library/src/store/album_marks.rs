//! What travels with a record when two records become one.
//!
//! Every place that folds one record into another calls this before it
//! deletes the one folded: stars, artwork, the heart and the tags are the
//! listener's, and a delete would take them with it.

use rusqlite::{params, Connection};

/// Carries the marks of `from` to `to`. Returns how many rows it wrote.
pub(crate) fn carry(db: &Connection, from: i64, to: i64) -> rusqlite::Result<usize> {
    let mut changed = super::ratings::merge_album_rating(db, from, to)?;
    changed += super::artwork::carry_album_artwork(db, from, to)?;
    changed += db.execute(
        "INSERT OR IGNORE INTO album_favorites (album_id, added_at)
         SELECT ?2, added_at FROM album_favorites WHERE album_id = ?1",
        params![from, to],
    )?;
    changed += db.execute(
        "INSERT OR IGNORE INTO album_tags (tag_id, album_id, origin, added_at)
         SELECT tag_id, ?2, origin, added_at FROM album_tags WHERE album_id = ?1",
        params![from, to],
    )?;
    Ok(changed)
}
