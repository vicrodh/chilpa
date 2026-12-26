//! Local features supplied by an analyzer plugin, and the playlists made
//! from them, as they are kept. What goes in each is `chilpa-sonic`'s.

use super::{now_unix, row_to_track, Library, PlaylistEntry, StoredTrack};
use rusqlite::{params, OptionalExtension};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

pub const ANALYZER: &str = "app.chilpa.mood";
pub const VECTOR_LENGTH: usize = 1280;
/// Vectors read at a time.
const PAGE: usize = 1_000;

/// An analyzed track as the lists are made from it, without its vector.
#[derive(Clone, Debug)]
pub struct ScoredTrack {
    pub id: i64,
    pub source_id: i64,
    pub external_id: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: i64,
    pub isrc: Option<String>,
    pub recording_mbid: Option<String>,
    /// Bits a second of one channel, 0 when the file has no fixed depth: the
    /// more, the better the copy.
    pub quality: i64,
    pub plays: i64,
    /// Happy, sad, relaxed, aggressive, party and danceability.
    pub scores: [f32; 6],
}

impl ScoredTrack {
    /// Its artist as told apart from another's.
    pub fn artist_key(&self) -> String {
        artist_key(&self.artist)
    }
}

/// A list made from the analysis. `key` tells it from the others for good.
#[derive(Clone, Debug)]
pub struct GeneratedList {
    pub key: &'static str,
    pub name: String,
    pub entries: Vec<PlaylistEntry>,
}

