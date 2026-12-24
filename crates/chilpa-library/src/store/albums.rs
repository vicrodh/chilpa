//! The album grid and the artists.
//!
//! Everything comes from one query with a `GROUP BY`: in QBZ every page
//! aggregated the whole library again, and that was the audit's high
//! finding.

use crate::store::Library;
use rusqlite::{params, OptionalExtension};
use crate::store::{row_to_track, StoredTrack};

/// A release date's year, month and day, zero where it names none:
/// "1981", "1981-04", "1981-4-26" and "1981-04-26T00:00:00Z" are dates;
/// "", "26/04/1981" and "1981-13-01" are not. As a tuple it sorts a date
/// that names only its year before every day of that year.
pub fn release_date_parts(text: &str) -> Option<(u16, u8, u8)> {
    let mut parts = text.trim().split(['T', ' ']).next().unwrap_or_default().split('-');
    let year: u16 = parts.next().filter(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))?.parse().ok().filter(|y| *y > 0)?;
    let mut next = |most: u8| match parts.next() {
        None => Some(0),
        Some(part) if (1..=2).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()) => part.parse().ok().filter(|n| (1..=most).contains(n)),
        Some(_) => None,
    };
    let (month, day) = (next(12)?, next(31)?);
    parts.next().is_none().then_some((year, month, day))
}

/// When a record came out, from its tracks' dates: the most complete
/// well-formed one that agrees with the record's year (the earliest of
/// those), zero-padded; else that year alone. Empty and malformed dates
/// say nothing.
fn release_date_of(dates: Vec<String>, year: Option<i32>) -> Option<String> {
    let best = dates.iter().filter_map(|date| release_date_parts(date))
        .filter(|(y, _, _)| year.is_none_or(|year| i32::from(*y) == year))
        .min_by_key(|&(y, m, d)| (std::cmp::Reverse(u8::from(m > 0) + u8::from(d > 0)), y, m, d));
    match best {
        Some((y, 0, _)) => Some(format!("{y:04}")),
        Some((y, m, 0)) => Some(format!("{y:04}-{m:02}")),
        Some((y, m, d)) => Some(format!("{y:04}-{m:02}-{d:02}")),
        None => year.map(|year| year.to_string()),
    }
}

/// An album, already grouped.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StoredAlbum {
    pub id: i64,
    pub title: String,
    pub album_artist: String,
    pub year: Option<i32>,
    pub artwork_path: Option<String>,
    pub track_count: usize,
    pub explicit: Option<bool>,
}


/// An artist in the library, with what they have.
///
/// Includes both album credits and contributing performers, with their
/// own track counts on compilations.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StoredArtist {
    pub name: String,
    pub album_count: usize,
    pub track_count: usize,
    /// The cover of one of their records, so there is no empty slot.
    pub artwork_path: Option<String>,
    /// Where they sort: their stored key (`crate::artist_sort`).
    pub sort_key: String,
}

/// How to sort the album grid.
///
/// These are the quick views: the same thing, looked at another way. They
/// all come from the same query with a different `ORDER BY`; none of them
/// aggregates the whole library twice.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AlbumSort {
    /// Artist, year and title: the order of a shelf.
    #[default]
    Artist,
    Title,
    /// Newest to oldest.
    Year,
    /// The latest arrivals in the library.
    Added,
    /// The most played.
    Played,
    /// The last thing that played.
    LastPlayed,
}

impl AlbumSort {
    /// What this view is called, for storing and for reading back.
    pub fn name(&self) -> &'static str {
        match self {
            AlbumSort::Artist => "artist",
            AlbumSort::Title => "title",
            AlbumSort::Year => "year",
            AlbumSort::Added => "added",
            AlbumSort::Played => "played",
            AlbumSort::LastPlayed => "last_played",
        }
    }

    /// The other way round. An unrecognized name gives the usual order, not
    /// an error: an old preference must not leave the grid empty.
    pub fn from_name(name: &str) -> Self {
        match name {
            "title" => AlbumSort::Title,
            "year" => AlbumSort::Year,
            "added" => AlbumSort::Added,
            "played" => AlbumSort::Played,
            "last_played" => AlbumSort::LastPlayed,
            _ => AlbumSort::Artist,
        }
    }

    /// All of them, in the order they are offered.
    pub fn all() -> [AlbumSort; 6] {
        [
            AlbumSort::Artist,
            AlbumSort::Title,
            AlbumSort::Year,
            AlbumSort::Added,
            AlbumSort::Played,
            AlbumSort::LastPlayed,
        ]
    }

    /// True when the ordering needs to aggregate the whole library to decide
    /// what comes first.
    ///
    /// The ordering, in terms of columns that exist before anything is
    /// counted.
    ///
    /// Three of these used to be an aggregate over the whole play log, so
    /// the page could not be trimmed until after it: the order *was* the
    /// aggregate. Since the V6 migration the three live in `album_rollup`,
    /// kept by triggers, so every ordering here reads a column and the page
    /// is trimmed first -- which is the difference between seven
    /// milliseconds and a hundred and fifty.
    ///
    /// `r` is the rollup. Every album has a row -- the triggers make one the
    /// moment it gets a track -- so only `last_played` needs a default: an
    /// album nobody has played has none, and zero is what puts it last.
    fn order_by(&self) -> &'static str {
        match self {
            AlbumSort::Artist => crate::artist_sort::ALBUM_ARTIST_ORDER,
            AlbumSort::Title => "a.title_key",
            AlbumSort::Year => "a.year DESC, a.title_key",
            AlbumSort::Added => "r.added_at DESC, a.title_key",
            AlbumSort::Played => "r.plays DESC, a.title_key",
            AlbumSort::LastPlayed => "r.last_played DESC, a.title_key",
        }
    }
}

