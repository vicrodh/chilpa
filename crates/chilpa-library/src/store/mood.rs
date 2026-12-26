//! Local features supplied by an analyzer plugin, and the playlists built
//! from those features when the user runs Mood generation.

use super::{now_unix, row_to_track, Library, PlaylistEntry, StoredTrack};
use rusqlite::{params, OptionalExtension};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

pub const ANALYZER: &str = "app.chilpa.mood";
pub const VECTOR_LENGTH: usize = 1280;
const TRACKS_PER_LIST: usize = 25;
const TRACKS_PER_ARTIST: usize = 4;

#[derive(Clone, Debug)]
pub struct MoodTrack {
    pub id: i64,
    pub source_id: i64,
    pub external_id: String,
    pub title: String,
    pub artist: String,
    pub plays: i64,
    pub scores: [f32; 6],
    pub embedding: Vec<f32>,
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
        let mut bytes = Vec::with_capacity(VECTOR_LENGTH * 4);
        for value in embedding { bytes.extend_from_slice(&value.to_le_bytes()); }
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

    pub fn mood_tracks(&self, version: i64) -> rusqlite::Result<Vec<MoodTrack>> {
        let mut stmt = self.db.prepare(
            "SELECT t.id, t.source_id, t.external_id, t.title, t.artist,
                    COALESCE(r.plays, 0), f.mood_happy, f.mood_sad, f.mood_relaxed,
                    f.mood_aggressive, f.mood_party, f.danceability, f.embedding
             FROM mood_features f JOIN tracks t ON t.id = f.track_id
             LEFT JOIN track_rollup r ON r.track_id = t.id
             WHERE f.analyzer = ?1 AND f.version >= ?2 AND t.present = 1 AND t.reachable = 1
               AND t.source_id IN (SELECT id FROM sources WHERE kind = 'local')",
        )?;
        let rows = stmt.query_map(params![ANALYZER, version], |row| {
            let bytes: Vec<u8> = row.get(12)?;
            if bytes.len() != VECTOR_LENGTH * 4 {
                return Err(rusqlite::Error::InvalidColumnType(12, "embedding".into(), rusqlite::types::Type::Blob));
            }
            let embedding = bytes.chunks_exact(4).map(|part| f32::from_le_bytes(part.try_into().unwrap())).collect();
            Ok(MoodTrack { id: row.get(0)?, source_id: row.get(1)?, external_id: row.get(2)?,
                title: row.get(3)?, artist: row.get(4)?, plays: row.get(5)?,
                scores: [row.get(6)?, row.get(7)?, row.get(8)?, row.get(9)?, row.get(10)?, row.get(11)?],
                embedding })
        })?;
        rows.collect()
    }

    /// Rebuild generated lists without changing their IDs or any hand-made list.
    pub fn rebuild_mood_playlists(&self, version: i64) -> rusqlite::Result<usize> {
        let tracks = self.mood_tracks(version)?;
        if tracks.is_empty() { return Ok(0); }
        let folder = match self.db.query_row(
            "SELECT id FROM playlist_folders WHERE name = 'Mood' ORDER BY id LIMIT 1", [], |row| row.get::<_, i64>(0)).optional()? {
            Some(id) => id,
            None => self.create_playlist_folder("Mood", "accent")?,
        };
        let source = self.source_id("local", "default")?;
        let mut lists: Vec<(&str, String, Vec<&MoodTrack>)> = vec![
            ("calm", "Calm".into(), ranked(&tracks, |track| track.scores[2])),
            ("melancholy", "Melancholy".into(), ranked(&tracks, |track| track.scores[1])),
            ("happy", "Happy".into(), ranked(&tracks, |track| track.scores[0])),
            ("party", "Party".into(), ranked(&tracks, |track| (track.scores[4] + track.scores[5]) * 0.5)),
            ("aggressive", "Aggressive".into(), ranked(&tracks, |track| track.scores[3])),
        ];
        let mut seeds: Vec<&MoodTrack> = tracks.iter().filter(|track| track.plays > 0).collect();
        seeds.sort_by(|a, b| b.plays.cmp(&a.plays).then(a.id.cmp(&b.id)));
        for (position, seed) in seeds.into_iter().take(2).enumerate() {
            lists.push((if position == 0 { "like-1" } else { "like-2" },
                        format!("Like {}", seed.title), similar(&tracks, seed)));
        }
        for (key, name, selected) in &lists {
            let id = self.create_playlist(source, name, &format!("{ANALYZER}:{key}"))?;
            self.move_playlist_to_folder(id, Some(folder))?;
            self.db.execute("UPDATE playlists SET description = ?2 WHERE id = ?1",
                params![id, "Generated from local audio by the Mood plugin."])?;
            let entries = selected.iter().map(|track| PlaylistEntry { track_id: Some(track.id),
                source_id: Some(track.source_id), external_id: track.external_id.clone() }).collect::<Vec<_>>();
            self.set_playlist_entries(id, &entries)?;
        }
        Ok(lists.len())
    }
}

