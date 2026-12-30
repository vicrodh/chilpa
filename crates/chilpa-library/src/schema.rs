//! The library's schema.
//!
//! Four decisions come from the QBZ audit (CHD-0001), where the database was
//! the bottleneck and the source of the data losses:
//!
//! 1. **A track's identity is `(source, external id)`.** An autoincrement
//!    integer as identity meant reindexing changed the ids and broke the
//!    playlists.
//! 2. **The play log is append-only and exists from day one.** The stats and
//!    the smart lists are queries over it. If it is not kept from the
//!    start, that history cannot be recovered later.
//! 3. **Audio features carry the analyzer's version.** A better analyzer can
//!    recompute without disturbing the old rows.
//! 4. **Nothing is deleted for not being found.** An unmounted root marks
//!    its tracks missing; deleting them was the audit's high finding.

mod later;
mod steps;
mod credits;
mod revisions;
mod metadata;
mod device_sync;
mod server_sessions;
mod server_storage;
mod offline_audio;
mod rating_sync;
mod favorite_sync;
mod local_presentation;
mod removed_albums;
mod tags;
mod server_loudness;
mod bitrates;
mod blacklist;
mod container_claims;
mod container_claims_index;
mod smart_playlists;
pub(crate) mod mixtapes;
mod sonic;
mod positions;
mod track_names;
mod performance_roles;
mod compositions_v2;
mod server_playlist_covers;
mod made_covers;
mod credit_backfill;
mod artist_sort;
pub(crate) mod track_addresses;
mod rebuild;
mod track_ids;
#[cfg(test)]
mod track_ids_tests;
pub mod upgrade;
#[cfg(test)]
mod upgrade_tests;

use rusqlite::Connection;
use std::path::{Path, PathBuf};
use later::*;
use steps::*;

/// The schema version this code understands.
pub const VERSION: i64 = 76;

/// The steps, in order. The index is the version they lead to: the first
/// goes from 0 to 1, the second from 1 to 2.
///
/// Each step runs once and is never edited after shipping: a database that
/// already applied it will not apply it again, so changing it would only
/// create two different shapes of the same version.
const STEPS: &[Step] = &[Step::Sql(SCHEMA_V1), Step::Sql(MIGRATION_V2), Step::Sql(MIGRATION_V3), Step::Sql(MIGRATION_V4), Step::Sql(MIGRATION_V5), Step::Sql(MIGRATION_V6), Step::Sql(MIGRATION_V7), Step::Sql(MIGRATION_V8), Step::Sql(MIGRATION_V9), Step::Sql(MIGRATION_V10), Step::Sql(MIGRATION_V11), Step::Sql(MIGRATION_V12), Step::Sql(MIGRATION_V13), Step::Sql(MIGRATION_V14), Step::Sql(MIGRATION_V15), Step::Sql(MIGRATION_V16), Step::Sql(MIGRATION_V17), Step::Sql(MIGRATION_V18), Step::Sql(MIGRATION_V19), Step::Sql(MIGRATION_V20), Step::Sql(MIGRATION_V21), Step::Sql(MIGRATION_V22), Step::Sql(MIGRATION_V23), Step::Sql(MIGRATION_V24), Step::Sql(MIGRATION_V25), Step::Sql(MIGRATION_V26), Step::Sql(MIGRATION_V27), Step::Sql(MIGRATION_V28), Step::Sql(MIGRATION_V29), Step::Sql(MIGRATION_V30), Step::Sql(MIGRATION_V31), Step::Sql(MIGRATION_V32), Step::Sql(MIGRATION_V33), Step::Sql(MIGRATION_V34), Step::Sql(MIGRATION_V35), Step::Sql(MIGRATION_V36), Step::Sql(MIGRATION_V37), Step::Sql(MIGRATION_V38), Step::Sql(MIGRATION_V39), Step::Sql(MIGRATION_V40), Step::Sql(MIGRATION_V41), Step::Sql(MIGRATION_V42), Step::Sql(revisions::MIGRATION_V43), Step::Sql(metadata::MIGRATION_V44), Step::Sql(device_sync::MIGRATION_V45), Step::Sql(revisions::MIGRATION_V46), Step::Sql(MIGRATION_V47), Step::Sql(MIGRATION_V48), Step::Sql(MIGRATION_V49), Step::Sql(MIGRATION_V50), Step::Sql(server_sessions::MIGRATION_V51), Step::Sql(server_storage::MIGRATION_V52), Step::Sql(offline_audio::MIGRATION_V53), Step::Sql(rating_sync::MIGRATION_V54), Step::Sql(favorite_sync::MIGRATION_V55), Step::Sql(local_presentation::MIGRATION_V56), Step::Rebuild(&track_ids::TRACKS), Step::Sql(removed_albums::MIGRATION_V58), Step::Sql(tags::MIGRATION_V59), Step::Sql(server_loudness::MIGRATION_V60), Step::Sql(blacklist::MIGRATION_V61), Step::Sql(container_claims::MIGRATION_V62), Step::Sql(positions::MIGRATION_V63), Step::Sql(track_names::MIGRATION_V64), Step::Sql(performance_roles::MIGRATION_V65), Step::Sql(compositions_v2::MIGRATION_V66), Step::Sql(server_playlist_covers::MIGRATION_V67), Step::Sql(container_claims_index::MIGRATION_V68), Step::SqlThen(credit_backfill::MIGRATION_V69, credit_backfill::backfill), Step::Run(artist_sort::upgrade), Step::Sql(track_addresses::MIGRATION_V71), Step::Sql(smart_playlists::MIGRATION_V72), Step::Sql(mixtapes::MIGRATION_V73), Step::Sql(made_covers::MIGRATION), Step::SqlThen(sonic::MIGRATION, sonic::move_results), Step::Sql(bitrates::MIGRATION_V76)];

