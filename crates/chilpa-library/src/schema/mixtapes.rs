//! From 72 to 73: collections, called mixtapes in the code because
//! `collection` already names other things there.
//!
//! One is an ordered list of albums, tracks and playlists from any source.
//! An item keeps what finds it another day (an id on a server, a plugin's own
//! reference, the tracks themselves for music of this computer) and a copy of
//! what a row draws, so one whose source is off still says what it is.
//!
//! `members` holds the tracks a local record had when it was added, or the one a
//! local track is: a JSON array of `[track id, length in ms, file size]`. An
//! item keeps no row of `albums`, which the library hands to other records,
//! and a row of `tracks` is that of a path, whatever file is there: the length
//! tells whether it is still the same one. The size does so for a file whose
//! length is not known, and is 0 for the rest. No local track is ever deleted,
//! and no id is given out twice.
//!
//! `mixtape_removed_covers` holds the cover of each item that was taken out:
//! its file has to be there if the item comes back. It goes by the item, as
//! two of them may share a cover, and names files for
//! `Library::artwork_in_use`; it never says that one can go.
//!
//! Nothing is seeded, and no row that was there is touched.
//!
//! Three tables that were there gain an index on the picture they name.
//! `Library::artwork_in_use` asks them all before a file goes, on the
//! window's thread, and read a hundred thousand tracks and as many listens
//! whole to say no. The one of the listens is not partial: the question does
//! not say that the path is not empty, and SQLite would not use it. The
//! records gain one more, on what their servers call them: an item from a
//! server is looked up by it, each time its collection is read. It is not
//! partial either, for the same reason. Each is analyzed as it is built, for
//! the reason in `track_addresses`.
pub(crate) const MIGRATION_V73: &str = r#"
CREATE TABLE IF NOT EXISTS mixtapes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    cover TEXT NOT NULL DEFAULT '',
    custom_position INTEGER NOT NULL DEFAULT 0,
    visible_sidebar INTEGER NOT NULL DEFAULT 1,
    play_count INTEGER NOT NULL DEFAULT 0,
    last_played_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS mixtape_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mixtape_id INTEGER NOT NULL REFERENCES mixtapes(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('track','album','playlist','smart')),
    origin TEXT NOT NULL CHECK (origin IN ('local','server','plugin','chilpa')),
    provider TEXT NOT NULL DEFAULT '',
    instance TEXT NOT NULL DEFAULT '',
    reference TEXT NOT NULL DEFAULT '',
    members TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    artist TEXT NOT NULL DEFAULT '',
    cover TEXT NOT NULL DEFAULT '',
    year INTEGER,
    tracks INTEGER,
    source_name TEXT NOT NULL DEFAULT '',
    added_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS mixtape_items_order ON mixtape_items(mixtape_id, position);
