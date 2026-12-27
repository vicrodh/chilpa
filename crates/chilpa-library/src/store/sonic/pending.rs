//! What the analyzer has still to hear, and what it could not.

use super::{counts, playable, same_file, same_music, Library, Model};
use crate::store::now_unix;
use rusqlite::{params, OptionalExtension};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// Failures with the same file and the same model after which a track is not
/// tried again.
pub const ATTEMPTS: i64 = 2;

/// A track to analyze and the file it has now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub id: i64,
    pub title: String,
    /// What plays it: a file, or a part of one.
    pub path: String,
    /// The file it is in.
    pub file: String,
    pub duration_ms: i64,
    /// 0 when the scan did not keep it.
    pub size: i64,
}

impl Waiting {
    /// `same_music!` of two reads of a track. Its tags may have been saved or
    /// its file moved in between.
    pub(super) fn has_the_music_of(&self, before: &Waiting) -> bool {
        match (self.duration_ms, before.duration_ms) {
            (1.., 1..) => (self.duration_ms - before.duration_ms).abs() <= 1000,
            _ => self.size == before.size || self.size == 0,
        }
    }
}

/// A track that no result counts for yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left {
    pub track: i64,
    /// Whether it can play now.
    pub reachable: bool,
    /// Whether it failed already, with the file it has now.
    pub failed: bool,
}

/// Which tracks a pass is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    pub folder: Option<String>,
    /// Leaves out what is neither played nor kept nor by an artist who is.
    pub only_played: bool,
}

/// What went wrong with a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The file could not be read.
    Unreadable,
    /// The analyzer answered with an error.
    Answered,
    /// The analyzer ended while it listened.
    Crashed,
}

impl Failure {
    fn key(self) -> &'static str {
        match self {
            Failure::Unreadable => "unreadable",
            Failure::Answered => "answered",
            Failure::Crashed => "crashed",
        }
    }
}

/// How far the analysis of the library is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Local tracks that can play, analyzed or given up on.
    pub done: usize,
    pub given_up: usize,
    /// Local tracks that can play.
    pub total: usize,
    /// Tracks of servers, which are not analyzed.
    pub on_servers: usize,
    /// Of `total`, those that were ever played, and of these the ones done.
    pub played: usize,
    pub played_done: usize,
}

/// An artist as told apart from another's, to take turns.
fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

impl Library {
    /// The tracks `model` has not heard, in the order it should: what the
    /// listener plays, then their favorites and what is in their playlists,
    /// then the rest by those artists, then everything else, and last the
    /// ones that failed once. Within each group the artists take turns, each
    /// with its most played first, so an early stop leaves a varied set and
    /// not one discography.
    pub fn sonic_pending(&self, model: &Model, scope: &Scope) -> rusqlite::Result<Vec<i64>> {
        Ok(self.waiting_for(model, scope, true)?.into_iter().map(|left| left.track).collect())
    }

    /// The same with what cannot be reached now: only when this is empty has
    /// `model` nothing left to hear in there.
    pub fn sonic_left(&self, model: &Model, scope: &Scope) -> rusqlite::Result<Vec<Left>> {
        self.waiting_for(model, scope, false)
    }

    /// Whether a track is a file of the library, even one that cannot be
    /// reached.
    pub fn sonic_holds(&self, track: i64) -> rusqlite::Result<bool> {
        self.db.prepare_cached("SELECT 1 FROM tracks WHERE id = ?1 AND present = 1 AND source_id IN (SELECT id FROM sources WHERE kind = 'local')")?.exists([track])
    }

    /// Whether `model` has nothing left to hear in the whole library, with
    /// the folders that cannot be reached now counted in.
    pub fn sonic_finished(&self, model: &Model, only_played: bool) -> rusqlite::Result<bool> {
        Ok(self.sonic_left(model, &Scope { folder: None, only_played })?.is_empty())
    }