/// One disc of a record, by what its first track says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumDisc {
    pub number: u16,
    /// Where its first track is.
    pub path: String,
    /// The cover its files gave; empty when they gave none.
    pub artwork: String,
    /// The album its tags name, which a box may give each disc its own.
    pub tagged: String,
    /// The disc subtitle from the first track on this disc that has one.
    pub subtitle: String,
}

impl Library {
    /// The albums, sorted by artist and title, with their track count.
    ///
    /// One query with a `GROUP BY`: in QBZ every page aggregated the whole
    /// library again, and that was the audit's high finding.
        pub fn albums(&self, limit: usize, offset: usize) -> rusqlite::Result<Vec<StoredAlbum>> {
        self.settle_keys_for_reading();
        let shown = self.blacklist_shown()?;
        let mut stmt = self.db.prepare(&format!(
            concat!("SELECT a.id, a.title, a.album_artist, a.year, ", album_art!("a"), ", count(t.id), ", album_advisory!("a"), "
             FROM albums a
             JOIN tracks t ON t.album_id = a.id AND t.present = 1{}{}
             JOIN sources s ON s.id = t.source_id AND s.enabled = 1
             GROUP BY a.id
             ORDER BY {}
             LIMIT ?1 OFFSET ?2"),
            shown.track("t"),
            shown.album("a"),
            AlbumSort::Artist.order_by()
        ))?;
        let rows = stmt.query_map(params![limit as i64, offset as i64], |r| {
            Ok(StoredAlbum {
                id: r.get(0)?,
                title: r.get(1)?,
                album_artist: r.get(2)?,
                year: r.get(3)?,
                artwork_path: r.get(4)?,
                track_count: r.get::<_, i64>(5)? as usize,
                    explicit: r.get(6)?,
            })
        })?;
        rows.collect()
    }

    /// The albums with their play count, in whatever order is asked for.
    ///
    /// One query: the plays come from a `GROUP BY` over the log joined once,
    /// not from a query per album. Asking the database once per row of a grid
    /// is exactly what made QBZ's library slow.
        pub fn albums_sorted(
        &self,
        order: AlbumSort,
        limit: usize,
        offset: usize,
    ) -> rusqlite::Result<Vec<(StoredAlbum, usize)>> {
        self.albums_filtered(order, None, limit, offset)
    }

    /// The records marked as favorites.
    pub fn favorite_albums(&self) -> rusqlite::Result<std::collections::HashSet<i64>> {
        let mut stmt = self.db.prepare("SELECT album_id FROM album_favorites")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    /// Marks a record as a favorite, or takes the mark away.
    pub fn set_album_favorite(&self, album_id: i64, on: bool) -> rusqlite::Result<()> {
        if on {
            self.db.execute(
                "INSERT OR IGNORE INTO album_favorites (album_id, added_at) VALUES (?1, ?2)",
                params![album_id, crate::store::now_unix()],
            )?;
        } else {
            self.db.execute("DELETE FROM album_favorites WHERE album_id = ?1", params![album_id])?;
        }
        Ok(())
    }

    /// The records by someone else that an artist plays on -- the
    /// compilations they are on and the ones that credit them with a
    /// role -- newest first, with their play counts.
    pub fn albums_appearing(&self, artist: &str) -> rusqlite::Result<Vec<(StoredAlbum, usize)>> {
        let shown = self.blacklist_shown()?;
        let mut stmt = self.db.prepare(&format!(
            concat!("SELECT a.id, a.title, a.album_artist, a.year, ", album_art!("a"), ", r.present_tracks, r.plays, ", album_advisory!("a"), "
             FROM albums a
             JOIN album_rollup r ON r.album_id = a.id AND r.present_tracks > 0
             WHERE a.album_artist <> ?1 COLLATE NOCASE{}
               AND NOT EXISTS (SELECT 1 FROM credit_parts p WHERE p.credit = trim(a.album_artist) AND p.name = ?1)
               AND EXISTS (SELECT 1 FROM tracks t
                           JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                           WHERE t.album_id = a.id AND t.present = 1{} AND
                           (t.artist = ?1 COLLATE NOCASE OR t.album_credit = ?1 COLLATE NOCASE
                            OR EXISTS (SELECT 1 FROM credit_parts p
                                       WHERE p.name = ?1 AND p.credit IN (trim(t.artist), trim(t.album_credit)))
                            OR t.id IN ({})))
             ORDER BY a.year DESC, a.title_key"),
            shown.album("a"),
            shown.track("t"),
            super::performers::credited("?1")
        ))?;
        let rows = stmt.query_map(params![artist.trim()], |r| {
            Ok((
                StoredAlbum {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    album_artist: r.get(2)?,
                    year: r.get(3)?,
                    artwork_path: r.get(4)?,
                    track_count: r.get::<_, i64>(5)? as usize,
                    explicit: r.get(7)?,
                },
                r.get::<_, i64>(6)? as usize,
            ))
        })?;
        rows.collect()
    }

    /// I test the credit before checking the availability of its records.
    pub fn has_artist(&self, name: &str) -> rusqlite::Result<bool> {
        self.db.query_row("SELECT EXISTS(SELECT 1 FROM albums a
            WHERE (a.album_artist = ?1 COLLATE NOCASE
                OR EXISTS(SELECT 1 FROM credit_parts p WHERE p.credit = trim(a.album_artist) AND p.name = ?1))
              AND EXISTS(SELECT 1 FROM tracks t JOIN sources s ON s.id = t.source_id
                WHERE t.album_id = a.id AND t.present = 1 AND s.enabled = 1))", [name], |row| row.get(0))
    }

    /// The enabled servers that hold records under that artist's name, as
    /// `has_artist` reads the name, by source id in the order they came in.
    pub fn artist_servers(&self, name: &str) -> rusqlite::Result<Vec<i64>> {
        let mut statement = self.db.prepare(
            "SELECT s.id FROM sources s WHERE s.kind = 'server' AND s.enabled = 1
               AND EXISTS(SELECT 1 FROM tracks t JOIN albums a ON a.id = t.album_id
                 WHERE t.source_id = s.id AND t.present = 1
                   AND (a.album_artist = ?1 COLLATE NOCASE
                     OR EXISTS(SELECT 1 FROM credit_parts p WHERE p.credit = trim(a.album_artist) AND p.name = ?1)))
             ORDER BY s.id",
        )?;
        let found = statement.query_map([name], |row| row.get(0))?.collect();
        found
    }

    /// The same, but only one artist's when one is asked for.
    pub fn albums_filtered(
        &self,
        order: AlbumSort,
        artist: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> rusqlite::Result<Vec<(StoredAlbum, usize)>> {
        // The page is trimmed first and only then is anything counted, for
        // the hundred rows that are going to come out. Counting the whole
        // library on every page was the QBZ audit's high finding; doing it
        // for three of the six orderings was what was left of it here.
        //
        // The filter goes as a parameter, never interpolated: a name with
        // quotes in it has no business breaking a query.
        self.settle_keys_for_reading();
        let shown = self.blacklist_shown()?;
        let sql = format!(
            concat!("WITH page AS MATERIALIZED (
                 SELECT a.id AS id
                 FROM albums a
                 JOIN album_rollup r ON r.album_id = a.id AND likely(r.present_tracks > 0)
                 WHERE EXISTS (SELECT 1 FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                               WHERE t.album_id = a.id AND t.present = 1{}){}
                   AND (?3 IS NULL OR a.album_artist = ?3 COLLATE NOCASE
                        OR EXISTS (SELECT 1 FROM credit_parts p WHERE p.credit = trim(a.album_artist) AND p.name = ?3))
                 ORDER BY {}
                 LIMIT ?1 OFFSET ?2
             )
             SELECT a.id, a.title, a.album_artist, a.year, ", album_art!("a"), ",
                    r.present_tracks,
                    r.plays, ", album_advisory!("a"), "
             FROM page g
             JOIN albums a ON a.id = g.id
             JOIN album_rollup r ON r.album_id = a.id
             ORDER BY {}"),
            shown.track("t"),
            shown.album("a"),
            order.order_by(),
            order.order_by()
        );
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt.query_map(params![limit as i64, offset as i64, artist], |r| {
            Ok((
                StoredAlbum {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    album_artist: r.get(2)?,
                    year: r.get(3)?,
                    artwork_path: r.get(4)?,
                    track_count: r.get::<_, i64>(5)? as usize,
                    explicit: r.get(7)?,
                },
                r.get::<_, i64>(6)? as usize,
            ))
        })?;
        rows.collect()
    }

    /// Every album with something present, in that order: the snapshot a
    /// grid of the whole library scrolls over, as with the tracks. Ids only,
    /// so ten thousand albums are one query and 80 KB.
    pub fn album_ids(&self, order: AlbumSort) -> rusqlite::Result<Vec<i64>> {
        self.settle_keys_for_reading();
        let sql = self.album_ids_sql(order)?;
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    /// The grid's query: what `album_ids` runs, and what its plan is
    /// checked on.
    pub(crate) fn album_ids_sql(&self, order: AlbumSort) -> rusqlite::Result<String> {
        let shown = self.blacklist_shown()?;
        Ok(format!(
            "SELECT a.id FROM albums a
             JOIN album_rollup r ON r.album_id = a.id AND likely(r.present_tracks > 0)
             WHERE EXISTS (SELECT 1 FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                           WHERE t.album_id = a.id AND t.present = 1{}){}
             ORDER BY {}",
            shown.track("t"),
            shown.album("a"),
            order.order_by()
        ))
    }

    /// The same, keeping only the records whose title or artist holds every
    /// word of `text`: the Albums screen's filter.
    pub fn album_ids_matching(&self, order: AlbumSort, text: &str) -> rusqlite::Result<Vec<i64>> {
        let words = crate::store::find::patterns(text);
        if words.is_empty() {
            return self.album_ids(order);
        }
        self.settle_keys_for_reading();
        let shown = self.blacklist_shown()?;
        let clause = format!(" AND (a.title LIKE ? ESCAPE '\\' OR a.album_artist LIKE ? ESCAPE '\\'
            OR EXISTS (SELECT 1 FROM tracks member WHERE member.album_id = a.id AND member.present = 1{}
            AND (member.artist LIKE ? ESCAPE '\\' OR member.album_credit LIKE ? ESCAPE '\\')))",
            shown.track("member")).repeat(words.len());
        let sql = format!(
            "SELECT a.id FROM albums a
             JOIN album_rollup r ON r.album_id = a.id AND likely(r.present_tracks > 0)
             WHERE EXISTS (SELECT 1 FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                           WHERE t.album_id = a.id AND t.present = 1{}){} {clause}
             ORDER BY {}",
            shown.track("t"),
            shown.album("a"),
            order.order_by()
        );
        let args: Vec<&String> = words.iter().flat_map(|w| [w, w, w, w]).collect();
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| r.get(0))?;
        rows.collect()
    }

    /// Those albums with their play counts, in the order given. By primary
    /// key: a page anywhere in the snapshot costs what the first one costs.
    pub fn albums_by_ids(&self, ids: &[i64]) -> rusqlite::Result<Vec<(StoredAlbum, usize)>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; ids.len()].join(",");
        let sql = format!(
            concat!("SELECT a.id, a.title, a.album_artist, a.year, ", album_art!("a"), ", r.present_tracks, r.plays, ", album_advisory!("a"), "
             FROM albums a JOIN album_rollup r ON r.album_id = a.id
             WHERE a.id IN ({marks}) AND EXISTS
               (SELECT 1 FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                WHERE t.album_id = a.id AND t.present = 1)"),
            marks = marks
        );
        let mut stmt = self.db.prepare(&sql)?;
        let found: std::collections::HashMap<i64, (StoredAlbum, usize)> = stmt
            .query_map(rusqlite::params_from_iter(ids.iter()), |r| {
                Ok((
                    StoredAlbum {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        album_artist: r.get(2)?,
                        year: r.get(3)?,
                        artwork_path: r.get(4)?,
                        track_count: r.get::<_, i64>(5)? as usize,
                    explicit: r.get(7)?,
                    },
                    r.get::<_, i64>(6)? as usize,
                ))
            })?
            .map(|row| row.map(|(a, n)| (a.id, (a, n))))
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids.iter().filter_map(|id| found.get(id).cloned()).collect())
    }

    /// Which of those records cannot be opened now: none of their tracks
    /// in the library is reachable. The grid draws them dimmed and a click
    /// says why instead of opening them (ADR-017).
    pub fn unavailable_albums(&self, ids: &[i64]) -> rusqlite::Result<std::collections::HashSet<i64>> {
        let mut out = std::collections::HashSet::new();
        for chunk in ids.chunks(500) {
            let marks = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "SELECT a.id FROM albums a WHERE a.id IN ({marks})
                   AND NOT EXISTS (SELECT 1 FROM tracks t
                                   WHERE t.album_id = a.id AND t.present = 1 AND t.reachable = 1)"
            );
            let mut stmt = self.db.prepare(&sql)?;
            for id in stmt.query_map(rusqlite::params_from_iter(chunk.iter()), |r| r.get::<_, i64>(0))? {
                out.insert(id?);
            }
        }
        Ok(out)
    }

