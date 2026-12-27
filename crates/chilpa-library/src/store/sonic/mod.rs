//! What an analyzer heard in the local tracks, as it is kept. What is made
//! of it is `chilpa-sonic`'s.
//!
//! A result belongs to a model, its version and the music it heard. It is
//! read only while the track still has that music, told by its length, and
//! everything shown comes from one version of one model: `sonic_shown`.

pub mod at_once;
pub mod moods;
pub mod passes;
pub mod pending;
pub mod played;
pub mod vector;

use super::{now_unix, Library};
use rusqlite::{params, OptionalExtension};

/// The analyzer plugin. It also names the model of one that does not name its
/// own.
pub const ANALYZER: &str = "app.chilpa.mood";
pub const VECTOR_LENGTH: usize = 1280;
/// Bytes a result takes: a page of the database, where no two vectors fit,
/// and its scores again in the index that spares reading them.
const RESULT_BYTES: u64 = 4096 + 116;
/// And a failure or a mood.
const ROW_BYTES: u64 = 90;
/// Rows deleted at a time, so nobody waits long for the library.
const BATCH: usize = 500;

/// SQL: whether the size kept in the row `$r` is the one the file of the
/// track `$t` has now. One that is not known is taken for the same.
macro_rules! same_size {
    ($r:literal, $t:literal) => {
        concat!("NOT EXISTS (SELECT 1 FROM scanned_files sf WHERE sf.path = ", $t, ".external_id AND sf.size <> ", $r, ".size)")
    };
}
pub(crate) use same_size;

/// SQL: whether the result `$r` was heard in the music the track `$t` has
/// now: they last the same within a second. Saving tags changes the size of a
/// file and not its music, so the size decides only for a length that is not
/// known.
macro_rules! same_music {
    ($r:literal, $t:literal) => {
        concat!("(CASE WHEN ", $r, ".duration_ms > 0 AND ", $t, ".duration_ms > 0 THEN abs(", $r, ".duration_ms - ", $t,
            ".duration_ms) <= 1000 ELSE ", $crate::store::sonic::same_size!($r, $t), " END)")
    };
}
pub(crate) use same_music;

/// SQL: whether the failure `$f` was with the very file the track `$t` has
/// now. Any change is reason enough to try again.
macro_rules! same_file {
    ($f:literal, $t:literal) => {
        concat!("(", $f, ".duration_ms = ", $t, ".duration_ms AND ", $crate::store::sonic::same_size!($f, $t), ")")
    };
}
pub(crate) use same_file;

/// SQL: whether the track `$t` is a file on this computer that can play now.
macro_rules! playable {
    ($t:literal) => {
        concat!("(", $t, ".present = 1 AND ", $t, ".reachable = 1 AND ", $t, ".source_id IN (SELECT id FROM sources WHERE kind = 'local'))")
    };
}
pub(crate) use playable;

/// SQL: whether the track `$t` counts for anything the listener is shown: it
/// is on this computer or of a source that is on.
macro_rules! counts {
    ($t:literal) => {
        concat!($t, ".source_id IN (SELECT id FROM sources WHERE kind = 'local' OR enabled = 1)")
    };
}
pub(crate) use counts;

/// One version of one model. Two of them are never mixed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Model {
    pub name: String,
    pub version: i64,
}

impl Model {
    pub fn new(name: impl Into<String>, version: i64) -> Self {
        Self { name: name.into(), version }
    }
}

/// An analyzed track as the moods are worked out from it, without its vector.
#[derive(Clone, Copy, Debug)]
pub struct Scored {
    pub track: i64,
    /// Happy, sad, relaxed, aggressive, party and danceability.
    pub scores: [f32; 6],
}