/// One step: SQL run in a transaction of its own, the same followed by what
/// SQL alone cannot do in that transaction, code run in one when the step has
/// to look before it changes something, or a table rebuilt (`rebuild`), which
/// needs settings a transaction cannot change.
pub(crate) enum Step {
    Sql(&'static str),
    SqlThen(&'static str, fn(&Connection) -> rusqlite::Result<()>),
    Run(fn(&Connection) -> rusqlite::Result<()>),
    Rebuild(&'static rebuild::Rebuild),
}

impl Step {
    /// How many parts it reports while it runs.
    fn parts(&self) -> usize {
        match self {
            Step::Sql(_) | Step::SqlThen(..) | Step::Run(_) => 1,
            Step::Rebuild(_) => rebuild::PARTS,
        }
    }
}

/// The parts of the steps after `from` and before `target`.
pub(crate) fn parts_between(from: i64, target: i64) -> usize {
    STEPS.iter().enumerate().filter(|(i, _)| (from + 1..target).contains(&(*i as i64 + 1))).map(|(_, step)| step.parts()).sum()
}

/// Where the copy of a library about to be upgraded goes.
///
/// Beside the library, so it is on the same filesystem -- a backup on a
/// different disk that fails halfway is worse than none -- and named after
/// it, so whoever finds it knows what it is.
pub fn backup_path(library: &Path) -> PathBuf {
    let mut name = library.file_name().unwrap_or_default().to_os_string();
    name.push(".before-upgrade");
    library.with_file_name(name)
}

/// Copies the library before changing its shape.
///
/// A migration rewrites the file in place and there is no way back from it.
/// Every schema change in here has been walked forward in a test, but a test
/// covers the cases somebody thought of, and what is at stake is a library
/// somebody spent years building. So: one copy, taken before the first step
/// runs, replaced by the next upgrade, in the same folder as the library.
///
/// `VACUUM INTO` and not a file copy: a copy of the file alone misses the
/// write-ahead log and produces a library missing its most recent writes,
/// which is exactly the shape of backup that looks fine until it is needed.
/// It costs about half a second and five per cent less room than the
/// original on two hundred thousand tracks, and it is paid only when there
/// is really something to upgrade.
///
/// If it cannot be taken, the upgrade does not happen. Chilpa opening at all
/// costs less than a library that cannot be gone back to.
pub fn back_up_before_upgrading(db: &Connection, library: &Path) -> rusqlite::Result<()> {
    let actual: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if actual == 0 || actual >= VERSION { return Ok(()); }
    let gate = migration_gate(db);
    let _process = gate.as_ref().map(|gate| gate.lock().unwrap_or_else(|error| error.into_inner()));
    let _file = upgrade::lock(library)?;
    upgrade::backup(db, library)
}

/// What an opener does before it touches the file: a library that is
/// missing beside the marker of an unfinished upgrade is waiting for its copy
/// to be put back (`upgrade::interrupted`), and creating it would make an
/// empty library over the one being put back.
pub(crate) fn refuse_interrupted(library: &Path) -> rusqlite::Result<()> {
    if !upgrade::interrupted(library) { return Ok(()); }
    Err(rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_MISMATCH),
        Some(chilpa_i18n::t("this library has to be updated first; start Chilpa to update it")),
    ))
}

/// What an opener does before anything else: a library older than this code
/// is refused as it is. Only `upgrade::run` changes a library's version,
/// under the startup cover; an opener only creates a new library or opens a
/// current one.
pub(crate) fn refuse_older(db: &Connection) -> rusqlite::Result<()> {
    let actual: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if actual == 0 || actual >= VERSION { return Ok(()); }
    Err(rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_MISMATCH),
        Some(chilpa_i18n::t("this library has to be updated first; start Chilpa to update it")),
    ))
}

/// Builds a database stopped at an older version, as a shipped Chilpa would
/// have left it.
///
/// It is here and not in a test module because the tests of this crate and
/// of the facade need it: the ones that walk every version forward, and the
/// ones that bring an older library up.
#[doc(hidden)]
pub fn stop_at(db: &Connection, version: usize) {
    for (i, step) in STEPS.iter().take(version).enumerate() {
        match step {
            Step::Sql(sql) => db.execute_batch(sql).unwrap(),
            Step::SqlThen(sql, then) => {
                db.execute_batch(sql).unwrap();
                then(db).unwrap();
            }
            Step::Run(run) => run(db).unwrap(),
            Step::Rebuild(rebuild) => rebuild::run(db, i as i64 + 1, rebuild, &mut |_| Ok(())).unwrap(),
        }
    }
    db.execute_batch(&format!("PRAGMA user_version = {version}")).unwrap();
}

