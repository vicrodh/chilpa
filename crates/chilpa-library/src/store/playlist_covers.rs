//! The covers a playlist's mosaic is made of, and the records that still lack
//! one: a playlist keeps its sources' tracks as copies that came without it.

use crate::store::Library;
use rusqlite::params;
use std::collections::HashSet;

/// A record a playlist holds through a source, with no cover here.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RecordWithoutCover {
    pub album_id: i64,
    /// One of its tracks, as its source names it.
    pub entry: String,
}

/// What two rows of one record share: a local copy and a source's have a row each.
type Record = (String, String);

struct Held {
    album_id: i64,
    record: Record,
    art: String,
    /// The first track a source has of it, empty when it is not only a source's.
    entry: String,
}

fn folded(key: &str) -> String { key.split('\u{1}').next().unwrap_or(key).to_lowercase() }

impl Library {
    /// The covers of the first records a playlist holds, up to `n`: what its
    /// mosaic shows. A record counts once, and so does a picture.
    pub fn playlist_covers(&self, playlist_id: i64, n: usize) -> rusqlite::Result<Vec<String>> {
        let (mut records, mut covers) = (HashSet::new(), Vec::new());
        for held in self.held_records(playlist_id, "")? {
            if covers.len() == n { break; }
            if held.art.is_empty() || covers.contains(&held.art) || !records.insert(held.record) { continue; }
            covers.push(held.art);
        }
        Ok(covers)
    }

    /// The records of a playlist only `provider` has, in its order, that have
    /// no cover and are not in it with one under another row.
    pub fn playlist_records_without_cover(&self, playlist_id: i64, provider: &str) -> rusqlite::Result<Vec<RecordWithoutCover>> {
        let held = self.held_records(playlist_id, provider)?;
        let mut seen: HashSet<Record> = held.iter().filter(|held| !held.art.is_empty()).map(|held| held.record.clone()).collect();
        Ok(held.into_iter().filter(|held| held.art.is_empty() && !held.entry.is_empty() && seen.insert(held.record.clone()))
            .map(|held| RecordWithoutCover { album_id: held.album_id, entry: held.entry }).collect())
    }

    /// Keeps the cover a source gave for records that have none.
    pub fn keep_source_covers(&self, covers: &[(i64, String)]) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        for (album_id, path) in covers {
            tx.execute("UPDATE albums SET artwork_path = ?2 WHERE id = ?1 AND ifnull(artwork_path, '') = ''", params![album_id, path])?;
        }
        tx.finish()
    }

    fn held_records(&self, playlist_id: i64, provider: &str) -> rusqlite::Result<Vec<Held>> {
        let mut stmt = self.db.prepare(concat!(
            "SELECT a.id, ifnull(nullif(a.artist_key, ''), a.album_artist), ifnull(nullif(a.title_key, ''), a.title),
                    ifnull(", album_art!("a"), ", ''),
                    CASE WHEN ?2 <> '' AND NOT EXISTS (SELECT 1 FROM tracks o WHERE o.album_id = a.id AND o.present <> 2)
                         THEN ifnull((SELECT st.external_id FROM playlist_tracks sp
                                        JOIN tracks st ON st.id = sp.track_id
                                        JOIN sources s ON s.id = st.source_id AND s.provider = ?2 AND s.enabled = 1
                                       WHERE sp.playlist_id = ?1 AND st.album_id = a.id ORDER BY sp.position LIMIT 1), '')
                         ELSE '' END
               FROM (SELECT t.album_id AS album, min(pt.position) AS place FROM playlist_tracks pt
                       JOIN tracks t ON t.id = pt.track_id
                      WHERE pt.playlist_id = ?1 GROUP BY t.album_id) first
               JOIN albums a ON a.id = first.album
              ORDER BY first.place"))?;
        let rows = stmt.query_map(params![playlist_id, provider], |r| Ok(Held {
            album_id: r.get(0)?,
            record: (folded(&r.get::<_, String>(1)?), folded(&r.get::<_, String>(2)?)),
            art: r.get(3)?,
            entry: r.get(4)?,
        }))?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{Library, PlaylistEntry};

    /// One playlist of (record, artist, source, cover), a track each.
    fn playlist(rows: &[(&str, &str, i64, &str)]) -> (Library, i64) {
        let lib = Library::in_memory().unwrap();
        lib.connection().execute_batch("INSERT INTO sources(id, provider, instance) VALUES (7, 'local', 'x'), (8, 'plugin', 'fixture');").unwrap();
        let mut entries = Vec::new();
        for (at, (title, artist, source, cover)) in rows.iter().enumerate() {
            let id = at as i64 + 1;
            // A folder each: the same record can be here twice.
            lib.connection().execute("INSERT INTO albums(id, title, album_artist, artwork_path, folder) VALUES (?1, ?2, ?3, nullif(?4, ''), ?5)",
                rusqlite::params![id, title, artist, cover, format!("/{id}")]).unwrap();
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, duration_ms, present, added_at) VALUES (?1, ?2, ?3, 'Song', ?4, ?1, 1000, ?5, 1)",
                rusqlite::params![id, source, format!("entry-{id}"), artist, if *source == 8 { 2 } else { 1 }]).unwrap();
            entries.push(PlaylistEntry { track_id: Some(id), source_id: Some(*source), external_id: format!("entry-{id}") });
        }
        let list = lib.create_playlist(7, "Mixed", "").unwrap();
        lib.set_playlist_entries(list, &entries).unwrap();
        (lib, list)
    }

    #[test]
    fn a_mosaic_repeats_neither_a_record_nor_a_picture() {
        let (lib, list) = playlist(&[("One", "Band", 7, "/1.jpg"), ("one", "band", 8, "/1-remote.jpg"), ("Two", "Band", 7, "/1.jpg"),
            ("Three", "Band", 7, "/3.jpg"), ("One", "Another", 7, "/4.jpg"), ("Five", "Band", 7, "/5.jpg"), ("Six", "Band", 7, "/6.jpg")]);
        assert_eq!(lib.playlist_covers(list, 4).unwrap(), ["/1.jpg", "/3.jpg", "/4.jpg", "/5.jpg"]);
    }

    #[test]
    fn a_source_record_without_a_cover_is_named_until_one_is_kept() {
        let (lib, list) = playlist(&[("One", "Band", 8, ""), ("Two", "Band", 7, ""), ("Three", "Band", 7, "/3.jpg"), ("Three", "Band", 8, ""), ("One", "Band", 8, "")]);
        let missing = lib.playlist_records_without_cover(list, "plugin").unwrap();
        assert_eq!(missing.iter().map(|record| (record.album_id, record.entry.as_str())).collect::<Vec<_>>(), [(1, "entry-1")],
            "not a local record, nor one that is here with its cover, nor one twice");
        lib.keep_source_covers(&[(1, "/kept.jpg".into()), (3, "/other.jpg".into())]).unwrap();
        assert!(lib.playlist_records_without_cover(list, "plugin").unwrap().is_empty());
        assert_eq!(lib.playlist_covers(list, 4).unwrap(), ["/kept.jpg", "/3.jpg"], "a cover that was here stays");
    }
}
