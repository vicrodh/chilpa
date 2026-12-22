//! From 66 to 67: covers of a server's own playlists.
//!
//! Mirrors `server_covers` (from V27) for playlists: keeps the cover id the
//! server gave each playlist until it is fetched into the server's cache
//! folder and written to `playlists.artwork_path`, or skipped after failing.
//! Additive only; existing rows and tables stay untouched.
//!
//! It runs again without harm: its number moves when the branches that also
//! add a step meet, and a library that ran it under the old number holds the
//! table already.
pub(super) const MIGRATION_V67: &str = r#"
CREATE TABLE IF NOT EXISTS server_playlist_covers (
    playlist_id INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    cover       TEXT NOT NULL,
    fetched     INTEGER NOT NULL DEFAULT 0
);
"#;