    /// Why a record cannot be played now, in the names the window shows: the
    /// servers that do not answer and the folders that are not mounted,
    /// among the sources its tracks come from.
    pub fn unreachable_sources_of(&self, album_id: i64) -> rusqlite::Result<Vec<String>> {
        let mut stmt = self.db.prepare(
            "SELECT DISTINCT CASE WHEN s.kind = 'local' THEN coalesce(r.path, '') ELSE s.label END
             FROM tracks t JOIN sources s ON s.id = t.source_id
             LEFT JOIN scanned_files f ON f.track_id = t.id
             LEFT JOIN roots r ON r.id = f.root_id
             WHERE t.album_id = ?1 AND t.present = 1 AND t.reachable = 0
             ORDER BY 1",
        )?;
        let rows = stmt.query_map(params![album_id], |r| r.get(0))?;
        rows.collect()
    }

    /// Paused servers that hold tracks of this record.
    pub fn disabled_servers_of(&self, album_id: i64) -> rusqlite::Result<Vec<String>> {
        let mut stmt = self.db.prepare(
            "SELECT DISTINCT s.label FROM tracks t JOIN sources s ON s.id = t.source_id
             WHERE t.album_id = ?1 AND t.present = 1 AND s.kind = 'server' AND s.enabled = 0 ORDER BY s.label COLLATE NATURAL_ORDER",
        )?;
        let rows = stmt.query_map(params![album_id], |r| r.get(0))?;
        rows.collect()
    }