impl Library {
    /// The tracks the analyzer has not heard, in the order it should: what
    /// the listener plays, then their favorites and what is in their
    /// playlists, then the rest by those artists, then everything else.
    /// Within each group the artists take turns, each with its most played
    /// first, so an early stop leaves a varied set and not one discography.
    pub fn tracks_pending_mood_under(&self, version: i64, folder: Option<&str>) -> rusqlite::Result<Vec<StoredTrack>> {
        let under = folder.map(super::browse::folder_prefix);
        let mut played: HashMap<i64, i64> = HashMap::new();
        let mut stmt = self.db.prepare("SELECT track_id, plays FROM track_rollup WHERE plays > 0")?;
        for row in stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))? {
            let (track, plays) = row?;
            played.insert(track, plays);
        }
        // The lists made from the analysis itself say nothing of the listener.
        let mut stmt = self.db.prepare(
            "SELECT track_id FROM track_favorites
             UNION
             SELECT e.track_id FROM playlist_tracks e JOIN playlists p ON p.id = e.playlist_id
             WHERE e.track_id IS NOT NULL AND substr(COALESCE(p.external_id, ''), 1, length(?1)) <> ?1",
        )?;
        let kept: HashSet<i64> = stmt.query_map([ANALYZER], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        // Their artists, from every copy the listener plays or keeps, on this
        // computer or on a server, analyzed or not.
        let mut artists: HashSet<String> = HashSet::new();
        let mut stmt = self.db.prepare("SELECT artist FROM tracks WHERE id = ?1")?;
        for track in played.keys().chain(&kept) {
            if let Some(artist) = stmt.query_row([track], |row| row.get::<_, String>(0)).optional()? {
                artists.insert(artist_key(&artist));
            }
        }
        artists.remove("");
        let mut stmt = self.db.prepare(
            "SELECT t.id, t.external_id, t.title, t.artist, COALESCE(a.title, ''),
                    t.track_number, t.duration_ms, (t.present = 1 AND t.reachable = 1)
             FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
             WHERE t.present = 1 AND t.reachable = 1
               AND t.source_id IN (SELECT id FROM sources WHERE kind = 'local')
               AND NOT EXISTS (SELECT 1 FROM mood_features f WHERE f.track_id = t.id
                               AND f.analyzer = ?1 AND f.version >= ?2)
               AND (?3 IS NULL OR substr(t.external_id, 1, length(?3)) = ?3)",
        )?;
        let mut waiting = Vec::new();
        for track in stmt.query_map(params![ANALYZER, version, under], row_to_track)? {
            let track = track?;
            let artist = artist_key(&track.artist);
            let plays = played.get(&track.id).copied().unwrap_or(0);
            let group = if plays > 0 {
                0
            } else if kept.contains(&track.id) {
                1
            } else if artists.contains(&artist) {
                2
            } else {
                3
            };
            waiting.push((group, Reverse(plays), track, artist));
        }
        waiting.sort_unstable_by_key(|(group, plays, track, _)| (*group, *plays, track.id));
        // Which of its artist's tracks each one is, in that order.
        let mut turns: HashMap<(u8, String), usize> = HashMap::new();
        let mut ordered: Vec<_> = waiting
            .into_iter()
            .map(|(group, plays, track, artist)| {
                let turn = turns.entry((group, artist)).or_default();
                *turn += 1;
                (group, *turn, plays, track)
            })
            .collect();
        ordered.sort_unstable_by_key(|(group, turn, plays, track)| (*group, *turn, *plays, track.id));
        Ok(ordered.into_iter().map(|(.., track)| track).collect())
    }

    pub fn save_mood_features(&self, track_id: i64, version: i64, scores: [f32; 6], embedding: &[f32]) -> rusqlite::Result<()> {
        if embedding.len() != VECTOR_LENGTH || !embedding.iter().all(|value| value.is_finite())
            || !scores.iter().all(|value| value.is_finite() && (0.0..=1.0).contains(value)) {
            return Err(rusqlite::Error::InvalidParameterName("invalid analyzer features".into()));
        }
        let bytes: Vec<u8> = embedding.iter().flat_map(|value| value.to_le_bytes()).collect();
        self.db.execute(
            "INSERT INTO mood_features
              (track_id, analyzer, version, mood_happy, mood_sad, mood_relaxed,
               mood_aggressive, mood_party, danceability, embedding, analyzed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(track_id, analyzer) DO UPDATE SET
               version = excluded.version, mood_happy = excluded.mood_happy,
               mood_sad = excluded.mood_sad, mood_relaxed = excluded.mood_relaxed,
               mood_aggressive = excluded.mood_aggressive, mood_party = excluded.mood_party,
               danceability = excluded.danceability, embedding = excluded.embedding,
               analyzed_at = excluded.analyzed_at",
            params![track_id, ANALYZER, version, scores[0], scores[1], scores[2],
                    scores[3], scores[4], scores[5], bytes, now_unix()],
        )?;
        Ok(())
    }

    /// What the analyzer heard in each local track that can play, analyzed
    /// with `version` or later. The vectors stay on disk.
    pub fn mood_scored(&self, version: i64) -> rusqlite::Result<Vec<ScoredTrack>> {
        let mut stmt = self.db.prepare(
            "SELECT t.id, t.source_id, t.external_id, t.title, t.artist, t.duration_ms, t.isrc, t.recording_mbid,
                    COALESCE(t.bit_depth, 0) * COALESCE(t.sample_rate_hz, 0), COALESCE(r.plays, 0),
                    f.mood_happy, f.mood_sad, f.mood_relaxed, f.mood_aggressive, f.mood_party, f.danceability
             FROM mood_features f JOIN tracks t ON t.id = f.track_id
             LEFT JOIN track_rollup r ON r.track_id = t.id
             WHERE f.analyzer = ?1 AND f.version >= ?2 AND t.present = 1 AND t.reachable = 1
               AND t.source_id IN (SELECT id FROM sources WHERE kind = 'local')
             ORDER BY t.id",
        )?;
        let rows = stmt.query_map(params![ANALYZER, version], |row| {
            Ok(ScoredTrack {
                id: row.get(0)?, source_id: row.get(1)?, external_id: row.get(2)?, title: row.get(3)?, artist: row.get(4)?,
                duration_ms: row.get(5)?, isrc: row.get(6)?, recording_mbid: row.get(7)?, quality: row.get(8)?, plays: row.get(9)?,
                scores: [row.get(10)?, row.get(11)?, row.get(12)?, row.get(13)?, row.get(14)?, row.get(15)?],
            })
        })?;
        rows.collect()
    }

    /// How close every track analyzed with `version` or later sits to each
    /// of `seeds`, from -1 to 1, by track id. One pass over the vectors, a
    /// page at a time; only the numbers are kept.
    pub fn mood_closeness(&self, version: i64, seeds: &[i64]) -> rusqlite::Result<Vec<HashMap<i64, f32>>> {
        let mut near = vec![HashMap::new(); seeds.len()];
        let mut centers = Vec::with_capacity(seeds.len());
        for seed in seeds {
            let bytes: Option<Vec<u8>> = self.db.query_row(
                "SELECT embedding FROM mood_features WHERE analyzer = ?1 AND version >= ?2 AND track_id = ?3",
                params![ANALYZER, version, seed], |row| row.get(0),
            ).optional()?;
            centers.push(bytes.as_deref().and_then(decode).and_then(normalized));
        }
        if centers.iter().all(Option::is_none) {
            return Ok(near);
        }
        let mut stmt = self.db.prepare(
            "SELECT track_id, embedding FROM mood_features
             WHERE analyzer = ?1 AND version >= ?2 AND track_id > ?3 ORDER BY track_id LIMIT ?4",
        )?;
        let mut after = 0;
        loop {
            let page = stmt.query_map(params![ANALYZER, version, after, PAGE as i64], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let Some((last, _)) = page.last() else { return Ok(near) };
            after = *last;
            for (track, bytes) in page {
                let Some(vector) = decode(&bytes).and_then(normalized) else { continue };
                for (centre, near) in centers.iter().zip(&mut near) {
                    if let Some(centre) = centre {
                        near.insert(track, dot(&vector, centre));
                    }
                }
            }
        }
    }

    /// Keeps the lists made from the analysis, each under the id it has, and
    /// says whether any is not what it was. One that comes empty empties the
    /// list it had and makes none. What is not in `lists` is not touched, nor
    /// is where the listener put a list that is already there.
    pub fn save_generated_lists(&self, lists: &[GeneratedList]) -> rusqlite::Result<bool> {
        let tx = self.own_transaction()?;
        let source = self.source_id("local", "default")?;
        let mut changed = false;
        for list in lists {
            let kept = format!("{ANALYZER}:{}", list.key);
            let there: Option<(i64, String)> = tx.query_row("SELECT id, name FROM playlists WHERE source_id = ?1 AND external_id = ?2",
                params![source, kept], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
            let id = match there {
                None if list.entries.is_empty() => continue,
                Some((id, name)) if name == list.name && self.holds(id, &list.entries)? => continue,
                Some((id, _)) => id,
                None => {
                    let id = self.create_playlist(source, &list.name, &kept)?;
                    self.move_playlist_to_folder(id, Some(self.mood_folder()?))?;
                    tx.execute("UPDATE playlists SET description = ?2 WHERE id = ?1", params![id, "Generated from local audio by the Mood plugin."])?;
                    id
                }
            };
            self.rename_playlist(id, &list.name)?;
            self.set_playlist_entries(id, &list.entries)?;
            changed = true;
        }
        tx.finish()?;
        Ok(changed)
    }

    /// Whether the playlist holds these tracks, in this order.
    fn holds(&self, playlist: i64, entries: &[PlaylistEntry]) -> rusqlite::Result<bool> {
        let mut stmt = self.db.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?;
        let held: Vec<Option<i64>> = stmt.query_map([playlist], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(held.iter().eq(entries.iter().map(|entry| &entry.track_id)))
    }

    fn mood_folder(&self) -> rusqlite::Result<i64> {
        match self.db.query_row("SELECT id FROM playlist_folders WHERE name = 'Mood' ORDER BY id LIMIT 1", [], |row| row.get(0)).optional()? {
            Some(id) => Ok(id),
            None => self.create_playlist_folder("Mood", "accent"),
        }
    }
}

/// An artist's name as told apart from another's.
fn artist_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// A stored vector, or `None` when it is not one of ours.
pub(crate) fn decode(bytes: &[u8]) -> Option<Vec<f32>> {
    (bytes.len() == VECTOR_LENGTH * 4).then(|| bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

pub(crate) fn normalized(mut vector: Vec<f32>) -> Option<Vec<f32>> {
    let norm = dot(&vector, &vector).sqrt();
    if !norm.is_finite() || norm <= f32::EPSILON {
        return None;
    }
    vector.iter_mut().for_each(|v| *v /= norm);
    Some(vector)
}

pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let lib = Library::in_memory().unwrap();
        let local = lib.source_id("local", "default").unwrap();
        let remote = lib.source_id("remote", "account").unwrap();
        for id in 1..=8 {
            let source = if id == 8 { remote } else { local };
            let artist = if id <= 5 { "First" } else { "Second" };
            lib.db.execute(
                "INSERT INTO tracks (id, source_id, external_id, title, artist, added_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1)",
                params![id, source, format!("/music/{id}.flac"), format!("Track {id}"), artist],
            ).unwrap();
        }
        lib.db.execute("INSERT INTO track_rollup (track_id, plays) VALUES (1, 12), (6, 8)", []).unwrap();
        lib
    }

    #[test]
    fn pending_tracks_respect_folder_version_and_local_files() {
        let lib = library();
        assert_eq!(lib.tracks_pending_mood_under(1, Some("/music")).unwrap().len(), 7);
        let vector = vec![1.0; VECTOR_LENGTH];
        lib.save_mood_features(1, 1, [0.5; 6], &vector).unwrap();
        assert_eq!(lib.tracks_pending_mood_under(1, None).unwrap().len(), 6);
        assert_eq!(lib.tracks_pending_mood_under(2, None).unwrap().len(), 7);
        assert!(lib.tracks_pending_mood_under(1, Some("/mus")).unwrap().is_empty());
        assert!(lib.save_mood_features(2, 1, [0.5; 6], &vector[..1]).is_err());
    }

    /// Ten local tracks by the artists given, in id order.
    fn by(artists: [&str; 10]) -> Library {
        let lib = Library::in_memory().unwrap();
        let local = lib.source_id("local", "default").unwrap();
        for (at, artist) in artists.iter().enumerate() {
            lib.db.execute(
                "INSERT INTO tracks (id, source_id, external_id, title, artist, added_at) VALUES (?1, ?2, ?3, ?3, ?4, 1)",
                params![at as i64 + 1, local, format!("/music/{}.flac", at + 1), artist],
            ).unwrap();
        }
        lib
    }

    fn pending(lib: &Library) -> Vec<i64> {
        lib.tracks_pending_mood_under(1, None).unwrap().into_iter().map(|track| track.id).collect()
    }

    #[test]
    fn what_is_played_is_analyzed_first_and_its_artists_take_turns() {
        let lib = by(["Z", "A", "A", "A", "B", "B", "C", "", "a ", ""]);
        lib.db.execute("INSERT INTO track_rollup (track_id, plays) VALUES (2, 9), (3, 30), (4, 20), (5, 5), (6, 7), (1, 0)", []).unwrap();
        assert_eq!(pending(&lib), [3, 6, 4, 5, 2, 9, 1, 7, 8, 10],
            "played with the artists in turns, then the rest of those artists, then the others");
        assert_eq!(pending(&lib), pending(&lib));
    }

    #[test]
    fn favorites_and_playlists_come_after_what_is_played_and_generated_lists_do_not_count() {
        let lib = by(["Z", "Y", "X", "X", "W", "V", "U", "Y", "W", "Z"]);
        let local = lib.source_id("local", "default").unwrap();
        let entry = |id: i64| PlaylistEntry { track_id: Some(id), source_id: Some(local), external_id: String::new() };
        lib.db.execute("INSERT INTO track_rollup (track_id, plays) VALUES (7, 1)", []).unwrap();
        lib.db.execute("INSERT INTO track_favorites (track_id, added_at) VALUES (4, 1)", []).unwrap();
        let mine = lib.create_playlist(local, "Mine", "").unwrap();
        lib.set_playlist_entries(mine, &[entry(9)]).unwrap();
        let generated = lib.create_playlist(local, "Calm", &format!("{ANALYZER}:calm")).unwrap();
        lib.set_playlist_entries(generated, &[entry(10)]).unwrap();
        assert_eq!(pending(&lib), [7, 4, 9, 3, 5, 1, 2, 6, 8, 10],
            "played, kept, the artists of both, the rest: the generated list moves nothing up");
    }

    #[test]
    fn generated_lists_keep_their_ids_and_leave_the_others_alone() {
        let lib = library();
        let local = lib.source_id("local", "default").unwrap();
        let entries = |ids: &[i64]| ids.iter().map(|id| PlaylistEntry { track_id: Some(*id), source_id: Some(local), external_id: format!("/music/{id}.flac") }).collect::<Vec<_>>();
        let list = |key, name: &str, ids: &[i64]| GeneratedList { key, name: name.into(), entries: entries(ids) };
        let manual = lib.create_playlist(local, "Calm", "").unwrap();
        lib.set_playlist_entries(manual, &entries(&[7])).unwrap();
        assert!(lib.save_generated_lists(&[list("calm", "Calm", &[1, 2]), list("happy", "Happy", &[3]), list("party", "Party", &[])]).unwrap());
        let shown = |lib: &Library| {
            let mut all: Vec<_> = lib.playlists().unwrap().into_iter().map(|p| (p.id, p.name, p.track_count, p.folder_id.is_some())).collect();
            all.sort();
            all
        };
        let first = shown(&lib);
        let (calm, happy) = (manual + 1, manual + 2);
        assert_eq!(first, [(manual, "Calm".into(), 1, false), (calm, "Calm".into(), 2, true), (happy, "Happy".into(), 1, true)],
            "a mood with nothing makes no list");
        assert!(!lib.save_generated_lists(&[list("calm", "Calm", &[1, 2]), list("happy", "Happy", &[3])]).unwrap(), "nothing changed");
        lib.move_playlist_to_folder(calm, None).unwrap();
        assert!(lib.save_generated_lists(&[list("calm", "Calm", &[2, 1]), list("happy", "Happy", &[])]).unwrap());
        assert_eq!(shown(&lib), [(manual, "Calm".into(), 1, false), (calm, "Calm".into(), 2, false), (happy, "Happy".into(), 0, true)],
            "one with nothing left is emptied under its id, and one the listener moved stays there");
    }

    #[test]
    fn closeness_is_read_from_vectors_of_the_same_version_only() {
        let lib = library();
        let vector = |x: f32, y: f32| { let mut v = vec![0.0; VECTOR_LENGTH]; v[0] = x; v[1] = y; v };
        lib.save_mood_features(1, 2, [0.5; 6], &vector(2.0, 0.0)).unwrap();
        lib.save_mood_features(2, 2, [0.5; 6], &vector(3.0, 3.0)).unwrap();
        lib.save_mood_features(3, 1, [0.5; 6], &vector(1.0, 0.0)).unwrap();
        lib.save_mood_features(4, 2, [0.5; 6], &vector(0.0, 0.0)).unwrap();
        let near = lib.mood_closeness(2, &[1, 6]).unwrap();
        assert!((near[0][&1] - 1.0).abs() < 1e-5 && (near[0][&2] - 0.5f32.sqrt()).abs() < 1e-5);
        assert_eq!((near[0].len(), near[1].len()), (2, 0), "another version, an empty vector and a seed without one");
        assert_eq!(lib.mood_scored(2).unwrap().iter().map(|track| track.id).collect::<Vec<_>>(), [1, 2, 4]);
    }
}
