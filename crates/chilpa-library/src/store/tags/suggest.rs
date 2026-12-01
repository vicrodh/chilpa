//! Tags offered to the listener, never put on anything until accepted.
//!
//! Three kinds, worked out when asked for and not stored: the analyzer's
//! scores turned into Chilpa's mood words, tracks that sound like the ones
//! the listener gave a tag, and another copy of a recording that carries a
//! tag. Only the ones turned down are kept (`tag_dismissed`), so they do not
//! come back.

use super::{marks, TAGGED};
use crate::store::mood::{ANALYZER, VECTOR_LENGTH};
use crate::store::query::Node;
use crate::store::{now_unix, Library};
use rusqlite::{params, params_from_iter};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

/// Chilpa's mood words: the key kept in `tags.word_key`, the name in
/// English (shown translated) and the score it reads. `mood.party` reads
/// party and danceability together.
pub const MOOD_WORDS: [(&str, &str, usize); 5] = [
    ("mood.relaxed", "Relaxed", 2),
    ("mood.happy", "Happy", 0),
    ("mood.sad", "Melancholic", 1),
    ("mood.party", "Party", 4),
    ("mood.aggressive", "Intense", 3),
];

/// No score below this is a suggestion, however the library is spread.
const FLOOR: f32 = 0.6;
/// Within a library, only the top 15 % of a score is offered.
const PERCENTILE: f32 = 0.85;
/// Fewer analyzed tracks with a tag than this teach nothing about it.
const MIN_MEMBERS: usize = 5;
/// The most tracks offered per tag for "sounds like".
const PER_TAG: usize = 25;

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    /// `mood.relaxed`-style vocabulary key, or `tag:<id>`.
    pub tag_key: String,
    /// `mood`, `similar` or `recording`.
    pub reason: &'static str,
    pub track: i64,
    pub score: f32,
}

fn score_of(scores: &[f32; 6], index: usize) -> f32 {
    if index == 4 { (scores[4] + scores[5]) / 2.0 } else { scores[index] }
}

/// The mood words each analyzed track earns. `already` holds, per
/// vocabulary key, the tracks that carry that word now.
pub fn mood_suggestions(scores: &[(i64, [f32; 6])], already: &HashMap<String, HashSet<i64>>) -> Vec<Suggestion> {
    let mut out = Vec::new();
    if scores.is_empty() {
        return out;
    }
    for (key, _, index) in MOOD_WORDS {
        let mut values: Vec<f32> = scores.iter().map(|(_, s)| score_of(s, index)).collect();
        values.sort_by(f32::total_cmp);
        let at = ((values.len() - 1) as f32 * PERCENTILE).round() as usize;
        let threshold = values[at].max(FLOOR);
        let have = already.get(key);
        for (track, s) in scores {
            let value = score_of(s, index);
            if value >= threshold && !have.is_some_and(|tracks| tracks.contains(track)) {
                out.push(Suggestion { tag_key: key.to_string(), reason: "mood", track: *track, score: value });
            }
        }
    }
    out
}

