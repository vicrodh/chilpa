//! From 75 to 76: the bitrate of what is compressed with loss, in kbps.
//!
//! It is the file's average as its tags' reader or its server states it. A
//! lossless track has none: its size says nothing of how it sounds.
//!
//! Only the lossy tracks already here are read again: a file by the next
//! scan (`release_evidence_read`), a server's by the next sync
//! (`loudness_read`).
pub(super) const MIGRATION_V76: &str = r#"
ALTER TABLE tracks ADD COLUMN bitrate_kbps INTEGER;
UPDATE tracks SET release_evidence_read = 0
 WHERE bit_depth IS NULL AND source_id IN (SELECT id FROM sources WHERE provider = 'local')
   AND (lower(external_id) LIKE '%.mp3' OR lower(external_id) LIKE '%.m4a' OR lower(external_id) LIKE '%.mp4'
     OR lower(external_id) LIKE '%.aac' OR lower(external_id) LIKE '%.ogg' OR lower(external_id) LIKE '%.oga'
     OR lower(external_id) LIKE '%.opus');
UPDATE tracks SET loudness_read = 0
 WHERE lower(coalesce(codec, '')) IN ('mp3', 'aac', 'm4a', 'mp4', 'ogg', 'oga', 'vorbis', 'opus')
   AND source_id NOT IN (SELECT id FROM sources WHERE provider = 'local');
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{apply_pragmas, migrate, stop_at, Step, STEPS};
    use rusqlite::Connection;

    #[test]
    fn only_the_lossy_tracks_are_read_again() {
        let db = Connection::open_in_memory().unwrap();
        apply_pragmas(&db).unwrap();
        let before = STEPS.iter().position(|step| matches!(step, Step::Sql(sql) if *sql == MIGRATION_V76)).unwrap();
        stop_at(&db, before);
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (50, 'local', 'files'), (51, 'subsonic', 'server');
             INSERT INTO tracks(id, source_id, external_id, title, codec, bit_depth, release_evidence_read, loudness_read, added_at) VALUES
               (1, 50, '/m/a.MP3', 'a', NULL, NULL, 1, 0, 1), (2, 50, '/m/b.flac', 'b', NULL, 16, 1, 0, 1),
               (3, 50, '/m/c.m4a', 'c', NULL, 16, 1, 0, 1), (4, 51, 'four', 'd', 'mp3', NULL, 0, 1, 1), (5, 51, 'five', 'e', 'flac', 16, 0, 1, 1);",
        ).unwrap();
        migrate(&db).unwrap();
        let read: Vec<(i64, i64)> = db.prepare("SELECT release_evidence_read, loudness_read FROM tracks ORDER BY id").unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(read, [(0, 0), (1, 0), (1, 0), (0, 0), (0, 1)]);
    }
}
