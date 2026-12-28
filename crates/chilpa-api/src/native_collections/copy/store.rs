//! One SQLite file holds a copy of each walked collection: the filter columns
//! next to the wire item, so a filter is a WHERE clause and never a scan of JSON.
//! The file is bounded (64 MiB) and evicts the least recently used copy.
use chilpa_library::store::query::fold;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value as Sql};
use serde_json::{Value, json};
use std::path::Path;

/// Pages of 4 KiB: 16384 of them make the 64 MiB file.
const MAX_PAGES: u32 = 16384;
/// The write-ahead log lives outside `max_page_count`; once checkpointed it
/// is truncated to this size, so the file plus its log stays near 68 MiB.
const JOURNAL_LIMIT: u64 = 4 * 1024 * 1024;
/// How long a write waits for the other thread's.
const BUSY: std::time::Duration = std::time::Duration::from_secs(2);
/// Rows kept per copy.
pub(super) const MAX_ROWS: usize = 20_000;
/// Largest stored item, in bytes of JSON.
const MAX_ITEM: usize = 64 * 1024;
/// Said when a walk's copy was evicted or forgotten before it finished.
pub(super) const REMOVED: &str = "The collection copy was removed while it was being read.";
pub(super) const UNFILTERED: &str = "This column cannot be filtered.";
/// Said when the file is full and no other copy is left to evict.
pub(super) const FULL: &str = "The collection copies are full.";
/// Choices returned per column page.
const CHOICES: usize = 100;
pub(super) const FIELDS: [&str; 7] = ["title", "artist", "album", "label", "year", "quality", "kind"];

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Clone, Debug)]
pub(super) struct CopyMeta {
    pub id: i64,
    pub plugin: String,
    pub route: String,
    pub revision: Option<String>,
    pub boot: String,
    pub generation: u64,
    pub epoch: u64,
    /// Marks set since the copy was walked: a change made here that the
    /// plugin's revision may not show. Zero means none.
    pub stale: u64,
    pub complete: bool,
    pub limited: bool,
    pub skipped: usize,
}

/// A field maps to an array of keys, or `favorite` to a boolean.
pub(super) type Filters = serde_json::Map<String, Value>;

pub(super) struct CopyStore {
    db: Connection,
}

struct Columns {
    values: [String; 7],
    favorite: bool,
}

