//! What is known of each name, in a small database of its own: a library
//! has thousands of people, and one answer must not rewrite the others nor
//! keep them all in memory. At most 20,000 rows; the oldest give way.
use chilpa_meta::portrait::Portrait;
use rusqlite::{params, Connection, OptionalExtension as _};
use std::{path::{Path, PathBuf}, sync::{Mutex, OnceLock}, time::{SystemTime, UNIX_EPOCH}};

const ROWS: usize = 20_000;
/// The largest index of the shape before this one that is read.
const OLDER: u64 = 1024 * 1024;

pub(super) fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64) }

/// The names whose absence is asked again.
type Anew = fn() -> Option<Vec<String>>;

/// With `lasting`, a portrait found stays known.
pub(super) struct Cache { path: PathBuf, lasting: bool, anew: Anew, db: OnceLock<Mutex<Option<Connection>>> }
impl Cache {
    pub(super) fn new(path: PathBuf, lasting: bool) -> Self { Self { path, lasting, anew: || None, db: OnceLock::new() } }

    /// Forgets the absence of those names, once in the life of the index.
    pub(super) fn asking_anew(self, anew: Anew) -> Self { Self { anew, ..self } }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Option<T> {
        let db = self.db.get_or_init(|| Mutex::new(open(&self.path, self.anew).ok()));
        let db = db.lock().unwrap_or_else(|error| error.into_inner());
        work(db.as_ref()?).ok()
    }

    /// What is known of `key`: nothing, that it has no portrait, or which.
    /// Offline, an old portrait still serves.
    pub(super) fn get(&self, key: &str, offline: bool) -> Option<Option<Portrait>> { self.at(key, offline, now()) }

    pub(super) fn at(&self, key: &str, offline: bool, at: i64) -> Option<Option<Portrait>> {
        let (expires, info): (i64, Option<String>) = self.with(|db| db.prepare_cached("SELECT expires, info FROM portraits WHERE key = ?1")?
            .query_row([key], |row| Ok((row.get(0)?, row.get(1)?))).optional())??;
        let info = info.and_then(|info| serde_json::from_str(&info).ok());
        (expires > at || (offline || self.lasting) && info.is_some()).then_some(info)
    }

    pub(super) fn put(&self, key: &str, info: Option<&Portrait>, transient: bool) {
        let lifetime = if transient { 600 } else if info.is_some() { 60 * 86_400 } else { 30 * 86_400 };
        let info = info.and_then(|info| serde_json::to_string(info).ok());
        let _ = self.with(|db| {
            db.prepare_cached("INSERT INTO portraits(key, expires, info) VALUES (?1, ?2, ?3)
                ON CONFLICT(key) DO UPDATE SET expires = excluded.expires, info = excluded.info")?
                .execute(params![key, now().saturating_add(lifetime), info])?;
            db.prepare_cached("DELETE FROM portraits WHERE key IN (SELECT key FROM portraits ORDER BY expires DESC LIMIT -1 OFFSET ?1)")?
                .execute([ROWS as i64])
        });
    }
}

/// An index left behind by an earlier version, only read.
pub struct Before(Cache);
impl Before {
    pub fn open(path: &Path) -> Option<Self> { path.is_file().then(|| Self(Cache::new(path.into(), true))) }
    pub fn get(&self, key: &str) -> Option<Option<Portrait>> { self.0.get(key, false) }
}

fn open(path: &Path, anew: Anew) -> rusqlite::Result<Connection> {
    if let Some(folder) = path.parent() { let _ = std::fs::create_dir_all(folder); }
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(2))?;
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA cache_size = -512;")?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version == 0 {
        db.execute_batch("BEGIN IMMEDIATE;
            CREATE TABLE IF NOT EXISTS portraits(key TEXT PRIMARY KEY, expires INTEGER NOT NULL, info TEXT) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS portraits_expires ON portraits(expires);
            PRAGMA user_version = 1; COMMIT;")?;
        for (key, expires, info) in older(&path.with_extension("json")) {
            db.execute("INSERT OR IGNORE INTO portraits(key, expires, info) VALUES (?1, ?2, ?3)", params![key, expires, info])?;
        }
    }
    if version < 2 {
        let Some(names) = anew() else { return Ok(db); };
        let work = db.unchecked_transaction()?;
        for name in names { work.execute("DELETE FROM portraits WHERE key = ?1 AND info IS NULL", [super::key_of(&name)])?; }
        work.execute_batch("PRAGMA user_version = 2;")?;
        work.commit()?;
    }
    Ok(db)
}

