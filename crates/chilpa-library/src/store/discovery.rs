//! Streaming, read-only associations for derived genre navigation.
use super::Library;
use rusqlite::OptionalExtension;

// Stale statistics must not turn an unassigned genre into a full track scan.
const GENRE_NAMES: &str = "SELECT g.name FROM genres g WHERE EXISTS (
    SELECT 1 FROM track_genres tg INDEXED BY track_genres_genre JOIN tracks t ON t.id=tg.track_id
    JOIN sources s ON s.id=t.source_id
    WHERE tg.genre_id=g.id AND t.present=1 AND s.enabled=1 /* scope */)
    ORDER BY g.name COLLATE NATURAL_ORDER";

const GENRE_RELEASES: &str = "SELECT DISTINCT t.album_id IS NULL, coalesce(t.album_id,t.id),
    g.name, coalesce(a.album_artist,t.artist)
    FROM tracks t JOIN sources s ON s.id=t.source_id AND s.enabled=1
    LEFT JOIN albums a ON a.id=t.album_id
    JOIN track_genres tg ON tg.track_id=t.id JOIN genres g ON g.id=tg.genre_id
    WHERE t.present=1 /* scope */ ORDER BY 1,2,3";

fn scoped(sql: &str, excluded: &[String], shown: super::blacklist::Shown) -> String {
    let mut clause = shown.track("t");
    if !excluded.is_empty() {
        clause.push_str(&format!(" AND (s.provider || ':' || s.instance) NOT IN ({})", vec!["?"; excluded.len()].join(",")));
    }
    sql.replace("/* scope */", &clause)
}