    /// The library's artists, by name.
    ///
    /// An artist with no present tracks does not show up: the view shows what
    /// can be played, not what was once there.
    pub fn artists(&self, limit: usize, offset: usize) -> rusqlite::Result<Vec<StoredArtist>> {
        self.artists_shown(self.blacklist_shown()?, limit, offset)
    }

    /// `artists` with the blacklist already read, for a caller that reads it
    /// once for more than this (`presented_artists`).
    pub(crate) fn artists_shown(&self, shown: super::blacklist::Shown, limit: usize, offset: usize) -> rusqlite::Result<Vec<StoredArtist>> {
        self.settle_keys_for_reading();
        let mut stmt = self.db.prepare(&format!(
            concat!("WITH grouped AS (
                 SELECT min(m.artist) AS name, count(m.album_id) AS albums, sum(m.tracks) AS tracks, max(", album_art!("a"), ") AS art
                 FROM album_artist_rollup m JOIN albums a ON a.id = m.album_id
                 WHERE EXISTS (SELECT 1 FROM tracks t JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                               WHERE t.album_id = a.id AND t.present = 1{}){}{}
                 GROUP BY m.artist COLLATE NOCASE
             )
             SELECT g.name, g.albums, g.tracks, g.art, k.sort_key
             FROM grouped g LEFT JOIN artist_keys k ON k.name = g.name
             ORDER BY k.sort_key, g.name COLLATE NOCASE, g.name
             LIMIT ?1 OFFSET ?2"),
            shown.track("t"),
            shown.name("m.artist"),
            shown.album("a")
        ))?;
        let rows = stmt.query_map(params![limit as i64, offset as i64], |r| {
            let name: String = r.get(0)?;
            let sort_key = r.get::<_, Option<String>>(4)?.unwrap_or_else(|| crate::default_key(&name));
            Ok(StoredArtist {
                name,
                album_count: r.get::<_, i64>(1)? as usize,
                track_count: r.get::<_, i64>(2)? as usize,
                artwork_path: r.get(3)?,
                sort_key,
            })
        })?;
        rows.collect()
    }