impl Library {
    /// The model whose results are shown: the one the moods were last worked
    /// out from, or the one with the most results before they were.
    pub fn sonic_shown(&self) -> rusqlite::Result<Option<Model>> {
        if let Some(model) = self.sonic_shelf()? {
            return Ok(Some(model));
        }
        self.db.query_row(
            "SELECT model, version FROM sonic_results GROUP BY model, version ORDER BY count(*) DESC, max(analyzed_at) DESC LIMIT 1",
            [], |row| Ok(Model { name: row.get(0)?, version: row.get(1)? })).optional()
    }

    /// The model the moods were worked out from, whatever came of it. `None`
    /// before they ever were.
    pub fn sonic_shelf(&self) -> rusqlite::Result<Option<Model>> {
        self.db.prepare_cached("SELECT model, version FROM sonic_shelf")?.query_row([], |row| Ok(Model { name: row.get(0)?, version: row.get(1)? })).optional()
    }

    /// The model that heard a track last, or that failed one when none has
    /// heard any. `None` when nothing was ever tried.
    pub fn sonic_latest(&self) -> rusqlite::Result<Option<Model>> {
        let last = |sql: &str| self.db.query_row(sql, [], |row| Ok(Model { name: row.get(0)?, version: row.get(1)? })).optional();
        match last("SELECT model, version, max(analyzed_at) FROM sonic_results HAVING count(*) > 0")? {
            None => last("SELECT model, version, max(failed_at) FROM sonic_failures HAVING count(*) > 0"),
            heard => Ok(heard),
        }
    }

    /// How many tracks that can play have a result of that model.
    pub fn sonic_count(&self, model: &Model) -> rusqlite::Result<usize> {
        self.db.query_row(
            concat!("SELECT count(*) FROM sonic_results r INDEXED BY sonic_results_scores CROSS JOIN tracks t ON t.id = r.track_id
                WHERE r.model = ?1 AND r.version = ?2 AND ", playable!("t"), " AND ", same_music!("r", "t")),
            params![model.name, model.version], |row| row.get::<_, i64>(0)).map(|count| count as usize)
    }

    /// About how many bytes `forget_sonic` frees, of every model. It counts
    /// rows and reads none, for the vectors take most of the library.
    pub fn sonic_bytes(&self) -> rusqlite::Result<u64> {
        let rows = |table: &str| self.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).map(|rows| rows as u64);
        Ok(rows("sonic_results INDEXED BY sonic_results_scores")? * RESULT_BYTES + (rows("sonic_failures")? + rows("sonic_moods")?) * ROW_BYTES)
    }

