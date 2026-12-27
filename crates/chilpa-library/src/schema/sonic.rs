//! What an analyzer hears in the local tracks, kept by the model that heard
//! it and the file it was in.
//!
//! `mood_features` held one row per track, whatever the model: a new version
//! wrote over the one before, and another file at the same path took the
//! result of the first. Its rows move to `sonic_results` with the length and
//! the size their files have now.
//!
//! A row of `sonic_results` is mostly its vector, so counting and reading
//! scores go by `sonic_results_scores`, which holds every other column.
//!
//! What was asked for and did not end is told from the history of passes, and
//! kept in `sonic_passes` from here on.
//!
//! The playlists the analysis used to write become the listener's: they lose
//! the `external_id` it knew them by, and keep everything else.
use crate::store::sonic::vector;
use rusqlite::types::ToSqlOutput;
use rusqlite::Connection;

pub(super) const MIGRATION: &str = r#"
CREATE TABLE sonic_results (
    track_id     INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    model        TEXT NOT NULL,
    version      INTEGER NOT NULL,
    duration_ms  INTEGER NOT NULL,
    size         INTEGER NOT NULL,
    happy        REAL NOT NULL,
    sad          REAL NOT NULL,
    relaxed      REAL NOT NULL,
    aggressive   REAL NOT NULL,
    party        REAL NOT NULL,
    danceability REAL NOT NULL,
    analyzed_at  INTEGER NOT NULL,
    embedding    BLOB NOT NULL,
    PRIMARY KEY (track_id, model, version)
);
CREATE INDEX sonic_results_scores ON sonic_results(track_id, model, version, duration_ms, size,
    happy, sad, relaxed, aggressive, party, danceability, analyzed_at);

CREATE TABLE sonic_failures (
    track_id    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    model       TEXT NOT NULL,
    version     INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    size        INTEGER NOT NULL,
    class       TEXT NOT NULL CHECK (class IN ('unreadable', 'answered', 'crashed')),
    attempts    INTEGER NOT NULL DEFAULT 1,
    reason      TEXT NOT NULL DEFAULT '',
    failed_at   INTEGER NOT NULL,
    PRIMARY KEY (track_id, model, version)
) WITHOUT ROWID;

CREATE TABLE sonic_moods (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    mood     TEXT NOT NULL,
    model    TEXT NOT NULL,
    version  INTEGER NOT NULL
);

-- What the listener took out of a mood: the track, and what is known of its
-- recording, which outlives the track, its copies and the model. An id is
-- never used twice: the moods are told by them to be of these rejections.
CREATE TABLE sonic_rejections (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    mood           TEXT NOT NULL,
    track_id       INTEGER REFERENCES tracks(id) ON DELETE SET NULL,
    isrc           TEXT,
    recording_mbid TEXT,
    artist         TEXT NOT NULL,
    title          TEXT NOT NULL,
    duration_ms    INTEGER NOT NULL,
    size           INTEGER NOT NULL,
    rejected_at    INTEGER NOT NULL
);
CREATE INDEX sonic_rejections_track ON sonic_rejections(track_id);

-- One row once the moods were worked out, whatever came of it.
CREATE TABLE sonic_shelf (
    one     INTEGER PRIMARY KEY CHECK (one = 1),
    model   TEXT NOT NULL,
    version INTEGER NOT NULL,
    made_at INTEGER NOT NULL
);

-- What was asked for and has not ended. `analysis_runs` is what happened.
CREATE TABLE sonic_passes (
    folder      TEXT PRIMARY KEY, -- '' is the whole library
    only_played INTEGER NOT NULL,
    paused      INTEGER NOT NULL DEFAULT 0,
    away        INTEGER NOT NULL DEFAULT 0, -- tracks it waits for, when nothing else is left
    asked_at    INTEGER NOT NULL
);

CREATE INDEX tracks_isrc_plain ON tracks(upper(replace(replace(isrc, '-', ''), ' ', ''))) WHERE isrc IS NOT NULL;
"#;

