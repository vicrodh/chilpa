//! Every result of a model for an answer somebody waits for: read by several
//! threads and as it was kept. Whether the track still is what was heard is
//! told from the recordings, which whoever asks has read as well, and not by
//! joining every row with its track.

use super::{same_music, vector, Library, Model, Scored, VECTOR_LENGTH};
use crate::store::recordings::Recordings;
use rusqlite::{params, OptionalExtension};

/// What a result was heard in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeardIn {
    pub track: i64,
    pub duration_ms: i64,
}

impl Library {
    /// The scores of every result, by track id.
    pub fn sonic_scores_at_once(&self, model: &Model) -> rusqlite::Result<Vec<(HeardIn, [f32; 6])>> {
        let parts = self.in_parts("tracks", |library, ids| {
            let mut stmt = library.db.prepare(
                "SELECT track_id, duration_ms, happy, sad, relaxed, aggressive, party, danceability FROM sonic_results INDEXED BY sonic_results_scores
                 WHERE track_id BETWEEN ?3 AND ?4 AND model = ?1 AND version = ?2 ORDER BY track_id")?;
            let rows = stmt.query_map(params![model.name, model.version, ids.start(), ids.end()], |row| {
                let scores = [row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?];
                Ok((HeardIn { track: row.get(0)?, duration_ms: row.get(1)? }, scores))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        Ok(parts.concat())
    }

    /// Hands every vector to `take`, one at a time and of length one. Each
    /// thread takes some of them into a `T` of its own.
    pub fn sonic_vectors_at_once<T: Default + Send>(&self, model: &Model, take: impl Fn(&mut T, HeardIn, &[f32]) + Sync) -> rusqlite::Result<Vec<T>> {
        self.in_parts("sonic_results", |library, rows| {
            // In the order they are on the disk.
            let mut stmt = library.db.prepare(
                "SELECT track_id, duration_ms, embedding FROM sonic_results NOT INDEXED WHERE rowid BETWEEN ?3 AND ?4 AND model = ?1 AND version = ?2")?;
            let mut rows = stmt.query(params![model.name, model.version, rows.start(), rows.end()])?;
            let mut unit = Vec::with_capacity(VECTOR_LENGTH);
            let mut taken = T::default();
            while let Some(row) = rows.next()? {
                if vector::unit_into(row.get_ref(2)?.as_blob()?, &mut unit) {
                    take(&mut taken, HeardIn { track: row.get(0)?, duration_ms: row.get(1)? }, &unit);
                }
            }
            Ok(taken)
        })
    }

    /// Whether the track can play and has the music that was heard, as
    /// `same_music` says.
    pub fn sonic_still(&self, model: &Model, heard: HeardIn, recordings: &Recordings) -> rusqlite::Result<bool> {
        let Some(copy) = recordings.copy(heard.track).filter(|copy| copy.playable_here) else { return Ok(false) };
        if heard.duration_ms > 0 && copy.duration_ms > 0 {
            return Ok((heard.duration_ms - i64::from(copy.duration_ms)).abs() <= 1_000);
        }
        let same = self.db.prepare_cached(concat!("SELECT ", same_music!("r", "t"), " FROM sonic_results r JOIN tracks t ON t.id = r.track_id
            WHERE r.track_id = ?1 AND r.model = ?2 AND r.version = ?3"))?
            .query_row(params![heard.track, model.name, model.version], |row| row.get(0)).optional()?;
        Ok(same.unwrap_or(false))
    }

    /// The scores of the tracks that can play, the same as `sonic_scored`.
    pub fn sonic_scored_still(&self, model: &Model, scores: Vec<(HeardIn, [f32; 6])>, recordings: &Recordings) -> rusqlite::Result<Vec<Scored>> {
        let mut scored = Vec::with_capacity(scores.len());
        for (heard, scores) in scores {
            if self.sonic_still(model, heard, recordings)? {
                scored.push(Scored { track: heard.track, scores });
            }
        }
        Ok(scored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A track for each way a result can be of what is not there any more.
    #[test]
    fn it_is_the_same_as_joining_each_with_its_track() {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::open(&folder.path().join("library.db")).unwrap();
        let local = library.source_id("local", "default").unwrap();
        let model = Model::new("model", 1);
        // The last id makes it large enough for the threads.
        for (at, id) in (1..=9).chain([90_000]).enumerate() {
            library.db.execute("INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, '/m/' || ?1, 'T' || ?1, 'A', ?3, 1)",
                params![id, local, if id > 6 && id < 10 { 0 } else { 60_000 }]).unwrap();
            library.db.execute("INSERT INTO scanned_files (root_id, path, mtime, size, track_id, scanned_at) VALUES (1, '/m/' || ?1, 1, 500, ?1, 1)", [id]).ok();
            let mut vector = vec![0.5; VECTOR_LENGTH];
            vector[at] = 1.0;
            assert!(library.hear_now(id, &model, [at as f32 / 10.0; 6], &vector).unwrap());
        }
        library.db.execute_batch(
            "UPDATE tracks SET duration_ms = 61000 WHERE id = 2; UPDATE tracks SET duration_ms = 61001 WHERE id = 3;
             UPDATE tracks SET reachable = 0 WHERE id = 4; UPDATE tracks SET present = 0 WHERE id = 5; UPDATE tracks SET duration_ms = 0 WHERE id = 6;
             UPDATE scanned_files SET size = 501 WHERE track_id IN (1, 8)").unwrap();
        let recordings = library.recordings().unwrap();
        let slow = library.sonic_scored(&model).unwrap();
        let fast = library.sonic_scored_still(&model, library.sonic_scores_at_once(&model).unwrap(), &recordings).unwrap();
        let told = |scored: &[Scored]| scored.iter().map(|scored| (scored.track, scored.scores)).collect::<Vec<_>>();
        assert_eq!(told(&fast), told(&slow));
        assert!(!told(&slow).iter().any(|(track, _)| [3, 4, 5].contains(track)) && slow.len() > 4);
        let mut slow = Vec::new();
        library.sonic_vectors(&model, |track, vector| slow.push((track, vector.to_vec()))).unwrap();
        let parts = library.sonic_vectors_at_once(&model, |taken: &mut Vec<(HeardIn, Vec<f32>)>, heard, vector| taken.push((heard, vector.to_vec()))).unwrap();
        let fast: Vec<_> = parts.into_iter().flatten().filter(|(heard, _)| library.sonic_still(&model, *heard, &recordings).unwrap()).map(|(heard, vector)| (heard.track, vector)).collect();
        assert_eq!(fast, slow);
    }
}
