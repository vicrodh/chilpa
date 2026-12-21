//! From 66 to 67: the roles a track's last read kept, shown until its file
//! is read again.
//!
//! V66 moved the roles an album page shows from `tracks.credit_roles` (V65)
//! to `track_credits` and copied nothing: it marked the files to be read
//! again, and a root scanned by hand or once a week showed no conductor and
//! no orchestra until its next scan.
//!
//! This step marks again the local files whose classical rows no read wrote
//! -- a work with no `track_works`, or roles with no row in `track_works`
//! nor `track_credits` -- and gives each track waiting for its read the
//! roles `credit_roles` kept. The read replaces them with what the file
//! says.
//!
//! It also forgets the composer identities a V66 build gave: it filed every
//! file with a lyricist, performers or a composer id the classical way, so a
//! song's "R. Williams" became Vaughan Williams, and it gave a spelling and
//! an id to whichever row the first file it read reached. The files linked
//! to a composer with a spelling, an id or a sort name are read again, and
//! those go: the read gives them back by the rule `composer_identity`
//! follows. Rows and links stay until then, so the library shows what it
//! showed. A file with a composer and nothing of that is not read again.
//! Running it twice changes nothing more.

use rusqlite::{params, Connection};

/// Runs before [`backfill`], so a track read since V66 keeps what its file
/// said and is neither marked nor filled.
pub(super) const MIGRATION_V67: &str = r#"
UPDATE tracks SET release_evidence_read = 0
 WHERE id IN (SELECT track_id FROM scanned_files WHERE track_id IS NOT NULL)
   AND id NOT IN (SELECT track_id FROM track_works)
   AND (trim(coalesce(work, '')) <> ''
        OR (credit_roles <> '' AND id NOT IN (SELECT track_id FROM track_credits)));

UPDATE tracks SET release_evidence_read = 0
 WHERE id IN (SELECT track_id FROM scanned_files WHERE track_id IS NOT NULL)
   AND (id IN (SELECT tc.track_id FROM track_composers tc JOIN composers c ON c.id = tc.composer_id
                WHERE c.mbid IS NOT NULL OR c.sort_name IS NOT NULL
                   OR c.id IN (SELECT composer_id FROM composer_aliases))
        OR album_id IN (SELECT ac.album_id FROM album_composers ac JOIN composers c ON c.id = ac.composer_id
                         WHERE c.mbid IS NOT NULL OR c.sort_name IS NOT NULL
                            OR c.id IN (SELECT composer_id FROM composer_aliases)));
DELETE FROM composer_aliases;
UPDATE composers SET mbid = NULL, sort_name = NULL WHERE mbid IS NOT NULL OR sort_name IS NOT NULL;
"#;

/// Copies each `role<TAB>name` line of `credit_roles` into `track_credits`
/// for the tracks that wait for a read and have no credit yet, keyed the way
/// a read keys them.
pub(super) fn backfill(db: &Connection) -> rusqlite::Result<()> {
    let waiting: Vec<(i64, String)> = {
        let mut statement = db.prepare(
            "SELECT id, credit_roles FROM tracks
              WHERE credit_roles <> '' AND release_evidence_read = 0
                AND id NOT IN (SELECT track_id FROM track_credits)",
        )?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut insert = db.prepare(
        "INSERT OR IGNORE INTO track_credits (track_id, entity_key, name, role, ordering, source)
         VALUES (?1, ?2, ?3, ?4, ?5, 'tag')",
    )?;
    for (track, text) in &waiting {
        let lines = text
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(role, name)| (role.trim(), name.trim()))
            .filter(|(role, name)| !role.is_empty() && !name.is_empty());
        for (ordering, (role, name)) in lines.enumerate() {
            let key = crate::store::query::fold(name);
            if key.is_empty() {
                continue;
            }
            insert.execute(params![track, key, name, role, ordering as i64])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filling_twice_adds_nothing_and_a_credited_track_is_left_alone() {
        let db = Connection::open_in_memory().unwrap();
        crate::schema::apply_pragmas(&db).unwrap();
        crate::schema::stop_at(&db, 66);
        db.execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
             INSERT INTO tracks(id, source_id, external_id, title, credit_roles, release_evidence_read, added_at)
                 VALUES(1, 1, '/a.flac', 'A', 'conductor\tSolti\nconductor\tsolti\n\tNobody\nnoise', 0, 1),
                       (2, 1, '/b.flac', 'B', 'conductor\tOld', 0, 1);
             INSERT INTO track_credits(track_id, entity_key, name, role, ordering, source) VALUES(2, 'new', 'New', 'conductor', 0, 'tag');",
        ).unwrap();
        for _ in 0..2 {
            db.execute_batch(MIGRATION_V67).unwrap();
            backfill(&db).unwrap();
        }
        let rows: Vec<(i64, String, String)> = db.prepare("SELECT track_id, entity_key, name FROM track_credits ORDER BY track_id, ordering").unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(rows, [(1, "solti".to_string(), "Solti".to_string()), (2, "new".to_string(), "New".to_string())]);
    }
}
