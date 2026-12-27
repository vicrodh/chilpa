//! The mood each track is in, and the recordings the listener took out of
//! one.

use super::{same_music, Library, Model};
use crate::store::recordings::Marks;
use crate::store::now_unix;
use rusqlite::{params, OptionalExtension};
use std::collections::{HashMap, HashSet};

/// A recording taken out of a mood: the one that holds `track`, and any that
/// `marks` tell a copy of what that was.
#[derive(Clone, Debug)]
pub struct Rejection {
    pub id: i64,
    pub mood: String,
    /// The track it was asked of, while it has the same music.
    pub track: Option<i64>,
    pub marks: Marks,
}

impl Library {
    /// The mood each track was last put in.
    pub fn sonic_moods(&self) -> rusqlite::Result<HashMap<i64, String>> {
        let mut stmt = self.db.prepare("SELECT track_id, mood FROM sonic_moods")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    /// Hands each track that is in a mood to `take`, by track id, without
    /// keeping a name for each.
    pub fn each_sonic_mood(&self, mut take: impl FnMut(i64, &str)) -> rusqlite::Result<()> {
        let mut stmt = self.db.prepare("SELECT track_id, mood FROM sonic_moods ORDER BY track_id")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            take(row.get(0)?, row.get_ref(1)?.as_str()?);
        }
        Ok(())
    }

    /// The same for these tracks only, each by its key: what a menu asks.
    pub fn sonic_moods_of(&self, tracks: &[i64]) -> rusqlite::Result<HashMap<i64, String>> {
        let mut stmt = self.db.prepare_cached("SELECT mood FROM sonic_moods WHERE track_id = ?1")?;
        let mut found = HashMap::new();
        for track in tracks {
            if let Some(mood) = stmt.query_row([track], |row| row.get(0)).optional()? {
                found.insert(*track, mood);
            }
        }
        Ok(found)
    }

    /// Puts each track in its mood and every other one in none, and says
    /// whether anything is not what it was. Only what changed is written, and
    /// that they were worked out, whatever came of it.
    /// `None`, with nothing written, when the rejections are not the ones the
    /// moods were worked out with any more.
    pub fn set_sonic_moods(&self, model: &Model, moods: &HashMap<i64, &str>, rejections: &[Rejection]) -> rusqlite::Result<Option<bool>> {
        let tx = self.own_transaction()?;
        if !self.sonic_rejections()?.iter().map(|now| now.id).eq(rejections.iter().map(|then| then.id)) {
            return Ok(None);
        }
        // What is not what it was, told row by row: the largest libraries have
        // one for each of a hundred thousand tracks.
        let (mut same, mut gone) = (HashSet::new(), Vec::new());
        let mut kept = tx.prepare("SELECT track_id, mood, model = ?1 AND version = ?2 FROM sonic_moods")?;
        let mut rows = kept.query(params![model.name, model.version])?;
        while let Some(row) = rows.next()? {
            let track: i64 = row.get(0)?;
            match moods.get(&track) {
                None => gone.push(track),
                Some(mood) if *mood == row.get_ref(1)?.as_str()? && row.get(2)? => {
                    same.insert(track);
                }
                Some(_) => {}
            }
        }
        drop(rows);
        drop(kept);
        let changed = !gone.is_empty() || same.len() < moods.len();
        {
            let mut drop = tx.prepare("DELETE FROM sonic_moods WHERE track_id = ?1")?;
            for track in &gone {
                drop.execute([track])?;
            }
            let mut put = tx.prepare("INSERT OR REPLACE INTO sonic_moods (track_id, mood, model, version) VALUES (?1, ?2, ?3, ?4)")?;
            for (track, mood) in moods.iter().filter(|(track, _)| !same.contains(track)) {
                put.execute(params![track, mood, model.name, model.version])?;
            }
        }
        if self.sonic_shelf()?.as_ref() != Some(model) {
            tx.execute("INSERT OR REPLACE INTO sonic_shelf (one, model, version, made_at) VALUES (1, ?1, ?2, ?3)", params![model.name, model.version, now_unix()])?;
        }
        tx.finish()?;
        Ok(Some(changed))
    }

    pub fn sonic_rejections(&self) -> rusqlite::Result<Vec<Rejection>> {
        let mut stmt = self.db.prepare(concat!(
            "SELECT r.id, r.mood, CASE WHEN ", same_music!("r", "t"), " THEN t.id END, r.isrc, r.recording_mbid, r.artist, r.title, r.duration_ms
             FROM sonic_rejections r LEFT JOIN tracks t ON t.id = r.track_id ORDER BY r.id"))?;
        let rows = stmt.query_map([], |row| {
            let (isrc, mbid): (Option<String>, Option<String>) = (row.get(3)?, row.get(4)?);
            let (artist, title): (String, String) = (row.get(5)?, row.get(6)?);
            Ok(Rejection {
                id: row.get(0)?, mood: row.get(1)?, track: row.get(2)?,
                marks: Marks::written(isrc.as_deref(), mbid.as_deref(), &artist, &title, row.get(7)?),
            })
        })?;
        rows.collect()
    }

    /// Takes the recording of `track` out of a mood for good, and these copies
    /// of it now.
    pub fn reject_sonic(&self, mood: &str, track: i64, copies: &[i64]) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        tx.execute(
            "INSERT INTO sonic_rejections (mood, track_id, isrc, recording_mbid, artist, title, duration_ms, size, rejected_at)
             SELECT ?1, t.id, t.isrc, t.recording_mbid, COALESCE(t.artist, ''), t.title, COALESCE(t.duration_ms, 0),
                 COALESCE((SELECT sf.size FROM scanned_files sf WHERE sf.path = t.external_id), 0), ?3
             FROM tracks t WHERE t.id = ?2",
            params![mood, track, now_unix()])?;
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
