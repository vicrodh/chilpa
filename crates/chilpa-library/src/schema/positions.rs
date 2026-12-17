//! From 62 to 63: a track's side and place on its record.
//!
//! A vinyl or tape rip numbers its tracks as the sleeve does, "A1" to "D3",
//! and that is kept here as the track field says it, in capitals.
//! `track_number` holds what it sorts by (side times a hundred plus the
//! place, `chilpa_tags::position`), so every order the library already
//! keeps puts the record's sides in turn. NULL for a track numbered the
//! usual way.
//!
//! Such a file was read before as a track with no number. The next scan
//! reads those files again, and only those: a file whose number came from
//! its tags or its name is left as it was.
pub(super) const MIGRATION_V63: &str = r#"
ALTER TABLE tracks ADD COLUMN position TEXT;

UPDATE tracks SET release_evidence_read = 0
 WHERE track_number IS NULL
   AND id IN (SELECT track_id FROM scanned_files WHERE track_id IS NOT NULL);
"#;
