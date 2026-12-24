//! What the listener chose not to see: blocked artists, records and genres,
//! and what they hide in this library.
//!
//! The lists live in three tables, one per kind. What they hide is written
//! out into four more (`refresh_blacklist`) when a list, the switch or the
//! library changes, and each listing leaves those rows out with a `NOT IN`
//! (`Shown`): no read matches names. Off, or with nothing listed, the four
//! are empty, and a listing that finds them so writes no `NOT IN` at all.
//!
//! A record hides by facts of the record: its edition group, its album
//! artist or an artist that credit names, or no track of it left to show.
//! What belongs to a track (its performer, a credited guest, its composer,
//! its genre) hides that track and nothing else.

use super::Library;
use rusqlite::functions::FunctionFlags;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use std::collections::HashSet;

/// Which list an entry is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlacklistKind {
    Artist,
    Album,
    Genre,
}

impl BlacklistKind {
    /// The three, in the order the manager shows them.
    pub const ALL: [BlacklistKind; 3] = [BlacklistKind::Artist, BlacklistKind::Album, BlacklistKind::Genre];

    /// The name the facade and the window use for it.
    pub fn as_str(self) -> &'static str {
        match self {
            BlacklistKind::Artist => "artist",
            BlacklistKind::Album => "album",
            BlacklistKind::Genre => "genre",
        }
    }

    /// The kind with that name, if it is one.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    fn table(self) -> &'static str {
        match self {
            BlacklistKind::Artist => "blacklist_artists",
            BlacklistKind::Album => "blacklist_albums",
            BlacklistKind::Genre => "blacklist_genres",
        }
    }

    /// The key as it is kept. An artist's is `name_key`, so any spelling of
    /// the name finds the entry; a record's and a genre's come computed.
    /// Public so a copy of the list kept elsewhere keys entries the same way.
    pub fn stored(self, key: &str) -> String {
        match self {
            BlacklistKind::Artist => name_key(key),
            BlacklistKind::Album | BlacklistKind::Genre => key.trim().to_string(),
        }
    }
}

/// One entry of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlacklistEntry {
    pub kind: BlacklistKind,
    /// Artist: `name_key`. Record: `versions::album_group`. Genre: the
    /// identity Discovery gives it.
    pub key: String,
    /// As it was seen when it was blocked; a record's title.
    pub name: String,
    /// A record's artist; empty otherwise.
    pub artist: String,
    /// A record's cover reference, never a cache path; empty otherwise.
    pub artwork: String,
    /// Where it was blocked, to open it again; empty when nowhere.
    pub origin: String,
    /// Unix seconds.
    pub added_at: i64,
}

/// How much the last refresh hid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HiddenCounts {
    pub names: usize,
    pub tracks: usize,
    pub albums: usize,
}

/// One artist in any case, accent or spacing: "Beyoncé", "BEYONCE" and
/// " beyonce " are one key.
pub fn name_key(name: &str) -> String {
    super::query::fold(name).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Which derived tables hold a row, read once per listing call
/// (`Library::blacklist_shown`). A table without rows adds nothing, so with
/// the lists empty or off every listing runs the SQL it ran before the
/// blacklist existed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) tracks: bool,
    pub(crate) albums: bool,
    pub(crate) names: bool,
}

impl Shown {
    /// ` AND` and the condition a listing adds for its tracks, or nothing.
    /// A constant marks where it goes with `/* shown */` (`compositions::WORKS`).
    pub(crate) fn track(self, alias: &str) -> String {
        if !self.tracks {
            return String::new();
        }
        format!(" AND {alias}.id NOT IN (SELECT track_id FROM blacklist_hidden_tracks)")
    }

    /// ` AND` and the condition a listing adds for its records, or nothing.
    pub(crate) fn album(self, alias: &str) -> String {
        if !self.albums {
            return String::new();
        }
        format!(" AND {alias}.id NOT IN (SELECT album_id FROM blacklist_hidden_albums)")
    }

    /// ` AND` and the condition a listing adds for a column of artist names,
    /// or nothing. A column that compares without case keeps doing so:
    /// `NOT IN` takes its collation.
    pub(crate) fn name(self, column: &str) -> String {
        if !self.names {
            return String::new();
        }
        format!(" AND {column} NOT IN (SELECT name FROM blacklist_hidden_names)")
    }
}

/// The two functions `refresh_blacklist` matches with, on every connection
/// a `Library` opens (`query::register`).
pub(crate) fn register(db: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("chilpa_name_key", 1, flags, |ctx| {
        Ok(name_key(&ctx.get::<Option<String>>(0)?.unwrap_or_default()))
    })?;
    db.create_scalar_function("chilpa_album_group", 2, flags, |ctx| {
        let title = ctx.get::<Option<String>>(0)?.unwrap_or_default();
        let artist = ctx.get::<Option<String>>(1)?.unwrap_or_default();
        Ok(super::versions::album_group(&title, &artist))
    })
}

