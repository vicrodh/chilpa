//! The mood each track is in, and the recordings the listener took out of
//! one.

use super::copies::Recording;
use super::{Library, Model};
use crate::store::now_unix;
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;

/// A recording taken out of a mood. Its `track` is the row it is kept in and
/// says nothing of a track.
#[derive(Clone, Debug)]
pub struct Rejection {
    pub id: i64,
    pub mood: String,
    pub recording: Recording,
}

impl Library {
    /// The mood each track was last put in.
    pub fn sonic_moods(&self) -> rusqlite::Result<HashMap<i64, String>> {
        let mut stmt = self.db.prepare("SELECT track_id, mood FROM sonic_moods")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    /// The same for these tracks only, and whether any track is in one.
    pub fn sonic_moods_of(&self, tracks: &[i64]) -> rusqlite::Result<(HashMap<i64, String>, bool)> {
        let mut stmt = self.db.prepare_cached("SELECT mood FROM sonic_moods WHERE track_id = ?1")?;
        let mut found = HashMap::new();
        for track in tracks {
            if let Some(mood) = stmt.query_row([track], |row| row.get(0)).optional()? {
                found.insert(*track, mood);
            }
        }
        let any = !found.is_empty() || self.db.query_row("SELECT EXISTS (SELECT 1 FROM sonic_moods)", [], |row| row.get(0))?;
        Ok((found, any))
    }

    /// Puts each track in its mood and every other one in none, and says
    /// whether anything is not what it was. Only what changed is written.
    /// `None`, with nothing written, when the rejections are not the ones the
    /// moods were worked out with any more.
    pub fn set_sonic_moods(&self, model: &Model, moods: &HashMap<i64, &str>, rejections: &[Rejection]) -> rusqlite::Result<Option<bool>> {
        let tx = self.own_transaction()?;
        if !self.sonic_rejections()?.iter().map(|now| now.id).eq(rejections.iter().map(|then| then.id)) {
            return Ok(None);
        }
        let mut there: HashMap<i64, (String, Model)> = HashMap::new();
        for row in tx.prepare("SELECT track_id, mood, model, version FROM sonic_moods")?
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, (row.get(1)?, Model { name: row.get(2)?, version: row.get(3)? }))))? {
            let (track, kept) = row?;
            there.insert(track, kept);
        }
        let mut changed = false;
        {
            let mut drop = tx.prepare("DELETE FROM sonic_moods WHERE track_id = ?1")?;
            for track in there.keys().filter(|track| !moods.contains_key(track)) {
                drop.execute([track])?;
                changed = true;
            }
            let mut put = tx.prepare("INSERT OR REPLACE INTO sonic_moods (track_id, mood, model, version) VALUES (?1, ?2, ?3, ?4)")?;
            for (track, mood) in moods {
                if there.get(track).is_none_or(|(was, of)| was != mood || of != model) {
                    put.execute(params![track, mood, model.name, model.version])?;
                    changed = true;
                }
            }
        }
        tx.finish()?;
        Ok(Some(changed))
    }

    pub fn sonic_rejections(&self) -> rusqlite::Result<Vec<Rejection>> {
        let mut stmt = self.db.prepare("SELECT id, mood, isrc, recording_mbid, artist, title, duration_ms FROM sonic_rejections ORDER BY id")?;
        let rows = stmt.query_map([], |row| Ok(Rejection {
            id: row.get(0)?, mood: row.get(1)?,
            recording: Recording { track: row.get(0)?, isrc: row.get(2)?, mbid: row.get(3)?, artist: row.get(4)?, title: row.get(5)?, duration_ms: row.get(6)?, quality: 0 },
        }))?;
        rows.collect()
    }

    /// Takes a recording out of a mood for good, and these copies of it now.
    pub fn reject_sonic(&self, mood: &str, recording: &Recording, copies: &[i64]) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        tx.execute(
            "INSERT INTO sonic_rejections (mood, isrc, recording_mbid, artist, title, duration_ms, rejected_at, track_id, size)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                 COALESCE((SELECT sf.size FROM tracks t JOIN scanned_files sf ON sf.path = t.external_id WHERE t.id = ?8), 0))",
            params![mood, recording.isrc, recording.mbid, recording.artist, recording.title, recording.duration_ms, now_unix(), recording.track])?;
        for copy in copies {
            tx.execute("DELETE FROM sonic_moods WHERE track_id = ?1 AND mood = ?2", params![copy, mood])?;
        }
        tx.finish()
    }

    /// Lets go of these rejections and puts these analyzed copies back.
    pub fn restore_sonic(&self, rejections: &[i64], model: &Model, mood: &str, copies: &[i64]) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        for id in rejections {
            tx.execute("DELETE FROM sonic_rejections WHERE id = ?1", [id])?;
        }
        for copy in copies {
            tx.execute("INSERT OR REPLACE INTO sonic_moods (track_id, mood, model, version) VALUES (?1, ?2, ?3, ?4)", params![copy, mood, model.name, model.version])?;
        }
        tx.finish()
    }
}
