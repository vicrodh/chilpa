//! What a mood does with the copies of a recording, however they are written.

use super::*;
use crate::fixtures::{high_in, model, Shelf};
use crate::like;

fn settled(shelf: &Shelf) {
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
}

fn sad(shelf: &Shelf) -> Vec<Entry> {
    mood(&shelf.library, "mood.sad", 1).unwrap().tracks
}

fn holds(shelf: &Shelf, track: i64) -> bool {
    sad(shelf).iter().any(|entry| entry.track == track)
}

/// Thirty sad tracks among a hundred others.
fn thirty(shelf: &mut Shelf) -> Vec<i64> {
    let sad = shelf.stand_out(1, 30);
    shelf.stand_out(2, 100);
    settled(shelf);
    sad
}

#[test]
fn a_track_with_no_artist_and_no_code_stays_turned_down_until_undone() {
    let mut shelf = Shelf::new();
    let rows = thirty(&mut shelf);
    let bare = rows[2];
    shelf.set(&format!("UPDATE tracks SET artist = '' WHERE id = {bare}"));
    assert!(holds(&shelf, bare));
    assert!(reject(&shelf.library, "mood.sad", bare).unwrap());
    assert!(!holds(&shelf, bare), "at once");
    settled(&shelf);
    assert!(!holds(&shelf, bare), "worked out again");
    // Moved, with its tags corrected.
    shelf.set(&format!("UPDATE tracks SET external_id = '/elsewhere/x.flac', artist = 'Found' WHERE id = {bare}"));
    settled(&shelf);
    assert!(!holds(&shelf, bare), "moved and corrected");
    assert!(undo(&shelf.library, "mood.sad", bare).unwrap());
    assert!(holds(&shelf, bare), "back at once");
    settled(&shelf);
    assert!(holds(&shelf, bare), "and to stay");
}

#[test]
fn undoing_finds_what_was_turned_down_with_no_artist() {
    let mut shelf = Shelf::new();
    let rows = thirty(&mut shelf);
    shelf.set(&format!("UPDATE tracks SET artist = '' WHERE id = {}", rows[2]));
    reject(&shelf.library, "mood.sad", rows[2]).unwrap();
    assert!(undo(&shelf.library, "mood.sad", rows[2]).unwrap());
    assert_eq!(shelf.number("SELECT count(*) FROM sonic_rejections"), 0);
}

#[test]
fn correcting_the_title_of_what_was_turned_down_does_not_bring_it_back() {
    let mut shelf = Shelf::new();
    let rows = thirty(&mut shelf);
    reject(&shelf.library, "mood.sad", rows[2]).unwrap();
    shelf.set(&format!("UPDATE tracks SET title = 'Corrected', title_key = NULL, artist = 'Another' WHERE id = {}", rows[2]));
    settled(&shelf);
    assert!(!holds(&shelf, rows[2]));
}

#[test]
fn another_file_at_the_path_of_what_was_turned_down_is_not_turned_down() {
    let mut shelf = Shelf::new();
    let rows = thirty(&mut shelf);
    shelf.set(&format!("UPDATE tracks SET artist = '' WHERE id = {}", rows[2]));
    reject(&shelf.library, "mood.sad", rows[2]).unwrap();
    shelf.set(&format!("UPDATE tracks SET duration_ms = 999000, title = 'Other music', title_key = NULL WHERE id = {}", rows[2]));
    shelf.hear(rows[2], 1, high_in(1, 2));
    settled(&shelf);
    assert!(holds(&shelf, rows[2]));
}