/// Moves what the analyzer heard, tells what is still asked for, and lets the
/// generated playlists go. A vector that is not one is left out, and its
/// track is heard again.
pub(super) fn move_results(db: &Connection) -> rusqlite::Result<()> {
    {
        let mut read = db.prepare(
            "SELECT f.track_id, f.analyzer, f.version, COALESCE(t.duration_ms, 0),
                    COALESCE((SELECT sf.size FROM scanned_files sf WHERE sf.path = t.external_id), 0),
                    f.mood_happy, f.mood_sad, f.mood_relaxed, f.mood_aggressive, f.mood_party, f.danceability, f.analyzed_at, f.embedding
             FROM mood_features f JOIN tracks t ON t.id = f.track_id ORDER BY f.track_id",
        )?;
        let mut write = db.prepare(
            "INSERT INTO sonic_results (track_id, model, version, duration_ms, size, happy, sad, relaxed, aggressive, party,
                 danceability, analyzed_at, embedding)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        )?;
        let mut rows = read.query([])?;
        while let Some(row) = rows.next()? {
            let bytes = row.get_ref(12)?.as_blob()?;
            let vector: Vec<f32> = bytes.chunks_exact(4).map(|four| f32::from_le_bytes([four[0], four[1], four[2], four[3]])).collect();
            let Some(packed) = vector::pack(&vector) else { continue };
            for at in 0..12 {
                write.raw_bind_parameter(at + 1, ToSqlOutput::Borrowed(row.get_ref(at)?))?;
            }
            write.raw_bind_parameter(13, packed)?;
            write.raw_execute()?;
        }
    }
    // How the last pass over each folder ended says whether it is still wanted.
    db.execute(
        "INSERT INTO sonic_passes (folder, only_played, paused, asked_at)
         SELECT COALESCE(r.folder, ''), 0, r.state = 'cancelled', r.started_at FROM analysis_runs r
         WHERE r.state <> 'completed' AND r.id IN (
             SELECT max(id) FROM analysis_runs WHERE analyzer = 'app.chilpa.mood' GROUP BY COALESCE(folder, ''))",
        [],
    )?;
    db.execute("UPDATE playlists SET external_id = NULL WHERE external_id LIKE 'app.chilpa.mood:%'", [])?;
    db.execute_batch("DROP TABLE mood_features")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{apply_pragmas, migrate, stop_at, upgrade, STEPS, VERSION};
    use crate::store::sonic::VECTOR_LENGTH;
    use rusqlite::params;

    /// The version this step starts from, wherever it sits among the others.
    fn before() -> i64 {
        STEPS.iter().position(|step| matches!(step, crate::schema::Step::SqlThen(sql, _) if *sql == MIGRATION)).unwrap() as i64
    }

    fn older(db: &Connection) {
        apply_pragmas(db).unwrap();
        stop_at(db, before() as usize);
    }

    fn floats(values: impl Fn(usize) -> f32) -> Vec<u8> {
        (0..VECTOR_LENGTH).flat_map(|at| values(at).to_le_bytes()).collect()
    }

    /// Two analyzed tracks, a third with a vector that is not one, a playlist
    /// the analysis wrote and the listener renamed, and one of their own.
    fn filled(db: &Connection) {
        older(db);
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
             INSERT INTO roots(id, source_id, path) VALUES (1, 1, '/m');
             INSERT INTO tracks(id, source_id, external_id, title, duration_ms, added_at) VALUES
                 (1, 1, '/m/1.flac', 'One', 61000, 1), (2, 1, '/m/2.flac', 'Two', 62000, 1), (3, 1, '/m/3.flac', 'Three', 63000, 1);
             INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES (1, '/m/1.flac', 1, 4321, 1, 1);
             INSERT INTO playlists(id, source_id, external_id, name, created_at, updated_at) VALUES
                 (4, 1, 'app.chilpa.mood:calm', 'My quiet one', 1, 7), (5, 1, NULL, 'Mine', 1, 1), (6, 1, 'app.other:calm', 'Other', 1, 1);
             INSERT INTO playlist_tracks(playlist_id, position, track_id, source_id, external_id) VALUES (4, 0, 2, 1, '/m/2.flac');",
        )
        .unwrap();
        for (id, bytes) in [(1, floats(|at| at as f32 / 100.0 - 3.0)), (2, floats(|at| if at == 5 { -2.0 } else { 0.5 })), (3, vec![0])] {
            db.execute(
                "INSERT INTO mood_features(track_id, analyzer, version, mood_happy, mood_sad, mood_relaxed, mood_aggressive,
                     mood_party, danceability, embedding, analyzed_at)
                 VALUES (?1, 'app.chilpa.mood', 1, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, ?2, 1000 + ?1)",
                params![id, bytes],
            )
            .unwrap();
        }
    }

    fn count(db: &Connection, sql: &str) -> i64 {
        db.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn moved(db: &Connection) {
        assert_eq!(count(db, "PRAGMA user_version"), VERSION);
        assert_eq!(count(db, "SELECT count(*) FROM sqlite_master WHERE name LIKE 'mood_features%'"), 0);
        let rows: Vec<(i64, String, i64, i64, i64, f64, f64, i64, Vec<u8>)> = db
            .prepare("SELECT track_id, model, version, duration_ms, size, happy, danceability, analyzed_at, embedding FROM sonic_results ORDER BY track_id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows.len(), 2, "both results, and not the one without a vector");
        assert_eq!((rows[0].0, rows[0].1.as_str(), rows[0].2, rows[0].3, rows[0].4), (1, "app.chilpa.mood", 1, 61_000, 4_321));
        assert_eq!((rows[1].3, rows[1].4), (62_000, 0), "a file with no size known");
        assert!((rows[0].5 - 0.1).abs() < 1e-6 && (rows[0].6 - 0.6).abs() < 1e-6 && rows[0].7 == 1001);
        let back = vector::unit(&rows[0].8).unwrap();
        let was: Vec<f32> = (0..VECTOR_LENGTH).map(|at| at as f32 / 100.0 - 3.0).collect();
        let long = was.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!(back.iter().zip(&was).all(|(a, b)| (a - b / long).abs() < 1e-4), "the same direction");
        assert_eq!(count(db, "SELECT count(*) FROM playlists WHERE id = 4 AND external_id IS NULL AND name = 'My quiet one' AND updated_at = 7"), 1);
        assert_eq!(count(db, "SELECT count(*) FROM playlist_tracks WHERE playlist_id = 4 AND track_id = 2"), 1);
        assert_eq!(count(db, "SELECT count(*) FROM playlists WHERE id = 6 AND external_id = 'app.other:calm'"), 1);
    }

    #[test]
    fn what_was_analyzed_moves_with_its_file_and_the_generated_playlists_are_let_go() {
        let db = Connection::open_in_memory().unwrap();
        filled(&db);
        migrate(&db).unwrap();
        moved(&db);
    }

    #[test]
    fn a_library_with_nothing_analyzed_gains_the_tables() {
        let db = Connection::open_in_memory().unwrap();
        older(&db);
        migrate(&db).unwrap();
        for table in ["sonic_results", "sonic_failures", "sonic_moods", "sonic_rejections", "sonic_shelf", "sonic_passes"] {
            assert_eq!(count(&db, &format!("SELECT count(*) FROM {table}")), 0);
        }
        assert_eq!(count(&db, "SELECT count(*) FROM sqlite_master WHERE name = 'mood_features'"), 0);
    }

    /// Each folder keeps how its last pass ended, and other analyzers have no
    /// say in it.
    #[test]
    fn the_passes_that_did_not_end_are_still_asked_for() {
        let db = Connection::open_in_memory().unwrap();
        older(&db);
        let mut run = db.prepare("INSERT INTO analysis_runs(analyzer, version, folder, started_at, state, total, previous) VALUES (?1, 1, ?2, ?3, ?4, 9, 0)").unwrap();
        for (at, (analyzer, folder, state)) in [
            ("app.chilpa.mood", None, "cancelled"), ("app.chilpa.mood", Some("/m/done"), "failed"), ("app.chilpa.mood", Some("/m/done"), "completed"),
            ("app.chilpa.mood", Some("/m/stopped"), "cancelled"), ("app.chilpa.mood", Some("/m/failed"), "failed"),
            ("app.chilpa.mood", Some("/m/closed"), "interrupted"), ("app.chilpa.mood", None, "running"), ("chilpa", Some("/m/other"), "running"),
            ("chilpa", None, "completed"),
        ].into_iter().enumerate() {
            run.execute(params![analyzer, folder, at as i64 + 100, state]).unwrap();
        }
        drop(run);
        migrate(&db).unwrap();
        let passes: Vec<(String, bool, bool, i64)> = db.prepare("SELECT folder, only_played, paused, asked_at FROM sonic_passes ORDER BY folder").unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(passes, [
            (String::new(), false, false, 106), ("/m/closed".into(), false, false, 105),
            ("/m/failed".into(), false, false, 104), ("/m/stopped".into(), false, true, 103),
        ]);
    }

    #[test]
    fn a_move_cut_in_the_middle_leaves_the_older_library_whole_and_ends_the_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        {
            let db = Connection::open(&path).unwrap();
            filled(&db);
            // Moved the first row, and then nothing more can be written.
            let tx = rusqlite::Transaction::new_unchecked(&db, rusqlite::TransactionBehavior::Immediate).unwrap();
            tx.execute_batch(MIGRATION).unwrap();
            tx.execute_batch("CREATE TEMP TRIGGER cut BEFORE INSERT ON main.sonic_results WHEN new.track_id = 2 BEGIN SELECT RAISE(ABORT, 'cut'); END;").unwrap();
            assert!(move_results(&tx).is_err(), "it was cut");
            assert_eq!(count(&tx, "SELECT count(*) FROM sonic_results"), 1, "in the middle");
            drop(tx);
        }
        let db = Connection::open(&path).unwrap();
        assert_eq!(count(&db, "PRAGMA user_version"), before());
        assert_eq!(count(&db, "SELECT count(*) FROM mood_features"), 3);
        assert_eq!(count(&db, "SELECT count(*) FROM sqlite_master WHERE name LIKE 'sonic%'"), 0);
        drop(db);
        upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
        moved(&Connection::open(&path).unwrap());
    }
}
