//! From 72 to 73: collections, called mixtapes in the code because
//! `collection` already names other things there.
//!
//! One is an ordered list of albums, tracks and playlists from any source.
//! An item keeps the reference that lasts (a path, an id on a server, a
//! plugin's own) and a copy of what a row draws, so one whose source is off
//! still says what it is.
//!
//! `track_id` is the track, or the anchor track of a local record. Both row
//! ids are `ON DELETE SET NULL`: `albums` hands the id of a deleted record out
//! again, and an item that kept it would become another record. Their indexes
//! are for the deletes, which otherwise read every item once per row deleted.
//!
//! Nothing is seeded, and no existing table is touched.
pub(super) const MIGRATION_V73: &str = r#"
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
    track_id INTEGER REFERENCES tracks(id) ON DELETE SET NULL,
    album_id INTEGER REFERENCES albums(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL DEFAULT '',
    cover TEXT NOT NULL DEFAULT '',
    year INTEGER,
    tracks INTEGER,
    source_name TEXT NOT NULL DEFAULT '',
    added_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS mixtape_items_order ON mixtape_items(mixtape_id, position);
CREATE INDEX IF NOT EXISTS mixtape_items_track ON mixtape_items(track_id) WHERE track_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS mixtape_items_album ON mixtape_items(album_id) WHERE album_id IS NOT NULL;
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

    #[test]
    fn a_record_given_a_deleted_ones_id_is_not_in_the_mixtape() {
        let db = new_library();
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
             INSERT INTO albums(id, title, album_artist) VALUES (3, 'Kept', 'Artist');
             INSERT INTO tracks(id, source_id, external_id, title, added_at) VALUES (5, 1, '/m/1.flac', 'One', 1);
             INSERT INTO mixtapes(id, name, created_at, updated_at) VALUES (1, 'x', 1, 1);
             INSERT INTO mixtape_items(mixtape_id, position, kind, origin, track_id, album_id, title, added_at)
                VALUES (1, 0, 'album', 'local', 5, 3, 'Kept', 1);
             DELETE FROM tracks; DELETE FROM albums;
             INSERT INTO albums(id, title, album_artist) VALUES (3, 'Another', 'Artist');",
        ).unwrap();
        assert_eq!(count(&db, "SELECT count(*) FROM mixtape_items WHERE title = 'Kept' AND album_id IS NULL AND track_id IS NULL"), 1);
    }

    #[test]
    fn deleting_rows_of_a_library_looks_items_up_by_index() {
        let db = new_library();
        for (table, index) in [("tracks", "mixtape_items_track"), ("albums", "mixtape_items_album")] {
            let column = if table == "tracks" { "track_id" } else { "album_id" };
            // The statement `ON DELETE SET NULL` runs for each row deleted.
            let plan: String = db.query_row(
                &format!("EXPLAIN QUERY PLAN UPDATE mixtape_items SET {column} = NULL WHERE {column} = ?1"), [1], |row| row.get(3)).unwrap();
            assert!(plan.contains(index), "{table}: {plan}");
        }
    }
}