    /// One album by its id, with its play count.
    pub fn album(&self, album_id: i64) -> rusqlite::Result<Option<(StoredAlbum, usize)>> {
        let album = self
            .db
            .query_row(
                concat!("SELECT a.id, a.title, a.album_artist, a.year, ", album_art!("a"), ", count(t.id), ", album_advisory!("a"), "
                 FROM albums a
                 JOIN tracks t ON t.album_id = a.id AND t.present = 1
                 JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                 WHERE a.id = ?1
                 GROUP BY a.id"),
                params![album_id],
                |r| {
                    Ok(StoredAlbum {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        album_artist: r.get(2)?,
                        year: r.get(3)?,
                        artwork_path: r.get(4)?,
                        track_count: r.get::<_, i64>(5)? as usize,
                    explicit: r.get(6)?,
                    })
                },
            )
            .optional()?;
        match album {
            Some(a) => {
                let listens = self.album_play_count(album_id)?;
                Ok(Some((a, listens)))
            }
            None => Ok(None),
        }
    }

    /// An album's tracks, in the record's order.
    /// What each disc of a record says of itself: where its first track
    /// is, the cover its own files gave when they were scanned, and the
    /// album its tags name. In disc order; a track that names no disc is
    /// of the first.
    pub fn album_discs(&self, album_id: i64) -> rusqlite::Result<Vec<AlbumDisc>> {
        let mut stmt = self.db.prepare(
            "SELECT max(coalesce(disc_number, 1), 1), external_id, coalesce(release_artwork, ''), album_title,
                    coalesce(disc_subtitle, '')
             FROM tracks WHERE album_id = ?1 AND source_id IN (SELECT id FROM sources WHERE enabled = 1)
             ORDER BY 1, present DESC, track_number, external_id",
        )?;
        let rows = stmt.query_map(params![album_id], |r| {
            Ok(AlbumDisc { number: r.get(0)?, path: r.get(1)?, artwork: r.get(2)?, tagged: r.get(3)?, subtitle: r.get(4)? })
        })?;
        let mut discs: Vec<AlbumDisc> = Vec::new();
        for disc in rows {
            let disc = disc?;
            if discs.last().is_none_or(|last| last.number != disc.number) {
                discs.push(disc);
            } else if let Some(first) = discs.last_mut() {
                if first.subtitle.is_empty() && !disc.subtitle.trim().is_empty() {
                    first.subtitle = disc.subtitle;
                }
            }
        }
        Ok(discs)
    }

    /// When a record came out: the most complete date its files carry
    /// ("1981-04-26") among those that agree with the record's year, else
    /// that year alone. An edited year leaves a date that no longer agrees
    /// unshown.
    pub fn album_release_date(&self, album_id: i64) -> rusqlite::Result<Option<String>> {
        Ok(self.album_release_dates(&[album_id])?.remove(&album_id))
    }

    /// The same for those records, by id in pages of 500. A record that
    /// has neither a date nor a year is not in it.
    pub fn album_release_dates(&self, ids: &[i64]) -> rusqlite::Result<std::collections::HashMap<i64, String>> {
        let mut records: std::collections::HashMap<i64, (Option<i32>, Vec<String>)> = std::collections::HashMap::with_capacity(ids.len());
        for chunk in ids.chunks(500) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut stmt = self.db.prepare(&format!("SELECT a.id, a.year, t.release_date FROM albums a
                LEFT JOIN tracks t ON t.album_id = a.id AND t.release_date IS NOT NULL AND trim(t.release_date) <> ''
                WHERE a.id IN ({marks})"))?;
            for row in stmt.query_map(rusqlite::params_from_iter(chunk.iter()), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i32>>(1)?, r.get::<_, Option<String>>(2)?)))? {
                let (id, year, date) = row?;
                records.entry(id).or_insert_with(|| (year, Vec::new())).1.extend(date);
            }
        }
        Ok(records.into_iter().filter_map(|(id, (year, dates))| Some((id, release_date_of(dates, year)?))).collect())
    }

    pub fn album_tracks(&self, album_id: i64) -> rusqlite::Result<Vec<StoredTrack>> {
        let mut stmt = self.db.prepare(
            "SELECT t.id, t.external_id, t.title, t.artist, COALESCE(a.title, ''),
                    t.track_number, t.duration_ms, (t.present = 1 AND t.reachable = 1)
             FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
             JOIN sources s ON s.id = t.source_id AND s.enabled = 1
             WHERE t.album_id = ?1
             ORDER BY coalesce(t.release_disc, t.disc_number), t.track_number, t.title_key",
        )?;
        let rows = stmt.query_map(params![album_id], row_to_track)?;
        rows.collect()
    }

    /// The most played albums, with their play count.
    ///
    /// It only counts what played more than halfway, like
    /// [`Library::play_count`]. It is the first smart list: it comes from the
    /// event log, not from a counter somebody has to maintain by hand.
    pub fn most_played_albums(&self, limit: usize) -> rusqlite::Result<Vec<(StoredAlbum, usize)>> {
        let mut stmt = self.db.prepare(
            concat!("SELECT a.id, a.title, a.album_artist, a.year, ", album_art!("a"), ",
                    count(DISTINCT t.id), count(p.id), ", album_advisory!("a"), "
             FROM albums a
             JOIN tracks t ON t.album_id = a.id
             JOIN sources s ON s.id = t.source_id AND s.enabled = 1
             JOIN play_events p ON p.track_id = t.id
                  AND (p.duration_ms = 0 OR p.played_ms * 2 >= p.duration_ms)
             GROUP BY a.id
             ORDER BY count(p.id) DESC, a.title_key
             LIMIT ?1"),
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok((
                StoredAlbum {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    album_artist: r.get(2)?,
                    year: r.get(3)?,
                    artwork_path: r.get(4)?,
                    track_count: r.get::<_, i64>(5)? as usize,
                    explicit: r.get(7)?,
                },
                r.get::<_, i64>(6)? as usize,
            ))
        })?;
        rows.collect()
    }

