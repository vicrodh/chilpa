//! The biographies the listener wrote or chose. They are theirs, so they
//! live with their data and never with the caches.
use crate::open_as;
use rusqlite::{params, Connection, OptionalExtension as _};
use std::{path::PathBuf, sync::Mutex};

/// The longest text kept, in characters.
pub const LONGEST: usize = 20_000;

/// A biography the listener keeps. An empty text shows none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text { pub text: String, /// Where it was read, empty when they wrote it.
    pub source: String, pub url: String }

pub struct Written { path: PathBuf, db: Mutex<Option<Connection>> }

impl Written {
    pub fn new(path: PathBuf) -> Self { Self { path, db: Mutex::new(None) } }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let mut db = self.db.lock().unwrap_or_else(|error| error.into_inner());
        if db.is_none() {
            *db = Some(open_as(&self.path, "CREATE TABLE IF NOT EXISTS biographies(name TEXT PRIMARY KEY, text TEXT NOT NULL, source TEXT NOT NULL, url TEXT NOT NULL) WITHOUT ROWID;")?);
        }
        work(db.as_ref().expect("it was just opened"))
    }

    /// What the listener keeps for the artist, if anything.
    pub fn get(&self, name: &str) -> Option<Text> {
        // Nothing is created for who never wrote one.
        if !self.path.exists() { return None; }
        self.with(|db| db.prepare_cached("SELECT text, source, url FROM biographies WHERE name = ?1")?
            .query_row([key(name)], |row| Ok(Text { text: row.get(0)?, source: row.get(1)?, url: row.get(2)? })).optional()).ok()?
    }

    /// Keeps it, or with `None` goes back to what the network says. Whether
    /// it was written.
    pub fn set(&self, name: &str, text: Option<&Text>) -> bool {
        if key(name).is_empty() { return false; }
        match text {
            Some(text) => self.with(|db| db.execute("INSERT OR REPLACE INTO biographies(name, text, source, url) VALUES (?1, ?2, ?3, ?4)",
                params![key(name), text.text.trim().chars().take(LONGEST).collect::<String>(), text.source, text.url])).is_ok(),
            None => !self.path.exists() || self.with(|db| db.execute("DELETE FROM biographies WHERE name = ?1", [key(name)])).is_ok(),
        }
    }
}

fn key(name: &str) -> String { name.trim().to_lowercase() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_kept_an_empty_one_too_until_the_listener_takes_it_back() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("texts.db");
        let written = Written::new(path.clone());
        assert_eq!(written.get("Venom"), None);
        assert!(!path.exists(), "reading creates nothing");
        let text = Text { text: "Newcastle, 1979.".into(), ..Default::default() };
        assert!(written.set("Venom", Some(&text)));
        assert_eq!(Written::new(path.clone()).get(" VENOM "), Some(text));
        assert!(written.set("Venom", Some(&Text::default())));
        assert_eq!(written.get("Venom"), Some(Text::default()), "none is shown");
        assert!(written.set("Venom", None));
        assert_eq!(written.get("Venom"), None);
    }
}