fn text(item: &Value, key: &str) -> String {
    item.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn columns(item: &Value) -> Columns {
    let year = match item.get("year").and_then(Value::as_u64) {
        Some(year) => year.to_string(),
        None => text(item, "release_date").chars().take(4).collect(),
    };
    let quality = match crate::source_catalog::native::format(item).map(|f| f.quality().tier.rank()) {
        Some(1) => "lossy",
        Some(2) => "lossless",
        Some(3) => "hires",
        Some(4) => "dsd",
        _ => "",
    };
    Columns {
        values: [
            text(item, "title"),
            text(item, "artist"),
            text(item, "album"),
            text(item, "label"),
            year,
            quality.to_string(),
            text(item, "kind"),
        ],
        favorite: item.get("favorite").and_then(Value::as_bool) == Some(true),
    }
}

/// The item to store: whole, or without its image and description, or none.
fn bounded(item: &Value) -> Option<String> {
    let whole = serde_json::to_string(item).ok()?;
    if whole.len() <= MAX_ITEM {
        return Some(whole);
    }
    let mut trimmed = item.clone();
    if let Some(fields) = trimmed.as_object_mut() {
        fields.remove("image");
        fields.remove("description");
    }
    serde_json::to_string(&trimmed).ok().filter(|s| s.len() <= MAX_ITEM)
}

/// `AND` conditions for the filters, leaving out the one on `skip`.
fn conditions(filters: &Filters, skip: &str) -> (String, Vec<Sql>) {
    let mut clause = String::new();
    let mut args = Vec::new();
    for (field, wanted) in filters {
        if field == skip {
            continue;
        }
        if field == "favorite" {
            if let Some(flag) = wanted.as_bool() {
                clause.push_str(" AND favorite=?");
                args.push(Sql::Integer(i64::from(flag)));
            }
        } else if let Some(name) = FIELDS.iter().find(|f| *f == field) {
            let keys: Vec<&str> = wanted.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if keys.is_empty() {
                continue;
            }
            clause.push_str(&format!(" AND {name} IN ({})", vec!["?"; keys.len()].join(",")));
            args.extend(keys.into_iter().map(|k| Sql::Text(k.to_string())));
        }
    }
    (clause, args)
}

impl CopyStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_pages(path, MAX_PAGES)
    }

    #[cfg(test)]
    pub fn open_with_pages(path: &Path, pages: u32) -> Result<Self, String> {
        Self::open_pages(path, pages)
    }

    /// A copy file is a cache: one that cannot be read, or that was made with
    /// other limits, is deleted with its log and created again, once.
    fn open_pages(path: &Path, pages: u32) -> Result<Self, String> {
        // The walker and the reader open the file on their first job, often
        // at once. Switching a new file to WAL and creating its tables fails
        // with "database is locked" (the busy timeout does not cover it), so
        // opens in this process take turns.
        static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _turn = OPENING.lock().unwrap_or_else(|error| error.into_inner());
        match Self::try_open(path, pages) {
            Ok(store) => Ok(store),
            Err((_, true)) => {
                for suffix in ["", "-wal", "-shm"] {
                    let mut name = path.as_os_str().to_owned();
                    name.push(suffix);
                    let _ = std::fs::remove_file(name);
                }
                Self::try_open(path, pages).map_err(|(failure, _)| failure)
            }
            Err((failure, false)) => Err(failure),
        }
    }

    /// The error says whether recreating the file could help.
    fn try_open(path: &Path, pages: u32) -> Result<Self, (String, bool)> {
        let fatal = |failure: rusqlite::Error| {
            let recoverable = matches!(
                failure.sqlite_error_code(),
                Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
            );
            (failure.to_string(), recoverable)
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| (e.to_string(), false))?;
        }
        let db = Connection::open(path).map_err(fatal)?;
        db.busy_timeout(BUSY).map_err(fatal)?;
        db.execute_batch(&format!(
            "PRAGMA page_size=4096; PRAGMA max_page_count={pages}; PRAGMA cache_size=-512;
            PRAGMA mmap_size=0; PRAGMA journal_mode=WAL; PRAGMA journal_size_limit={JOURNAL_LIMIT}; PRAGMA synchronous=NORMAL;
            PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;
            CREATE TABLE IF NOT EXISTS copies(id INTEGER PRIMARY KEY AUTOINCREMENT, plugin TEXT NOT NULL, route TEXT UNIQUE NOT NULL,
                revision TEXT, boot TEXT NOT NULL, generation INTEGER NOT NULL, epoch INTEGER NOT NULL,
                rows INTEGER NOT NULL DEFAULT 0, complete INTEGER NOT NULL DEFAULT 0, limited INTEGER NOT NULL DEFAULT 0,
                skipped INTEGER NOT NULL DEFAULT 0, touched INTEGER NOT NULL, stale INTEGER NOT NULL DEFAULT 0);
            CREATE INDEX IF NOT EXISTS copy_lru ON copies(touched);
            CREATE INDEX IF NOT EXISTS copy_plugin ON copies(plugin);
            CREATE TABLE IF NOT EXISTS copy_rows(copy_id INTEGER NOT NULL REFERENCES copies(id) ON DELETE CASCADE,
                position INTEGER NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL, artist TEXT NOT NULL,
                album TEXT NOT NULL, label TEXT NOT NULL, year TEXT NOT NULL, quality TEXT NOT NULL,
                favorite INTEGER NOT NULL, item TEXT NOT NULL, PRIMARY KEY(copy_id, position));"
        ))
        .map_err(fatal)?;
        // A file made before the mark existed gets its column.
        let marked: i64 =
            db.query_row("SELECT COUNT(*) FROM pragma_table_info('copies') WHERE name='stale'", [], |row| row.get(0)).map_err(fatal)?;
        if marked == 0 {
            db.execute_batch("ALTER TABLE copies ADD COLUMN stale INTEGER NOT NULL DEFAULT 0").map_err(fatal)?;
        }
        let max: i64 = db.query_row("PRAGMA max_page_count", [], |row| row.get(0)).map_err(fatal)?;
        let size: i64 = db.query_row("PRAGMA page_size", [], |row| row.get(0)).map_err(fatal)?;
        if max > i64::from(MAX_PAGES) || size != 4096 {
            return Err(("The collection copies exceed their storage limit.".into(), true));
        }
        Ok(Self { db })
    }

    /// A write transaction that takes the write lock at once, so a second
    /// thread touching `touched` cannot fail it half way.
    fn write(&self) -> rusqlite::Result<rusqlite::Transaction<'_>> {
        rusqlite::Transaction::new_unchecked(&self.db, rusqlite::TransactionBehavior::Immediate)
    }

    /// Runs a write; when the file is full, deletes the least recently used
    /// copy other than `active` and tries once more, until nothing is left to drop.
    fn room<T>(&self, active: i64, mut write: impl FnMut() -> rusqlite::Result<T>) -> Result<T, String> {
        loop {
            match write() {
                Ok(value) => return Ok(value),
                Err(rusqlite::Error::SqliteFailure(code, message)) if code.code == rusqlite::ErrorCode::DiskFull => {
                    let oldest: Option<i64> = self
                        .db
                        .query_row("SELECT id FROM copies WHERE id<>?1 ORDER BY touched,id LIMIT 1", [active], |row| row.get(0))
                        .optional()
                        .map_err(error)?;
                    let Some(oldest) = oldest else {
                        eprintln!("collection copy: {}", rusqlite::Error::SqliteFailure(code, message));
                        return Err(FULL.into());
                    };
                    // The failed transaction has rolled back; freed pages are reused.
                    self.db.execute("DELETE FROM copies WHERE id=?1", [oldest]).map_err(error)?;
                }
                Err(failure) => return Err(failure.to_string()),
            }
        }
    }

    /// The copy of a route, marked as just used.
    pub fn meta(&self, route: &str) -> Result<Option<CopyMeta>, String> {
        let found = self
            .db
            .query_row(
                "SELECT id,plugin,route,revision,boot,generation,epoch,complete,limited,skipped,stale FROM copies WHERE route=?1",
                [route],
                |row| {
                    Ok(CopyMeta {
                        id: row.get(0)?,
                        plugin: row.get(1)?,
                        route: row.get(2)?,
                        revision: row.get(3)?,
                        boot: row.get(4)?,
                        generation: row.get::<_, i64>(5)? as u64,
                        epoch: row.get::<_, i64>(6)? as u64,
                        complete: row.get::<_, i64>(7)? != 0,
                        limited: row.get::<_, i64>(8)? != 0,
                        skipped: row.get::<_, i64>(9)? as usize,
                        stale: row.get::<_, i64>(10)? as u64,
                    })
                },
            )
            .optional()
            .map_err(error)?;
        if let Some(meta) = &found {
            // Touching is only the eviction order, so it never waits: with no
            // busy timeout a write held by the other thread skips it at once.
            let _ = self.db.busy_timeout(std::time::Duration::ZERO);
            let _ = self.db.execute("UPDATE copies SET touched=?2 WHERE id=?1", params![meta.id, crate::now_unix()]);
            let _ = self.db.busy_timeout(BUSY);
        }
        Ok(found)
    }

    /// Starts a walk: the route's copy, incomplete, with its old rows kept
    /// until the new ones overwrite them.
    pub fn begin(&self, meta: &CopyMeta) -> Result<i64, String> {
        self.room(0, || {
            self.db.execute(
                "INSERT INTO copies(plugin,route,revision,boot,generation,epoch,touched) VALUES(?1,?2,?3,?4,?5,?6,?7)
                 ON CONFLICT(route) DO UPDATE SET plugin=?1,revision=?3,boot=?4,generation=?5,epoch=?6,complete=0,touched=?7",
                params![meta.plugin, meta.route, meta.revision, meta.boot, meta.generation as i64, meta.epoch as i64, crate::now_unix()],
            )?;
            self.db.query_row("SELECT id FROM copies WHERE route=?1", [&meta.route], |row| row.get(0))
        })
    }

    /// Stores `items` from position `first`. Returns `(stored, skipped)`: an item
    /// that is too large is skipped; rows past the 20,000 cap count in neither,
    /// the caller reports `limited` for them.
    pub fn put(&self, copy: i64, first: usize, items: &[Value]) -> Result<(usize, usize), String> {
        // Items too large to keep are counted apart from rows past the cap.
        let wanted = items.len().min(MAX_ROWS.saturating_sub(first));
        let rows: Vec<(usize, Option<(Columns, String)>)> = items[..wanted]
            .iter()
            .enumerate()
            .map(|(n, item)| (first + n, bounded(item).map(|body| (columns(item), body))))
            .collect();
        let stored = rows.iter().filter(|(_, row)| row.is_some()).count();
        self.room(copy, || {
            let tx = self.write()?;
            {
                let mut write = tx.prepare_cached(
                    "INSERT OR REPLACE INTO copy_rows(copy_id,position,kind,title,artist,album,label,year,quality,favorite,item)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                )?;
                let mut drop = tx.prepare_cached("DELETE FROM copy_rows WHERE copy_id=?1 AND position=?2")?;
                for (position, row) in &rows {
                    match row {
                        Some((c, body)) => {
                            let v = &c.values;
                            write.execute(params![copy, *position as i64, v[6], v[0], v[1], v[2], v[3], v[4], v[5], i64::from(c.favorite), body])?;
                        }
                        None => {
                            drop.execute(params![copy, *position as i64])?;
                        }
                    }
                }
            }
            tx.commit()
        })?;
        Ok((stored, wanted - stored))
    }

    /// Ends a walk: the copy is complete with `rows` positions; the old tail goes.
    /// A copy evicted or forgotten during the walk is an error, not a success.
    pub fn finish(&self, copy: i64, rows: usize, limited: bool, skipped: usize) -> Result<(), String> {
        let updated = self.room(copy, || {
            let tx = self.write()?;
            tx.execute("DELETE FROM copy_rows WHERE copy_id=?1 AND position>=?2", params![copy, rows as i64])?;
            let updated = tx.execute(
                "UPDATE copies SET rows=?2,limited=?3,skipped=?4,complete=1,touched=?5 WHERE id=?1",
                params![copy, rows as i64, i64::from(limited), skipped as i64, crate::now_unix()],
            )?;
            tx.commit()?;
            Ok(updated)
        })?;
        if updated == 0 {
            return Err(REMOVED.into());
        }
        Ok(())
    }

    pub fn count(&self, copy: i64, filters: &Filters) -> Result<usize, String> {
        let (clause, mut args) = conditions(filters, "");
        args.insert(0, Sql::Integer(copy));
        let n: i64 = self
            .db
            .query_row(&format!("SELECT COUNT(*) FROM copy_rows WHERE copy_id=?{clause}"), params_from_iter(args), |row| row.get(0))
            .map_err(error)?;
        Ok(n as usize)
    }

    fn select(&self, copy: i64, filters: &Filters, extra: &str, first: i64, limit: i64) -> Result<Vec<(usize, Value)>, String> {
        let (clause, mut args) = conditions(filters, "");
        args.insert(0, Sql::Integer(copy));
        args.push(Sql::Integer(limit));
        args.push(Sql::Integer(first));
        let mut query = self
            .db
            .prepare(&format!("SELECT position,item FROM copy_rows WHERE copy_id=?{extra}{clause} ORDER BY position LIMIT ? OFFSET ?"))
            .map_err(error)?;
        let rows = query
            .query_map(params_from_iter(args), |row| Ok((row.get::<_, i64>(0)? as usize, row.get::<_, String>(1)?)))
            .map_err(error)?;
        let mut out = Vec::new();
        for row in rows {
            let (position, body) = row.map_err(error)?;
            out.push((position, serde_json::from_str(&body).map_err(error)?));
        }
        Ok(out)
    }

    pub fn rows(&self, copy: i64, filters: &Filters, first: usize, limit: usize) -> Result<Vec<(usize, Value)>, String> {
        self.select(copy, filters, "", first as i64, limit as i64)
    }

    #[cfg(test)]
    pub fn tracks(&self, copy: i64, filters: &Filters, limit: usize) -> Result<Vec<(usize, Value)>, String> {
        self.tracks_after(copy, filters, None, limit)
    }

    /// Tracks past position `after`, in order: a list read in chunks stays
    /// in step even while a walk rewrites rows behind it.
    pub fn tracks_after(&self, copy: i64, filters: &Filters, after: Option<usize>, limit: usize) -> Result<Vec<(usize, Value)>, String> {
        let extra = match after {
            Some(position) => format!(" AND kind='track' AND position>{position}"),
            None => " AND kind='track'".to_string(),
        };
        self.select(copy, filters, &extra, 0, limit as i64)
    }

    /// The item at `position`, if it passes `filters`.
    pub fn passing(&self, copy: i64, filters: &Filters, position: usize) -> Result<Option<Value>, String> {
        Ok(self.select(copy, filters, &format!(" AND position={position}"), 0, 1)?.pop().map(|(_, item)| item))
    }

    pub fn item(&self, copy: i64, position: usize) -> Result<Option<Value>, String> {
        let body: Option<String> = self
            .db
            .query_row("SELECT item FROM copy_rows WHERE copy_id=?1 AND position=?2", params![copy, position as i64], |row| row.get(0))
            .optional()
            .map_err(error)?;
        body.map(|b| serde_json::from_str(&b).map_err(error)).transpose()
    }

    /// The values of one column with their counts, over the rows that pass
    /// every filter but the one on that column.
    pub fn column(&self, copy: i64, filters: &Filters, field: &str, search: &str, cursor: &str) -> Result<Value, String> {
        let start: usize = cursor.parse().unwrap_or(0);
        let answer = |items: Vec<Value>, next: String, more: bool, failure: &str| {
            json!({"field": field, "search": search, "cursor": cursor, "items": items, "next": next, "more": more, "error": failure})
        };
        if field != "favorite" && !FIELDS.contains(&field) {
            return Ok(answer(Vec::new(), String::new(), false, UNFILTERED));
        }
        let (clause, mut args) = conditions(filters, field);
        args.insert(0, Sql::Integer(copy));
        let mut query = self
            .db
            .prepare(&format!("SELECT {field},COUNT(*) FROM copy_rows WHERE copy_id=?{clause} GROUP BY {field}"))
            .map_err(error)?;
        let grouped = query
            .query_map(params_from_iter(args), |row| {
                let key = match row.get_ref(0)? {
                    rusqlite::types::ValueRef::Integer(flag) => (flag != 0).to_string(),
                    other => other.as_str().unwrap_or_default().to_string(),
                };
                Ok((key, row.get::<_, i64>(1)?))
            })
            .map_err(error)?;
        let needle = fold(search);
        // `favorite` lists "true" and "false"; the caller turns the choice into a JSON boolean.
        let mut keys = Vec::new();
        for group in grouped {
            let (key, count) = group.map_err(error)?;
            let folded = fold(&key);
            if folded.contains(&needle) {
                keys.push((key.is_empty(), folded, key, count));
            }
        }
        keys.sort();
        let more = keys.len() > start + CHOICES;
        let items = keys
            .into_iter()
            .skip(start)
            .take(CHOICES)
            .map(|(_, _, key, count)| json!({"key": key, "label": key, "count": count}))
            .collect();
        let next = if more { (start + CHOICES).to_string() } else { String::new() };
        Ok(answer(items, next, more, ""))
    }

    /// Marks every copy of a plugin as changed since it was walked.
    pub fn mark_stale(&self, plugin: &str) -> Result<(), String> {
        self.db.execute("UPDATE copies SET stale=stale+1 WHERE plugin=?1", [plugin]).map_err(error)?;
        Ok(())
    }

    /// Clears the marks a finished walk answers for: those already set when
    /// it started (`seen`). A mark set while it ran stays.
    pub fn clear_stale(&self, copy: i64, seen: u64) -> Result<(), String> {
        self.db.execute("UPDATE copies SET stale=0 WHERE id=?1 AND stale<=?2", params![copy, seen as i64]).map_err(error)?;
        Ok(())
    }

    /// Drops every copy of a plugin.
    pub fn forget(&self, plugin: &str) -> Result<(), String> {
        self.db.execute("DELETE FROM copies WHERE plugin=?1", [plugin]).map_err(error)?;
        Ok(())
    }
}

#[cfg(test)]
impl CopyStore {
    pub fn set_touched(&self, route: &str, touched: i64) {
        self.db.execute("UPDATE copies SET touched=?2 WHERE route=?1", params![route, touched]).unwrap();
    }

    /// Takes the write lock and keeps it until `release_write`.
    pub fn hold_write(&self) {
        self.db.execute_batch("BEGIN IMMEDIATE").unwrap();
    }

    pub fn release_write(&self) {
        self.db.execute_batch("ROLLBACK").unwrap();
    }

    /// The rows `finish` recorded for a route's copy.
    pub fn stored_rows(&self, route: &str) -> usize {
        self.db.query_row("SELECT rows FROM copies WHERE route=?1", [route], |row| row.get::<_, i64>(0)).unwrap() as usize
    }

    pub fn journal_limit(&self) -> i64 {
        self.db.query_row("PRAGMA journal_size_limit", [], |row| row.get(0)).unwrap()
    }
}
