//! Keeps the stored sort keys filled (`schema/artist_sort.rs`): the key of
//! each record's and track's title, and the key of each artist on every row
//! that names it.
//!
//! A write leaves a title without a key (`NULL`) or puts an artist's name on
//! `artist_sort_stale`; [`settle`] fills the one and works out the other
//! again. It runs before each of the library's own transactions commits,
//! before a scan's batch commits, when the library opens, and, without
//! waiting for a lock, before a big list is read on a connection that can
//! write: a list never orders by a key that is missing.

use crate::artist_sort;
use rusqlite::{params, Connection};

/// What a title sorts by: its key, without the spaces around it.
pub fn title_key(title: &str) -> String {
    chilpa_collate::natural_key(title.trim())
}

/// Whether a write left something for [`settle`]. Five probes of partial
/// indexes and of a small table.
pub(crate) fn unsettled(db: &Connection) -> rusqlite::Result<bool> {
    db.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM artist_sort_stale)
             OR EXISTS (SELECT 1 FROM tracks WHERE title_key IS NULL)
             OR EXISTS (SELECT 1 FROM albums WHERE title_key IS NULL)
             OR EXISTS (SELECT 1 FROM tracks WHERE artist_key IS NULL)
             OR EXISTS (SELECT 1 FROM albums WHERE artist_key IS NULL)",
    )?
    .query_row([], |r| r.get(0))
}

/// Fills every key a write left unset and works out again the key of each
/// artist a write named. Inside the caller's transaction.
pub(crate) fn settle(db: &Connection) -> rusqlite::Result<()> {
    fill_titles(db, "albums")?;
    fill_titles(db, "tracks")?;
    // A row without a key whose name never reached the list: written before
    // the triggers were there.
    db.prepare_cached("INSERT INTO artist_sort_stale(name) SELECT DISTINCT trim(artist) FROM tracks WHERE artist_key IS NULL")?.execute([])?;
    db.prepare_cached("INSERT INTO artist_sort_stale(name) SELECT DISTINCT trim(album_artist) FROM albums WHERE artist_key IS NULL")?.execute([])?;
    let names: Vec<String> = db.prepare_cached("SELECT DISTINCT name FROM artist_sort_stale")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for name in &names {
        settle_artist(db, name)?;
    }
    // A name stored with spaces around it is not the trimmed one to NOCASE:
    // it takes the key of its trimmed name, or it would stay unset and come
    // back here on every write.
    db.prepare_cached(
        "UPDATE tracks SET artist_key = (SELECT sort_key FROM artist_keys WHERE name = trim(tracks.artist))
         WHERE artist_key IS NULL",
    )?
    .execute([])?;
    db.prepare_cached(
        "UPDATE albums SET artist_key = (SELECT sort_key FROM artist_keys WHERE name = trim(albums.album_artist))
         WHERE artist_key IS NULL",
    )?
    .execute([])?;
    db.prepare_cached("DELETE FROM artist_sort_stale")?.execute([])?;
    Ok(())
}

fn fill_titles(db: &Connection, table: &str) -> rusqlite::Result<()> {
    let unset: Vec<(i64, String)> = db
        .prepare_cached(&format!("SELECT id, title FROM {table} WHERE title_key IS NULL"))?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut set = db.prepare_cached(&format!("UPDATE {table} SET title_key = ?2 WHERE id = ?1"))?;
    for (id, title) in unset {
        set.execute(params![id, title_key(&title)])?;
    }
    Ok(())
}

/// The sort tags the rows of an artist carry, with how many carry each: a
/// track's own for its artist, and the record's for its album artist.
fn votes(db: &Connection, name: &str) -> rusqlite::Result<Vec<(String, usize)>> {
    db.prepare_cached(
        "SELECT artist_sort, count(*) FROM tracks
          WHERE artist = ?1 COLLATE NOCASE AND artist_sort <> '' GROUP BY artist_sort
         UNION ALL
         SELECT album_artist_sort, count(*) FROM tracks
          WHERE album_credit = ?1 COLLATE NOCASE AND album_artist_sort <> '' GROUP BY album_artist_sort",
    )?
    .query_map([name], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?
    .collect()
}

/// One artist's key, worked out from its rows, kept and copied to them.
fn settle_artist(db: &Connection, name: &str) -> rusqlite::Result<()> {
    // Nobody is named by an empty name: no tag votes for it.
    let key = if name.trim().is_empty() { artist_sort::default_key(name) } else { artist_sort::key_of(name, &votes(db, name)?) };
    db.prepare_cached(
        "INSERT INTO artist_keys(name, sort_key) VALUES (?1, ?2)
         ON CONFLICT(name) DO UPDATE SET sort_key = excluded.sort_key WHERE sort_key IS NOT excluded.sort_key",
    )?
    .execute(params![name, key])?;
    db.prepare_cached("UPDATE tracks SET artist_key = ?2 WHERE artist = ?1 COLLATE NOCASE AND artist_key IS NOT ?2")?.execute(params![name, key])?;
    db.prepare_cached("UPDATE albums SET artist_key = ?2 WHERE album_artist = ?1 COLLATE NOCASE AND artist_key IS NOT ?2")?.execute(params![name, key])?;
    Ok(())
}

impl crate::Library {
    /// Before a big list is read: fills what a write left unset, on a
    /// connection that can write and is not inside a transaction, without
    /// waiting for another writer. When it cannot, the list is read as it is
    /// and the writer's own commit settles it.
    pub(crate) fn settle_keys_for_reading(&self) {
        if !self.db.is_autocommit() || self.db.is_readonly(rusqlite::MAIN_DB).unwrap_or(true) {
            return;
        }
        if !unsettled(&self.db).unwrap_or(false) {
            return;
        }
        let _ = self.settle_without_waiting();
    }

    fn settle_without_waiting(&self) -> rusqlite::Result<()> {
        let waits: i64 = self.db.query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
        self.db.busy_timeout(std::time::Duration::ZERO)?;
        let settled = (|| {
            let tx = rusqlite::Transaction::new_unchecked(&self.db, rusqlite::TransactionBehavior::Immediate)?;
            settle(&tx)?;
            tx.commit()
        })();
        self.db.busy_timeout(std::time::Duration::from_millis(waits.max(0) as u64))?;
        settled
    }

    /// Fills every key a write left unset: for a writer that does not go
    /// through a transaction of the library's own.
    pub fn settle_sort_keys(&self) -> rusqlite::Result<()> {
        // Its commit settles them (`store::Writing`).
        self.own_transaction()?.finish()
    }
}