/// The portraits of the index before this one. Its names without one are
/// asked again: fanart.tv was not asked then.
fn older(path: &Path) -> Vec<(String, i64, String)> {
    if !path.metadata().is_ok_and(|meta| meta.len() <= OLDER) { return Vec::new(); }
    let rows: Vec<serde_json::Value> = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    rows.iter().filter(|row| row["info"].is_object())
        .filter_map(|row| Some((row["key"].as_str()?.into(), row["expires"].as_i64()?, row["info"].to_string()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_portrait_serves_only_offline_and_an_old_absence_never() {
        let folder = tempfile::tempdir().unwrap();
        let cache = Cache::new(folder.path().join("portraits.db"), false);
        cache.put("artist", Some(&Portrait::default()), false);
        cache.put("missing", None, false);
        assert!(matches!(cache.get("missing", false), Some(None)));
        let later = now() + 61 * 86_400;
        assert!(cache.at("artist", false, later).is_none());
        assert!(cache.at("artist", true, later).unwrap().is_some());
        assert!(cache.at("missing", true, later).is_none());
    }

    #[test]
    fn a_lasting_portrait_never_ends_and_an_absence_does() {
        let folder = tempfile::tempdir().unwrap();
        let cache = Cache::new(folder.path().join("portraits.db"), true);
        cache.put("artist", Some(&Portrait::default()), false);
        cache.put("missing", None, false);
        let later = now() + 3_650 * 86_400;
        assert!(cache.at("artist", false, later).unwrap().is_some());
        assert!(cache.at("missing", false, later).is_none());
    }

    #[test]
    fn an_absence_kept_before_a_new_way_to_look_is_asked_again_once() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("portraits.db");
        let open = |anew| Cache::new(path.clone(), true).asking_anew(anew);
        let before = Cache::new(path.clone(), true);
        for name in [":debussy", ":opeth"] { before.put(name, None, false); }
        before.put(":bach", Some(&Portrait::default()), false);
        let anew: Anew = || Some(vec!["Debussy".into(), "Bach".into()]);
        assert!(open(|| None).get(":debussy", false).is_some(), "the names could not be read");
        let cache = open(anew);
        assert!(cache.get(":debussy", false).is_none() && cache.get(":opeth", false).is_some() && matches!(cache.get(":bach", false), Some(Some(_))));
        cache.put(":debussy", None, false);
        assert!(open(anew).get(":debussy", false).is_some(), "only once");
    }

    #[test]
    fn an_identity_found_once_is_read_back_by_the_next_run() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("portraits.db");
        let cache = Cache::new(path.clone(), false);
        assert!(cache.get("artist", false).is_none());
        cache.put("artist", Some(&Portrait { mbid: "id".into(), ..Default::default() }), false);
        assert_eq!(Cache::new(path, false).get("artist", false).unwrap().unwrap().mbid, "id");
    }

    #[test]
    fn the_index_before_this_one_gives_its_portraits_and_not_its_absences() {
        let folder = tempfile::tempdir().unwrap();
        let info = serde_json::to_value(Portrait { mbid: "id".into(), ..Default::default() }).unwrap();
        let rows = serde_json::json!([{"key":"artist","expires":now() + 100,"info":info},{"key":"missing","expires":now() + 100,"info":null}]);
        std::fs::write(folder.path().join("portraits.json"), rows.to_string()).unwrap();
        let cache = Cache::new(folder.path().join("portraits.db"), false);
        assert_eq!(cache.get("artist", false).unwrap().unwrap().mbid, "id");
        assert!(cache.get("missing", false).is_none());
    }
}
