//! What was played lately, and the covers of a few tracks.

use super::{counts, Library};

/// A track played, and how much.
#[derive(Clone, Copy, Debug)]
pub struct Played {
    pub track: i64,
    pub plays: i64,
    pub last_played: i64,
}

impl Library {
    /// What was played last, the latest first, on this computer or on a
    /// server that is on.
    pub fn sonic_played(&self, limit: usize) -> rusqlite::Result<Vec<Played>> {
        let mut stmt = self.db.prepare(concat!(
            "SELECT p.track_id, p.plays, p.last_played FROM track_rollup p JOIN tracks t ON t.id = p.track_id
             WHERE p.plays > 0 AND p.last_played IS NOT NULL AND ", counts!("t"), " ORDER BY p.last_played DESC, p.track_id LIMIT ?1"))?;
        let rows = stmt.query_map([limit as i64], |row| Ok(Played { track: row.get(0)?, plays: row.get(1)?, last_played: row.get(2)? }))?;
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
