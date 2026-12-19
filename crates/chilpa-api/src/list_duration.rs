//! How long a track list lasts, counted where its rows come from, so the
//! window shows the total it is handed instead of adding the rows up itself.

use crate::{Chilpa, TrackEntry};

/// The time a list's track rows add up to; headers add nothing.
pub fn entries_duration_ms(entries: &[TrackEntry]) -> u64 {
    entries.iter().map(|entry| if let TrackEntry::Track(track) = entry { track.duration_ms } else { 0 }).sum()
}

/// The rows, cut to the first `limit` when there is one, with the time the
/// rows that stay add up to.
pub fn timed_entries(mut entries: Vec<TrackEntry>, limit: Option<usize>) -> (Vec<TrackEntry>, u64) {
    if let Some(limit) = limit {
        entries.truncate(limit);
    }
    let duration = entries_duration_ms(&entries);
    (entries, duration)
}

/// A keyed list's rows and keys, with the time its rows add up to.
pub fn timed_keyed((entries, keys): (Vec<TrackEntry>, Vec<String>)) -> (Vec<TrackEntry>, Vec<String>, u64) {
    let duration = entries_duration_ms(&entries);
    (entries, keys, duration)
}

impl Chilpa {
    /// A source shelf's rows, as `source_track_entries` finds them, cut to
    /// `limit` when there is one, with their time and what its controls
    /// offer.
    pub fn timed_source_entries(&mut self, query: &str, limit: Option<usize>) -> (Vec<TrackEntry>, u64, String) {
        let (entries, choices) = self.source_track_entries(query);
        let (entries, duration) = timed_entries(entries, limit);
        (entries, duration, choices)
    }

    /// The rows of one playlist in the requested order that hold every word
    /// typed (`entries_matching`), with their time.
    pub fn timed_playlist_entries(&mut self, playlist_id: i64, order: &str, ascending: bool, typed: &str) -> (Vec<TrackEntry>, u64) {
        let rows = self.playlist_rows_sorted(playlist_id, order, ascending).into_iter().map(TrackEntry::Track).collect();
        timed_entries(crate::entries_matching(rows, typed), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::Quality;
    use crate::TrackRow;

    fn track(duration_ms: u64) -> TrackEntry {
        TrackEntry::Track(TrackRow {
            id: duration_ms as i64, path: String::new(), title: String::new(), artist: String::new(),
            album: String::new(), album_id: 1, disc: 1, number: 1, position: String::new(), duration_ms, plays: 0,
            bit_depth: None, quality: Quality::default(), artwork_path: String::new(), available: true,
            composer: String::new(), disc_subtitle: String::new(), work: String::new(),
            section: String::new(), root_work_id: 0,
            composer_target: String::new(),
            groups: None, ai_generated: None, explicit: None, credits: None,
        })
    }

    fn list() -> Vec<TrackEntry> {
        vec![TrackEntry::header("Disc 1".into(), String::new()), track(1_000), track(2_500), TrackEntry::header("Disc 2".into(), String::new()), track(4_000)]
    }

    #[test]
    fn a_list_lasts_what_its_tracks_add_up_to_and_headers_add_nothing() {
        assert_eq!(entries_duration_ms(&list()), 7_500);
        assert_eq!(entries_duration_ms(&[]), 0);
        let (entries, duration) = timed_entries(list(), None);
        assert_eq!((entries.len(), duration), (5, 7_500));
    }

    #[test]
    fn a_cut_list_lasts_what_the_rows_shown_add_up_to() {
        let (entries, duration) = timed_entries(list(), Some(3));
        assert_eq!(entries, list()[..3].to_vec());
        assert_eq!(duration, 3_500);
        let (entries, duration) = timed_entries(list(), Some(10));
        assert_eq!((entries.len(), duration), (5, 7_500));
        assert_eq!(timed_entries(list(), Some(0)), (Vec::new(), 0));
    }

    #[test]
    fn a_keyed_list_keeps_its_keys_with_its_time() {
        let keys: Vec<String> = (0..5).map(|n| format!("row:{n}")).collect();
        let (entries, kept, duration) = timed_keyed((list(), keys.clone()));
        assert_eq!((entries, kept, duration), (list(), keys, 7_500));
    }
}
