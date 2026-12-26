//! The recording a track is a copy of, and the other copies there are.

use super::{playable, Library};
use rusqlite::{params, Row};

/// What tells a recording from another, and one of its copies.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub track: i64,
    pub title: String,
    pub artist: String,
    pub duration_ms: i64,
    pub isrc: Option<String>,
    pub mbid: Option<String>,
    /// Bits a second of one channel, 0 when the file has no fixed depth: the
    /// more, the better the copy.
    pub quality: i64,
}

/// What `Recording::read` takes, from `tracks t`.
pub(super) const COLUMNS: &str = "t.id, t.title, t.artist, COALESCE(t.duration_ms, 0), t.isrc, t.recording_mbid,
    COALESCE(t.bit_depth, 0) * COALESCE(t.sample_rate_hz, 0)";
pub(super) const WIDTH: usize = 7;

/// Something played, and how much.
#[derive(Clone, Debug)]
pub struct Played {
    pub recording: Recording,
    pub plays: i64,
    pub last_played: i64,
}

impl Recording {
    pub(super) fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            track: row.get(0)?, title: row.get(1)?, artist: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
            duration_ms: row.get(3)?, isrc: row.get(4)?, mbid: row.get(5)?, quality: row.get(6)?,
        })
    }

    /// Its artist and its title as told apart from another's.
    pub fn artist_key(&self) -> String {
        name_key(&self.artist)
    }

    pub fn title_key(&self) -> String {
        name_key(&self.title)
    }
}

pub(super) fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

impl Library {
    /// These tracks as recordings, in their order, wherever they are.
    pub fn recordings_of(&self, tracks: &[i64]) -> rusqlite::Result<Vec<Recording>> {
        let mut stmt = self.db.prepare_cached(&format!("SELECT {COLUMNS} FROM tracks t WHERE t.id = ?1"))?;
        let mut found = Vec::with_capacity(tracks.len());
        for track in tracks {
            found.extend(stmt.query_map([track], Recording::read)?.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        Ok(found)
    }

    /// The files on this computer that can play and share a code or a title
    /// with `recording`, itself among them. Whether each one is a copy of it
    /// is for whoever asks to say.
    pub fn maybe_copies(&self, recording: &Recording) -> rusqlite::Result<Vec<Recording>> {
        // The last arm is for a title a scan has just written: its key comes
        // when the scan settles.
        let mut stmt = self.db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM tracks t WHERE {} AND t.id IN (
                 SELECT ?1
                 UNION SELECT id FROM tracks WHERE isrc IS NOT NULL AND isrc = ?2
                 UNION SELECT id FROM tracks WHERE recording_mbid IS NOT NULL AND recording_mbid = ?3
                 UNION SELECT id FROM tracks WHERE title_key = ?4 AND ?5 <> ''
                 UNION SELECT id FROM tracks WHERE title_key IS NULL AND trim(title) = ?5 COLLATE NOCASE AND ?5 <> '')
             ORDER BY t.id", playable!("t")))?;
        let title = recording.title.trim();
        let rows = stmt.query_map(params![recording.track, recording.isrc, recording.mbid, crate::title_key(title), title], Recording::read)?;
        rows.collect()
    }

    /// What was played last, the latest first, on this computer or on a
    /// server.
    pub fn sonic_played(&self, limit: usize) -> rusqlite::Result<Vec<Played>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT {COLUMNS}, p.plays, p.last_played FROM track_rollup p JOIN tracks t ON t.id = p.track_id
             WHERE p.plays > 0 AND p.last_played IS NOT NULL ORDER BY p.last_played DESC, p.track_id LIMIT ?1"))?;
        let rows = stmt.query_map([limit as i64], |row| Ok(Played { recording: Recording::read(row)?, plays: row.get(WIDTH)?, last_played: row.get(WIDTH + 1)? }))?;
        rows.collect()
    }

    /// Up to `limit` covers of these tracks, each of another record.
    pub fn sonic_covers(&self, tracks: &[i64], limit: usize) -> rusqlite::Result<Vec<String>> {
        let mut stmt = self.db.prepare_cached(concat!(
            "SELECT ", track_art!("t", "a"), " FROM tracks t LEFT JOIN albums a ON a.id = t.album_id WHERE t.id = ?1"))?;
        let mut covers: Vec<String> = Vec::new();
        for track in tracks {
            if covers.len() == limit {
                break;
            }
            let cover: Option<String> = stmt.query_row([track], |row| row.get(0))?;
            covers.extend(cover.filter(|cover| !cover.is_empty() && !covers.contains(cover)));
        }
        Ok(covers)
    }
}
