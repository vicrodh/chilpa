//! Reading a large library from several threads, for an answer somebody waits
//! for. Each has its own connection, so what they read is of nearly the same
//! moment and not of the same one: whoever puts it together takes a track that
//! came or went meanwhile.

use super::Library;
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};

/// A table whose ids go no further apart than this is read before the threads
/// would have started.
const LARGE: i64 = 20_000;
const READERS: i64 = 6;
/// Many more than readers: some processors have slow cores, and one with a
/// sixth of the library would keep the others waiting.
const PARTS: i64 = 48;

impl Library {
    /// Another reader of the same library, for a thread of its own. `None`
    /// when it is of no use, for one that is small, or when it would not see
    /// the same: in memory and inside a transaction.
    pub fn beside(&self) -> rusqlite::Result<Option<Library>> {
        let (first, last) = self.ends("tracks")?;
        self.shared().filter(|_| last - first > LARGE).map(Self::open_read_only).transpose()
    }

    /// The file, when another reader of it sees what this one does.
    fn shared(&self) -> Option<&Path> {
        self.file().filter(|_| self.db.is_autocommit())
    }

    /// The lowest row of a table and the highest.
    fn ends(&self, table: &str) -> rusqlite::Result<(i64, i64)> {
        // Each in its own query, or it reads every row.
        self.db.query_row(&format!("SELECT COALESCE((SELECT min(rowid) FROM {table}), 0), COALESCE((SELECT max(rowid) FROM {table}), 0)"), [], |row| Ok((row.get(0)?, row.get(1)?)))
    }

    /// Does the work for every row of a table, each thread taking the next
    /// stretch of them when it is done with one, and gives what came of it in
    /// their order. All in this thread for a small one, or when there can be
    /// no other reader.
    pub(crate) fn in_parts<T: Send>(&self, table: &str, work: impl Fn(&Library, RangeInclusive<i64>) -> rusqlite::Result<T> + Sync) -> rusqlite::Result<Vec<T>> {
        let (first, last) = self.ends(table)?;
        let Some(path) = self.shared().filter(|_| last - first > LARGE) else { return Ok(vec![work(self, i64::MIN..=i64::MAX)?]) };
        let long = (last - first) / PARTS + 1;
        let next = AtomicI64::new(0);
        let read = |library: &Library| -> rusqlite::Result<Vec<(i64, T)>> {
            let mut done = Vec::new();
            loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                if at >= PARTS {
                    return Ok(done);
                }
                // The first and the last take whatever has come since.
                let from = if at == 0 { i64::MIN } else { first + at * long };
                let to = if at == PARTS - 1 { i64::MAX } else { first + (at + 1) * long - 1 };
                done.push((at, work(library, from..=to)?));
            }
        };
        let mut found = std::thread::scope(|scope| {
            let others: Vec<_> = (1..READERS).map(|_| scope.spawn(|| read(&Self::open_read_only(path)?))).collect();
            let mut found = read(self)?;
            for other in others {
                found.extend(other.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))?);
            }
            Ok::<_, rusqlite::Error>(found)
        })?;
        found.sort_unstable_by_key(|(at, _)| *at);
        Ok(found.into_iter().map(|(_, part)| part).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    /// A thousand tracks spread over many ids, every tenth with a copy.
    fn library(path: &std::path::Path, last: i64) -> Library {
        let library = Library::open(path).unwrap();
        let local = library.source_id("local", "default").unwrap();
        library.db.execute_batch("BEGIN").unwrap();
        for at in 1..=1_000 {
            let song = if at % 10 == 0 { at - 1 } else { at };
            library.db.execute(
                "INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, '/m/' || ?1, 'Song ' || ?3, 'Artist', 60000, 1)",
                params![at * last / 1_000, local, song]).unwrap();
        }
        library.db.execute_batch("COMMIT").unwrap();
        library
    }

    #[test]
    fn in_parts_it_is_all_read_once_and_in_order() {
        let folder = tempfile::tempdir().unwrap();
        let ids = |library: &Library, of: RangeInclusive<i64>| -> rusqlite::Result<Vec<i64>> {
            library.db.prepare("SELECT id FROM tracks WHERE id BETWEEN ?1 AND ?2 ORDER BY id")?.query_map([of.start(), of.end()], |row| row.get(0))?.collect()
        };
        for (last, parts) in [(LARGE, 1), (LARGE + 2_000, 48), (LARGE * 9, 48)] {
            let library = library(&folder.path().join(format!("{last}.db")), last);
            let found = library.in_parts("tracks", ids).unwrap();
            assert_eq!((found.len(), found.concat()), (parts, ids(&library, i64::MIN..=i64::MAX).unwrap()));
            library.db.execute_batch("BEGIN").unwrap();
            assert_eq!(library.in_parts("tracks", ids).unwrap().len(), 1, "another connection would not see what this one is writing");
        }
    }

    #[test]
    fn the_recordings_are_the_same_in_parts() {
        let folder = tempfile::tempdir().unwrap();
        let library = library(&folder.path().join("library.db"), LARGE * 2);
        let (whole, parts) = (library.recordings().unwrap(), library.recordings_at_once().unwrap());
        let told = |of: &crate::store::recordings::Recordings| of.ids().map(|id| (id, of.copies(id).to_vec())).collect::<Vec<_>>();
        assert_eq!(told(&whole), told(&parts));
        assert_eq!(told(&whole).len(), 900);
        library.db.prepare("SELECT id FROM tracks").unwrap().query_map([], |row| row.get::<_, i64>(0)).unwrap()
            .for_each(|id| { let id = id.unwrap(); assert_eq!(whole.of(id), parts.of(id)) });
    }
}