/// Every spelling the library has of a blocked artist, from each column that
/// names artists, read once from its own distinct values; then the credits
/// the library split that name one of them; then each of those as tracks
/// and records spell it, with spaces around or in other capitals.
const HIDDEN_NAMES: &str = "
WITH names AS MATERIALIZED (SELECT DISTINCT artist AS name FROM tracks)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE name <> '' AND chilpa_name_key(name) IN (SELECT key FROM blacklist_artists);
WITH names AS MATERIALIZED (SELECT DISTINCT album_artist AS name FROM albums)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE name <> '' AND chilpa_name_key(name) IN (SELECT key FROM blacklist_artists);
WITH names AS MATERIALIZED (SELECT DISTINCT artist AS name FROM album_members)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE name <> '' AND chilpa_name_key(name) IN (SELECT key FROM blacklist_artists);
WITH names AS MATERIALIZED (SELECT DISTINCT name FROM credit_parts)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE name <> '' AND chilpa_name_key(name) IN (SELECT key FROM blacklist_artists);
WITH names AS MATERIALIZED (SELECT DISTINCT name FROM composers)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE name <> '' AND chilpa_name_key(name) IN (SELECT key FROM blacklist_artists);
WITH names AS MATERIALIZED (SELECT DISTINCT credit AS name FROM composer_credits)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE name <> '' AND chilpa_name_key(name) IN (SELECT key FROM blacklist_artists);
WITH names AS MATERIALIZED (SELECT DISTINCT name FROM track_credits)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE name <> '' AND chilpa_name_key(name) IN (SELECT key FROM blacklist_artists);
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT DISTINCT credit FROM credit_parts WHERE name IN (SELECT name FROM blacklist_hidden_names);
WITH names AS MATERIALIZED (SELECT DISTINCT artist AS name FROM tracks)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE trim(name) COLLATE NOCASE IN (SELECT name FROM blacklist_hidden_names);
WITH names AS MATERIALIZED (SELECT DISTINCT album_artist AS name FROM albums)
INSERT OR IGNORE INTO blacklist_hidden_names (name)
    SELECT name FROM names WHERE trim(name) COLLATE NOCASE IN (SELECT name FROM blacklist_hidden_names);
";

/// Every copy and edition of a blocked record: one key for all of them.
const HIDDEN_BY_KEY: &str = "
INSERT OR IGNORE INTO blacklist_hidden_albums (album_id)
    SELECT id FROM albums WHERE chilpa_album_group(title, album_artist) IN (SELECT key FROM blacklist_albums);
";

/// The records credited to a hidden name, their tracks, the tracks a hidden
/// name performs, is credited on or composed, the tracks of a hidden genre,
/// and last the records with a track there and none left to show. Each
/// join starts from the small table and walks an index of the large one.
const HIDDEN_TRACKS: &str = "
INSERT OR IGNORE INTO blacklist_hidden_albums (album_id)
    SELECT id FROM albums WHERE album_artist IN (SELECT name FROM blacklist_hidden_names);
INSERT OR IGNORE INTO blacklist_hidden_tracks (track_id)
    SELECT t.id FROM blacklist_hidden_albums h JOIN tracks t ON t.album_id = h.album_id;
INSERT OR IGNORE INTO blacklist_hidden_tracks (track_id)
    SELECT t.id FROM blacklist_hidden_names h JOIN tracks t ON t.artist = h.name;
INSERT OR IGNORE INTO blacklist_hidden_tracks (track_id)
    SELECT t.id FROM blacklist_hidden_names h JOIN album_members m ON m.artist = h.name
    JOIN tracks t ON t.id = m.track_id;
INSERT OR IGNORE INTO blacklist_hidden_tracks (track_id)
    SELECT t.id FROM blacklist_hidden_names h JOIN composers c ON c.name = h.name
    JOIN track_composers tc ON tc.composer_id = c.id JOIN tracks t ON t.id = tc.track_id;
INSERT OR IGNORE INTO blacklist_hidden_tracks (track_id)
    SELECT cc.track_id FROM blacklist_hidden_names h JOIN composer_credits cc ON cc.credit = h.name;
INSERT OR IGNORE INTO blacklist_hidden_tracks (track_id)
    SELECT t.id FROM blacklist_genre_names b JOIN genres g ON g.name = b.name
    JOIN track_genres tg ON tg.genre_id = g.id JOIN tracks t ON t.id = tg.track_id;
WITH touched AS MATERIALIZED (
    SELECT DISTINCT a.id FROM blacklist_hidden_tracks h JOIN tracks t ON t.id = h.track_id
    JOIN albums a ON a.id = t.album_id WHERE t.present = 1)
