//! What the library shows without a picture: composers, labels and records.
use crate::Library;

/// A record nobody gave a cover, as much as says which one it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordToCover { pub id: i64, pub title: String, pub artist: String, pub mbid: String, pub year: i64 }

impl Library {
    /// The composers of the tracks shown, those with most first, without the
    /// ones whose picture was chosen.
    pub fn composers_without_picture(&self) -> rusqlite::Result<Vec<String>> {
        let shown = self.blacklist_shown()?;
        let found = self.names(&format!("SELECT min(c.name) FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                JOIN track_composers tc ON tc.track_id = t.id JOIN composers c ON c.id = tc.composer_id
              WHERE t.present = 1 AND c.name <> ''{}{} GROUP BY c.name COLLATE NOCASE ORDER BY count(*) DESC, 1", shown.track("t"), shown.name("c.name")))?;
        let chosen = self.artist_pictures()?;
        Ok(found.into_iter().filter(|name| chosen.of(name).is_none()).collect())
    }

    /// The labels of the tracks shown, those with most first.
    pub fn labels_shown(&self) -> rusqlite::Result<Vec<String>> {
        self.names(&format!("SELECT min(trim(t.label)) FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1
              WHERE t.present = 1 AND trim(coalesce(t.label, '')) <> ''{} GROUP BY trim(t.label) COLLATE NOCASE ORDER BY count(*) DESC, 1", self.blacklist_shown()?.track("t")))
    }

    fn names(&self, query: &str) -> rusqlite::Result<Vec<String>> { self.db.prepare(query)?.query_map([], |row| row.get(0))?.collect() }

    /// The records shown that have no cover, found or chosen.
    pub fn records_to_cover(&self) -> rusqlite::Result<Vec<RecordToCover>> {
        let query = format!(concat!("SELECT a.id, a.title, a.album_artist, coalesce(a.mbid, ''), coalesce(a.year, 0) FROM albums a
              WHERE a.title <> '' AND coalesce(", album_art!("a"), ", '') = ''
                AND EXISTS (SELECT 1 FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1 WHERE t.album_id = a.id AND t.present = 1{})
              ORDER BY a.id"), self.blacklist_shown()?.track("t"));
        self.db.prepare(&query)?.query_map([], |row| Ok(RecordToCover { id: row.get(0)?, title: row.get(1)?, artist: row.get(2)?, mbid: row.get(3)?, year: row.get(4)? }))?.collect()
    }

    /// Whether that record has no cover, found or chosen.
    pub fn lacks_cover(&self, id: i64) -> rusqlite::Result<bool> {
        self.db.query_row(concat!("SELECT EXISTS(SELECT 1 FROM albums a WHERE a.id = ?1 AND coalesce(", album_art!("a"), ", '') = '')"), [id], |row| row.get(0))
    }

    /// Tracks of that composer, as (title, artist), of as many artists as
    /// there are.
    pub fn tracks_written_by(&self, name: &str, limit: usize) -> rusqlite::Result<Vec<(String, String)>> {
        self.db.prepare("SELECT min(t.title), t.artist FROM composers c JOIN track_composers tc ON tc.composer_id = c.id
                JOIN tracks t ON t.id = tc.track_id JOIN sources s ON s.id = t.source_id AND s.enabled = 1
              WHERE c.name = ?1 COLLATE NOCASE AND t.present = 1 AND t.title <> '' AND coalesce(t.artist, '') <> ''
              GROUP BY t.artist ORDER BY count(*) DESC, 2 LIMIT ?2")?
            .query_map(rusqlite::params![name.trim(), limit as i64], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    /// Titles of the records of that album artist, one of each.
    pub fn titles_of_artist(&self, name: &str, limit: usize) -> rusqlite::Result<Vec<String>> {
        self.db.prepare("SELECT min(title) FROM albums WHERE album_artist = ?1 COLLATE NOCASE AND trim(coalesce(title, '')) <> ''
              GROUP BY lower(title) ORDER BY min(id) LIMIT ?2")?
            .query_map(rusqlite::params![name.trim(), limit as i64], |row| row.get(0))?.collect()
    }

    pub fn is_composer(&self, name: &str) -> rusqlite::Result<bool> {
        self.db.query_row("SELECT EXISTS(SELECT 1 FROM composers WHERE name = ?1 COLLATE NOCASE)", [name.trim()], |row| row.get(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_shown_and_has_no_picture_is_looked_for() {
        let library = Library::in_memory().unwrap();
        library.connection().execute_batch(
            "INSERT INTO sources(id, kind, provider, instance, enabled) VALUES (1, 'local', 'local', 'x', 1), (2, 'server', 'x', 'off', 0);
             INSERT INTO albums(id, title, album_artist, mbid, year, artwork_path) VALUES (1, 'Bare', 'A', 'id', 1990, NULL), (2, 'Covered', 'A', NULL, NULL, '/c.jpg'), (3, 'Chosen', 'A', NULL, NULL, NULL), (4, 'Off', 'A', NULL, NULL, NULL);
             INSERT INTO tracks(id, source_id, external_id, title, album_id, label, added_at) VALUES
                (1, 1, '/1', 'x', 1, 'ECM', 1), (2, 1, '/2', 'x', 2, ' ecm ', 1), (3, 1, '/3', 'x', 3, 'Verve', 1), (4, 2, '4', 'x', 4, 'Hidden', 1);
             INSERT INTO composers(id, name) VALUES (1, 'Bach'), (2, 'Pictured'), (3, 'Far');
             INSERT INTO track_composers(track_id, composer_id) VALUES (1, 1), (2, 1), (3, 2), (4, 3);").unwrap();
        library.set_artist_artwork("Pictured", Some("/x.jpg")).unwrap();
        library.set_album_artwork(3, Some("/y.jpg")).unwrap();
        assert_eq!(library.composers_without_picture().unwrap(), ["Bach"]);
        assert_eq!(library.titles_of_artist(" a ", 2).unwrap(), ["Bare", "Covered"]);
        assert!(library.titles_of_artist("B", 2).unwrap().is_empty());
        assert_eq!(library.labels_shown().unwrap().iter().map(|label| label.to_lowercase()).collect::<Vec<_>>(), ["ecm", "verve"]);
        assert_eq!(library.records_to_cover().unwrap(), [RecordToCover { id: 1, title: "Bare".into(), artist: "A".into(), mbid: "id".into(), year: 1990 }]);
        library.connection().execute_batch("UPDATE tracks SET artist = 'Gould', title = 'Aria' WHERE id = 1; UPDATE tracks SET artist = 'Hahn', title = 'Chaconne' WHERE id = 2; UPDATE tracks SET artist = 'Off' WHERE id = 4;").unwrap();
        assert_eq!(library.tracks_written_by("bach", 2).unwrap(), [("Aria".to_string(), "Gould".to_string()), ("Chaconne".into(), "Hahn".into())]);
        assert!(library.tracks_written_by("Far", 2).unwrap().is_empty(), "nothing of a server that is off");
        assert!(library.is_composer(" bach ").unwrap() && !library.is_composer("Nobody").unwrap());
    }
}