/// An artist's name as told apart from another's.
fn artist_key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn capped<'a>(ordered: impl IntoIterator<Item = &'a MoodTrack>) -> Vec<&'a MoodTrack> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut selected = Vec::new();
    for track in ordered {
        let count = counts.entry(track.artist.to_lowercase()).or_default();
        if *count >= TRACKS_PER_ARTIST { continue; }
        *count += 1;
        selected.push(track);
        if selected.len() == TRACKS_PER_LIST { break; }
    }
    selected
}

fn ranked(tracks: &[MoodTrack], score: impl Fn(&MoodTrack) -> f32) -> Vec<&MoodTrack> {
    let mut ordered = tracks.iter().collect::<Vec<_>>();
    ordered.sort_by(|a, b| score(b).total_cmp(&score(a)).then(a.id.cmp(&b.id)));
    capped(ordered)
}

fn similar<'a>(tracks: &'a [MoodTrack], seed: &'a MoodTrack) -> Vec<&'a MoodTrack> {
    let norm = |values: &[f32]| values.iter().map(|value| value * value).sum::<f32>().sqrt();
    let seed_norm = norm(&seed.embedding);
    let mut ordered = tracks.iter().filter(|track| track.id != seed.id).collect::<Vec<_>>();
    ordered.sort_by(|a, b| {
        let cosine = |track: &MoodTrack| {
            let denominator = norm(&track.embedding) * seed_norm;
            if denominator <= f32::EPSILON { return -1.0; }
            track.embedding.iter().zip(&seed.embedding).map(|(x, y)| x * y).sum::<f32>() / denominator
        };
        cosine(b).total_cmp(&cosine(a)).then(a.id.cmp(&b.id))
    });
    capped(std::iter::once(seed).chain(ordered))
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
    fn generated_playlists_keep_ids_and_do_not_replace_manual_lists() {
        let lib = library();
        let local = lib.source_id("local", "default").unwrap();
        let manual = lib.create_playlist(local, "My Mood", "").unwrap();
        for id in 1..=7 {
            let mut vector = vec![0.0; VECTOR_LENGTH];
            vector[id as usize] = 1.0;
            lib.save_mood_features(id, 1, [id as f32 / 10.0; 6], &vector).unwrap();
        }
        assert_eq!(lib.rebuild_mood_playlists(1).unwrap(), 7);
        // I exercise a changed recency order without depending on a clock boundary.
        lib.db.execute("UPDATE playlists SET updated_at = id WHERE external_id LIKE ?1",
            params![format!("{ANALYZER}:%")]).unwrap();
        let first = lib.playlists().unwrap();
        let generated = first.iter().filter(|item| item.external_id.starts_with(ANALYZER)).collect::<Vec<_>>();
        assert_eq!(generated.len(), 7);
        assert!(generated.iter().all(|item| item.folder_id.is_some()));
        let calm = generated.iter().find(|item| item.name == "Calm").unwrap();
        let mut stmt = lib.db.prepare("SELECT t.artist FROM playlist_tracks p JOIN tracks t ON t.id = p.track_id
                                      WHERE p.playlist_id = ?1 ORDER BY p.position").unwrap();
        let artists = stmt.query_map(params![calm.id], |row| row.get::<_, String>(0)).unwrap()
            .collect::<rusqlite::Result<Vec<_>>>().unwrap();
        assert_eq!(artists.iter().filter(|artist| *artist == "First").count(), 4);
        let identities = generated.iter().map(|item| (item.external_id.clone(), item.id))
            .collect::<std::collections::BTreeMap<_, _>>();
        lib.rebuild_mood_playlists(1).unwrap();
        let second = lib.playlists().unwrap();
        assert_eq!(second.iter().filter(|item| item.external_id.starts_with(ANALYZER))
                   .map(|item| (item.external_id.clone(), item.id)).collect::<std::collections::BTreeMap<_, _>>(), identities);
        assert!(second.iter().any(|item| item.id == manual && item.name == "My Mood"));
    }
}