CREATE TABLE IF NOT EXISTS mixtape_removed_covers (
    item_id INTEGER PRIMARY KEY,
    cover TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS tracks_release_artwork ON tracks(release_artwork) WHERE release_artwork IS NOT NULL;
CREATE INDEX IF NOT EXISTS play_context_artwork ON play_context(artwork_path);
CREATE INDEX IF NOT EXISTS albums_artwork_path ON albums(artwork_path) WHERE artwork_path IS NOT NULL;
CREATE INDEX IF NOT EXISTS albums_version_key ON albums(version_key);
ANALYZE tracks_release_artwork;
ANALYZE play_context_artwork;
ANALYZE albums_artwork_path;
ANALYZE albums_version_key;
"#;

#[cfg(test)]
mod tests {
    use crate::schema::{apply_pragmas, migrate, stop_at, VERSION};
    use rusqlite::{types::Value, Connection};

    const ROWS_OF_72: &str = "
        INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default'), (2, 'server', 'one:8080');
        INSERT INTO albums(id, title, album_artist) VALUES (3, 'Record', 'Artist');
        INSERT INTO tracks(id, source_id, external_id, title, album_id, added_at)
            VALUES (5, 1, '/m/1.flac', 'One', 3, 1), (6, 2, 'song-6', 'Two', NULL, 1);
        INSERT INTO playlists(id, source_id, name, created_at, updated_at) VALUES (7, 1, 'Mine', 1, 1);
        INSERT INTO smart_playlists(id, name, definition_json, created_at, updated_at) VALUES (9, 'Rules', '{}', 1, 1);";

    fn new_library() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        apply_pragmas(&db).unwrap();
        migrate(&db).unwrap();
        db
    }

    fn count(db: &Connection, sql: &str) -> i64 {
        db.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn a_library_of_72_gains_the_tables_and_keeps_its_playlists() {
        let db = Connection::open_in_memory().unwrap();
        apply_pragmas(&db).unwrap();
        stop_at(&db, 72);
        db.execute_batch(ROWS_OF_72).unwrap();
        migrate(&db).unwrap();
        assert_eq!(count(&db, "PRAGMA user_version"), VERSION);
        assert_eq!(count(&db, "SELECT count(*) FROM playlists WHERE id = 7 AND name = 'Mine'"), 1);
        assert_eq!(count(&db, "SELECT count(*) FROM smart_playlists WHERE id = 9 AND name = 'Rules'"), 1);
        assert_eq!(count(&db, "SELECT count(*) FROM mixtapes"), 0, "nothing is seeded");
        assert_eq!(count(&db, "SELECT count(*) FROM mixtape_items"), 0, "nothing is seeded");
        assert_eq!(count(&db, "SELECT count(*) FROM mixtape_removed_covers"), 0, "nothing is seeded");
    }

    #[test]
    fn a_new_library_and_one_of_72_have_the_indexes_on_the_pictures() {
        let upgraded = Connection::open_in_memory().unwrap();
        apply_pragmas(&upgraded).unwrap();
        stop_at(&upgraded, 72);
        upgraded.execute_batch(ROWS_OF_72).unwrap();
        migrate(&upgraded).unwrap();
        for db in [new_library(), upgraded] {
            let indexes: Vec<(String, String)> = db
                .prepare("SELECT tbl_name, sql FROM sqlite_schema WHERE type = 'index' AND (sql LIKE '%(artwork_path)%' OR sql LIKE '%(release_artwork)%') ORDER BY tbl_name").unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
            assert_eq!(indexes.iter().map(|(table, _)| table.as_str()).collect::<Vec<_>>(), ["albums", "play_context", "tracks"], "{indexes:?}");
        }
    }

    #[test]
    fn a_new_library_and_one_of_72_find_a_record_by_what_its_server_calls_it() {
        let upgraded = Connection::open_in_memory().unwrap();
        apply_pragmas(&upgraded).unwrap();
        stop_at(&upgraded, 72);
        upgraded.execute_batch(ROWS_OF_72).unwrap();
        migrate(&upgraded).unwrap();
        for db in [new_library(), upgraded] {
            assert_eq!(count(&db, "SELECT count(*) FROM pragma_index_info('albums_version_key') WHERE name = 'version_key'"), 1);
            // Of every record: with a condition of its own, SQLite would not use it.
            assert_eq!(count(&db, "SELECT partial FROM pragma_index_list('albums') WHERE name = 'albums_version_key'"), 0);
        }
    }

    /// The step with and without the index on what a server calls its records.
    #[test]
    #[ignore = "it measures, and nothing else is checked here"]
    fn how_long_the_step_takes_in_a_large_library() {
        use super::MIGRATION_V73;
        let less: String = MIGRATION_V73.lines().filter(|line| !line.contains("albums_version_key")).map(|line| format!("{line}\n")).collect();
        assert_eq!(less.lines().count() + 2, MIGRATION_V73.lines().count());
        let directory = tempfile::tempdir().unwrap();
        let kept = directory.path().join("kept.db");
        let db = Connection::open(&kept).unwrap();
        apply_pragmas(&db).unwrap();
        stop_at(&db, 72);
        db.execute_batch("BEGIN;
            INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10000)
                INSERT INTO albums(id, title, album_artist, version_key) SELECT i, 'Record ' || i, 'Ana', CASE WHEN i % 5 THEN '' ELSE '2:al-' || i END FROM n;
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100000)
                INSERT INTO tracks(source_id, external_id, title, album_id, added_at) SELECT 1, '/m/' || i || '.flac', 'Song ' || i, (i - 1) / 10 + 1, 1 FROM n;
            COMMIT;").unwrap();
        for round in 1..=5 {
            for (name, step) in [("without the index", less.as_str()), ("with it", MIGRATION_V73)] {
                let copy = directory.path().join(format!("{round} {name}.db"));
                db.execute("VACUUM INTO ?1", [copy.to_str().unwrap()]).unwrap();
                let copy = Connection::open(&copy).unwrap();
                apply_pragmas(&copy).unwrap();
                let start = std::time::Instant::now();
                copy.execute_batch(&format!("BEGIN;{step}COMMIT;")).unwrap();
                println!("round {round}, {name}: {:?}", start.elapsed());
            }
        }
    }

    /// Every table a library had, as it was made, with its rows.
    fn contents(db: &Connection, tables: &[String]) -> Vec<(String, String, Vec<Vec<Value>>)> {
        tables.iter().map(|table| {
            let made = db.query_row("SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1", [table], |row| row.get(0)).unwrap();
            let mut stmt = db.prepare(&format!("SELECT * FROM \"{table}\"")).unwrap();
            let columns = stmt.column_count();
            let rows = stmt.query_map([], |row| (0..columns).map(|at| row.get(at)).collect()).unwrap();
            (table.clone(), made, rows.collect::<rusqlite::Result<_>>().unwrap())
        }).collect()
    }

    #[test]
    fn the_step_on_a_copy_of_a_library_changes_no_row_that_was_there() {
        let directory = tempfile::tempdir().unwrap();
        let (kept, copy) = (directory.path().join("kept.db"), directory.path().join("library.db"));
        {
            let db = Connection::open(&kept).unwrap();
            apply_pragmas(&db).unwrap();
            stop_at(&db, 72);
            db.execute_batch(ROWS_OF_72).unwrap();
            db.execute("VACUUM INTO ?1", [copy.to_str().unwrap()]).unwrap();
        }
        let (before, after) = (Connection::open(&kept).unwrap(), Connection::open(&copy).unwrap());
        apply_pragmas(&after).unwrap();
        // The step alone: the whole upgrade also opens the library, which
        // settles what the scan left (`upgrade_tests` covers that way).
        migrate(&after).unwrap();
        assert_eq!((count(&before, "PRAGMA user_version"), count(&after, "PRAGMA user_version")), (72, VERSION));
        let tables: Vec<String> = before
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name").unwrap()
            .query_map([], |row| row.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert!(tables.iter().any(|table| table == "tracks"));
        assert_eq!(contents(&before, &tables), contents(&after, &tables));
        assert_eq!(count(&after, "SELECT count(*) FROM pragma_foreign_key_check"), 0);
        assert_eq!(after.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0)).unwrap(), "ok");
        assert_eq!(count(&after, "SELECT count(*) FROM mixtapes"), 0);
    }

    #[test]
    fn a_deleted_id_is_not_given_out_again() {
        let db = new_library();
        let add = || {
            db.execute("INSERT INTO mixtapes(name, created_at, updated_at) VALUES ('x', 1, 1)", []).unwrap();
            let mixtape = db.last_insert_rowid();
            db.execute("INSERT INTO mixtape_items(mixtape_id, position, kind, origin, title, added_at) VALUES (?1, 0, 'album', 'local', 'x', 1)", [mixtape]).unwrap();
            (mixtape, db.last_insert_rowid())
        };
        let first = add();
        db.execute("DELETE FROM mixtapes", []).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM mixtape_items"), 0, "its items go with it");
        let second = add();
        assert!(second.0 > first.0 && second.1 > first.1, "{first:?} then {second:?}");
    }
}