/// Creates the schema, or brings a database up in place: what a new library
/// and the tests need. A library on disk is upgraded by `upgrade::run` alone.
pub(crate) fn migrate(db: &Connection) -> rusqlite::Result<()> {
    let gate = migration_gate(db);
    let _migration = gate.as_ref().map(|gate| gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
    let actual: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let _file = db.path().filter(|path| !path.is_empty() && actual < VERSION)
        .map(|path| upgrade::lock(Path::new(path))).transpose()?;
    migrate_locked(db)
}

fn migrate_locked(db: &Connection) -> rusqlite::Result<()> {
    steps_locked(db, &mut |_, _| Ok(()))
}

/// Applies every step the file still needs, each in its own transaction.
/// `before` hears the version a step leads to and the part of it about to
/// begin, and an error from it stops there, with the steps before it kept.
fn steps_locked(db: &Connection, before: &mut dyn FnMut(i64, usize) -> rusqlite::Result<()>) -> rusqlite::Result<()> {
    let actual: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if actual > VERSION {
        // A database from a newer version is left alone: downgrading loses
        // data silently. What happened is said, because rusqlite's generic
        // error ("Query is not read-only") tells nobody anything and this
        // does happen: an old Chilpa against a library a newer one already
        // opened.
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_MISMATCH),
            Some(chilpa_i18n::t_args(
                "this library is version {} and this Chilpa understands up to {}; \
                 update Chilpa instead of opening it with an old one",
                &[&actual.to_string(), &VERSION.to_string()],
            )),
        ));
    }
    if actual == VERSION { return Ok(()); }
    for (i, step) in STEPS.iter().enumerate() {
        let target = i as i64 + 1;
        if actual >= target {
            continue;
        }
        before(target, 0)?;
        if let Step::Rebuild(rebuild) = step {
            rebuild::run(db, target, rebuild, &mut |part| before(target, part))?;
            continue;
        }
        // Each step goes in its own transaction: if it blows up halfway, the
        // version does not advance and the database stays as it was.
        let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
        // I reread the version after acquiring the writer lock. Another
        // startup connection may already have committed this same step.
        let applied: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if applied >= target { tx.commit()?; continue; }
        if target == 23 { credits::upgrade(&tx)?; }
        match step {
            Step::Sql(sql) => tx.execute_batch(sql)?,
            Step::SqlThen(sql, then) => {
                tx.execute_batch(sql)?;
                then(&tx)?;
            }
            Step::Run(run) => run(&tx)?,
            Step::Rebuild(_) => unreachable!("rebuilt above"),
        }
        tx.pragma_update(None, "user_version", target)?;
        tx.commit()?;
    }
    Ok(())
}

fn migration_gate(db: &Connection) -> Option<std::sync::Arc<std::sync::Mutex<()>>> {
    use std::sync::{Arc, Mutex, Weak};
    static GATES: Mutex<Option<std::collections::HashMap<String, Weak<Mutex<()>>>>> = Mutex::new(None);
    let path = db.path().filter(|path| !path.is_empty())?;
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let path = path.to_string_lossy();
    let mut gates = GATES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let gates = gates.get_or_insert_with(Default::default);
    gates.retain(|_, gate| gate.strong_count() > 0);
    if let Some(gate) = gates.get(path.as_ref()).and_then(Weak::upgrade) { return Some(gate); }
    let gate = Arc::new(Mutex::new(()));
    gates.insert(path.to_string(), Arc::downgrade(&gate));
    Some(gate)
}

/// The pragmas it opens with. WAL lets the interface read while the scan
/// writes, which is exactly what gave "database is locked" in QBZ.
///
/// **What is not here was measured and left out.** `temp_store = MEMORY`,
/// `cache_size = -32000` and `mmap_size = 256 MB` are on every SQLite
/// performance list. Measured against a fifty-thousand-track library on
/// disk, each of them and all three together moved the grid, the search and
/// the stats by less than the noise -- the file is sixteen megabytes and the
/// operating system is already holding it. A pragma that does nothing is not
/// free: it is a promise in the code that nobody will re-check. If the
/// library ever grows past what the machine will cache, this is the place
/// to measure again, not to assume.
///
/// `synchronous = NORMAL` with WAL is the deliberate trade: a power cut can
/// lose the last transactions, and cannot corrupt the file. For a library
/// that is rebuilt by rescanning, losing the last few seconds is cheap and
/// paying `FULL` on every write is not.
/// Lets the planner see the library it actually has.
///
/// Every query plan in this file was chosen by the planner out of
/// `sqlite_stat1`, and until this existed that table held the statistics of
/// an **empty** database: the migrations end in `ANALYZE`, and a migration
/// runs before there is a single track. The planner then spent the rest of
/// the library's life guessing, and it guessed the same way every time --
/// drive from `tracks`, probe everything else once per row.
///
/// What that cost, measured on two hundred thousand tracks on disk:
///
/// | | guessing | knowing |
/// | --- | --- | --- |
/// | "What you play most", counted | 72 ms | 44 us |
/// | "Played this week", counted | 73 ms | 41 us |
/// | search | 48-76 ms | 18 ms |
/// | search, short prefix | 67 ms | 13 ms |
///
/// The eight smart lists counted together, which is what the panel does
/// every time its tab opens, went from 365 ms to 2 ms. Part of that is these
/// statistics and part is `MIGRATION_V9`; the numbers above are the part
/// that is only this.
///
/// This is `ANALYZE` and not `PRAGMA optimize`, which is the pragma written
/// for the job and is wrong for it: optimize samples two thousand rows per
/// index and will not be talked out of it -- `analysis_limit` at zero means
/// "unset", and it re-imposes its own cap; at a billion it caps anyway
/// (SQLite 3.53). Two thousand rows of `track_rollup(plays)` say that about
/// two thousand tracks share a play count when forty thousand do, and on a
/// hundredfold underestimate the planner decides the index is worth driving
/// from. Counting "What you play most" is 72 ms on the sampled estimate and
/// 44 us on the true one, so the sampling costs more than it saves.
///
/// The full pass is about 200 ms on two hundred thousand tracks. A scan
/// pays it, because a scan already took seconds and is the only thing that
/// changes the shape of the library.
pub fn update_statistics(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("ANALYZE;")
}

