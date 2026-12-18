//! From 64 to 65: the roles a track's file credits.
//!
//! `credit_roles` keeps one `role<TAB>name` line per credit (conductor,
//! orchestra, ensemble, choir, soloist), in the order the file names them.
//! Empty when the file credits none.
//!
//! Such a file was read before without them. The next scan reads again the
//! files of tracks that name a composer, where these tags live, and only
//! those; the rest of the library is left as it was.
pub(super) const MIGRATION_V65: &str = r#"
ALTER TABLE tracks ADD COLUMN credit_roles TEXT NOT NULL DEFAULT '';

UPDATE tracks SET release_evidence_read = 0
 WHERE id IN (SELECT track_id FROM track_composers)
   AND id IN (SELECT track_id FROM scanned_files WHERE track_id IS NOT NULL);
"#;
