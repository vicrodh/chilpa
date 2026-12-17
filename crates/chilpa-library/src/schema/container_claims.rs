//! From 61 to 62: what a container held.
//!
//! A CUE sheet holds the audio file it cuts, and that file is not a track of
//! its own while the sheet is there. Which file a sheet held is kept here
//! between scans: a sheet that does not read one time must keep hiding it,
//! or the whole file shows up as an album next to the tracks cut from it.
//! Rewritten by every scan from the sheets it reads; nothing in it is the
//! listener's.
pub(super) const MIGRATION_V62: &str = r#"
CREATE TABLE container_claims (
    container TEXT NOT NULL,
    file      TEXT NOT NULL,
    PRIMARY KEY (container, file)
) WITHOUT ROWID;

-- Which containers held a file: asked for every file a sheet takes.
CREATE INDEX container_claims_file ON container_claims(file);
"#;