/// The same, but only when what the planner believes is far from what is
/// there.
///
/// Opening cannot pay 200 ms every time, and it does not have to: the
/// statistics only go wrong when the library changes size, and a scan
/// updates them itself. What this is for is the library that already exists
/// -- filled before any of this was written, carrying the statistics of an
/// empty database, and with no reason to ever scan again.
///
/// The check is one count, about 2 ms at two hundred thousand tracks. The
/// factor is four rather than something tighter because a plan does not turn
/// on a rounding error: what ruins one is believing there are no tracks when
/// there are two hundred thousand.
pub fn update_statistics_if_stale(db: &Connection) -> rusqlite::Result<()> {
    let believed = believed_tracks(db);
    let real: i64 = db.query_row("SELECT count(*) FROM tracks", [], |r| r.get(0))?;
    if real > believed.saturating_mul(4) || believed > real.saturating_mul(4) {
        update_statistics(db)?;
    }
    Ok(())
}

/// How many tracks the planner believes there are: the largest first field
/// of `stat` among the rows for `tracks`. One row per index, and a partial
/// index counts only the rows it holds, so whichever row came first could
/// say nearly none.
pub(crate) fn believed_tracks(db: &Connection) -> i64 {
    // No `sqlite_stat1` at all: nothing has ever been analyzed.
    let Ok(mut stmt) = db.prepare("SELECT stat FROM sqlite_stat1 WHERE tbl = 'tracks'") else { return 0 };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else { return 0 };
    rows.flatten().filter_map(|s| s.split_whitespace().next().and_then(|n| n.parse::<i64>().ok())).max().unwrap_or(0)
}

/// How long a connection waits for whoever is writing, unless it says.
pub(crate) const BUSY: std::time::Duration = std::time::Duration::from_secs(5);

pub fn apply_pragmas(db: &Connection) -> rusqlite::Result<()> {
    apply_pragmas_waiting(db, BUSY)
}

