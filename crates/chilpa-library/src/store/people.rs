//! Everybody the library credits, for whoever looks for their pictures.
use super::{artists::is_various, Library};

impl Library {
    /// The names of the album artists, then of artists, composers,
    /// conductors, groups and soloists, then of other players: each once,
    /// those with most tracks first, and none the blacklist hides nor one
    /// whose picture was chosen. With `folder`, only those heard under it.
    pub fn people_without_picture(&self, folder: Option<&str>) -> rusqlite::Result<Vec<String>> {
        let shown = self.blacklist_shown()?;
        let (tracks, names) = (shown.track("t"), shown.name("people.name"));
        let mut statement = self.db.prepare(&format!(
            "WITH heard AS (
                 SELECT t.id, trim(t.artist) AS artist, trim(a.album_artist) AS album_artist
                   FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                   LEFT JOIN albums a ON a.id = t.album_id
                  WHERE t.present = 1{tracks} AND (?1 IS NULL OR substr(t.external_id, 1, length(?1)) = ?1)),
             people(name, rank, track) AS (
                 SELECT coalesce(p.name, h.album_artist), 0, h.id FROM heard h LEFT JOIN credit_parts p ON p.credit = h.album_artist
                 UNION ALL SELECT coalesce(p.name, h.artist), 1, h.id FROM heard h LEFT JOIN credit_parts p ON p.credit = h.artist
                 UNION ALL SELECT c.name, 1, h.id FROM heard h JOIN track_composers tc ON tc.track_id = h.id JOIN composers c ON c.id = tc.composer_id
                 UNION ALL SELECT tc.name, CASE tc.role WHEN 'performer' THEN 2 ELSE 1 END, h.id FROM heard h JOIN track_credits tc ON tc.track_id = h.id
                  WHERE tc.role IN ('conductor', 'orchestra', 'ensemble', 'choir', 'soloist', 'performer'))
             SELECT min(people.name) FROM people WHERE people.name <> ''{names}
              GROUP BY people.name COLLATE NOCASE
              ORDER BY min(people.rank), count(DISTINCT people.track) DESC, 1"))?;
        let under = folder.map(super::browse::folder_prefix);
        let found = statement.query_map([under], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        let chosen = self.artist_pictures()?;
        Ok(found.into_iter().filter(|name| !is_various(name) && chosen.of(name).is_none()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_named_once_in_order_and_only_those_that_lack_a_picture() {
        let library = Library::in_memory().unwrap();
        library.connection().execute_batch(
            "INSERT INTO sources(id, kind, provider, instance, enabled) VALUES (1, 'local', 'local', 'x', 1), (2, 'server', 'x', 'off', 0);
             INSERT INTO albums(id, title, album_artist) VALUES (1, 'One', 'Quartet'), (2, 'Two', 'Various Artists'), (3, 'Far', 'Elsewhere');
             INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, added_at) VALUES
                (1, 1, '/a/1.flac', 'x', 'quartet', 1, 1), (2, 1, '/a/2.flac', 'y', 'Singer', 2, 1),
                (3, 1, '/b/3.flac', 'z', 'Chosen', 1, 1), (4, 2, 'far', 'w', 'Elsewhere', 3, 1);
             INSERT INTO track_credits(track_id, entity_key, name, role) VALUES (1, 'c', 'Conductor', 'conductor'), (1, 'd', 'Drummer', 'performer');").unwrap();
        library.set_artist_artwork("Chosen", Some("/x.jpg")).unwrap();
        assert_eq!(library.people_without_picture(None).unwrap(), ["Quartet", "Conductor", "Singer", "Drummer"]);
        assert_eq!(library.people_without_picture(Some("/b")).unwrap(), ["Quartet"]);
    }
}
