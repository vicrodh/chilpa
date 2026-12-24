//! What the network said of each artist, kept between runs: the biography,
//! where they began, who they played with and who sounds alike. A page seen
//! before shows it at once and asks nobody.
//!
//! One small database, at most 5,000 artists of 64 KiB each; the oldest
//! give way. Asking the network is the application's.
pub mod written;
use chilpa_meta::artist::{Origin, Relationships};
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::{Deserialize, Serialize};
use std::{path::{Path, PathBuf}, sync::{Mutex, OnceLock}, time::{SystemTime, UNIX_EPOCH}};

const ROWS: i64 = 5_000;
const BYTES: usize = 64 * 1024;
const DAY: i64 = 86_400;

/// What the network knows of one artist, as the page reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    /// Being asked now, with nothing older to show.
    #[serde(skip)]
    pub loading: bool,
    pub mbid: String,
    pub origin: Option<Origin>,
    pub relationships: Relationships,
    /// The biography and the artists held similar: a server's that holds
    /// the artist first, then Last.fm's for what it left empty.
    pub bio: String,
    pub bio_url: String,
    /// Where the biography was read: the server's name, or Last.fm.
    pub bio_source: String,
    pub similar: Vec<String>,
}

impl Known {
    pub fn is_empty(&self) -> bool { self.mbid.is_empty() && self.bio.is_empty() && self.similar.is_empty() }

    /// Takes from an older answer what this one lacks, for one that a
    /// service cut short.
    pub fn or(mut self, older: &Known) -> Known {
        if self.mbid.is_empty() {
            (self.mbid, self.origin, self.relationships) = (older.mbid.clone(), older.origin.clone(), older.relationships.clone());
        }
        if self.bio.is_empty() {
            (self.bio, self.bio_url, self.bio_source) = (older.bio.clone(), older.bio_url.clone(), older.bio_source.clone());
        }
        if self.similar.is_empty() { self.similar = older.similar.clone(); }
        self
    }

    /// How long it serves, in seconds: sixty days, a week without a
    /// biography, ten minutes when a service did not answer.
    pub fn lifetime(&self, whole: bool) -> i64 {
        if !whole { 600 } else if self.bio.is_empty() { 7 * DAY } else { 60 * DAY }
    }
}

pub fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64) }

/// The database, opened the first time it is needed.
pub struct Notes { path: PathBuf, db: OnceLock<Mutex<Option<Connection>>> }

impl Notes {
    pub fn new(path: PathBuf) -> Self { Self { path, db: OnceLock::new() } }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Option<T> {
        let db = self.db.get_or_init(|| Mutex::new(open(&self.path).ok()));
        let db = db.lock().unwrap_or_else(|error| error.into_inner());
        work(db.as_ref()?).ok()
    }

    /// What is kept under `key`, and until when it serves without asking.
    pub fn get(&self, key: &str) -> Option<(Known, i64)> {
        let (until, text): (i64, String) = self.with(|db| db.prepare_cached("SELECT until, known FROM artists WHERE key = ?1")?
            .query_row([key.to_lowercase()], |row| Ok((row.get(0)?, row.get(1)?))).optional())??;
        Some((serde_json::from_str(&text).ok()?, until))
    }

    pub fn put(&self, key: &str, known: &Known, until: i64) {
        let Ok(text) = serde_json::to_string(known) else { return };
        if text.len() > BYTES { return; }
        self.with(|db| {
            db.prepare_cached("INSERT INTO artists(key, until, known) VALUES (?1, ?2, ?3)
                ON CONFLICT(key) DO UPDATE SET until = excluded.until, known = excluded.known")?.execute(params![key.to_lowercase(), until, text])?;
            db.prepare_cached("DELETE FROM artists WHERE key IN (SELECT key FROM artists ORDER BY until DESC LIMIT -1 OFFSET ?1)")?.execute([ROWS])
        });
    }
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    open_as(path, "CREATE TABLE IF NOT EXISTS artists(key TEXT PRIMARY KEY, until INTEGER NOT NULL, known TEXT NOT NULL) WITHOUT ROWID;
        CREATE INDEX IF NOT EXISTS artists_until ON artists(until);")
}

fn open_as(path: &Path, tables: &str) -> rusqlite::Result<Connection> {
    if let Some(folder) = path.parent() { let _ = std::fs::create_dir_all(folder); }
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_millis(250))?;
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA cache_size = -512;")?;
    db.execute_batch(tables)?;
    Ok(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bowie() -> Known {
        Known { mbid: "id".into(), origin: Some(Origin { place: "Brixton".into(), ..Default::default() }), bio: "English singer.".into(),
            bio_source: "Last.fm".into(), similar: vec!["Iggy Pop".into()], ..Default::default() }
    }

    #[test]
    fn what_one_run_read_the_next_one_has() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.db");
        Notes::new(path.clone()).put("David Bowie", &bowie(), 100);
        let next = Notes::new(path);
        assert_eq!(next.get("david bowie"), Some((bowie(), 100)));
        assert_eq!(next.get("Venom"), None);
    }

    #[test]
    fn an_answer_cut_short_keeps_what_was_known_and_is_asked_again_soon() {
        let short = Known { similar: vec!["Lou Reed".into()], ..Default::default() };
        let merged = short.or(&bowie());
        assert_eq!((merged.bio.as_str(), merged.mbid.as_str(), merged.similar[0].as_str()), ("English singer.", "id", "Lou Reed"));
        assert_eq!((merged.lifetime(false), merged.lifetime(true), Known::default().lifetime(true)), (600, 60 * DAY, 7 * DAY));
    }
}
