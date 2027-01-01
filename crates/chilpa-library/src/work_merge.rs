//! Merges local and external source compositions by work key and selects the
//! cleanest display title.

use crate::classical::canonical_composer_key;
use crate::store::compositions::{Composition, Place};
use crate::work_titles::{choose_display_title, strip_leading_composer};
use std::collections::{BTreeSet, HashMap, HashSet};

struct Merged {
    work: Composition,
    title_counts: HashMap<String, usize>,
}

impl Merged {
    fn new(work: Composition, title_counts: Vec<(String, usize)>) -> Self {
        let mut counts = HashMap::new();
        for (title, count) in title_counts {
            if !title.trim().is_empty() && count > 0 {
                *counts.entry(title).or_insert(0) += count;
            }
        }
        Self { work, title_counts: counts }
    }

    fn merge(&mut self, other: Self) {
        self.work.tracks += other.work.tracks;
        self.work.recordings += other.work.recordings;
        self.work.duration_ms += other.work.duration_ms;
        self.work.classical_genre |= other.work.classical_genre;
        self.work.has_sections |= other.work.has_sections;
        if self.work.work_type.is_none() { self.work.work_type = other.work.work_type; }
        if self.work.catalogue_number.is_none() { self.work.catalogue_number = other.work.catalogue_number; }
        if self.work.composed_year.is_none() { self.work.composed_year = other.work.composed_year; }
        if self.work.instrumentation.is_none() { self.work.instrumentation = other.work.instrumentation; }
        let prefer_other = match (self.work.example_track, other.work.example_track) {
            (mine, theirs) if mine <= 0 && theirs > 0 => true,
            (mine, theirs) if mine > 0 && theirs > 0 => theirs < mine,
            (mine, theirs) if mine <= 0 && theirs <= 0 => theirs < mine,
            _ => false,
        };
        if prefer_other {
            self.work.example_track = other.work.example_track;
        }
        let mut albums: BTreeSet<i64> = self.work.album_ids.iter().copied().collect();
        albums.extend(other.work.album_ids);
        self.work.album_ids = albums.into_iter().collect();
        self.work.albums = self.work.album_ids.len().max(self.work.albums.max(other.work.albums));
        for place in other.work.places {
            Place::count(place, &mut self.work.places);
        }
        for source in other.work.sources {
            if !self.work.sources.contains(&source) {
                self.work.sources.push(source);
            }
        }
        let mut seen: HashSet<String> = self.work.composers.iter().map(|name| canonical_composer_key(name)).collect();
        for name in other.work.composers {
            let key = canonical_composer_key(&name);
            if !key.is_empty() && seen.insert(key) {
                self.work.composers.push(name);
            }
        }
        for (title, count) in other.title_counts {
            *self.title_counts.entry(title).or_insert(0) += count;
        }
    }
}

/// Accumulates local and source compositions and produces a merged, sorted list.
#[derive(Default)]
pub struct WorkMerger {
    entries: HashMap<String, Merged>,
}

impl WorkMerger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, work: Composition, title_counts: Vec<(String, usize)>) {
        let key = work.key.clone();
        let incoming = Merged::new(work, title_counts);
        if let Some(existing) = self.entries.get_mut(&key) {
            existing.merge(incoming);
        } else {
            self.entries.insert(key, incoming);
        }
    }

    pub fn finish(self, only_classical: bool) -> Vec<(Composition, bool)> {
        let mut rows: Vec<(Composition, bool)> = self
            .entries
            .into_values()
            .filter_map(|mut entry| {
                let mut counts: HashMap<String, usize> = HashMap::new();
                for (title, count) in &entry.title_counts {
                    let stripped = strip_leading_composer(title.trim(), &entry.work.composers).trim();
                    let chosen = if stripped.is_empty() { title.trim() } else { stripped };
                    if !chosen.is_empty() {
                        *counts.entry(chosen.to_string()).or_insert(0) += *count;
                    }
                }
                let best = choose_display_title(counts.iter().map(|(t, c)| (t.as_str(), *c)));
                if !best.is_empty() {
                    entry.work.title = best;
                }
                let is_classical = entry.work.classical_genre;
                (!only_classical || is_classical).then_some((entry.work, is_classical))
            })
            .collect();
        rows.sort_by(|(a, _), (b, _)| {
            chilpa_collate::natural_key(&a.title.to_lowercase())
                .cmp(&chilpa_collate::natural_key(&b.title.to_lowercase()))
                .then_with(|| a.key.cmp(&b.key))
        });
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::compositions::work_key;
    use serde_json::Value;

    fn comp(title: &str, composer: &str, album_id: i64, tracks: usize, example_track: i64, source: &str) -> Composition {
        Composition {
            key: work_key(title, &[composer.to_string()], Value::Null),
            title: title.to_string(),
            composers: vec![composer.to_string()],
            albums: 1,
            album_ids: vec![album_id],
            tracks,
            recordings: 1,
            duration_ms: 1000,
            example_track,
            sources: vec![source.to_string()],
            classical_genre: true,
            work_type: None,
            catalogue_number: None,
            composed_year: None,
            instrumentation: None,
            has_sections: false,
            places: Vec::new(),
        }
    }

    #[test]
    fn merges_local_and_remote_by_work_key_and_picks_cleanest_title() {
        let mut merger = WorkMerger::new();
        let local = comp("Mass in B minor, BWV 232", "J.S. Bach", 1, 2, 10, "");
        let remote = comp("Messe h-Moll, BWV 232", "Bach, Johann Sebastian", -10, 3, -20, "guest");
        merger.add(local, vec![("Mass in B minor, BWV 232".into(), 2)]);
        merger.add(remote, vec![("Messe h-Moll, BWV 232".into(), 3)]);
        let rows = merger.finish(true);
        assert_eq!(rows.len(), 1);
        let work = &rows[0].0;
        assert_eq!(work.tracks, 5);
        assert_eq!(work.recordings, 2);
        assert_eq!(work.albums, 2);
        assert_eq!(work.example_track, 10);
        assert_eq!(work.title, "Messe h-Moll, BWV 232");
    }
}