impl Library {
    /// Each label with each record one of its present tracks is on, a pair
    /// once per spelling. A track without a record is on none.
    pub fn visit_label_albums_excluding(&self, excluded: &[String], mut visit: impl FnMut(&str, i64)) -> rusqlite::Result<()> {
        let (clause, args) = self.browse_clause(&super::Filter { excluded_sources: excluded.to_vec(), ..Default::default() })?;
        let mut statement = self.db.prepare(&format!("SELECT DISTINCT t.label, t.album_id {} {clause}
            AND t.album_id IS NOT NULL AND t.label IS NOT NULL AND t.label <> ''", super::browse::FACET_FROM))?;
        let mut rows = statement.query(rusqlite::params_from_iter(args.iter()))?;
        while let Some(row) = rows.next()? {
            visit(&row.get::<_, String>(0)?, row.get(1)?);
        }
        Ok(())
    }

    /// Every spelling of a label the tracks carry, from its index.
    pub fn label_spellings(&self) -> rusqlite::Result<Vec<String>> {
        self.db.prepare("SELECT DISTINCT label FROM tracks WHERE label IS NOT NULL AND label <> ''")?
            .query_map([], |row| row.get(0))?.collect()
    }

    /// Up to `limit` albums of the sources that are on, released on `label`,
    /// as (title, album artist).
    pub fn records_of_label(&self, label: &str, limit: usize) -> rusqlite::Result<Vec<(String, String)>> {
        self.db.prepare("SELECT DISTINCT a.title, a.album_artist FROM tracks t JOIN albums a ON a.id = t.album_id
              JOIN sources s ON s.id = t.source_id AND s.enabled = 1
              WHERE trim(t.label) = ?1 COLLATE NOCASE AND t.present = 1 AND a.title <> '' AND a.album_artist <> ''
              ORDER BY a.id LIMIT ?2")?
            .query_map(rusqlite::params![label.trim(), limit as i64], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    /// Compact navigation anchors reuse the existing genre primary key.
    pub fn genre_id_for_name(&self, name: &str) -> rusqlite::Result<Option<i64>> {
        self.db.query_row("SELECT id FROM genres WHERE name=?1", [name], |row| row.get(0)).optional()
    }

    /// The caller validates the strong identity before using a stored route.
    pub fn genre_name_by_id(&self, id: i64) -> rusqlite::Result<Option<String>> {
        self.db.query_row("SELECT name FROM genres WHERE id=?1", [id], |row| {
            let name = row.get_ref(0)?.as_str().map_err(|error|
                rusqlite::Error::FromSqlConversionFailure(0,rusqlite::types::Type::Text,Box::new(error)))?;
            crate::genre_index::validate_tag(name)?;
            Ok(name.to_string())
        }).optional()
    }

    /// Stream exact-album associations into a bounded query-owned index.
    /// Duplicates are handled by the consumer without a library-wide sort.
    pub fn visit_album_genres(&self, album: i64, mut visit: impl FnMut(&str, &str) -> rusqlite::Result<()>) -> rusqlite::Result<()> {
        let mut statement = self.db.prepare("SELECT g.name,s.provider || ':' || s.instance FROM tracks t
            JOIN sources s ON s.id=t.source_id LEFT JOIN track_genres tg ON tg.track_id=t.id
            LEFT JOIN genres g ON g.id=tg.genre_id
            WHERE t.album_id=?1 AND t.present=1 AND s.enabled=1")?;
        let mut rows = statement.query([album])?;
        while let Some(row) = rows.next()? {
            let tag = row.get_ref(0)?;
            let name = match tag {
                rusqlite::types::ValueRef::Null => "",
                rusqlite::types::ValueRef::Text(bytes) if bytes.len() <= crate::genre_index::MAX_TAG_BYTES => std::str::from_utf8(bytes)
                    .map_err(|error|rusqlite::Error::FromSqlConversionFailure(0,rusqlite::types::Type::Text,Box::new(error)))?,
                _ => return Err(rusqlite::Error::InvalidParameterName("Genre text exceeds the 1 MiB query limit.".into())),
            };
            visit(name,&row.get::<_,String>(1)?)?;
        }
        Ok(())
    }

    /// Original spellings attached to present tracks in enabled sources.
    /// Discovery needs names, not the per-release counts of the facet query.
    /// Each genre's indexed existence lookup stops at its first eligible track.
    pub fn genre_names(&self) -> rusqlite::Result<Vec<String>> {
        self.genre_names_excluding(&[])
    }

    /// Apply the same source keys as browsing, before recognizing any tag.
    pub fn genre_names_excluding(&self, excluded: &[String]) -> rusqlite::Result<Vec<String>> {
        self.db.prepare(&scoped(GENRE_NAMES, excluded, self.blacklist_shown()?))?.query_map(rusqlite::params_from_iter(excluded), |row| row.get(0))?.collect()
    }

    /// Stream populated album tags for navigation eligibility. The existence
    /// lookup stops at one album-bearing track and retains no second tag list.
    pub fn visit_album_genre_names_excluding(&self, excluded: &[String], mut visit: impl FnMut(&str)) -> rusqlite::Result<()> {
        let sql = GENRE_NAMES.replace("/* scope */", "AND t.album_id IS NOT NULL /* scope */");
        let mut statement = self.db.prepare(&scoped(&sql, excluded, self.blacklist_shown()?))?;
        let mut rows = statement.query(rusqlite::params_from_iter(excluded))?;
        while let Some(row) = rows.next()? {
            let name = row.get_ref(0)?.as_str().map_err(|error|
                rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error)))?;
            visit(name);
        }
        Ok(())
    }

    /// Original tags and contributing sources of this exact visible edition.
    /// Other editions and disabled or absent tracks do not contribute links.
    pub fn album_genre_sources(&self, album: i64) -> rusqlite::Result<(Vec<String>, Vec<String>)> {
        let sources = self.db.prepare("SELECT DISTINCT s.provider || ':' || s.instance FROM tracks t
            JOIN sources s ON s.id=t.source_id WHERE t.album_id=?1 AND t.present=1 AND s.enabled=1 ORDER BY 1")?
            .query_map([album], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        let tags = self.db.prepare("SELECT DISTINCT g.name FROM tracks t JOIN sources s ON s.id=t.source_id
            JOIN track_genres tg ON tg.track_id=t.id JOIN genres g ON g.id=tg.genre_id
            WHERE t.album_id=?1 AND t.present=1 AND s.enabled=1 ORDER BY g.name COLLATE NATURAL_ORDER, g.name")?
            .query_map([album], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok((tags, sources))
    }

    /// Visit distinct original tag/release pairs in release order. Albumless
    /// tracks keep their own identity; no full track inventory is materialized.
    /// Only the credited artist crosses this boundary, never album artwork.
    pub fn visit_genre_releases(&self, visit: impl FnMut(bool, i64, &str, &str)) -> rusqlite::Result<()> {
        self.visit_genre_releases_excluding(&[], visit)
    }

    /// Restrict tracks before release deduplication, including shared albums.
    pub fn visit_genre_releases_excluding(&self, excluded: &[String], mut visit: impl FnMut(bool, i64, &str, &str)) -> rusqlite::Result<()> {
        let mut statement = self.db.prepare(&scoped(GENRE_RELEASES, excluded, self.blacklist_shown()?))?;
        let mut rows = statement.query(rusqlite::params_from_iter(excluded))?;
        while let Some(row) = rows.next()? {
            let tag: String = row.get(2)?;
            let artist: String = row.get(3)?;
            visit(row.get(0)?, row.get(1)?, &tag, &artist);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
