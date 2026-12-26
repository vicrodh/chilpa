//! The covers the listener chooses for playlists, and what a cover made here
//! is made of.
//!
//! `playlist_artwork` is read before `playlists.artwork_path`, which belongs
//! to whoever the playlist came from: a sync writes there and never here.
//! `cover_recipes` goes by the picture's path, whatever shows it, so a cover
//! made for a playlist or a record opens again as it was left.
//!
//! It runs again without harm: its number moves when the branches that also
//! add a step meet, and a library that ran it under the old number holds the
//! tables already.
pub(super) const MIGRATION: &str = r#"
CREATE TABLE IF NOT EXISTS playlist_artwork (
    playlist_id INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    path        TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS cover_recipes (
    path   TEXT PRIMARY KEY,
    recipe TEXT NOT NULL
) WITHOUT ROWID;
"#;

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    #[test]
    fn a_library_from_before_keeps_its_playlists_and_their_covers() {
        let db = Connection::open_in_memory().unwrap();
        let before = super::super::STEPS.len() - 1;
        super::super::stop_at(&db, before);
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (90, 'example', 'one');
             INSERT INTO playlists(id, source_id, name, artwork_path, created_at, updated_at) VALUES (7, 90, 'Mine', '/own.jpg', 1, 1);",
        ).unwrap();
        super::super::migrate(&db).unwrap();
        db.execute_batch(super::MIGRATION).unwrap();
        let kept: (String, String) = db.query_row("SELECT name, artwork_path FROM playlists WHERE id = 7", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(kept, ("Mine".into(), "/own.jpg".into()));
        for table in ["playlist_artwork", "cover_recipes"] {
            assert_eq!(db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        }
    }
}
