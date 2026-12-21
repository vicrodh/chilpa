//! The stored sort keys: what the big lists order by.
//!
//! `natural_key` of a record's title (`albums.title_key`) and of a track's
//! (`tracks.title_key`), and the key of each artist (`artist_keys`, copied
//! to `albums.artist_key` and `tracks.artist_key`), so the grid and Tracks
//! order by a `BINARY` column and an index instead of calling a collation
//! for every comparison. A key holds the order the natural collation gives:
//! numbers by value, case and accents folded.
//!
//! The sort tags the files carry (`ARTISTSORT` / `ALBUMARTISTSORT`, `TSOP` /
//! `TSO2`, `soar` / `soaa`) are kept on each track, trimmed and empty when
//! there is none: an artist's key comes from them (`crate::artist_sort`).
//! Every file was read before without them. The tracks that came from a
//! scanned file are listed in `artist_sort_pending`, and a pass reads only
//! their tags, a few at a time, at the end of each scan
//! (`Library::read_waiting_sort_tags`); nothing is read again whole.
//!
//! The triggers use nothing but SQLite's own SQL, so a Chilpa that does not
//! know these columns can still write to the library: what it writes has no
//! key (`NULL`) or names an artist again (`artist_sort_stale`), and this one
//! fills them in (`crate::sort_keys::settle`).
//!
//! The step looks before it changes anything, so running it on a library
//! that already has a part of it adds only what is missing: its number is
//! not something it relies on.

use rusqlite::Connection;

const OBJECTS: &str = r#"
CREATE TABLE IF NOT EXISTS artist_keys (
    name TEXT NOT NULL PRIMARY KEY COLLATE NOCASE,
    sort_key TEXT NOT NULL
) WITHOUT ROWID;

-- No unique key: a trigger's OR IGNORE gives way to the conflict policy of
-- the statement that fires it (an upsert's aborts), so the triggers never
-- conflict and `settle` reads the names DISTINCT.
CREATE TABLE IF NOT EXISTS artist_sort_stale (
    name TEXT NOT NULL COLLATE NOCASE
);

CREATE TABLE IF NOT EXISTS artist_sort_pending (
    track_id INTEGER PRIMARY KEY
);

DROP INDEX IF EXISTS albums_artist_sort_year_title;
DROP INDEX IF EXISTS tracks_artist_sort;

CREATE INDEX IF NOT EXISTS albums_artist_key_year_title ON albums(artist_key, album_artist COLLATE NOCASE, year, title_key);
CREATE INDEX IF NOT EXISTS albums_title_key ON albums(title_key);
CREATE INDEX IF NOT EXISTS albums_year_title_key ON albums(year DESC, title_key);
CREATE INDEX IF NOT EXISTS albums_title_key_unset ON albums(id) WHERE title_key IS NULL;
CREATE INDEX IF NOT EXISTS albums_artist_key_unset ON albums(album_artist) WHERE artist_key IS NULL;

CREATE INDEX IF NOT EXISTS tracks_title_key ON tracks(title_key);
CREATE INDEX IF NOT EXISTS tracks_artist_nocase ON tracks(artist COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS tracks_album_credit_sorted ON tracks(album_credit COLLATE NOCASE) WHERE album_artist_sort <> '';
CREATE INDEX IF NOT EXISTS tracks_title_key_unset ON tracks(id) WHERE title_key IS NULL;
CREATE INDEX IF NOT EXISTS tracks_artist_key_unset ON tracks(artist) WHERE artist_key IS NULL;

CREATE TRIGGER IF NOT EXISTS tracks_sort_names_inserted AFTER INSERT ON tracks BEGIN
    INSERT INTO artist_sort_stale(name) VALUES (trim(new.artist)), (trim(new.album_credit));
END;
CREATE TRIGGER IF NOT EXISTS tracks_sort_names_changed AFTER UPDATE OF artist, album_credit ON tracks
WHEN old.artist IS NOT new.artist OR old.album_credit IS NOT new.album_credit BEGIN
    INSERT INTO artist_sort_stale(name)
        VALUES (trim(old.artist)), (trim(new.artist)), (trim(old.album_credit)), (trim(new.album_credit));
END;
CREATE TRIGGER IF NOT EXISTS tracks_sort_names_deleted AFTER DELETE ON tracks BEGIN
    INSERT INTO artist_sort_stale(name) VALUES (trim(old.artist)), (trim(old.album_credit));
END;
CREATE TRIGGER IF NOT EXISTS tracks_title_key_changed AFTER UPDATE OF title ON tracks
WHEN old.title IS NOT new.title BEGIN
    UPDATE tracks SET title_key = NULL WHERE id = new.id;
END;

CREATE TRIGGER IF NOT EXISTS albums_sort_names_inserted AFTER INSERT ON albums BEGIN
    INSERT INTO artist_sort_stale(name) VALUES (trim(new.album_artist));
END;
CREATE TRIGGER IF NOT EXISTS albums_sort_names_changed AFTER UPDATE OF album_artist ON albums
WHEN old.album_artist IS NOT new.album_artist BEGIN
    INSERT INTO artist_sort_stale(name) VALUES (trim(old.album_artist)), (trim(new.album_artist));
END;
CREATE TRIGGER IF NOT EXISTS albums_title_key_changed AFTER UPDATE OF title ON albums
WHEN old.title IS NOT new.title BEGIN
    UPDATE albums SET title_key = NULL WHERE id = new.id;
END;
"#;

fn has_column(db: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    db.query_row(&format!("SELECT count(*) FROM pragma_table_info('{table}') WHERE name = ?1"), [column], |r| r.get::<_, i64>(0)).map(|n| n > 0)
}

fn add_column(db: &Connection, table: &str, column: &str, definition: &str) -> rusqlite::Result<bool> {
    if has_column(db, table, column)? {
        return Ok(false);
    }
    db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"))?;
    Ok(true)
}

/// Adds what is missing and fills every key. Its own transaction is the
/// caller's: the schema runner's, behind the splash.
pub(super) fn upgrade(db: &Connection) -> rusqlite::Result<()> {
    let tags_new = add_column(db, "tracks", "artist_sort", "TEXT NOT NULL DEFAULT ''")?;
    add_column(db, "tracks", "album_artist_sort", "TEXT NOT NULL DEFAULT ''")?;
    add_column(db, "tracks", "artist_key", "TEXT")?;
    add_column(db, "tracks", "title_key", "TEXT")?;
    add_column(db, "albums", "artist_key", "TEXT")?;
    add_column(db, "albums", "title_key", "TEXT")?;
    db.execute_batch(OBJECTS)?;
    if tags_new {
        // The files read before this step were read without their sort tags.
        // A track inside another file is not one: its tags came with that
        // file's, and there is nothing of its own to open.
        db.execute_batch(
            "INSERT OR IGNORE INTO artist_sort_pending(track_id)
             SELECT track_id FROM scanned_files WHERE track_id IS NOT NULL AND container IS NULL",
        )?;
    }
    crate::sort_keys::settle(db)
}
