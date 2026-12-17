//! From 63 to 64: the names each track gives apart from its credit.
//!
//! `credit_parts` is kept by credit, and several tracks carry the same one.
//! When a track stops naming its credit's artists apart, its names emptied
//! or its credit changed, the library takes the parts back only when no
//! other track still names them, so each track keeps here the names it
//! stated, joined by U+001F, for the credit it carries. Empty when it
//! stated none.
pub(super) const MIGRATION_V64: &str = r#"
ALTER TABLE tracks ADD COLUMN artist_names TEXT NOT NULL DEFAULT '';

-- Which tracks still name a credit apart: asked when one stops naming it.
CREATE INDEX tracks_named ON tracks(trim(artist) COLLATE NOCASE) WHERE artist_names <> '';
"#;
