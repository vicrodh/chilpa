//! Tags offered to the listener, never put on anything until accepted.
//!
//! Three kinds, worked out when asked for and not stored: the analyzer's
//! scores turned into Chilpa's mood words, tracks that sound like the ones
//! the listener gave a tag, and another copy of a recording that carries a
//! tag. Only the ones turned down are kept (`tag_dismissed`), so they do not
//! come back.

use super::{marks, TAGGED};
use crate::store::sonic::vector::{centre, dot};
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

/// A mood word's score among the analyzer's six.
pub fn mood_score(scores: &[f32; 6], index: usize) -> f32 {
    if index == 4 { (scores[4] + scores[5]) / 2.0 } else { scores[index] }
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
    /// How many tracks in the library the analyzer has read.
    pub fn mood_analyzed_count(&self) -> rusqlite::Result<i64> {
        Ok(match self.sonic_shown()? {
            Some(model) => self.sonic_count(&model)? as i64,
            None => 0,
        })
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
    /// carrying it. One pass over the vectors, whatever the number of tags:
    /// the memory in flight is one vector plus a `PER_TAG` heap per tag.
    pub fn similar_suggestions(&self, tags: &[i64]) -> rusqlite::Result<Vec<Suggestion>> {
        let Some(model) = self.sonic_shown()? else { return Ok(Vec::new()) };
        let members = self.tag_members(tags)?;
        let mut centers: Vec<Centre> = Vec::new();
        for tag in tags {
            let Some(own) = members.get(tag) else { continue };
            let wanted: Vec<i64> = own.iter().copied().collect();
            let vectors = self.sonic_vectors_of(&model, &wanted)?;
            if vectors.len() < MIN_MEMBERS {
                continue;
            }
            let Some(centre) = centre(vectors.iter().map(|(_, vector)| vector.as_slice())) else { continue };
            let closeness: Vec<f32> = vectors.iter().map(|(_, v)| dot(v, &centre)).collect();
            let mean = closeness.iter().sum::<f32>() / closeness.len() as f32;
            let spread = (closeness.iter().map(|c| (c - mean).powi(2)).sum::<f32>() / closeness.len() as f32).sqrt();
            centers.push(Centre { tag: *tag, vector: centre, members: own.clone(), threshold: mean - spread, best: BinaryHeap::new() });
        }
        if centers.is_empty() {
            return Ok(Vec::new());
        }
        self.sonic_vectors(&model, |track, vector| {
            for centre in centers.iter_mut().filter(|centre| !centre.members.contains(&track)) {
                let score = dot(vector, &centre.vector);
                if score < centre.threshold {
                    continue;
                }
                centre.best.push(Reverse((Ordered(score), track)));
                if centre.best.len() > PER_TAG {
                    centre.best.pop();
                }
            }
        })?;
        let mut out = Vec::new();
        for centre in centers {
            let mut found: Vec<(f32, i64)> = centre.best.into_iter().map(|Reverse((Ordered(score), track))| (score, track)).collect();
            found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            out.extend(found.into_iter().map(|(score, track)| Suggestion { tag_key: format!("tag:{}", centre.tag), reason: "similar", track, score }));
        }
        Ok(out)
    }

    /// Up to `limit` library tracks that sound like `seeds`, closest first,
    /// each with the seed it sits nearest to, all heard by one model. `None`
    /// when fewer than `MIN_MEMBERS` seeds are analyzed: a centre of so few
    /// says nothing. Only tracks a plugin may be given come back
    /// (`library_ids`), inside `within` when there is one.
    pub fn similar_to(&self, seeds: &[i64], within: Option<&Node>, exclude: &HashSet<i64>, limit: usize) -> rusqlite::Result<Option<(usize, Vec<(i64, i64)>)>> {
        let Some(model) = self.sonic_shown()? else { return Ok(None) };
        let known = self.sonic_vectors_of(&model, seeds)?;
        if known.len() < MIN_MEMBERS {
            return Ok(None);
        }
        let Some(centre) = centre(known.iter().map(|(_, vector)| vector.as_slice())) else { return Ok(None) };
        let inside: HashSet<i64> = self.library_ids(within)?.into_iter().collect();
        let own: HashSet<i64> = known.iter().map(|(id, _)| *id).collect();
        let mut near: Vec<(f32, i64)> = Vec::new();
        self.sonic_vectors(&model, |track, vector| {
            if !own.contains(&track) && !exclude.contains(&track) && inside.contains(&track) {
                near.push((dot(vector, &centre), track));
            }
        })?;
        near.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        near.truncate(limit.max(1));
        let found: Vec<i64> = near.into_iter().map(|(_, track)| track).collect();
        let nearest = |vector: &[f32]| known.iter().max_by(|a, b| dot(&a.1, vector).total_cmp(&dot(&b.1, vector))).map_or(0, |(id, _)| *id);
        let found = self.sonic_vectors_of(&model, &found)?.into_iter().map(|(track, vector)| (track, nearest(&vector))).collect();
        Ok(Some((known.len(), found)))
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