fn decode(bytes: &[u8]) -> Option<Vec<f32>> {
    (bytes.len() == VECTOR_LENGTH * 4).then(|| bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

fn normalized(mut vector: Vec<f32>) -> Option<Vec<f32>> {
    let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !norm.is_finite() || norm <= f32::EPSILON {
        return None;
    }
    vector.iter_mut().for_each(|v| *v /= norm);
    Some(vector)
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// A tag's centre and how close its own tracks sit to it.
struct Centre {
    tag: i64,
    vector: Vec<f32>,
    members: HashSet<i64>,
    threshold: f32,
    best: BinaryHeap<Reverse<(Ordered, i64)>>,
}

#[derive(Clone, Copy)]
struct Ordered(f32);
impl PartialEq for Ordered {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Ordered {}
impl PartialOrd for Ordered {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Ordered {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl Library {
    /// Every analyzed track that is in the library, with its six scores in
    /// the order `mood_tracks` uses.
    pub fn mood_scores(&self) -> rusqlite::Result<Vec<(i64, [f32; 6])>> {
        let mut stmt = self.db.prepare(
            "SELECT f.track_id, f.mood_happy, f.mood_sad, f.mood_relaxed, f.mood_aggressive, f.mood_party, f.danceability
             FROM mood_features f JOIN tracks t ON t.id = f.track_id AND t.present = 1
             WHERE f.analyzer = ?1 ORDER BY f.track_id",
        )?;
        let rows = stmt.query_map([ANALYZER], |r| {
            Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?]))
        })?;
        rows.collect()
    }

    /// How many tracks in the library the analyzer has read.
    pub fn mood_analyzed_count(&self) -> rusqlite::Result<i64> {
        self.db.query_row(
            "SELECT count(*) FROM mood_features f JOIN tracks t ON t.id = f.track_id AND t.present = 1 WHERE f.analyzer = ?1",
            [ANALYZER],
            |r| r.get(0),
        )
    }

    /// One page of analyzed vectors, by track id after `after`.
    pub fn mood_vectors_after(&self, after: i64, limit: usize) -> rusqlite::Result<Vec<(i64, Vec<f32>)>> {
        let mut stmt = self.db.prepare(
            "SELECT f.track_id, f.embedding FROM mood_features f JOIN tracks t ON t.id = f.track_id AND t.present = 1
             WHERE f.analyzer = ?1 AND f.track_id > ?2 ORDER BY f.track_id LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![ANALYZER, after, limit as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (track, bytes) = row?;
            if let Some(vector) = decode(&bytes) {
                out.push((track, vector));
            }
        }
        Ok(out)
    }

    /// The tracks, their own or through their record, that carry each tag.
    pub fn tag_members(&self, tags: &[i64]) -> rusqlite::Result<HashMap<i64, HashSet<i64>>> {
        let mut out: HashMap<i64, HashSet<i64>> = HashMap::new();
        if tags.is_empty() {
            return Ok(out);
        }
        let mut stmt = self.db.prepare(&format!("SELECT tag_id, track_id FROM ({TAGGED}) WHERE tag_id IN ({})", marks(tags.len())))?;
        for row in stmt.query_map(params_from_iter(tags), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (tag, track) = row?;
            out.entry(tag).or_default().insert(track);
        }
        Ok(out)
    }

    /// Up to `PER_TAG` analyzed tracks per tag that sound like the ones
    /// carrying it. One pass over the vectors, `page` at a time, whatever
    /// the number of tags: the memory in flight is one page plus a
    /// `PER_TAG` heap per tag.
    pub fn similar_suggestions(&self, tags: &[i64], page: usize) -> rusqlite::Result<Vec<Suggestion>> {
        let members = self.tag_members(tags)?;
        let mut centers: Vec<Centre> = Vec::new();
        for tag in tags {
            let Some(own) = members.get(tag) else { continue };
            let wanted: Vec<i64> = own.iter().copied().collect();
            let mut vectors: Vec<Vec<f32>> = Vec::new();
            for chunk in wanted.chunks(500) {
                let mut stmt = self.db.prepare(&format!(
                    "SELECT embedding FROM mood_features WHERE analyzer = ? AND track_id IN ({})", marks(chunk.len())
                ))?;
                let mut args: Vec<rusqlite::types::Value> = vec![ANALYZER.to_string().into()];
                args.extend(chunk.iter().map(|id| rusqlite::types::Value::Integer(*id)));
                for bytes in stmt.query_map(params_from_iter(args), |r| r.get::<_, Vec<u8>>(0))? {
                    if let Some(vector) = decode(&bytes?).and_then(normalized) {
                        vectors.push(vector);
                    }
                }
            }
            if vectors.len() < MIN_MEMBERS {
                continue;
            }
            let mut sum = vec![0.0f32; VECTOR_LENGTH];
            for vector in &vectors {
                sum.iter_mut().zip(vector).for_each(|(s, v)| *s += v);
            }
            let Some(centre) = normalized(sum) else { continue };
            let closeness: Vec<f32> = vectors.iter().map(|v| dot(v, &centre)).collect();
            let mean = closeness.iter().sum::<f32>() / closeness.len() as f32;
            let spread = (closeness.iter().map(|c| (c - mean).powi(2)).sum::<f32>() / closeness.len() as f32).sqrt();
            centers.push(Centre { tag: *tag, vector: centre, members: own.clone(), threshold: mean - spread, best: BinaryHeap::new() });
        }
        if centers.is_empty() {
            return Ok(Vec::new());
        }
        let mut after = 0;
        loop {
            let batch = self.mood_vectors_after(after, page.max(1))?;
            let Some((last, _)) = batch.last() else { break };
            after = *last;
            for (track, vector) in batch {
                let Some(vector) = normalized(vector) else { continue };
                for centre in centers.iter_mut() {
                    if centre.members.contains(&track) {
                        continue;
                    }
                    let score = dot(&vector, &centre.vector);
                    if score < centre.threshold {
                        continue;
                    }
                    centre.best.push(Reverse((Ordered(score), track)));
                    if centre.best.len() > PER_TAG {
                        centre.best.pop();
                    }
                }
            }
        }
        let mut out = Vec::new();
        for centre in centers {
            let mut found: Vec<(f32, i64)> = centre.best.into_iter().map(|Reverse((Ordered(score), track))| (score, track)).collect();
            found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            out.extend(found.into_iter().map(|(score, track)| Suggestion { tag_key: format!("tag:{}", centre.tag), reason: "similar", track, score }));
        }
        Ok(out)
    }

    /// Up to `limit` library tracks that sound like `seeds`, closest first,
    /// each with the seed it sits nearest to. `None` when fewer than
    /// `MIN_MEMBERS` seeds are analyzed: a centre of so few says nothing.
    /// Only tracks a plugin may be given come back (`library_ids`), inside
    /// `within` when there is one. One pass over the vectors, a page at a
    /// time, with a heap of `limit`.
    pub fn similar_to(&self, seeds: &[i64], within: Option<&Node>, exclude: &HashSet<i64>, limit: usize) -> rusqlite::Result<Option<(usize, Vec<(i64, i64)>)>> {
        let mut known: Vec<(i64, Vec<f32>)> = Vec::new();
        for chunk in seeds.chunks(500) {
            let mut stmt = self.db.prepare(&format!(
                "SELECT track_id, embedding FROM mood_features WHERE analyzer = ? AND track_id IN ({})", marks(chunk.len())
            ))?;
            let mut args: Vec<rusqlite::types::Value> = vec![ANALYZER.to_string().into()];
            args.extend(chunk.iter().map(|id| rusqlite::types::Value::Integer(*id)));
            for row in stmt.query_map(params_from_iter(args), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))? {
                let (track, bytes) = row?;
                if let Some(vector) = decode(&bytes).and_then(normalized) {
                    known.push((track, vector));
                }
            }
        }
        if known.len() < MIN_MEMBERS {
            return Ok(None);
        }
        let mut sum = vec![0.0f32; VECTOR_LENGTH];
        for (_, vector) in &known {
            sum.iter_mut().zip(vector).for_each(|(s, v)| *s += v);
        }
        let Some(centre) = normalized(sum) else { return Ok(None) };
        let inside: HashSet<i64> = self.library_ids(within)?.into_iter().collect();
        let own: HashSet<i64> = known.iter().map(|(id, _)| *id).collect();
        let mut best: BinaryHeap<Reverse<(Ordered, i64)>> = BinaryHeap::new();
        let mut vectors: HashMap<i64, Vec<f32>> = HashMap::new();
        let mut after = 0;
        loop {
            let batch = self.mood_vectors_after(after, 1_000)?;
            let Some((last, _)) = batch.last() else { break };
            after = *last;
            for (track, vector) in batch {
                if own.contains(&track) || exclude.contains(&track) || !inside.contains(&track) {
                    continue;
                }
                let Some(vector) = normalized(vector) else { continue };
                best.push(Reverse((Ordered(dot(&vector, &centre)), track)));
                vectors.insert(track, vector);
                if best.len() > limit.max(1) {
                    if let Some(Reverse((_, dropped))) = best.pop() { vectors.remove(&dropped); }
                }
            }
        }
        let mut found: Vec<(f32, i64)> = best.into_iter().map(|Reverse((Ordered(score), track))| (score, track)).collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let nearest = |vector: &[f32]| known.iter().max_by(|a, b| dot(&a.1, vector).total_cmp(&dot(&b.1, vector))).map_or(0, |(id, _)| *id);
        let out = found.into_iter().map(|(_, track)| (track, vectors.get(&track).map_or(0, |v| nearest(v)))).collect();
        Ok(Some((known.len(), out)))
    }

    /// Another copy of a recording that carries a tag, by ISRC or recording
    /// MBID, that does not carry it yet. Source items count when their ISRC
    /// was kept.
    pub fn recording_suggestions(&self) -> rusqlite::Result<Vec<Suggestion>> {
        let mut stmt = self.db.prepare(&format!(
            "WITH tagged(track_id, tag_id) AS ({TAGGED})
             SELECT DISTINCT x.tag_id, o.id FROM tagged x
             JOIN tracks s ON s.id = x.track_id
             JOIN tracks o ON o.id <> s.id AND o.present = 1
                  AND ((s.isrc IS NOT NULL AND o.isrc = s.isrc)
                    OR (s.recording_mbid IS NOT NULL AND o.recording_mbid = s.recording_mbid))
             WHERE NOT EXISTS (SELECT 1 FROM tagged y WHERE y.tag_id = x.tag_id AND y.track_id = o.id)
             UNION
             SELECT DISTINCT st.tag_id, o.id FROM source_tags st
             JOIN tracks o ON o.isrc = st.isrc AND o.present = 1
             WHERE st.isrc IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM tagged y WHERE y.tag_id = st.tag_id AND y.track_id = o.id)"
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok(Suggestion { tag_key: format!("tag:{}", r.get::<_, i64>(0)?), reason: "recording", track: r.get(1)?, score: 1.0 })
        })?;
        rows.collect()
    }

    /// The suggestions the listener turned down, as (tag key, target).
    pub fn dismissed_suggestions(&self) -> rusqlite::Result<HashSet<(String, String)>> {
        let mut stmt = self.db.prepare("SELECT tag_key, target FROM tag_dismissed")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    pub fn dismiss_suggestion(&self, tag_key: &str, target: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO tag_dismissed (tag_key, target, dismissed_at) VALUES (?1, ?2, ?3)",
            params![tag_key, target, now_unix()],
        )?;
        Ok(())
    }

    /// The tracks that carry each of Chilpa's mood words now.
    pub fn word_members(&self) -> rusqlite::Result<HashMap<String, HashSet<i64>>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT g.word_key, x.track_id FROM ({TAGGED}) x JOIN tags g ON g.id = x.tag_id WHERE g.word_key IS NOT NULL"
        ))?;
        let mut out: HashMap<String, HashSet<i64>> = HashMap::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (key, track) = row?;
            out.entry(key).or_default().insert(track);
        }
        Ok(out)
    }
}
