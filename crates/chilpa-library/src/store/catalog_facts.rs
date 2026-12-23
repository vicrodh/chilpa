//! What a list can be asked to show of each track that its row does not
//! carry: genre, label and year. Read only for a list that shows them.

use std::collections::HashMap;

use rusqlite::params_from_iter;

use crate::store::Library;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogFacts {
    /// Joined with commas; empty when it has none.
    pub genre: String,
    pub label: String,
    /// Its record's year, or its own when it is on no record.
    pub year: Option<i32>,
}

const FACTS: &str = "SELECT t.id,
        (SELECT group_concat(g.name, ', ') FROM track_genres tg JOIN genres g ON g.id = tg.genre_id WHERE tg.track_id = t.id),
        t.label, CASE WHEN t.album_id IS NULL THEN t.release_year ELSE a.year END
    FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
    WHERE t.external_id IN";

const BATCH: usize = 500;

impl Library {
    /// The facts of each of `paths` the library holds, by track.
    pub fn catalog_facts(&self, paths: &[String]) -> rusqlite::Result<HashMap<i64, CatalogFacts>> {
        let mut found = HashMap::with_capacity(paths.len());
        for chunk in paths.chunks(BATCH) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut stmt = self.db.prepare(&format!("{FACTS} ({marks})"))?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), |r| {
                Ok((r.get::<_, i64>(0)?, CatalogFacts {
                    genre: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    label: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    year: r.get(3)?,
                }))
            })?;
            for row in rows {
                let (id, facts) = row?;
                found.insert(id, facts);
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::CatalogFacts;
    use crate::store::fixtures::sample_library;

    #[test]
    fn a_track_says_its_genres_its_label_and_the_year_of_its_record() {
        let lib = sample_library();
        lib.set_track_genres(1, &["Jazz".into(), "Hard Bop".into()]).unwrap();
        lib.db.execute_batch(
            "UPDATE tracks SET label = 'Blue Note', release_year = 1999 WHERE id = 1;
             UPDATE albums SET year = 1959 WHERE id = (SELECT album_id FROM tracks WHERE id = 1);
             UPDATE tracks SET album_id = NULL, release_year = 1971 WHERE id = 3;",
        ).unwrap();
        let path = |id: i64| lib.db.query_row("SELECT external_id FROM tracks WHERE id = ?1", [id], |r| r.get::<_, String>(0)).unwrap();
        let mut paths: Vec<String> = (0..700).map(|n| format!("/nowhere/{n}.flac")).collect();
        paths.extend([path(1), path(3)]);
        let found = lib.catalog_facts(&paths).unwrap();
        assert_eq!(found.len(), 2, "what the library does not hold is left out");
        assert_eq!(found[&1].label, "Blue Note");
        assert_eq!(found[&1].year, Some(1959), "the record's year over the file's");
        let mut genres: Vec<_> = found[&1].genre.split(", ").collect();
        genres.sort_unstable();
        assert_eq!(genres, ["Hard Bop", "Jazz"]);
        assert_eq!(found[&3], CatalogFacts { year: Some(1971), ..Default::default() });
    }
}