    /// How many times each track of an album has been played.
    pub fn album_play_count(&self, album_id: i64) -> rusqlite::Result<usize> {
        let n: i64 = self.db.query_row(
            "SELECT count(*) FROM play_events p
             JOIN tracks t ON t.id = p.track_id
             WHERE t.album_id = ?1
               AND (p.duration_ms = 0 OR p.played_ms * 2 >= p.duration_ms)",
            params![album_id],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::fixtures::*;

    #[test]
    fn each_view_sorts_the_grid_its_own_way() {
        let lib = sample_library();
        assert_eq!(
            titles(&lib, AlbumSort::Artist),
            ["Bayou", "Cosmo", "Aqualung"],
            "artist, then year"
        );
        assert_eq!(titles(&lib, AlbumSort::Title), ["Aqualung", "Bayou", "Cosmo"]);
        assert_eq!(titles(&lib, AlbumSort::Year), ["Aqualung", "Cosmo", "Bayou"], "newest first");
        assert_eq!(titles(&lib, AlbumSort::Added), ["Aqualung", "Cosmo", "Bayou"], "the last thing that came in");
        assert_eq!(titles(&lib, AlbumSort::Played), ["Cosmo", "Bayou", "Aqualung"]);
        assert_eq!(
            titles(&lib, AlbumSort::LastPlayed),
            ["Cosmo", "Bayou", "Aqualung"],
            "the last thing that played, and what never played at the end"
        );
    }

    #[test]
    fn a_release_date_is_read_by_its_parts() {
        assert_eq!(release_date_parts("1981-04-26"), Some((1981, 4, 26)));
        assert_eq!(release_date_parts("1981-4-6"), Some((1981, 4, 6)));
        assert_eq!(release_date_parts(" 2025-11-06T00:00:00Z"), Some((2025, 11, 6)));
        assert_eq!(release_date_parts("1981"), Some((1981, 0, 0)));
        for odd in ["", "soon", "26/04/1981", "1981-13-01", "1981-04-32", "81-04-26", "1981-04-26-1", "1981-04-", "0000"] {
            assert_eq!(release_date_parts(odd), None, "{odd}");
        }
        let day = |text: &str| release_date_parts(text).unwrap();
        assert!(day("1980-12-31") < day("1981") && day("1981") < day("1981-01-01") && day("1981-4-26") < day("1981-11-02"), "a year alone sorts with its year");
    }

    #[test]
    fn a_record_s_release_date_is_the_most_complete_one_its_tracks_carry() {
        let lib = sample_library();
        let source = lib.source_id("local", "default").unwrap();
        lib.db.execute_batch("INSERT INTO albums (id, title, album_artist, year) VALUES (4, 'Dated', 'Band', 1981), (5, 'Yearless', 'Band', NULL);").unwrap();
        for (n, album, date) in [(1, 4, "1981"), (2, 4, "1981-11-02"), (3, 4, "1981-4-26"), (4, 4, ""), (5, 4, "1982-01-01"), (6, 5, ""), (7, 5, "1990-05"), (8, 5, "soon")] {
            lib.db.execute("INSERT INTO tracks (source_id, external_id, title, album_id, release_date, added_at) VALUES (?1, ?2, 'Track', ?3, ?4, 0)",
                params![source, format!("/dated/{n}.flac"), album, date]).unwrap();
        }
        assert_eq!(lib.album_release_date(4).unwrap().as_deref(), Some("1981-04-26"), "a whole date over the year alone, the earliest day, padded; another year's date does not count");
        assert_eq!(lib.album_release_date(5).unwrap().as_deref(), Some("1990-05"), "an empty or malformed date hides nothing");
        let dates = lib.album_release_dates(&[4, 5, 1, 99]).unwrap();
        assert_eq!((dates.get(&4).map(String::as_str), dates.get(&1).map(String::as_str), dates.len()), (Some("1981-04-26"), Some("1969"), 3), "a year alone without dates; no record, nothing");
    }

    #[test]
    fn an_album_that_never_played_sorts_last_and_not_first() {
        // The ordering used to wrap last_played in a COALESCE to put a null
        // at the end. SQLite already sorts a null last on DESC, and the
        // COALESCE was the reason the index could not serve the ordering.
        // Same answer, so this is what says the answer is the same.
        let lib = sample_library();
        lib.db
            .execute(
                "INSERT INTO albums (id, title, album_artist, year)
                 VALUES (4, 'Zeta', 'Nobody', 1990)",
                [],
            )
            .unwrap();
        let source = lib.source_id("local", "default").unwrap();
        lib.db
            .execute(
                "INSERT INTO tracks (id, source_id, external_id, title, album_id,
                                     duration_ms, added_at)
                 VALUES (40, ?1, '/z.flac', 'Z', 4, 200000, 1)",
                params![source],
            )
            .unwrap();

        let order = titles(&lib, AlbumSort::LastPlayed);
        assert_eq!(
            order,
            ["Cosmo", "Bayou", "Aqualung", "Zeta"],
            "what played is first, and what never played comes after it, by title"
        );
    }

    #[test]
    fn the_snapshot_of_the_grid_is_the_grids_order() {
        let lib = sample_library();
        for order in AlbumSort::all() {
            let ids = lib.album_ids(order).unwrap();
            let paged: Vec<i64> = lib.albums_sorted(order, 50, 0).unwrap().into_iter().map(|(a, _)| a.id).collect();
            assert_eq!(ids, paged, "{}", order.name());
        }
    }

    #[test]
    fn artist_presence_respects_disabled_sources_and_absent_tracks() {
        let lib = sample_library();
        let artist: String = lib.db.query_row("SELECT album_artist FROM albums WHERE id = 1", [], |row| row.get(0)).unwrap();
        assert!(lib.has_artist(&artist).unwrap());
        assert!(!lib.has_artist("No matching credit").unwrap());
        lib.db.execute("UPDATE sources SET enabled = 0", []).unwrap();
        assert!(!lib.has_artist(&artist).unwrap());
        lib.db.execute("UPDATE sources SET enabled = 1", []).unwrap();
        lib.db.execute("UPDATE tracks SET present = 0", []).unwrap();
        assert!(!lib.has_artist(&artist).unwrap());
    }

    #[test]
    fn the_servers_that_hold_an_artist_are_the_enabled_ones_with_its_records() {
        let lib = sample_library();
        let artist: String = lib.db.query_row("SELECT album_artist FROM albums WHERE id = 1", [], |row| row.get(0)).unwrap();
        assert!(lib.artist_servers(&artist).unwrap().is_empty(), "only this computer holds it");
        lib.db.execute_batch("INSERT INTO sources (id, provider, instance, kind) VALUES (20, 'subsonic', 'home', 'server'), (21, 'jellyfin', 'den', 'server');").unwrap();
        for (n, source) in [(1, 20), (2, 21)] {
            lib.db.execute("INSERT INTO tracks (source_id, external_id, title, album_id, added_at) VALUES (?1, ?2, 'Track', 1, 0)", params![source, format!("remote:x/{n}")]).unwrap();
        }
        assert_eq!(lib.artist_servers(&artist).unwrap(), [20, 21]);
        assert_eq!(lib.artist_servers(&artist.to_uppercase()).unwrap(), [20, 21], "letter case aside");
        lib.db.execute("UPDATE sources SET enabled = 0 WHERE id = 20", []).unwrap();
        lib.db.execute("UPDATE tracks SET present = 0 WHERE source_id = 21", []).unwrap();
        assert!(lib.artist_servers(&artist).unwrap().is_empty(), "a disabled server, a server whose tracks left");
    }

    #[test]
    fn albums_come_back_in_the_order_they_were_asked_for() {
        let lib = sample_library();
        let rows: Vec<(i64, usize)> =
            lib.albums_by_ids(&[3, 1]).unwrap().into_iter().map(|(a, n)| (a.id, n)).collect();
        assert_eq!(rows, [(3, 2), (1, 1)], "with their plays");
        assert!(lib.albums_by_ids(&[]).unwrap().is_empty());
    }

    #[test]
    fn the_grid_brings_play_counts_in_the_same_query() {
        let lib = sample_library();
        let listens: Vec<(String, usize)> = lib
            .albums_sorted(AlbumSort::Played, 50, 0)
            .unwrap()
            .into_iter()
            .map(|(a, n)| (a.title, n))
            .collect();
        assert_eq!(
            listens,
            vec![("Cosmo".into(), 2), ("Bayou".into(), 1), ("Aqualung".into(), 0)]
        );
    }


    #[test]
    fn a_single_album_brings_its_own_and_its_plays() {
        let lib = sample_library();
        let (album, listens) = lib.album(3).unwrap().expect("the album exists");
        assert_eq!(album.title, "Cosmo");
        assert_eq!(album.album_artist, "Creedence");
        assert_eq!(album.track_count, 1);
        assert_eq!(listens, 2);
        assert!(lib.album(99).unwrap().is_none(), "one that does not exist is not an error");
    }

    #[test]
    fn artists_come_out_with_what_they_have() {
        let lib = sample_library();
        let artists = lib.artists(50, 0).unwrap();
        assert_eq!(
            artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            ["Creedence", "Tull"],
            "by name"
        );
        assert_eq!(artists[0].album_count, 2, "Creedence carries two albums");
        assert_eq!(artists[0].track_count, 2, "with one track each");
        assert_eq!(artists[1].album_count, 1);
    }

    #[test]
    fn the_grid_can_be_filtered_by_artist() {
        let lib = sample_library();
        let own: Vec<String> = lib
            .albums_filtered(AlbumSort::Title, Some("Creedence"), 50, 0)
            .unwrap()
            .into_iter()
            .map(|(a, _)| a.title)
            .collect();
        assert_eq!(own, ["Bayou", "Cosmo"]);

        // With no filter, all of them come out.
        assert_eq!(lib.albums_filtered(AlbumSort::Title, None, 50, 0).unwrap().len(), 3);
        // And a name that does not exist brings nothing, without crashing.
        assert!(lib.albums_filtered(AlbumSort::Title, Some("Nobody"), 50, 0).unwrap().is_empty());
    }

    #[test]
    fn a_name_with_quotes_does_not_break_the_query() {
        let lib = sample_library();
        let odd = "O'Connor'; DROP TABLE albums; --";
        assert!(lib.albums_filtered(AlbumSort::Title, Some(odd), 50, 0).unwrap().is_empty());
        assert_eq!(lib.albums_sorted(AlbumSort::Title, 50, 0).unwrap().len(), 3, "the table is still there");
    }

    #[test]
    fn an_unknown_view_name_does_not_leave_the_grid_empty() {
        assert_eq!(AlbumSort::from_name("whatever"), AlbumSort::Artist);
        for v in AlbumSort::all() {
            assert_eq!(AlbumSort::from_name(v.name()), v, "{} goes there and back", v.name());
        }
    }

    #[test]
    fn the_most_played_come_from_the_log_and_in_order() {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        for (album, title) in [(1, "One"), (2, "Two")] {
            lib.db
                .execute(
                    "INSERT INTO albums (id, title, album_artist) VALUES (?1, ?2, 'Artist')",
                    params![album, title],
                )
                .unwrap();
            lib.db
                .execute(
                    "INSERT INTO tracks (source_id, external_id, title, album_id, duration_ms, added_at)
                     VALUES (?1, ?2, 'Track', ?3, 1000, 0)",
                    params![source, format!("/{title}.flac"), album],
                )
                .unwrap();
        }
        // Album 2 is played three times; album 1, once.
        lib.log_play(Some(1), Some(source), 1, 1000, 1000, false, None, None, true).unwrap();
        for i in 0..3 {
            lib.log_play(Some(2), Some(source), 10 + i, 1000, 1000, false, None, None, true)
                .unwrap();
        }
        // And one halfway through, which does not count.
        lib.log_play(Some(1), Some(source), 20, 100, 1000, true, None, None, true).unwrap();

        let top = lib.most_played_albums(10).unwrap();
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].0.title, "Two");
        assert_eq!(top[0].1, 3);
        assert_eq!(top[1].1, 1, "a half play does not count");
        assert_eq!(lib.album_play_count(2).unwrap(), 3);
    }

}

