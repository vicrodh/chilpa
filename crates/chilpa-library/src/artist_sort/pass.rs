//! The sort tags of the files a library read before it kept them, read in
//! the background, a round at a time.
//!
//! `artist_sort_pending` lists the tracks still to read and is the pass's
//! progress: a round that is cut off leaves its tracks there, and the next
//! scan goes on from them. Each file is opened for its tags alone
//! (`chilpa_tags::tags_only`: no audio properties, no pictures), and only
//! the two sort columns are written; a scan that reads a file whole takes
//! its track off the list.

use crate::Library;
use rusqlite::params;
use std::path::Path;

/// How many files a round opens before it writes what they said.
pub const SORT_TAG_ROUND: usize = 200;

/// Two names as `NOCASE` matches them.
fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

impl Library {
    /// How many tracks still wait for their sort tags.
    pub fn sort_tags_pending(&self) -> rusqlite::Result<usize> {
        self.db.prepare_cached("SELECT count(*) FROM artist_sort_pending")?.query_row([], |r| r.get::<_, i64>(0)).map(|n| n as usize)
    }

    /// Reads the sort tags of up to `limit` waiting tracks and writes them,
    /// then works out again the keys of the artists they name. A file's tag
    /// is taken only while the file names the artist the library keeps for
    /// the track: when a sidecar or an edit renamed it, the tag belongs to
    /// the old name. A file that cannot be read leaves the list all the
    /// same; it is read whole the next time it changes. Returns how many
    /// still wait.
    pub fn read_pending_sort_tags(&self, limit: usize) -> rusqlite::Result<usize> {
        let waiting: Vec<(i64, Option<String>, String, String)> = self
            .db
            .prepare_cached(
                "SELECT p.track_id, CASE WHEN t.id IS NOT NULL THEN f.path END, coalesce(t.artist, ''), coalesce(t.album_credit, '')
                 FROM artist_sort_pending p
                 LEFT JOIN tracks t ON t.id = p.track_id
                 LEFT JOIN scanned_files f ON f.track_id = p.track_id
                 ORDER BY p.track_id LIMIT ?1",
            )?
            .query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        // The files are opened outside the write lock: a slow disk does not
        // hold up the window's own writes. A track that is gone, or whose
        // file is no longer listed, has nothing to read and leaves the list.
        let read: Vec<(i64, Option<(String, String)>)> = waiting
            .into_iter()
            .map(|(id, path, artist, credit)| {
                let tags = path.and_then(|path| chilpa_tags::tags_only(Path::new(&path)).ok());
                let sorts = tags.map(|tags| {
                    let artist_sort = tags.artist_sort.clone().filter(|_| same(&tags.artist_line(), &artist)).unwrap_or_default();
                    let album_sort = tags
                        .album_artist_sort
                        .clone()
                        .filter(|_| tags.album_artist.as_deref().is_some_and(|named| same(named, &credit)))
                        .unwrap_or_default();
                    (artist_sort.trim().to_string(), album_sort.trim().to_string())
                });
                (id, sorts)
            })
            .collect();
        let tx = self.own_transaction()?;
        for (id, sorts) in &read {
            if let Some((artist_sort, album_sort)) = sorts {
                let changed = tx
                    .prepare_cached("UPDATE tracks SET artist_sort = ?2, album_artist_sort = ?3 WHERE id = ?1 AND (artist_sort <> ?2 OR album_artist_sort <> ?3)")?
                    .execute(params![id, artist_sort, album_sort])?;
                if changed > 0 {
                    tx.prepare_cached(
                        "INSERT INTO artist_sort_stale(name)
                         SELECT trim(artist) FROM tracks WHERE id = ?1 UNION ALL SELECT trim(album_credit) FROM tracks WHERE id = ?1",
                    )?
                    .execute([id])?;
                }
            }
            tx.prepare_cached("DELETE FROM artist_sort_pending WHERE track_id = ?1")?.execute([id])?;
        }
        tx.finish()?;
        self.sort_tags_pending()
    }
}