    /// The scores of those tracks, by track id. The vectors stay on disk.
    pub fn sonic_scored(&self, model: &Model) -> rusqlite::Result<Vec<Scored>> {
        let mut stmt = self.db.prepare(concat!(
            "SELECT r.track_id, r.happy, r.sad, r.relaxed, r.aggressive, r.party, r.danceability
             FROM sonic_results r INDEXED BY sonic_results_scores CROSS JOIN tracks t ON t.id = r.track_id
             WHERE r.model = ?1 AND r.version = ?2 AND ", playable!("t"), " AND ", same_music!("r", "t"), " ORDER BY r.track_id"))?;
        let rows = stmt.query_map(params![model.name, model.version], |row| Ok(Scored {
            track: row.get(0)?,
            scores: [row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?],
        }))?;
        rows.collect()
    }

    /// Hands every vector of that model to `take`, one at a time and of
    /// length one, with the track it was heard in. Only tracks that can play.
    pub fn sonic_vectors(&self, model: &Model, mut take: impl FnMut(i64, &[f32])) -> rusqlite::Result<()> {
        let mut stmt = self.db.prepare(
            concat!("SELECT r.track_id, r.embedding FROM sonic_results r CROSS JOIN tracks t ON t.id = r.track_id
                WHERE r.model = ?1 AND r.version = ?2 AND ", playable!("t"), " AND ", same_music!("r", "t")))?;
        let mut rows = stmt.query(params![model.name, model.version])?;
        let mut unit = Vec::with_capacity(VECTOR_LENGTH);
        while let Some(row) = rows.next()? {
            if vector::unit_into(row.get_ref(1)?.as_blob()?, &mut unit) {
                take(row.get(0)?, &unit);
            }
        }
        Ok(())
    }

    /// The vectors of these tracks, for the ones that have one.
    pub fn sonic_vectors_of(&self, model: &Model, tracks: &[i64]) -> rusqlite::Result<Vec<(i64, Vec<f32>)>> {
        let mut stmt = self.db.prepare(
            concat!("SELECT r.embedding FROM sonic_results r JOIN tracks t ON t.id = r.track_id
                WHERE r.track_id = ?1 AND r.model = ?2 AND r.version = ?3 AND ", same_music!("r", "t")))?;
        let mut found = Vec::new();
        for track in tracks {
            let bytes: Option<Vec<u8>> = stmt.query_row(params![track, model.name, model.version], |row| row.get(0)).optional()?;
            found.extend(bytes.as_deref().and_then(vector::unit).map(|unit| (*track, unit)));
        }
        Ok(found)
    }

    /// Keeps what a model heard in a track, in the file it was read from.
    /// `false` when the track is gone or has other music by now: the result is
    /// of nothing the library holds.
    pub fn save_sonic_result(&self, heard: &pending::Waiting, model: &Model, scores: [f32; 6], embedding: &[f32]) -> rusqlite::Result<bool> {
        let packed = vector::pack(embedding)
            .filter(|_| scores.iter().all(|value| (0.0..=1.0).contains(value)))
            .ok_or_else(|| rusqlite::Error::InvalidParameterName("invalid analyzer features".into()))?;
        if !self.sonic_waiting(heard.id)?.is_some_and(|now| now.has_the_music_of(heard)) {
            return Ok(false);
        }
        self.db.execute(
            "INSERT OR REPLACE INTO sonic_results (track_id, model, version, duration_ms, size, happy, sad, relaxed,
                 aggressive, party, danceability, analyzed_at, embedding)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![heard.id, model.name, model.version, heard.duration_ms, heard.size, scores[0], scores[1], scores[2],
                scores[3], scores[4], scores[5], now_unix(), packed])?;
        self.db.execute("DELETE FROM sonic_failures WHERE track_id = ?1 AND model = ?2 AND version = ?3", params![heard.id, model.name, model.version])?;
        Ok(true)
    }

    /// The same for a track with the file it has now, for the tests.
    #[doc(hidden)]
    pub fn hear_now(&self, track: i64, model: &Model, scores: [f32; 6], embedding: &[f32]) -> rusqlite::Result<bool> {
        match self.sonic_waiting(track)? {
            Some(waiting) => self.save_sonic_result(&waiting, model, scores, embedding),
            None => Ok(false),
        }
    }

    /// Lets go of every model but this one, a few rows at a time.
    pub fn drop_other_sonic_models(&self, model: &Model) -> rusqlite::Result<()> {
        for table in ["sonic_results", "sonic_failures"] {
            self.delete_in_batches(table, "model <> ?1 OR version <> ?2", params![model.name, model.version])?;
        }
        Ok(())
    }

    /// Forgets the results, the failures, the moods and what was asked for,
    /// which goes first: nothing starts by itself on what is left if this is
    /// cut in the middle. What the listener turned down is theirs and stays.
    pub fn forget_sonic(&self) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM sonic_passes", [])?;
        for table in ["sonic_moods", "sonic_failures", "sonic_results"] {
            self.delete_in_batches(table, "1", [])?;
        }
        self.db.execute("DELETE FROM sonic_shelf", [])?;
        Ok(())
    }

    fn delete_in_batches(&self, table: &str, which: &str, args: impl rusqlite::Params + Clone) -> rusqlite::Result<()> {
        let delete = format!("DELETE FROM {table} WHERE track_id IN (SELECT track_id FROM {table} WHERE {which} LIMIT {BATCH}) AND ({which})");
        while self.db.execute(&delete, args.clone())? > 0 {}
        Ok(())
    }
}

#[cfg(test)]
mod tests;