#[cfg(test)]
mod compilation_tests {
    use crate::store::Library;
    use rusqlite::params;

    /// A record of their own by Aimer, and a compilation Aimer and YUI are on.
    fn shelf() -> Library {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        for (id, title, artist, year) in [(1, "Sun Dance", "Aimer", 2019), (2, "OP&ED", "Various Artists", 2024)] {
            lib.db
                .execute(
                    "INSERT INTO albums (id, title, album_artist, year) VALUES (?1, ?2, ?3, ?4)",
                    params![id, title, artist, year],
                )
                .unwrap();
        }
        for (id, album, artist) in [(10, 1, "Aimer"), (20, 2, "Aimer"), (21, 2, "YUI"), (22, 2, "YUI")] {
            lib.db
                .execute(
                    "INSERT INTO tracks (id, source_id, external_id, title, artist, album_id, duration_ms, added_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1000, ?1)",
                    params![id, source, format!("/{id}.flac"), format!("T{id}"), artist, album],
                )
                .unwrap();
        }
        lib
    }

    #[test]
    fn whoever_plays_on_a_compilation_is_an_artist_with_it_counted() {
        let lib = shelf();
        let artists: Vec<(String, usize, usize)> =
            lib.artists(10, 0).unwrap().into_iter().map(|a| (a.name, a.album_count, a.track_count)).collect();
        assert_eq!(
            artists,
            [
                ("Aimer".to_string(), 2, 2),
                ("Various Artists".to_string(), 1, 3),
                ("YUI".to_string(), 1, 2)
            ],
            "Aimer: their record and the compilation, one track on each"
        );
    }

