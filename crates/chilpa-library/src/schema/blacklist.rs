//! From 60 to 61: the blacklist.
//!
//! Three lists the listener keeps, one per kind, and a switch that starts
//! on. The four tables after them are derived: `refresh_blacklist`
//! (`store/blacklist.rs`) writes what the lists hide in this library, and
//! the listings leave those rows out. They are empty while the switch is off
//! or the lists are, and they can always be written again from the lists
//! and the library: nothing in them is the listener's.
//!
//! A hidden track or record takes its row with it when it is deleted, so an
//! id a later scan hands out again does not come back hidden.
pub(super) const MIGRATION_V61: &str = r#"
CREATE TABLE blacklist_artists (
    key      TEXT NOT NULL PRIMARY KEY,
    name     TEXT NOT NULL,
    artist   TEXT NOT NULL DEFAULT '',
    artwork  TEXT NOT NULL DEFAULT '',
    origin   TEXT NOT NULL DEFAULT '',
    added_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE blacklist_albums (
    key      TEXT NOT NULL PRIMARY KEY,
    name     TEXT NOT NULL,
    artist   TEXT NOT NULL DEFAULT '',
    artwork  TEXT NOT NULL DEFAULT '',
    origin   TEXT NOT NULL DEFAULT '',
    added_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE blacklist_genres (
    key      TEXT NOT NULL PRIMARY KEY,
    name     TEXT NOT NULL,
    artist   TEXT NOT NULL DEFAULT '',
    artwork  TEXT NOT NULL DEFAULT '',
    origin   TEXT NOT NULL DEFAULT '',
    added_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE blacklist_state (
    id      INTEGER PRIMARY KEY CHECK (id = 1),
    enabled INTEGER NOT NULL DEFAULT 1
);
INSERT INTO blacklist_state (id, enabled) VALUES (1, 1);

CREATE TABLE blacklist_genre_names (
    name TEXT NOT NULL PRIMARY KEY COLLATE NOCASE
) WITHOUT ROWID;
CREATE TABLE blacklist_hidden_names (
    name TEXT NOT NULL PRIMARY KEY
) WITHOUT ROWID;
CREATE TABLE blacklist_hidden_tracks (
    track_id INTEGER NOT NULL PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE TABLE blacklist_hidden_albums (
    album_id INTEGER NOT NULL PRIMARY KEY REFERENCES albums(id) ON DELETE CASCADE
) WITHOUT ROWID;
"#;
