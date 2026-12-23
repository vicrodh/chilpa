//! From 71 to 72: smart playlists.
//!
//! A smart playlist is a set of rules, not a list of tracks, so it has a
//! table of its own: a row in `playlists` without tracks would be an empty
//! list to everything that reads that table. What the rules say is
//! `definition_json`, written and read by `chilpa-smart-lists`.
//!
//! `AUTOINCREMENT` keeps an id from being given out twice, so a tab left
//! open on a deleted one never shows another. Nothing is seeded, and no
//! existing table is touched.
pub(super) const MIGRATION_V72: &str = r#"
CREATE TABLE IF NOT EXISTS smart_playlists (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    name            TEXT NOT NULL,
    description     TEXT NOT NULL DEFAULT '',
    definition_json TEXT NOT NULL,
    custom_position INTEGER NOT NULL DEFAULT 0,
    visible_sidebar INTEGER NOT NULL DEFAULT 1,
    play_count      INTEGER NOT NULL DEFAULT 0,
    last_played_at  INTEGER,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);
"#;

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    #[test]
    fn a_library_of_71_gains_the_table_and_keeps_its_playlists() {
        let db = Connection::open_in_memory().unwrap();
        crate::schema::apply_pragmas(&db).unwrap();
        crate::schema::stop_at(&db, 71);
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
             INSERT INTO playlists(id, source_id, name, created_at, updated_at) VALUES (7, 1, 'Mine', 1, 1);",
        )
        .unwrap();
        crate::schema::migrate(&db).unwrap();
        let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(count("PRAGMA user_version"), crate::schema::VERSION);
        assert_eq!(count("SELECT count(*) FROM playlists WHERE id = 7 AND name = 'Mine'"), 1);
        assert_eq!(count("SELECT count(*) FROM smart_playlists"), 0, "nothing is seeded");
    }

    #[test]
    fn a_deleted_id_is_not_given_out_again() {
        let db = Connection::open_in_memory().unwrap();
        crate::schema::apply_pragmas(&db).unwrap();
        crate::schema::migrate(&db).unwrap();
        let add = || {
            db.execute(
                "INSERT INTO smart_playlists(name, definition_json, created_at, updated_at) VALUES ('x', '{}', 1, 1)",
                [],
            )
            .unwrap();
            db.last_insert_rowid()
        };
        let first = add();
        db.execute("DELETE FROM smart_playlists", []).unwrap();
        assert!(add() > first);
    }
}