    #[test]
    fn the_albums_filter_looks_at_the_title_and_the_artist() {
        let lib = shelf();
        assert_eq!(lib.album_ids_matching(super::AlbumSort::Title, "sun").unwrap(), [1]);
        assert_eq!(lib.album_ids_matching(super::AlbumSort::Title, "various").unwrap(), [2]);
        assert_eq!(lib.album_ids_matching(super::AlbumSort::Title, "").unwrap().len(), 2, "nothing typed, everything");
        assert!(lib.album_ids_matching(super::AlbumSort::Title, "sun various").unwrap().is_empty(), "every word");
    }

    #[test]
    fn a_favorite_is_kept_and_goes_with_its_record() {
        let lib = shelf();
        lib.set_album_favorite(1, true).unwrap();
        lib.set_album_favorite(1, true).unwrap();
        assert_eq!(lib.favorite_albums().unwrap(), [1].into_iter().collect());
        lib.set_album_favorite(1, false).unwrap();
        assert!(lib.favorite_albums().unwrap().is_empty());
        lib.set_album_favorite(2, true).unwrap();
        lib.db.execute("DELETE FROM tracks WHERE album_id = 2", []).unwrap();
        lib.db.execute("DELETE FROM albums WHERE id = 2", []).unwrap();
        assert!(lib.favorite_albums().unwrap().is_empty(), "gone with the record");
    }

    #[test]
    fn an_artist_appears_on_the_compilations_they_play_on() {
        let lib = shelf();
        let on: Vec<i64> = lib.albums_appearing("aimer").unwrap().into_iter().map(|(a, _)| a.id).collect();
        assert_eq!(on, [2], "not their own record");
        assert!(lib.albums_appearing("Various Artists").unwrap().is_empty());
    }

    #[test]
    fn a_soloist_appears_on_the_records_that_credit_them_and_has_their_tracks() {
        let lib = shelf();
        lib.db.execute_batch("INSERT INTO track_credits(track_id, entity_key, name, role) VALUES (21, 'stephen shingles', 'Stephen Shingles', 'soloist'),
            (10, 'aimer', 'Aimer', 'performer')").unwrap();
        let on = |name: &str| lib.albums_appearing(name).unwrap().into_iter().map(|(album, _)| album.id).collect::<Vec<_>>();
        assert_eq!(on("Stephen Shingles"), [2]);
        assert_eq!(on("Aimer"), [2], "their own record stays out");
        let filter = crate::store::browse::Filter { credited: Some("Stephen Shingles".into()), ..Default::default() };
        let tracks = lib.browse_tracks(&filter, crate::store::browse::TrackOrder::Artist, 10).unwrap();
        assert_eq!(tracks.iter().map(|track| track.id).collect::<Vec<_>>(), [21]);
    }
}

#[cfg(test)]
mod grid_plan_tests {
    use super::AlbumSort;
    use crate::store::Library;
    use rusqlite::params;

    /// Three hundred records of sixty artists, a track each, with the
    /// statistics a scan leaves.
    fn grid() -> Library {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        for id in 1..=300i64 {
            lib.db
                .execute("INSERT INTO albums (id, title, album_artist, year) VALUES (?1, ?2, ?3, ?4)", params![id, format!("Record {id}"), format!("Artist {}", id % 60), 1960 + id % 50])
                .unwrap();
            lib.db
                .execute(
                    "INSERT INTO tracks (id, source_id, external_id, title, artist, album_id, added_at) VALUES (?1, ?2, ?3, 'Track', ?4, ?1, 0)",
                    params![id, source, format!("/m/{id}.flac"), format!("Artist {}", id % 60)],
                )
                .unwrap();
        }
        lib.settle_sort_keys().unwrap();
        lib.db.execute_batch("ANALYZE").unwrap();
        lib
    }

    /// The grid by artist, by title and by year reads its stored keys in
    /// index order: no sort of every record for a page.
    #[test]
    fn the_grid_reads_its_keys_from_an_index_in_order() {
        let lib = grid();
        for (order, index) in [(AlbumSort::Artist, "albums_artist_key_year_title"), (AlbumSort::Title, "albums_title_key"), (AlbumSort::Year, "albums_year_title_key")] {
            let sql = lib.album_ids_sql(order).unwrap();
            let plan: Vec<String> = lib.db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap().query_map([], |r| r.get(3)).unwrap().map(Result::unwrap).collect();
            let plan = plan.join(" | ");
            assert!(plan.contains(index), "{order:?} reads {index}: {plan}");
            assert!(!plan.contains("TEMP B-TREE FOR ORDER BY"), "{order:?} sorts nothing: {plan}");
        }
        assert_eq!(lib.album_ids(AlbumSort::Title).unwrap()[..3], [1, 2, 3], "Record 1, 2, 3, not 1, 10, 100");
    }
}
