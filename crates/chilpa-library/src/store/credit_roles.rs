//! The roles an album's files credit (conductor, orchestra, ensemble, choir,
//! soloist), the composers its tracks name and the genres it is filed under,
//! read for its page without loading its tracks.
use super::Library;

impl Library {
    /// Every role the album's present tracks credit as `(role, name)`, in the
    /// order the tracks come and each person once per role.
    pub fn album_role_credits(&self, album: i64) -> rusqlite::Result<Vec<(String, String)>> {
        let mut statement = self.db.prepare_cached(
            "SELECT tc.role, tc.name
               FROM tracks t
               JOIN track_credits tc ON tc.track_id = t.id
              WHERE t.album_id = ?1 AND t.present = 1
                AND tc.role IN ('conductor', 'orchestra', 'ensemble', 'choir', 'soloist')
              ORDER BY coalesce(t.release_disc, t.disc_number), t.track_number, t.id, tc.ordering")?;
        let mut found: Vec<(String, String)> = Vec::new();
        for row in statement.query_map([album], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
            let (role, name) = row?;
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            if !found.iter().any(|(seen, other)| seen == &role && other.to_lowercase() == name.to_lowercase()) {
                found.push((role, name.to_string()));
            }
        }
        Ok(found)
    }

    /// The composers the album's present tracks name, each once, in track order.
    pub fn album_composers(&self, album: i64) -> rusqlite::Result<Vec<String>> {
        let mut statement = self.db.prepare_cached(
            "SELECT c.name FROM tracks t JOIN track_composers tc ON tc.track_id = t.id JOIN composers c ON c.id = tc.composer_id
             WHERE t.album_id = ?1 AND t.present = 1
             ORDER BY coalesce(t.release_disc, t.disc_number), t.track_number, t.id, c.id")?;
        let mut found: Vec<String> = Vec::new();
        for name in statement.query_map([album], |row| row.get::<_, String>(0))? {
            let name = name?;
            if !found.contains(&name) { found.push(name); }
        }
        Ok(found)
    }

    /// The genre tags the album's present tracks carry, each once.
    pub fn album_genre_names(&self, album: i64) -> rusqlite::Result<Vec<String>> {
        let mut found: Vec<String> = Vec::new();
        self.visit_album_genres(album, |tag, _| {
            if !tag.is_empty() && !found.iter().any(|seen| seen == tag) { found.push(tag.to_string()); }
            Ok(())
        })?;
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_album_lists_each_credited_role_once_in_track_order() {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        let album = lib.source_edition(source, "record", "Record", "Band", Some(2001)).unwrap();
        for (id, number, roles) in [
            (2, 2, vec![("conductor", "Solti"), ("orchestra", "Wiener Philharmoniker")]),
            (1, 1, vec![("orchestra", "wiener philharmoniker"), ("choir", "Chor")]),
            (3, 3, vec![]),
        ] {
            lib.connection().execute(
                "INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,track_number,added_at) VALUES (?1,?2,?3,'T','A',?4,?5,0)",
                rusqlite::params![id, source, format!("{id}.flac"), album, number]).unwrap();
            for (ordering, (role, name)) in roles.into_iter().enumerate() {
                lib.connection().execute(
                    "INSERT INTO track_credits(track_id,entity_key,name,role,ordering,source) VALUES (?1,?2,?3,?4,?5,'tag')",
                    rusqlite::params![id, name.to_lowercase(), name, role, ordering as i64]).unwrap();
            }
        }
        let roles = lib.album_role_credits(album).unwrap();
        let roles: Vec<(&str, &str)> = roles.iter().map(|(role, name)| (role.as_str(), name.as_str())).collect();
        assert_eq!(roles, [("orchestra", "wiener philharmoniker"), ("choir", "Chor"), ("conductor", "Solti")]);
        assert!(lib.album_composers(album).unwrap().is_empty());
    }
}
