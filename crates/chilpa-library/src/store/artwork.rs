//! The covers and pictures the listener chose: a record's, an artist's and a
//! record of a plugin's. The files are the facade's; here is only which one
//! goes where.
use super::favorites::folded;
use super::Library;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The pictures chosen for artists, asked by name whatever its capitals.
#[derive(Clone, Debug, Default)]
pub struct ArtistPictures(HashMap<String, String>);

impl ArtistPictures {
    pub fn of(&self, name: &str) -> Option<&str> {
        self.0.get(&folded(name)).map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Library {
    /// Cache files still named by persistent library rows. Pruning these
    /// without changing the rows would leave blank covers until a rescan.
    pub fn protected_cache_artwork(&self, root: &Path) -> rusqlite::Result<HashSet<PathBuf>> {
        let mut paths = HashSet::new();
        let mut stmt = self.db.prepare(
            "SELECT artwork_path FROM albums UNION SELECT release_artwork FROM tracks
             UNION SELECT artwork_path FROM playlists UNION SELECT path FROM playlist_artwork UNION SELECT path FROM album_artwork
             UNION SELECT path FROM artist_artwork UNION SELECT path FROM remote_artwork
             UNION SELECT artwork_path FROM play_context
             UNION SELECT cover FROM mixtapes
             UNION SELECT cover FROM mixtape_items
             UNION SELECT cover FROM mixtape_removed_covers
             UNION SELECT artwork FROM blacklist_albums
             UNION SELECT image_url FROM source_saved
             UNION SELECT picture FROM cover_recipe_pictures",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, Option<String>>(0))?;
        for path in rows {
            if let Some(path) = path? {
                let path = PathBuf::from(path);
                if path.starts_with(root) {
                    paths.insert(path);
                }
            }
        }
        Ok(paths)
    }

    /// The cover chosen for a record, if one was.
    pub fn album_artwork(&self, album_id: i64) -> rusqlite::Result<Option<String>> {
        self.db.query_row("SELECT path FROM album_artwork WHERE album_id = ?1", params![album_id], |r| r.get(0)).optional()
    }

    /// Gives the record that cover, or with `None` takes the chosen one away.
    /// Says whether anything changed.
    pub fn set_album_artwork(&self, album_id: i64, path: Option<&str>) -> rusqlite::Result<bool> {
        let changed = match path {
            Some(path) => self.db.execute(
                "INSERT INTO album_artwork(album_id, path) VALUES (?1, ?2)
                 ON CONFLICT(album_id) DO UPDATE SET path = excluded.path WHERE path IS NOT excluded.path",
                params![album_id, path],
            )?,
            None => self.db.execute("DELETE FROM album_artwork WHERE album_id = ?1", params![album_id])?,
        };
        Ok(changed > 0)
    }

    /// The pictures chosen for artists.
    pub fn artist_pictures(&self) -> rusqlite::Result<ArtistPictures> {
        let rows = self.db.prepare("SELECT folded, path FROM artist_artwork")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(ArtistPictures(rows))
    }

    /// The picture chosen for that artist, if one was.
    pub fn artist_artwork(&self, name: &str) -> rusqlite::Result<Option<String>> {
        self.db.query_row("SELECT path FROM artist_artwork WHERE folded = ?1", params![folded(name)], |r| r.get(0)).optional()
    }

    /// Gives the artist that picture, or with `None` takes it away.
    pub fn set_artist_artwork(&self, name: &str, path: Option<&str>) -> rusqlite::Result<bool> {
        let key = folded(name);
        if key.is_empty() {
            return Ok(false);
        }
        let changed = match path {
            Some(path) => self.db.execute(
                "INSERT INTO artist_artwork(folded, path) VALUES (?1, ?2)
                 ON CONFLICT(folded) DO UPDATE SET path = excluded.path WHERE path IS NOT excluded.path",
                params![key, path],
            )?,
            None => self.db.execute("DELETE FROM artist_artwork WHERE folded = ?1", params![key])?,
        };
        Ok(changed > 0)
    }

    /// The covers chosen for records of a plugin, by plugin and identity.
    pub fn remote_artworks(&self) -> rusqlite::Result<HashMap<(String, String), String>> {
        self.db
            .prepare("SELECT origin, identity, path FROM remote_artwork")?
            .query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?
            .collect()
    }

    /// Gives that record of a plugin a cover, or with `None` takes it away.
    pub fn set_remote_artwork(&self, origin: &str, identity: &str, path: Option<&str>) -> rusqlite::Result<bool> {
        if origin.is_empty() || identity.is_empty() {
            return Ok(false);
        }
        let changed = match path {
            Some(path) => self.db.execute(
                "INSERT INTO remote_artwork(origin, identity, path) VALUES (?1, ?2, ?3)
                 ON CONFLICT(origin, identity) DO UPDATE SET path = excluded.path WHERE path IS NOT excluded.path",
                params![origin, identity, path],
            )?,
            None => self.db.execute("DELETE FROM remote_artwork WHERE origin = ?1 AND identity = ?2", params![origin, identity])?,
        };
        Ok(changed > 0)
    }

    /// A cover of the artist's records, the record with most of theirs,
    /// for where a picture of them is wanted and none was chosen.
    pub fn artist_cover(&self, name: &str) -> rusqlite::Result<Option<String>> {
        self.db
            .query_row(
                concat!("SELECT ", album_art!("a"), " FROM albums a JOIN album_artist_rollup m ON m.album_id = a.id
                 WHERE m.artist = ?1 COLLATE NOCASE AND ", album_art!("a"), " IS NOT NULL
                 ORDER BY m.tracks DESC LIMIT 1"),
                params![name],
                |r| r.get(0),
            )
            .optional()
    }

    /// What `artwork_in_use` asks. It is asked on the window's thread, so none
    /// of the large tables is read whole: each has an index for its line.
    const NAMES_IT: &str =
            "SELECT EXISTS(SELECT 1 FROM album_artwork WHERE path = ?1)
                 OR EXISTS(SELECT 1 FROM artist_artwork WHERE path = ?1)
                 OR EXISTS(SELECT 1 FROM remote_artwork WHERE path = ?1)
                 OR EXISTS(SELECT 1 FROM playlist_artwork WHERE path = ?1)
                 OR EXISTS(SELECT 1 FROM playlists WHERE artwork_path = ?1)
                 OR EXISTS(SELECT 1 FROM albums WHERE artwork_path = ?1)
                 OR EXISTS(SELECT 1 FROM play_context WHERE artwork_path = ?1)
                 OR EXISTS(SELECT 1 FROM tracks WHERE release_artwork = ?1)
                 OR EXISTS(SELECT 1 FROM mixtapes WHERE cover = ?1 AND cover <> '')
                 OR EXISTS(SELECT 1 FROM mixtape_items WHERE cover = ?1 AND cover <> '')
                 OR EXISTS(SELECT 1 FROM mixtape_removed_covers WHERE cover = ?1 AND cover <> '')
                 OR EXISTS(SELECT 1 FROM blacklist_albums WHERE artwork = ?1)
                 OR EXISTS(SELECT 1 FROM source_saved WHERE image_url = ?1)
                 OR EXISTS(SELECT 1 FROM cover_recipe_pictures WHERE picture = ?1)";

    /// Whether anything still names that file, so the facade knows when the
    /// file can go: a choice, or a row that took the chosen cover of a
    /// plugin's record as its own. A collection and its items show copies of
    /// what was chosen for others, and an item that was removed may come back
    /// with its own. What was blocked or saved is listed with the cover it had
    /// that day. What a cover made here is made of is there to edit it again.
    pub fn artwork_in_use(&self, path: &str) -> rusqlite::Result<bool> {
        self.db.query_row(Self::NAMES_IT, params![path], |r| r.get(0))
    }
}

/// A record that is folded into another, or split off it, keeps the cover
/// chosen for it; the one the other already had wins.
pub(crate) fn carry_album_artwork(db: &Connection, from: i64, to: i64) -> rusqlite::Result<usize> {
    db.execute(
        "INSERT OR IGNORE INTO album_artwork(album_id, path) SELECT ?2, path FROM album_artwork WHERE album_id = ?1",
        params![from, to],
    )
}

#[cfg(test)]
mod tests {
    use crate::store::fixtures;

    fn cover(lib: &crate::Library, id: i64) -> Option<String> {
        lib.albums(10, 0).unwrap().into_iter().find(|a| a.id == id).and_then(|a| a.artwork_path)
    }

    #[test]
    fn a_chosen_cover_is_shown_and_taking_it_away_brings_the_original_back() {
        let lib = fixtures::sample_library();
        let id = 1;
        lib.db.execute("UPDATE albums SET artwork_path = '/bayou.jpg' WHERE id = 1", []).unwrap();
        let original = cover(&lib, id);
        assert_eq!(original.as_deref(), Some("/bayou.jpg"));
        assert!(lib.set_album_artwork(id, Some("/chosen.png")).unwrap());
        assert_eq!(cover(&lib, id).as_deref(), Some("/chosen.png"));
        assert_eq!(lib.album(id).unwrap().unwrap().0.artwork_path.as_deref(), Some("/chosen.png"));
        assert!(!lib.set_album_artwork(id, Some("/chosen.png")).unwrap(), "the same choice changes nothing");
        assert!(lib.artwork_in_use("/chosen.png").unwrap());
        assert!(lib.set_album_artwork(id, None).unwrap());
        assert_eq!(cover(&lib, id), original);
        assert!(!lib.artwork_in_use("/chosen.png").unwrap());
    }

    #[test]
    fn a_file_a_row_took_as_its_own_is_still_in_use() {
        let lib = fixtures::sample_library();
        lib.db.execute("UPDATE albums SET artwork_path = '/album.png' WHERE id = 1", []).unwrap();
        lib.db.execute("UPDATE tracks SET release_artwork = '/track.png' WHERE id = (SELECT min(id) FROM tracks)", []).unwrap();
        assert!(lib.artwork_in_use("/album.png").unwrap() && lib.artwork_in_use("/track.png").unwrap());
        assert!(!lib.artwork_in_use("/other.png").unwrap());
    }

    #[test]
    fn a_cover_goes_with_its_record() {
        let lib = fixtures::sample_library();
        let id = 2;
        lib.set_album_artwork(id, Some("/chosen.png")).unwrap();
        lib.db.execute("DELETE FROM tracks WHERE album_id = ?1", [id]).unwrap();
        lib.db.execute("DELETE FROM albums WHERE id = ?1", [id]).unwrap();
        assert!(lib.album_artwork(id).unwrap().is_none());
    }

    #[test]
    fn a_record_folded_into_another_keeps_its_cover_unless_the_other_has_one() {
        let lib = fixtures::sample_library();
        lib.set_album_artwork(1, Some("/one.png")).unwrap();
        super::carry_album_artwork(&lib.db, 1, 2).unwrap();
        assert_eq!(lib.album_artwork(2).unwrap().as_deref(), Some("/one.png"));
        lib.set_album_artwork(3, Some("/three.png")).unwrap();
        super::carry_album_artwork(&lib.db, 1, 3).unwrap();
        assert_eq!(lib.album_artwork(3).unwrap().as_deref(), Some("/three.png"));
    }

    #[test]
    fn an_artist_picture_is_by_name_whatever_the_capitals() {
        let lib = fixtures::sample_library();
        assert!(lib.set_artist_artwork("Ólafur Arnalds", Some("/olafur.jpg")).unwrap());
        assert_eq!(lib.artist_pictures().unwrap().of("ÓLAFUR arnalds"), Some("/olafur.jpg"));
        assert_eq!(lib.artist_artwork("ólafur arnalds").unwrap().as_deref(), Some("/olafur.jpg"));
        assert!(lib.set_artist_artwork("ÓLAFUR ARNALDS", None).unwrap());
        assert!(lib.artist_pictures().unwrap().is_empty());
        assert!(lib.set_remote_artwork("plugin", "record-1", Some("/r.webp")).unwrap());
        assert_eq!(lib.remote_artworks().unwrap().get(&("plugin".into(), "record-1".into())).map(String::as_str), Some("/r.webp"));
    }

    #[test]
    fn cache_cleanup_keeps_artwork_chosen_for_source_records() {
        let lib = fixtures::sample_library();
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let chosen = root.join("chosen.webp");
        lib.set_remote_artwork("plugin", "record-1", chosen.to_str()).unwrap();
        lib.set_artist_artwork("Other", Some("other.webp")).unwrap();
        let protected = lib.protected_cache_artwork(root).unwrap();
        assert!(protected.contains(&root.join("chosen.webp")));
        assert!(!protected.contains(std::path::Path::new("other.webp")));
    }

    /// A collection of two items, with the covers it, one item and the other have.
    fn collection(lib: &crate::Library, own: &str, items: [&str; 2]) {
        lib.db.execute("INSERT INTO mixtapes(id, name, cover, created_at, updated_at) VALUES (1, 'Road trip', ?1, 1, 1)", [own]).unwrap();
        for (at, cover) in items.iter().enumerate() {
            lib.db.execute("INSERT INTO mixtape_items(mixtape_id, position, kind, origin, reference, title, cover, added_at)
                VALUES (1, ?1, 'album', 'server', ?1, 'Record', ?2, 1)", rusqlite::params![at as i64, cover]).unwrap();
        }
    }

    #[test]
    fn a_cover_chosen_for_a_record_and_a_collection_is_in_use_until_neither_names_it() {
        let lib = fixtures::sample_library();
        lib.set_album_artwork(1, Some("/chosen.png")).unwrap();
        collection(&lib, "/chosen.png", ["", ""]);
        lib.set_album_artwork(1, None).unwrap();
        assert!(lib.artwork_in_use("/chosen.png").unwrap(), "the collection shows it");
        lib.db.execute("UPDATE mixtapes SET cover = ''", []).unwrap();
        assert!(!lib.artwork_in_use("/chosen.png").unwrap());
    }

    #[test]
    fn a_cover_only_an_item_of_a_collection_holds_is_in_use() {
        let lib = fixtures::sample_library();
        collection(&lib, "", ["", "/of-item.png"]);
        assert!(lib.artwork_in_use("/of-item.png").unwrap());
        lib.db.execute("DELETE FROM mixtape_items", []).unwrap();
        assert!(!lib.artwork_in_use("/of-item.png").unwrap());
    }

    /// Each table by itself: the row is the only thing that names the file.
    #[track_caller]
    fn a_row_keeps_its_file(names_it: &str, forgets_it: &str) {
        let lib = fixtures::sample_library();
        let root = std::path::Path::new("/kept");
        assert!(!lib.artwork_in_use("/kept/one.png").unwrap());
        lib.db.execute_batch(names_it).unwrap();
        assert!(lib.artwork_in_use("/kept/one.png").unwrap());
        assert!(!lib.artwork_in_use("/kept/other.png").unwrap());
        assert_eq!(lib.protected_cache_artwork(root).unwrap(), [root.join("one.png")].into());
        lib.db.execute_batch(forgets_it).unwrap();
        assert!(!lib.artwork_in_use("/kept/one.png").unwrap());
    }

    #[test]
    fn the_cover_a_record_took_is_in_use() {
        a_row_keeps_its_file("UPDATE albums SET artwork_path = '/kept/one.png' WHERE id = 1", "UPDATE albums SET artwork_path = NULL");
    }

    #[test]
    fn the_cover_a_track_took_is_in_use() {
        a_row_keeps_its_file("UPDATE tracks SET release_artwork = '/kept/one.png' WHERE id = 1", "UPDATE tracks SET release_artwork = NULL");
    }

    #[test]
    fn the_cover_a_playlist_took_is_in_use() {
        a_row_keeps_its_file(
            "INSERT INTO playlists(source_id, name, created_at, updated_at, artwork_path) SELECT min(id), 'Mine', 1, 1, '/kept/one.png' FROM sources",
            "DELETE FROM playlists",
        );
    }

    #[test]
    fn the_cover_a_listen_took_is_in_use() {
        a_row_keeps_its_file(
            "INSERT INTO play_events(id, started_at, played_ms) VALUES (900, 1, 1);
             INSERT INTO play_context(event_id, artwork_path) VALUES (900, '/kept/one.png')",
            "DELETE FROM play_context",
        );
    }

    #[test]
    fn the_cover_a_blocked_record_took_is_in_use() {
        a_row_keeps_its_file(
            "INSERT INTO blacklist_albums(key, name, artwork, added_at) VALUES ('one', 'One', '/kept/one.png', 1)",
            "DELETE FROM blacklist_albums",
        );
    }

    #[test]
    fn the_cover_a_place_of_a_source_was_saved_with_is_in_use() {
        a_row_keeps_its_file(
            "INSERT INTO source_saved(source, external_id, title, image_url, kind, saved_at) VALUES ('shows', 'one', 'One', '/kept/one.png', 'folder', 1)",
            "DELETE FROM source_saved",
        );
    }

    #[test]
    fn a_picture_a_cover_was_made_of_is_in_use() {
        a_row_keeps_its_file("INSERT INTO cover_recipe_pictures(picture, path) VALUES ('/kept/one.png', '/made.jpg')", "DELETE FROM cover_recipe_pictures");
    }

    /// On a library nobody analyzed, on an analyzed one, and on one analyzed
    /// by a scan before the indexes were there.
    #[test]
    fn asking_whether_a_file_is_in_use_reads_no_large_table_whole() {
        let lib = fixtures::sample_library();
        lib.db.execute_batch("
            WITH RECURSIVE n(i) AS (SELECT 10 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
            INSERT INTO albums(id, title, album_artist, artwork_path) SELECT i, 'Record ' || i, 'Artist', '/kept/' || i || '.png' FROM n;
            INSERT INTO tracks(source_id, external_id, title, album_id, added_at, release_artwork)
                SELECT (SELECT min(id) FROM sources), '/m/' || id, 'Track', id, 1, artwork_path FROM albums WHERE id >= 10;
            INSERT INTO play_events(id, started_at, played_ms) SELECT id + 1000, 1, 1 FROM albums WHERE id >= 10;
            INSERT INTO play_context(event_id, artwork_path) SELECT id + 1000, artwork_path FROM albums WHERE id >= 10;
            INSERT INTO cover_recipe_pictures(picture, path) SELECT artwork_path, '/made/' || id FROM albums WHERE id >= 10;").unwrap();
        let upgraded = format!(
            "DROP INDEX tracks_release_artwork; DROP INDEX play_context_artwork; DROP INDEX albums_artwork_path; ANALYZE; {}",
            crate::schema::mixtapes::MIGRATION_V73);
        for (state, prepare) in [("no statistics", ""), ("analyzed", "ANALYZE"), ("analyzed, then upgraded", upgraded.as_str())] {
            lib.db.execute_batch(prepare).unwrap();
            let mut stmt = lib.db.prepare(&format!("EXPLAIN QUERY PLAN {}", crate::Library::NAMES_IT)).unwrap();
            let steps: Vec<String> = stmt.query_map(["/kept/none.png"], |row| row.get(3)).unwrap().map(Result::unwrap).collect();
            for table in ["tracks", "play_context", "albums", "cover_recipe_pictures"] {
                let step = steps.iter().find(|step| step.split(' ').nth(1) == Some(table));
                assert!(step.is_some_and(|step| step.starts_with("SEARCH ")), "{state}, {table}: {steps:?}");
            }
        }
    }

    #[test]
    fn the_cover_of_a_removed_item_is_in_use_and_cache_cleanup_keeps_it() {
        let lib = fixtures::sample_library();
        let root = std::path::Path::new("/cache/remote");
        lib.db.execute_batch("INSERT INTO mixtape_removed_covers(item_id, cover) VALUES (1, '/cache/remote/shared.webp'), (2, '/cache/remote/shared.webp')").unwrap();
        for item in [1, 2] {
            assert!(lib.artwork_in_use("/cache/remote/shared.webp").unwrap(), "until both are gone");
            assert_eq!(lib.protected_cache_artwork(root).unwrap(), [root.join("shared.webp")].into());
            lib.db.execute("DELETE FROM mixtape_removed_covers WHERE item_id = ?1", [item]).unwrap();
        }
        assert!(!lib.artwork_in_use("/cache/remote/shared.webp").unwrap());
        assert!(lib.protected_cache_artwork(root).unwrap().is_empty());
    }

    #[test]
    fn cache_cleanup_keeps_the_covers_of_a_collection_and_of_its_items() {
        let lib = fixtures::sample_library();
        let root = std::path::Path::new("/cache/remote");
        collection(&lib, "/cache/remote/own.webp", ["/cache/remote/of-item.webp", ""]);
        let protected = lib.protected_cache_artwork(root).unwrap();
        assert_eq!(protected, [root.join("own.webp"), root.join("of-item.webp")].into());
    }

    #[test]
    fn a_collection_without_covers_protects_nothing() {
        let lib = fixtures::sample_library();
        // A listen without a cover holds the empty path as well.
        lib.db.execute("DELETE FROM play_context", []).unwrap();
        collection(&lib, "", ["", ""]);
        assert!(!lib.artwork_in_use("").unwrap());
        assert!(lib.protected_cache_artwork(std::path::Path::new("/cache/remote")).unwrap().is_empty());
    }
}
