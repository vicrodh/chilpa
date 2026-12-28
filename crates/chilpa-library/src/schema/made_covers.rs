//! The covers the listener chooses for playlists, and what a cover made here
//! is made of.
//!
//! `playlist_artwork` is read before `playlists.artwork_path`, which belongs
//! to whoever the playlist came from: a sync writes there and never here.
//! `cover_recipes` goes by the picture's path, whatever shows it, so a cover
//! made for a playlist or a record opens again as it was left.
//! `cover_recipe_pictures` says which pictures each of them is made of, for
//! `Library::artwork_in_use`: a picture stays while a recipe uses it.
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
CREATE TABLE IF NOT EXISTS cover_recipe_pictures (
    picture TEXT NOT NULL,
    path    TEXT NOT NULL,
    PRIMARY KEY (picture, path)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS cover_recipe_pictures_path ON cover_recipe_pictures(path);
INSERT OR IGNORE INTO cover_recipe_pictures(picture, path)
    SELECT used.value, made.path FROM cover_recipes made, json_each(CASE WHEN json_valid(made.recipe) THEN made.recipe ELSE '{}' END, '$.covers') used
    WHERE used.type = 'text' AND used.value <> made.path;
"#;

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    #[test]
    fn a_library_from_before_keeps_its_playlists_and_their_covers() {
        for before in [72, 73] {
            let db = Connection::open_in_memory().unwrap();
            super::super::stop_at(&db, before);
            db.execute_batch(
                "INSERT INTO sources(id, provider, instance) VALUES (90, 'example', 'one');
                 INSERT INTO playlists(id, source_id, name, artwork_path, created_at, updated_at) VALUES (7, 90, 'Mine', '/own.jpg', 1, 1);",
            ).unwrap();
            super::super::migrate(&db).unwrap();
            assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), super::super::VERSION);
            db.execute_batch(super::MIGRATION).unwrap();
            let kept: (String, String) = db.query_row("SELECT name, artwork_path FROM playlists WHERE id = 7", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            assert_eq!(kept, ("Mine".into(), "/own.jpg".into()));
            for table in ["playlist_artwork", "cover_recipes", "cover_recipe_pictures"] {
                assert_eq!(db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).unwrap(), 0);
            }
        }
    }

    #[test]
    fn a_library_that_ran_it_under_its_old_number_gains_the_pictures_of_its_recipes() {
        let db = Connection::open_in_memory().unwrap();
        super::super::stop_at(&db, 72);
        db.execute_batch(
            r#"CREATE TABLE cover_recipes (path TEXT PRIMARY KEY, recipe TEXT NOT NULL) WITHOUT ROWID;
             INSERT INTO cover_recipes VALUES ('/made.jpg', '{"covers":["/a.jpg","/b.jpg","/a.jpg"]}'), ('/bare.jpg', '{"seed":1}'), ('/damaged.jpg', '{"cov');"#,
        ).unwrap();
        super::super::migrate(&db).unwrap();
        let used: Vec<(String, String)> = db.prepare("SELECT picture, path FROM cover_recipe_pictures ORDER BY picture").unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(used, [("/a.jpg".into(), "/made.jpg".into()), ("/b.jpg".into(), "/made.jpg".into())]);
    }
}