/// The same for whoever says how long it waits, for these as well.
pub(crate) fn apply_pragmas_waiting(db: &Connection, wait: std::time::Duration) -> rusqlite::Result<()> {
    // A wait before giving up: a long scan must not knock over a read
    // from the interface.
    db.busy_timeout(wait)?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.pragma_update(None, "foreign_keys", "ON")?;
    // Room for every statement a scan repeats per file. The default keeps
    // sixteen, and the scan's loop runs more than that, so the ones it
    // needed most were thrown out and compiled again each time.
    db.set_prepared_statement_cache_capacity(64);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_backup_keeps_the_previous_copy_and_original_sqlite_code() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE fixture(id INTEGER); PRAGMA user_version=55;").unwrap();
        let backup = backup_path(&path);
        let saved = Connection::open(&backup).unwrap();
        saved.execute_batch("CREATE TABLE fixture(id INTEGER); INSERT INTO fixture VALUES(19); PRAGMA user_version=54;").unwrap();
        drop(saved);
        let before = std::fs::read(&backup).unwrap();
        db.execute_batch("PRAGMA query_only=ON").unwrap();
        let error = back_up_before_upgrading(&db, &path).unwrap_err();
        assert_eq!(std::fs::read(&backup).unwrap(), before);
        assert_eq!(error.sqlite_error_code(), Some(rusqlite::ErrorCode::ReadOnly));
        assert_eq!(db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 55);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 3);
    }

    #[test]
    fn concurrent_connections_do_not_apply_the_same_migration_twice() {
        for version in [0, 20] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("library.db");
            let db = Connection::open(&path).unwrap();
            apply_pragmas(&db).unwrap();
            stop_at(&db, version);
            drop(db);
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
            let workers: Vec<_> = (0..2).map(|_| {
                let (path, barrier) = (path.clone(), barrier.clone());
                std::thread::spawn(move || {
                    let db = Connection::open(path).unwrap();
                    apply_pragmas(&db).unwrap();
                    barrier.wait();
                    migrate(&db).unwrap();
                })
            }).collect();
            for worker in workers { worker.join().unwrap(); }
            let db = Connection::open(path).unwrap();
            assert_eq!(db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), VERSION);
        }
    }

    fn in_memory() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        db
    }

    #[test]
    fn an_older_library_is_brought_up_and_keeps_what_it_had() {
        // Nothing tested the upgrade path, which is the one every library
        // that already exists takes. This one starts where a shipped Chilpa
        // left it and walks it to today.
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db, 8);
        db.execute("INSERT INTO sources (provider, instance) VALUES ('local', 'default')", []).unwrap();
        db.execute(
            "INSERT INTO tracks (id, source_id, external_id, title, added_at)
             VALUES (1, 1, '/a.flac', 'One', 0)",
            [],
        )
        .unwrap();
        // The same track measured twice by the same analyzer, and once by
        // another. Version 8 held all three.
        for (analyzer, version, bpm) in [("chilpa", 1, 130.0), ("chilpa", 2, 90.0), ("other", 1, 77.0)] {
            db.execute(
                "INSERT INTO audio_features (track_id, analyzer, version, bpm, analyzed_at)
                 VALUES (1, ?1, ?2, ?3, 0)",
                rusqlite::params![analyzer, version, bpm],
            )
            .unwrap();
        }
        assert_eq!(db.query_row("SELECT count(*) FROM audio_features", [], |r| r.get::<_, i64>(0)).unwrap(), 3);

        migrate(&db).unwrap();

        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        let rows: Vec<(String, i64, f64)> = db.prepare("SELECT analyzer, version, bpm FROM audio_features ORDER BY analyzer").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(rows, vec![("chilpa".to_string(), 2, 90.0), ("other".to_string(), 1, 77.0)], "the newest of each analyzer, and the superseded one gone");
        assert_eq!(db.query_row("SELECT title FROM tracks WHERE id = 1", [], |r| r.get::<_, String>(0)).unwrap(), "One", "and the track it was about is still there");

        // And what the old key allowed cannot happen again.
        assert!(
            db.execute(
                "INSERT INTO audio_features (track_id, analyzer, version, bpm, analyzed_at)
                 VALUES (1, 'chilpa', 3, 999.0, 0)",
                [],
            )
            .is_err(),
            "a second row for the same analyzer is refused"
        );
    }

    #[test]
    fn the_albums_a_scan_duplicated_are_made_one_again() {
        // What every library written before version 14 looks like: a row per
        // track of each album, with the tracks all pointing at the first.
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db, 13);
        db.execute("INSERT INTO sources (provider, instance) VALUES ('local', 'd')", []).unwrap();
        for id in 1..=3 {
            db.execute(
                "INSERT INTO albums (id, title, album_artist, year, artwork_path)
                 VALUES (?1, 'Kind of Blue', 'Miles', ?2, ?3)",
                rusqlite::params![
                    id,
                    // Only the third one got a year, and only the second a cover.
                    if id == 3 { Some(1959) } else { None },
                    if id == 2 { Some("/covers/kob.jpg") } else { None }
                ],
            )
            .unwrap();
        }
        // One track on the survivor, one that a later scan left on a duplicate.
        db.execute(
            "INSERT INTO tracks (id, source_id, external_id, title, album_id, added_at)
             VALUES (1, 1, '/a.flac', 'So What', 1, 0),
                    (2, 1, '/b.flac', 'Blue in Green', 3, 0)",
            [],
        )
        .unwrap();

        migrate(&db).unwrap();

        let (rows, id, year, cover): (i64, i64, Option<i64>, Option<String>) = db.query_row("SELECT (SELECT count(*) FROM albums), id, year, artwork_path FROM albums", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(rows, 1, "one album");
        assert_eq!(id, 1, "the first one is the one that stays");
        assert_eq!(year, Some(1959), "and it kept what the others knew");
        assert_eq!(cover, Some("/covers/kob.jpg".to_string()));

        let on_it: i64 = db.query_row("SELECT count(*) FROM tracks WHERE album_id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(on_it, 2, "both tracks point at it");

        // And it cannot happen again.
        assert!(db.execute("INSERT INTO albums (title, album_artist) VALUES ('Kind of Blue', 'Miles')", [],).is_err(), "a second row for the same album is refused");
    }

    #[test]
    fn every_version_in_between_can_be_walked_forward() {
        // A library can have stopped at any of them.
        for v in 0..STEPS.len() {
            let db = Connection::open_in_memory().unwrap();
            stop_at(&db, v);
            migrate(&db).unwrap_or_else(|e| panic!("from version {v}: {e}"));
            assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION, "from version {v}");
        }
    }

    #[test]
    fn adding_listen_art_keeps_an_existing_play_and_its_context() {
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db, 38);
        db.execute_batch("INSERT INTO sources(id, provider, instance) VALUES (1, 'plugin', 'fixture');
            INSERT INTO play_events(id, source_id, started_at, played_ms, duration_ms) VALUES (1, 1, 100, 1000, 1000);
            INSERT INTO play_context(event_id, external_id, album_external_id, title) VALUES (1, 'track:1', 'album:1', 'Song');").unwrap();
        migrate(&db).unwrap();
        let (title, art): (String, String) = db.query_row("SELECT title, artwork_path FROM play_context WHERE event_id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((title.as_str(), art.as_str()), ("Song", ""));
        assert_eq!(db.query_row("SELECT count(*) FROM play_events", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn a_library_at_forty_six_gains_the_count_index_and_keeps_its_tracks() {
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db, 46);
        db.execute_batch("INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
            INSERT INTO albums(id, title, album_artist) VALUES (1, 'Record', 'Artist');
            INSERT INTO tracks(id, source_id, external_id, title, album_id, added_at)
            VALUES (1, 1, '/a.flac', 'One', 1, 0), (2, 1, '/b.flac', 'Two', 1, 0);").unwrap();
        let indexes = |db: &Connection| db.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name = 'tracks_present_source_album'", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(indexes(&db), 0, "version 46 did not have it");
        migrate(&db).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        assert_eq!(indexes(&db), 1);
        let columns: Vec<String> = db.prepare("PRAGMA index_info(tracks_present_source_album)").unwrap()
            .query_map([], |r| r.get::<_, String>(2)).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(columns, ["present", "source_id", "album_id"], "the order the eligibility test asks in");
        assert_eq!(db.query_row("SELECT count(*) FROM tracks WHERE album_id = 1", [], |r| r.get::<_, i64>(0)).unwrap(), 2, "both tracks are still there");
        migrate(&db).unwrap();
        assert_eq!(indexes(&db), 1, "a second run leaves one index");
    }

    #[test]
    fn a_library_at_forty_seven_gains_the_overlay_table_after_a_copy_is_kept() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.db");
        let db = Connection::open(&path).unwrap();
        apply_pragmas(&db).unwrap();
        stop_at(&db, 47);
        db.execute_batch("INSERT INTO sources(id, provider, instance, kind) VALUES (1, 'example-server', 'aaaa', 'server');
            INSERT INTO albums(id, title, album_artist, version_key) VALUES (1, 'Record', 'Artist', '1:al-1');
            INSERT INTO tracks(id, source_id, external_id, title, album_id, added_at)
            VALUES (1, 1, 'remote:example-server/aaaa/1', 'One', 1, 0);").unwrap();
        let tables = |db: &Connection| db.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'source_overlay'", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(tables(&db), 0, "version 47 did not have it");
        drop(db);

        upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
        let lib = crate::Library::open(&path).unwrap();
        let backup = backup_path(&path);
        assert!(backup.is_file(), "a copy is kept before the shape of the file changes");
        let copied = Connection::open(&backup).unwrap();
        assert_eq!(copied.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 47, "as it was");
        let db = lib.connection();
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        assert_eq!(tables(db), 1);
        assert_eq!(db.query_row("SELECT title FROM tracks WHERE id = 1", [], |r| r.get::<_, String>(0)).unwrap(), "One", "and the track is still there");
        db.execute("INSERT INTO source_overlay (source_id, scope, key, document, updated_at) VALUES (1, 'album', 'al-1', '{}', 0)", []).unwrap();
        assert!(db.execute("INSERT INTO source_overlay (source_id, scope, key, document, updated_at) VALUES (1, 'album', 'al-1', '{}', 1)", []).is_err(), "one overlay per record");
        assert!(db.execute("INSERT INTO source_overlay (source_id, scope, key, document, updated_at) VALUES (1, 'folder', 'x', '{}', 1)", []).is_err(), "a scope is a record or a track");
        db.execute_batch("DELETE FROM tracks; DELETE FROM sources WHERE id = 1;").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(db.query_row("SELECT count(*) FROM source_overlay", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "it goes with its source");
    }

    #[test]
    fn a_library_at_forty_nine_gains_the_unsent_mark_and_keeps_its_playlists() {
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db, 49);
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance, kind) VALUES (1, 'example-server', 'aaaa', 'server');
            INSERT INTO playlists(id, source_id, external_id, name, created_at, updated_at, left_out) VALUES (1, 1, 'pl-1', 'Road', 0, 0, 2);",
        )
        .unwrap();
        let columns = |db: &Connection| db.prepare("PRAGMA table_info(playlists)").unwrap().query_map([], |r| r.get::<_, String>(1)).unwrap().map(|r| r.unwrap()).collect::<Vec<_>>();
        assert!(!columns(&db).iter().any(|c| c == "unsent"), "version 49 did not have it");
        migrate(&db).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        let (name, left_out, unsent): (String, i64, i64) = db.query_row("SELECT name, left_out, unsent FROM playlists WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((name.as_str(), left_out, unsent), ("Road", 2, 0), "the playlist is there, on its server");
    }

    #[test]
    fn session_revisions_preserve_existing_accounts_and_advertisements() {
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db,50);
        db.execute_batch("INSERT INTO sources(id,provider,instance,kind) VALUES(1,'example-server','fixture','server');
            INSERT INTO servers(source_id,address,account,identity,product,libraries,details,added_at)
            VALUES(1,'http://fixture.invalid','fixture-user','fixture-server','Fixture','[\"music\"]','{\"extensions\":[\"songLyrics\"]}',0);").unwrap();
        migrate(&db).unwrap();
        let kept: (i64,String,String) = db.query_row("SELECT session_revision,account,details FROM servers WHERE source_id=1",[],
            |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
        assert_eq!(kept,(0,"fixture-user".into(),r#"{"extensions":["songLyrics"]}"#.into()));
    }

    #[test]
    fn offline_destinations_start_inherited_and_preserve_existing_sessions() {
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db,51);
        db.execute_batch("INSERT INTO sources(id,provider,instance,kind) VALUES(1,'example-server','fixture','server');
            INSERT INTO servers(source_id,address,account,identity,product,libraries,details,added_at,session_revision)
            VALUES(1,'http://fixture.invalid','fixture-user','fixture-server','Fixture','[]','{}',0,7);").unwrap();
        migrate(&db).unwrap();
        let kept: (String,i64,String) = db.query_row("SELECT offline_folder,session_revision,account FROM servers WHERE source_id=1",[],
            |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
        assert_eq!(kept,(String::new(),7,"fixture-user".into()));
    }

    #[test]
    fn a_library_at_forty_eight_gains_the_left_out_count_and_keeps_its_playlists() {
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db, 48);
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance, kind) VALUES (1, 'example-server', 'aaaa', 'server');
            INSERT INTO playlists(id, source_id, external_id, name, created_at, updated_at) VALUES (1, 1, 'pl-1', 'Road', 0, 0);",
        )
        .unwrap();
        let columns = |db: &Connection| db.prepare("PRAGMA table_info(playlists)").unwrap().query_map([], |r| r.get::<_, String>(1)).unwrap().map(|r| r.unwrap()).collect::<Vec<_>>();
        assert!(!columns(&db).iter().any(|c| c == "left_out"), "version 48 did not have it");
        migrate(&db).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        let (name, left_out): (String, i64) = db.query_row("SELECT name, left_out FROM playlists WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((name.as_str(), left_out), ("Road", 0), "the playlist is there, with nothing left out yet");
    }

    #[test]
    fn a_library_at_sixty_two_gains_the_side_and_place_and_reads_its_unnumbered_files_again() {
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db, 62);
        db.execute_batch("INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default'), (2, 'example-server', 'aaaa');
            INSERT INTO roots(id, source_id, path) VALUES (1, 1, '/music');
            INSERT INTO albums(id, title, album_artist) VALUES (1, 'Fused', 'Tony Iommi');
            INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, release_evidence_read, added_at)
            VALUES (1, 1, '/music/A1. Dopamine.dff', 'Dopamine', 1, NULL, 1, 0), (2, 1, '/music/03 Grace.dff', 'Grace', 1, 3, 1, 0),
                   (3, 2, 'server-track', 'Remote', NULL, NULL, 1, 0);
            INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at)
            VALUES (1, '/music/A1. Dopamine.dff', 1, 1, 1, 0), (1, '/music/03 Grace.dff', 1, 1, 2, 0);").unwrap();
        let columns = |db: &Connection| db.prepare("PRAGMA table_info(tracks)").unwrap().query_map([], |r| r.get::<_, String>(1)).unwrap().map(|r| r.unwrap()).collect::<Vec<_>>();
        assert!(!columns(&db).iter().any(|c| c == "position"), "version 62 did not have it");
        migrate(&db).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        let rows: Vec<(i64, String, Option<i64>, Option<String>, bool)> = db.prepare("SELECT id, title, track_number, position, release_evidence_read FROM tracks ORDER BY id").unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(rows, vec![
            (1, "Dopamine".into(), None, None, false),
            (2, "Grace".into(), Some(3), None, true),
            (3, "Remote".into(), None, None, true),
        ], "the tracks are kept; only the scanned file with no number is read again");
    }

    #[test]
    fn a_library_at_sixty_three_gains_the_names_its_tracks_state_and_names_none_yet() {
        let db = Connection::open_in_memory().unwrap();
        stop_at(&db, 63);
        db.execute_batch("INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
            INSERT INTO tracks(id, source_id, external_id, title, artist, added_at) VALUES (1, 1, '/music/one.dff', 'One', 'Lead feat. Guest', 0);").unwrap();
        let columns = |db: &Connection| db.prepare("PRAGMA table_info(tracks)").unwrap().query_map([], |r| r.get::<_, String>(1)).unwrap().map(|r| r.unwrap()).collect::<Vec<_>>();
        assert!(!columns(&db).iter().any(|c| c == "artist_names"), "version 63 did not have it");
        migrate(&db).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        let kept: (String, String) = db.query_row("SELECT artist, artist_names FROM tracks WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(kept, ("Lead feat. Guest".to_string(), String::new()), "the track is kept, and states no names until it is read");
        let plan: String = db.query_row(
            "EXPLAIN QUERY PLAN SELECT artist_names FROM tracks WHERE artist_names <> '' AND trim(artist) = 'x' COLLATE NOCASE ORDER BY id",
            [], |r| r.get(3)).unwrap();
        assert!(plan.contains("tracks_named"), "who still names a credit is found by its index: {plan}");
    }

    #[test]
    fn a_library_at_sixty_six_gains_server_playlist_covers_and_keeps_its_playlists() {
        let db = Connection::open_in_memory().unwrap();
        apply_pragmas(&db).unwrap();
        stop_at(&db, 66);
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance, kind) VALUES (1, 'example-server', 'aaaa', 'server');
             INSERT INTO playlists(id, source_id, external_id, name, created_at, updated_at) VALUES (1, 1, 'pl-1', 'Road', 0, 0);",
        )
        .unwrap();
        let tables = |db: &Connection| db.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'server_playlist_covers'", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(tables(&db), 0, "version 66 did not have it");
        migrate(&db).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        assert_eq!(tables(&db), 1);
        db.execute("INSERT INTO server_playlist_covers (playlist_id, cover) VALUES (1, 'pl-1_0')", []).unwrap();
        db.execute("DELETE FROM playlists WHERE id = 1", []).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM server_playlist_covers", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "cascades with its playlist");
    }

    /// The step takes another number when the branches that also add one
    /// meet: a library that ran it under the old number runs it again, and
    /// one that holds another step's work under this number runs it once.
    #[test]
    fn the_server_playlist_covers_step_runs_again_over_a_library_that_has_its_table() {
        let db = in_memory();
        db.execute_batch(server_playlist_covers::MIGRATION_V67).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'server_playlist_covers'", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn a_library_whose_claims_lost_their_file_index_gains_it_and_one_that_has_it_is_untouched() {
        let index = |db: &Connection| -> Option<String> {
            db.query_row("SELECT sql FROM sqlite_master WHERE type = 'index' AND name = 'container_claims_file'", [], |r| r.get(0)).ok()
        };
        let claims = |db: &Connection| -> Vec<(String, String)> {
            db.prepare("SELECT container, file FROM container_claims ORDER BY container").unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect()
        };
        let held = vec![("/m/a.cue".to_string(), "/m/a.flac".to_string()), ("/m/b.cue".to_string(), "/m/b.flac".to_string())];
        // A build of version 62 made the table without its index; the library
        // went on to the later versions without it.
        for (stopped, without) in [(62, true), (66, true), (66, false)] {
            let db = Connection::open_in_memory().unwrap();
            stop_at(&db, stopped);
            if without {
                db.execute_batch("DROP INDEX container_claims_file").unwrap();
            }
            db.execute_batch("INSERT INTO container_claims (container, file) VALUES ('/m/a.cue', '/m/a.flac'), ('/m/b.cue', '/m/b.flac')").unwrap();
            let before = index(&db);
            migrate(&db).unwrap();
            assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
            let after = index(&db);
            assert!(after.is_some(), "stopped at {stopped}, without the index: {without}");
            if !without {
                assert_eq!(after, before, "an index that was there is left as it was");
            }
            assert_eq!(claims(&db), held, "the claims are kept");
            let plan: String = db.query_row("EXPLAIN QUERY PLAN SELECT container FROM container_claims WHERE file = '/m/a.flac'", [], |r| r.get(3)).unwrap();
            assert!(plan.contains("container_claims_file"), "the containers of a file are found by its index: {plan}");
        }
    }

    #[test]
    fn the_schema_is_created_and_stamped_with_its_version() {
        let db = in_memory();
        let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, VERSION);
    }

    #[test]
    fn migrating_twice_does_nothing_the_second_time() {
        let db = in_memory();
        migrate(&db).unwrap();
        let tables: i64 = db.query_row("SELECT count(*) FROM sqlite_master WHERE type='table'", [], |r| r.get(0)).unwrap();
        assert!(tables >= 8, "{tables} tables");
    }

    #[test]
    fn a_version_one_database_upgrades_without_losing_anything() {
        let db = Connection::open_in_memory().unwrap();
        // A database as version 1 left it.
        db.execute_batch(SCHEMA_V1).unwrap();
        db.pragma_update(None, "user_version", 1).unwrap();
        db.execute("INSERT INTO sources (provider, instance) VALUES ('local', 'default')", []).unwrap();
        db.execute(
            "INSERT INTO tracks (source_id, external_id, title, added_at)
             VALUES (1, '/music/a.flac', 'One', 0)",
            [],
        )
        .unwrap();

        migrate(&db).unwrap();

        let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, VERSION, "it ended up on today's version");
        let n: i64 = db.query_row("SELECT count(*) FROM tracks", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "what was there is still there");
        // And the new table is there.
        db.execute(
            "INSERT INTO playlists (source_id, name, created_at, updated_at)
             VALUES (1, 'A list', 0, 0)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn tempo_confidence_has_a_column_of_its_own() {
        let db = in_memory();
        db.execute("INSERT INTO sources (provider, instance) VALUES ('local', 'default')", []).unwrap();
        db.execute(
            "INSERT INTO tracks (id, source_id, external_id, title, added_at)
             VALUES (1, 1, '/a.flac', 'One', 0)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO audio_features (track_id, analyzer, version, bpm, tempo_confidence, analyzed_at)
             VALUES (1, 'chilpa', 1, 128.0, 0.8, 0)",
            [],
        )
        .unwrap();
        let (bpm, conf): (f64, f64) = db.query_row("SELECT bpm, tempo_confidence FROM audio_features", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(bpm, 128.0);
        assert_eq!(conf, 0.8);
    }

    #[test]
    fn a_genre_is_the_same_however_it_is_spelled() {
        let db = in_memory();
        db.execute("INSERT INTO genres (name) VALUES ('Rock')", []).unwrap();
        assert!(db.execute("INSERT INTO genres (name) VALUES ('rock')", []).is_err(), "different case is not two genres");
    }

    #[test]
    fn a_playlist_never_repeats_a_position() {
        let db = in_memory();
        db.execute("INSERT INTO sources (provider, instance) VALUES ('local', 'default')", []).unwrap();
        db.execute(
            "INSERT INTO playlists (source_id, name, created_at, updated_at)
             VALUES (1, 'Mine', 0, 0)",
            [],
        )
        .unwrap();
        let set = |pos: i64| {
            db.execute(
                "INSERT INTO playlist_tracks (playlist_id, position, external_id)
                 VALUES (1, ?1, '/a.flac')",
                [pos],
            )
        };
        set(0).unwrap();
        assert!(set(0).is_err(), "a list's order is not duplicated");
        set(1).unwrap();
    }

    #[test]
    fn a_newer_database_is_left_alone() {
        let db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "user_version", VERSION + 1).unwrap();
        let e = migrate(&db).expect_err("going down a version would lose data");
        let said = e.to_string();
        assert!(said.contains("version"), "the error has to explain itself: {said}");
        assert!(said.contains("update"), "and say what to do: {said}");
    }

    #[test]
    fn two_tracks_cannot_share_a_source_and_an_external_id() {
        let db = in_memory();
        db.execute("INSERT INTO sources (provider, instance) VALUES ('local', 'default')", []).unwrap();
        let insert = |external: &str| {
            db.execute(
                "INSERT INTO tracks (source_id, external_id, title, added_at)
                 VALUES (1, ?1, 'x', 0)",
                [external],
            )
        };
        insert("/music/a.flac").unwrap();
        assert!(insert("/music/a.flac").is_err(), "the identity does not repeat");
        insert("/music/b.flac").unwrap();
    }

    #[test]
    fn the_play_log_accepts_what_the_stats_need() {
        let db = in_memory();
        db.execute("INSERT INTO sources (provider, instance) VALUES ('local', 'default')", []).unwrap();
        db.execute(
            "INSERT INTO tracks (source_id, external_id, title, added_at)
             VALUES (1, '/a.flac', 'One', 0)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO play_events
             (track_id, source_id, started_at, played_ms, duration_ms, skipped,
              sample_rate_hz, bit_depth, bit_perfect)
             VALUES (1, 1, 1700000000, 180000, 200000, 0, 44100, 16, 1)",
            [],
        )
        .unwrap();
        let (ms, bp): (i64, i64) = db.query_row("SELECT played_ms, bit_perfect FROM play_events", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((ms, bp), (180_000, 1));
    }
}