INSERT OR IGNORE INTO blacklist_hidden_albums (album_id)
    SELECT id FROM touched WHERE NOT EXISTS (SELECT 1 FROM tracks v
        WHERE v.album_id = touched.id AND v.present = 1
          AND v.id NOT IN (SELECT track_id FROM blacklist_hidden_tracks));
";

impl Library {
    /// Every entry: artists, then records, then genres, the latest first in
    /// each.
    pub fn blacklist_entries(&self) -> rusqlite::Result<Vec<BlacklistEntry>> {
        let mut out = Vec::new();
        for kind in BlacklistKind::ALL {
            let mut stmt = self.db.prepare(&format!(
                "SELECT key, name, artist, artwork, origin, added_at FROM {}
                 ORDER BY added_at DESC, name COLLATE NATURAL_ORDER",
                kind.table()
            ))?;
            let rows = stmt.query_map([], |r| {
                Ok(BlacklistEntry {
                    kind,
                    key: r.get(0)?,
                    name: r.get(1)?,
                    artist: r.get(2)?,
                    artwork: r.get(3)?,
                    origin: r.get(4)?,
                    added_at: r.get(5)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Adds an entry. False when its key is already listed, or empty.
    pub fn blacklist_add(&self, entry: &BlacklistEntry) -> rusqlite::Result<bool> {
        let key = entry.kind.stored(&entry.key);
        if key.is_empty() {
            return Ok(false);
        }
        let added = self.db.execute(
            &format!(
                "INSERT OR IGNORE INTO {} (key, name, artist, artwork, origin, added_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                entry.kind.table()
            ),
            params![key, entry.name, entry.artist, entry.artwork, entry.origin, entry.added_at],
        )?;
        Ok(added > 0)
    }

    /// Takes an entry off its list. False when it was not on it.
    pub fn blacklist_remove(&self, kind: BlacklistKind, key: &str) -> rusqlite::Result<bool> {
        let removed = self.db.execute(&format!("DELETE FROM {} WHERE key = ?1", kind.table()), [kind.stored(key)])?;
        Ok(removed > 0)
    }

    /// Empties one list; how many entries it had.
    pub fn blacklist_clear(&self, kind: BlacklistKind) -> rusqlite::Result<usize> {
        self.db.execute(&format!("DELETE FROM {}", kind.table()), [])
    }

    /// Whether the lists hide anything. On until it is turned off.
    pub fn blacklist_enabled(&self) -> rusqlite::Result<bool> {
        let on = self
            .db
            .query_row("SELECT enabled FROM blacklist_state WHERE id = 1", [], |r| r.get::<_, bool>(0))
            .optional()?;
        Ok(on.unwrap_or(true))
    }

    /// Turns the lists on or off. The derived tables follow at the next
    /// `refresh_blacklist`, which the caller runs right after.
    pub fn set_blacklist_enabled(&self, on: bool) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO blacklist_state (id, enabled) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET enabled = excluded.enabled",
            [on],
        )?;
        Ok(())
    }

    /// Every genre name the library holds, whatever its tracks: what a
    /// blocked genre is resolved against. `genre_names` is Discovery's and
    /// leaves out what the blacklist hides.
    pub fn all_genre_names(&self) -> rusqlite::Result<Vec<String>> {
        let mut stmt = self.db.prepare("SELECT name FROM genres ORDER BY name COLLATE NATURAL_ORDER")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    /// Writes out what the lists hide, from the lists and the library as
    /// they are now: after a list or the switch changes, and after the
    /// library does. `hidden_genres` are the library's genre names the
    /// blocked genres stand for, their subgenres included, as the facade
    /// resolves them. Off, or with nothing listed, it only empties the
    /// derived tables.
    pub fn refresh_blacklist(&self, hidden_genres: &[String]) -> rusqlite::Result<HiddenCounts> {
        let tx = self.own_transaction()?;
        tx.execute_batch(
            "DELETE FROM blacklist_genre_names; DELETE FROM blacklist_hidden_names;
             DELETE FROM blacklist_hidden_tracks; DELETE FROM blacklist_hidden_albums;",
        )?;
        let (artists, albums): (i64, i64) = tx.query_row(
            "SELECT (SELECT count(*) FROM blacklist_artists), (SELECT count(*) FROM blacklist_albums)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let genres: Vec<&str> = hidden_genres.iter().map(|name| name.trim()).filter(|name| !name.is_empty()).collect();
        if !self.blacklist_enabled()? || (artists == 0 && albums == 0 && genres.is_empty()) {
            tx.finish()?;
            return Ok(HiddenCounts::default());
        }
        {
            let mut insert = tx.prepare("INSERT OR IGNORE INTO blacklist_genre_names (name) VALUES (?1)")?;
            for name in &genres {
                insert.execute([*name])?;
            }
        }
        if artists > 0 {
            tx.execute_batch(HIDDEN_NAMES)?;
        }
        if albums > 0 {
            tx.execute_batch(HIDDEN_BY_KEY)?;
        }
        tx.execute_batch(HIDDEN_TRACKS)?;
        let counts = tx.query_row(
            "SELECT (SELECT count(*) FROM blacklist_hidden_names), (SELECT count(*) FROM blacklist_hidden_tracks),
                    (SELECT count(*) FROM blacklist_hidden_albums)",
            [],
            |r| {
                Ok(HiddenCounts {
                    names: r.get::<_, i64>(0)? as usize,
                    tracks: r.get::<_, i64>(1)? as usize,
                    albums: r.get::<_, i64>(2)? as usize,
                })
            },
        )?;
        tx.finish()?;
        Ok(counts)
    }

    /// Which derived tables hold a row now, in one cached statement on this
    /// connection: what a listing reads before it writes its SQL. Nothing is
    /// kept between calls, because the refresh commits on another connection.
    pub(crate) fn blacklist_shown(&self) -> rusqlite::Result<Shown> {
        let mut stmt = self.db.prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM blacklist_hidden_tracks), EXISTS (SELECT 1 FROM blacklist_hidden_albums),
                    EXISTS (SELECT 1 FROM blacklist_hidden_names)",
        )?;
        stmt.query_row([], |r| Ok(Shown { tracks: r.get(0)?, albums: r.get(1)?, names: r.get(2)? }))
    }

    /// ` AND` and the condition a listing of tracks `alias` adds to leave out
    /// what the blacklist hides now, or nothing: for a crate that writes its
    /// own listing over the library.
    pub fn blacklist_track_clause(&self, alias: &str) -> rusqlite::Result<String> {
        Ok(self.blacklist_shown()?.track(alias))
    }

    /// Of these tracks, the ones the blacklist hides now. While it hides no
    /// track, the one cached `EXISTS` every listing reads answers, and no id
    /// is looked up (ADR-018).
    pub fn blacklist_hidden_tracks(&self, ids: &[i64]) -> rusqlite::Result<HashSet<i64>> {
        let mut out = HashSet::new();
        if ids.is_empty() || !self.blacklist_shown()?.tracks {
            return Ok(out);
        }
        for chunk in ids.chunks(500) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut stmt =
                self.db.prepare(&format!("SELECT track_id FROM blacklist_hidden_tracks WHERE track_id IN ({marks})"))?;
            for id in stmt.query_map(params_from_iter(chunk.iter()), |r| r.get::<_, i64>(0))? {
                out.insert(id?);
            }
        }
        Ok(out)
    }

    /// Whether the derived tables hold anything: what a start with the list
    /// off or empty asks, to know whether an earlier run left rows behind.
    pub fn blacklist_hides_anything(&self) -> rusqlite::Result<bool> {
        let shown = self.blacklist_shown()?;
        let genres: bool = self.db.query_row("SELECT EXISTS (SELECT 1 FROM blacklist_genre_names)", [], |r| r.get(0))?;
        Ok(shown.tracks || shown.albums || shown.names || genres)
    }

    /// What the derived tables hold now, as one number; `None` when they hold
    /// nothing. Read before and after a refresh, it says whether the refresh
    /// changed what is hidden, so the window reads again only then.
    pub fn blacklist_hidden_digest(&self) -> rusqlite::Result<Option<u64>> {
        use std::hash::{Hash, Hasher};
        let mut digest = std::collections::hash_map::DefaultHasher::new();
        let mut rows = 0usize;
        for (table, column) in [("blacklist_genre_names", "name"), ("blacklist_hidden_names", "name")] {
            table.hash(&mut digest);
            let mut stmt = self.db.prepare(&format!("SELECT {column} FROM {table} ORDER BY {column}"))?;
            for name in stmt.query_map([], |r| r.get::<_, String>(0))? {
                name?.hash(&mut digest);
                rows += 1;
            }
        }
        for (table, column) in [("blacklist_hidden_tracks", "track_id"), ("blacklist_hidden_albums", "album_id")] {
            table.hash(&mut digest);
            let mut stmt = self.db.prepare(&format!("SELECT {column} FROM {table} ORDER BY {column}"))?;
            for id in stmt.query_map([], |r| r.get::<_, i64>(0))? {
                id?.hash(&mut digest);
                rows += 1;
            }
        }
        Ok((rows > 0).then(|| digest.finish()))
    }

    /// The records the blacklist hides whole, for counts kept outside SQL.
    pub(crate) fn blacklist_hidden_albums(&self) -> rusqlite::Result<HashSet<i64>> {
        let mut stmt = self.db.prepare("SELECT album_id FROM blacklist_hidden_albums")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests;