/// The first and the last are only copies through the one between them.
#[test]
fn turning_one_down_takes_every_copy_and_undoing_it_brings_them_all_back() {
    let mut shelf = Shelf::new();
    let rows = shelf.stand_out(1, 30);
    shelf.stand_out(2, 100);
    let (first, middle, last) = (rows[0], rows[1], rows[2]);
    shelf.set(&format!(
        "UPDATE tracks SET title = 'One', title_key = NULL, artist = 'Same', bit_depth = CASE id WHEN {middle} THEN 16 END, sample_rate_hz = CASE id WHEN {middle} THEN 44100 END,
             duration_ms = CASE id WHEN {first} THEN 900000 WHEN {middle} THEN 902500 ELSE 905000 END WHERE id IN ({first}, {middle}, {last})"));
    for row in [first, middle, last] {
        shelf.hear(row, 1, high_in(1, 0));
    }
    settled(&shelf);
    let of_them = |shelf: &Shelf| shelf.number(&format!("SELECT count(*) FROM sonic_moods WHERE track_id IN ({first}, {middle}, {last})"));
    assert_eq!(of_them(&shelf), 3);
    assert!(sad(&shelf).contains(&Entry { track: middle, copies: 3 }));
    assert!(reject(&shelf.library, "mood.sad", last).unwrap());
    assert_eq!(of_them(&shelf), 0, "every copy leaves");
    assert!(![first, middle, last].iter().any(|row| holds(&shelf, *row)), "and none is shown");
    assert!(undo(&shelf.library, "mood.sad", first).unwrap());
    assert_eq!(of_them(&shelf), 3);
}

#[test]
fn a_record_with_no_lengths_and_one_code_is_not_one_recording() {
    let mut shelf = Shelf::new();
    let rows = shelf.stand_out(1, 14);
    shelf.stand_out(2, 60);
    shelf.set("UPDATE tracks SET duration_ms = 0, isrc = 'USAAA0000001' WHERE id <= 14");
    for (at, row) in rows.iter().enumerate() {
        shelf.hear(*row, 1, high_in(1, at));
    }
    settled(&shelf);
    let shown = sad(&shelf);
    assert_eq!(shown.iter().filter(|entry| rows.contains(&entry.track)).count(), 14, "{shown:?}");
    assert!(shown.iter().all(|entry| entry.copies == 1), "{shown:?}");
}

#[test]
fn a_title_in_other_letters_is_the_same_recording() {
    let mut shelf = Shelf::new();
    let rows = thirty(&mut shelf);
    let other = shelf.copy(rows[0]);
    let key = |title: &str| chilpa_library::title_key(title).replace('\u{1}', "' || char(1) || '");
    let (one, two) = ("Children Of The Damned", "Children of the damned");
    shelf.set(&format!("UPDATE tracks SET title = '{one}', title_key = '{}', artist = 'Same' WHERE id = {};
        UPDATE tracks SET title = '{two}', title_key = '{}', artist = 'SAME', bit_depth = 8, sample_rate_hz = 1 WHERE id = {other}", key(one), rows[0], key(two)));
    settled(&shelf);
    assert_eq!(sad(&shelf)[0], Entry { track: other, copies: 2 });
}

/// The best copy, which nobody heard, is a copy of two that are none of each
/// other.
fn joined_by_the_best(shelf: &mut Shelf) -> (i64, [i64; 3], i64) {
    let rows = shelf.stand_out(1, 30);
    shelf.stand_out(2, 100);
    let (one, two) = (rows[0], rows[1]);
    let best = shelf.track("Same");
    shelf.set(&format!("UPDATE tracks SET title = 'One', title_key = NULL, artist = 'Same', duration_ms = CASE id WHEN {one} THEN 900000 WHEN {best} THEN 902500 ELSE 905000 END WHERE id IN ({one}, {two}, {best});
        UPDATE tracks SET bit_depth = 16, sample_rate_hz = 44100 WHERE id = {best}"));
    shelf.hear(one, 1, high_in(1, 0));
    shelf.hear(two, 1, high_in(1, 1));
    settled(shelf);
    (best, [one, two, best], rows[5])
}

#[test]
fn a_recording_is_shown_once_even_when_only_its_best_copy_joins_the_others() {
    let mut shelf = Shelf::new();
    let (best, all, _) = joined_by_the_best(&mut shelf);
    let shown: Vec<Entry> = sad(&shelf).into_iter().filter(|entry| all.contains(&entry.track)).collect();
    assert_eq!(shown, [Entry { track: best, copies: 3 }]);
}

#[test]
fn what_sounds_alike_brings_a_recording_once_as_well() {
    let mut shelf = Shelf::new();
    let (best, _, seed) = joined_by_the_best(&mut shelf);
    let alike = like(&shelf.library, seed, 200).unwrap().unwrap();
    assert_eq!(alike.iter().filter(|alike| alike.track == best).count(), 1);
}

/// With no index of the scores, working anything out fails.
#[test]
fn the_moods_of_some_tracks_are_read_and_never_worked_out() {
    let mut shelf = Shelf::new();
    let rows = shelf.stand_out(1, 30);
    shelf.set("DROP INDEX sonic_results_scores");
    assert!(moods_of(&shelf.library, &rows).unwrap().is_empty(), "none were worked out yet");
}

#[test]
fn a_library_with_everything_turned_down_is_not_worked_out_again() {
    let mut shelf = Shelf::new();
    let rows = shelf.stand_out(1, 30);
    settled(&shelf);
    for row in moods_of(&shelf.library, &rows).unwrap().into_keys().collect::<Vec<_>>() {
        reject(&shelf.library, "mood.sad", row).unwrap();
    }
    assert_eq!(shelf.number("SELECT count(*) FROM sonic_moods"), 0);
    shelf.set("DROP INDEX sonic_results_scores");
    assert!(moods_of(&shelf.library, &rows).unwrap().is_empty(), "a second menu only reads");
    assert!(!settle_first(&shelf.library, &Turn::at_once()).unwrap(), "it was worked out, and this is what came of it");
}