    fn waiting_for(&self, model: &Model, scope: &Scope, reachable: bool) -> rusqlite::Result<Vec<Left>> {
        let under = scope.folder.as_deref().map(crate::store::browse::folder_prefix);
        let mut played: HashMap<i64, i64> = HashMap::new();
        let mut stmt = self.db.prepare("SELECT track_id, plays FROM track_rollup WHERE plays > 0")?;
        for row in stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))? {
            let (track, plays) = row?;
            played.insert(track, plays);
        }
        let mut stmt = self.db.prepare("SELECT track_id FROM track_favorites UNION SELECT track_id FROM playlist_tracks WHERE track_id IS NOT NULL")?;
        let kept: HashSet<i64> = stmt.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        // Their artists, from every copy the listener plays or keeps, on this
        // computer or on a server that is on, analyzed or not.
        let mut artists: HashSet<String> = HashSet::new();
        let mut stmt = self.db.prepare(concat!("SELECT t.artist FROM tracks t WHERE t.id = ?1 AND ", counts!("t")))?;
        for track in played.keys().chain(&kept) {
            if let Some(artist) = stmt.query_row([track], |row| row.get::<_, Option<String>>(0)).optional()?.flatten() {
                artists.insert(name_key(&artist));
            }
        }
        artists.remove("");
        let mut stmt = self.db.prepare(concat!(
            "SELECT t.id, COALESCE(t.artist, ''), COALESCE(f.attempts, 0), t.reachable = 1
             FROM tracks t LEFT JOIN sonic_failures f ON f.track_id = t.id AND f.model = ?1 AND f.version = ?2 AND ", same_file!("f", "t"), "
             WHERE t.present = 1 AND (t.reachable = 1 OR NOT ?5)
               AND t.source_id IN (SELECT id FROM sources WHERE kind = 'local')
               AND COALESCE(f.attempts, 0) < ?4
               AND NOT EXISTS (SELECT 1 FROM sonic_results r INDEXED BY sonic_results_scores WHERE r.track_id = t.id AND r.model = ?1 AND r.version = ?2 AND ", same_music!("r", "t"), ")
               AND (?3 IS NULL OR substr(t.external_id, 1, length(?3)) = ?3)"))?;
        let mut waiting = Vec::new();
        let rows = stmt.query_map(params![model.name, model.version, under, ATTEMPTS, reachable], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?, row.get(3)?))
        })?;
        for row in rows {
            let (track, artist, attempts, reachable) = row?;
            let artist = name_key(&artist);
            let plays = played.get(&track).copied().unwrap_or(0);
            let group: u8 = if plays > 0 {
                0
            } else if kept.contains(&track) {
                1
            } else if artists.contains(&artist) {
                2
            } else if scope.only_played {
                continue;
            } else {
                3
            };
            let left = Left { track, reachable, failed: attempts > 0 };
            waiting.push((if left.failed { 4 } else { group }, Reverse(plays), track, artist, left));
        }
        waiting.sort_unstable_by_key(|(group, plays, track, ..)| (*group, *plays, *track));
        // Which of its artist's tracks each one is, in that order.
        let mut turns: HashMap<(u8, String), usize> = HashMap::new();
        let mut ordered: Vec<_> = waiting
            .into_iter()
            .map(|(group, plays, track, artist, left)| {
                let turn = turns.entry((group, artist)).or_default();
                *turn += 1;
                ((group, *turn, plays, track), left)
            })
            .collect();
        ordered.sort_unstable_by_key(|(place, _)| *place);
        Ok(ordered.into_iter().map(|(_, left)| left).collect())
    }

    /// The file a track has now, or `None` when it cannot play.
    pub fn sonic_waiting(&self, track: i64) -> rusqlite::Result<Option<Waiting>> {
        self.db.prepare_cached(concat!(
            "SELECT t.id, t.title, t.external_id, COALESCE(sf.container, t.external_id), COALESCE(t.duration_ms, 0), COALESCE(sf.size, 0)
             FROM tracks t LEFT JOIN scanned_files sf ON sf.path = t.external_id WHERE t.id = ?1 AND ", playable!("t")))?
            .query_row([track], |row| Ok(Waiting {
                id: row.get(0)?, title: row.get(1)?, path: row.get(2)?, file: row.get(3)?, duration_ms: row.get(4)?, size: row.get(5)?,
            })).optional()
    }

    /// Writes down that a track failed. Failures with another file do not
    /// count for this one.
    pub fn save_sonic_failure(&self, track: &Waiting, model: &Model, failure: Failure, reason: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO sonic_failures (track_id, model, version, duration_ms, size, class, attempts, reason, failed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8)
             ON CONFLICT (track_id, model, version) DO UPDATE SET
                 attempts = CASE WHEN duration_ms = excluded.duration_ms AND size = excluded.size THEN attempts + 1 ELSE 1 END,
                 duration_ms = excluded.duration_ms, size = excluded.size, class = excluded.class,
                 reason = excluded.reason, failed_at = excluded.failed_at",
            params![track.id, model.name, model.version, track.duration_ms, track.size, failure.key(), reason, now_unix()])?;
        Ok(())
    }

    /// How far `model` is, or how much there is when none has heard a track.
    pub fn sonic_counts(&self, model: Option<&Model>) -> rusqlite::Result<Counts> {
        let one = |sql: &str, args: &[&dyn rusqlite::ToSql]| self.db.query_row(sql, args, |row| row.get::<_, i64>(0)).map(|n| n as usize);
        let mut counts = Counts {
            total: one(concat!("SELECT count(*) FROM tracks t WHERE ", playable!("t")), &[])?,
            played: one(concat!("SELECT count(*) FROM track_rollup p CROSS JOIN tracks t ON t.id = p.track_id WHERE p.plays > 0 AND ", playable!("t")), &[])?,
            on_servers: one("SELECT count(*) FROM tracks t WHERE t.present = 1 AND t.source_id IN (SELECT id FROM sources WHERE kind = 'server' AND enabled = 1)", &[])?,
            ..Counts::default()
        };
        if let Some(model) = model {
            counts.given_up = one(concat!("SELECT count(*) FROM sonic_failures f CROSS JOIN tracks t ON t.id = f.track_id
                WHERE f.model = ?1 AND f.version = ?2 AND f.attempts >= ?3 AND ", playable!("t"), " AND ", same_file!("f", "t")),
                &[&model.name, &model.version, &ATTEMPTS])?;
            counts.done = self.sonic_count(model)? + counts.given_up;
            counts.played_done = one(concat!("SELECT count(*) FROM track_rollup p CROSS JOIN tracks t ON t.id = p.track_id WHERE p.plays > 0 AND ", playable!("t"), "
                AND (EXISTS (SELECT 1 FROM sonic_results r INDEXED BY sonic_results_scores WHERE r.track_id = t.id AND r.model = ?1 AND r.version = ?2 AND ", same_music!("r", "t"), ")
                  OR EXISTS (SELECT 1 FROM sonic_failures f WHERE f.track_id = t.id AND f.model = ?1 AND f.version = ?2 AND f.attempts >= ?3 AND ", same_file!("f", "t"), "))"),
                &[&model.name, &model.version, &ATTEMPTS])?;
        }
        Ok(counts)
    }
}
