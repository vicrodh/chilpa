//! From 68 to 69 (66 to 67 on the branch that wrote it): the roles a track's last read kept, shown until its file
//! is read again; and the composers worked out from credits.
//!
//! V66 moved the roles an album page shows from `tracks.credit_roles` (V65)
//! to `track_credits` and copied nothing: it marked the files to be read
//! again, and a root scanned by hand or once a week showed no conductor and
//! no orchestra until its next scan. This step marks again the local files
//! whose classical rows no read wrote -- a work with no `track_works`, or
//! roles with no row in `track_works` nor `track_credits` -- and gives each
//! track waiting for its read the roles `credit_roles` kept. The read
//! replaces them with what the file says.
//!
//! The composers stop being decided one credit at a time. What files, the
//! editor and overlays say goes to `composer_credits` and
//! `album_composer_credits`, and `composers`, `track_composers` and
//! `album_composers` are worked out from all of it (`composer_identity`).
//! The credits are seeded from the links the library has: each one with
//! its composer's name, which is how the file spelled it since V65 linked
//! by name. No file is read again for it. The spellings and ids a V66 build
//! gave go; the rule is stored as 0, so the first open works the composers
//! out again.
//!
//! It does not depend on the number it runs as, and running it twice
//! changes nothing more.

use rusqlite::{params, Connection};

/// Runs before [`backfill`], so a track read since V66 keeps what its file
/// said and is neither marked nor filled.
pub(super) const MIGRATION_V69: &str = r#"
UPDATE tracks SET release_evidence_read = 0
 WHERE id IN (SELECT track_id FROM scanned_files WHERE track_id IS NOT NULL)
   AND id NOT IN (SELECT track_id FROM track_works)
   AND (trim(coalesce(work, '')) <> ''
        OR (credit_roles <> '' AND id NOT IN (SELECT track_id FROM track_credits)));

CREATE TABLE IF NOT EXISTS composer_credits (
    track_id  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    credit    TEXT NOT NULL,
    mbid      TEXT,
    sort_name TEXT,
    origin    TEXT NOT NULL DEFAULT 'tag',
    PRIMARY KEY (track_id, position)
);
CREATE INDEX IF NOT EXISTS composer_credits_credit ON composer_credits(credit);

CREATE TABLE IF NOT EXISTS album_composer_credits (
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    credit   TEXT NOT NULL,
    origin   TEXT NOT NULL DEFAULT 'tag',
    PRIMARY KEY (album_id, position)
);

CREATE TABLE IF NOT EXISTS composer_rule (
    id   INTEGER PRIMARY KEY CHECK (id = 1),
    rule INTEGER NOT NULL
);

INSERT INTO composer_credits (track_id, position, credit, origin)
SELECT tc.track_id, row_number() OVER (PARTITION BY tc.track_id ORDER BY tc.composer_id) - 1, c.name, 'tag'
  FROM track_composers tc
  JOIN composers c ON c.id = tc.composer_id
  JOIN tracks t ON t.id = tc.track_id
 WHERE tc.track_id NOT IN (SELECT track_id FROM composer_credits);

INSERT INTO album_composer_credits (album_id, position, credit, origin)
SELECT ac.album_id, row_number() OVER (PARTITION BY ac.album_id ORDER BY ac.ordering, ac.composer_id) - 1, c.name, ac.source
  FROM album_composers ac
  JOIN composers c ON c.id = ac.composer_id
  JOIN albums a ON a.id = ac.album_id
 WHERE ac.source IN ('tag', 'sidecar')
   AND ac.album_id NOT IN (SELECT album_id FROM album_composer_credits);

DELETE FROM composer_aliases;
UPDATE composers SET mbid = NULL, sort_name = NULL WHERE mbid IS NOT NULL OR sort_name IS NOT NULL;
INSERT OR REPLACE INTO composer_rule (id, rule) VALUES (1, 0);
"#;

/// What SQL alone cannot do twice: the columns the composers keep for the
/// rebuild, added once. Then each `role<TAB>name` line of `credit_roles`
/// goes into `track_credits` for the tracks that wait for a read and have
/// no credit yet, keyed the way a read keys them.
pub(super) fn backfill(db: &Connection) -> rusqlite::Result<()> {
    if !has_column(db, "composers", "person_key")? {
        db.execute_batch("ALTER TABLE composers ADD COLUMN person_key TEXT")?;
    }
    if !has_column(db, "composers", "classical")? {
        db.execute_batch("ALTER TABLE composers ADD COLUMN classical INTEGER NOT NULL DEFAULT 0")?;
    }
    db.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS composers_person_key ON composers(person_key)")?;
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

fn has_column(db: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut statement = db.prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2")?;
    statement.exists(params![table, column])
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
            db.execute_batch(MIGRATION_V69).unwrap();
            backfill(&db).unwrap();
        }
        let rows: Vec<(i64, String, String)> = db.prepare("SELECT track_id, entity_key, name FROM track_credits ORDER BY track_id, ordering").unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(rows, [(1, "solti".to_string(), "Solti".to_string()), (2, "new".to_string(), "New".to_string())]);
    }
}
