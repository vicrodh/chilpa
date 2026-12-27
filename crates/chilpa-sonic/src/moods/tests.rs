use super::*;
use crate::fixtures::{high_in, model, Shelf};

/// Each mood and the score it reads.
const SCORE: [(&str, usize); 5] = [("mood.sad", 1), ("mood.relaxed", 2), ("mood.aggressive", 3), ("mood.happy", 0), ("mood.party", 4)];

fn tracks(shelf: &Shelf, key: &str) -> Vec<i64> {
    mood(&shelf.library, key, 7).unwrap().tracks.into_iter().map(|entry| entry.track).collect()
}

/// Twenty-two tracks in each mood, by the number of the score.
fn five_moods(shelf: &mut Shelf) -> Vec<Vec<i64>> {
    let made = SCORE.map(|(_, score)| shelf.stand_out(score, 22)).to_vec();
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    made
}

#[test]
fn each_track_is_in_the_one_mood_it_stands_out_in() {
    let mut shelf = Shelf::new();
    let made = five_moods(&mut shelf);
    // As sad as it is relaxed: high in both, and in one of them only.
    let both = shelf.add("Both", [0.1, 0.95, 0.95, 0.1, 0.1, 0.1]);
    assert!(settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap());
    let shown: Vec<Vec<i64>> = SCORE.iter().map(|(key, _)| tracks(&shelf, key)).collect();
    for ((shown, made), (key, _)) in shown.iter().zip(&made).zip(SCORE) {
        let rest: Vec<i64> = shown.iter().copied().filter(|track| *track != both).collect();
        assert_eq!(rest, *made, "{key}, the ones that stand out the most first");
    }
    assert_eq!(shown.iter().flatten().filter(|track| **track == both).count(), 1);
    assert!(!settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap(), "nothing changed since");
    let cards = moods(&shelf.library).unwrap();
    assert_eq!(cards.iter().map(|card| (card.key, card.name)).collect::<Vec<_>>(), MOODS);
    assert!(cards.iter().zip(&shown).all(|(card, tracks)| card.tracks == tracks.len() && card.enough));
}

#[test]
fn before_any_pass_works_them_out_the_moods_come_from_what_was_analyzed() {
    let mut shelf = Shelf::new();
    let sad = shelf.stand_out(1, 22);
    shelf.stand_out(2, 50);
    assert_eq!(shelf.number("SELECT count(*) FROM sonic_moods"), 0);
    assert_eq!(tracks(&shelf, "mood.sad"), sad);
    assert!(moods_of(&shelf.library, &[sad[0]]).unwrap().is_empty(), "a menu does not wait for that");
    assert!(settle_first(&shelf.library, &Turn::at_once()).unwrap());
    assert_eq!(moods_of(&shelf.library, &[sad[0]]).unwrap(), HashMap::from([(sad[0], "mood.sad")]));
}

#[test]
fn a_mood_with_few_tracks_says_so_and_covers_are_of_different_records() {
    let mut shelf = Shelf::new();
    let few = shelf.stand_out(0, FEWEST - 1);
    shelf.stand_out(1, 60);
    shelf.set("INSERT INTO albums (id, title, album_artist, artwork_path) VALUES (1, 'a', 'a', '/1.jpg'), (2, 'b', 'b', '/2.jpg'), (3, 'c', 'c', NULL)");
    shelf.set(&format!("UPDATE tracks SET album_id = CASE WHEN id = {} THEN 2 WHEN id = {} THEN 3 ELSE 1 END WHERE id <= {}", few[3], few[4], few[18]));
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    let happy = moods(&shelf.library).unwrap().into_iter().find(|card| card.key == "mood.happy").unwrap();
    assert_eq!((happy.tracks, happy.enough, happy.covers), (19, false, vec!["/1.jpg".to_string(), "/2.jpg".to_string()]));
}

/// Finding 3.
#[test]
fn the_version_before_is_shown_whole_until_the_new_one_catches_up() {
    let mut shelf = Shelf::new();
    let heard: Vec<i64> = [1, 2].iter().flat_map(|score| shelf.stand_out(*score, 100)).collect();
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    let before = tracks(&shelf, "mood.sad");
    assert_eq!(before.len(), 60);
    // The new one says the opposite of the first fifty.
    for (at, track) in heard[..50].iter().enumerate() {
        shelf.hear(*track, 2, high_in(3, at));
    }
    assert!(!settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap());
    assert_eq!((tracks(&shelf, "mood.sad"), tracks(&shelf, "mood.aggressive").len()), (before.clone(), 0));
    assert_eq!(shelf.number("SELECT count(*) FROM sonic_results"), 250);
    for (at, track) in heard[50..].iter().enumerate() {
        shelf.hear(*track, 2, high_in(3, 50 + at));
        if at == 148 {
            settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap();
            assert_eq!(tracks(&shelf, "mood.sad"), before, "with one to go");
        }
    }
    assert!(settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap());
    assert_eq!((tracks(&shelf, "mood.sad").len(), tracks(&shelf, "mood.aggressive").len()), (0, 60));
    assert_eq!(shelf.number("SELECT count(*) FROM sonic_results WHERE version = 1"), 0, "and the one before is let go");
}

#[test]
fn a_new_version_with_nothing_left_to_hear_is_shown_with_fewer() {
    let mut shelf = Shelf::new();
    let heard = shelf.stand_out(1, 30);
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    heard[1..].iter().for_each(|track| shelf.hear(*track, 2, high_in(2, 0)));
    settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap();
    assert_eq!(shelf.library.sonic_shown().unwrap(), Some(model(1)), "one is still to be heard");
    let last = shelf.library.sonic_waiting(heard[0]).unwrap().unwrap();
    for _ in 0..2 {
        shelf.library.save_sonic_failure(&last, &model(2), chilpa_library::store::sonic::pending::Failure::Answered, "").unwrap();
    }
    settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap();
    assert_eq!(shelf.library.sonic_shown().unwrap(), Some(model(2)));
}

/// The margin.
#[test]
fn a_track_changes_its_mood_only_when_the_other_beats_it_by_the_margin() {
    let ranks = |sad: f32, relaxed: f32| [Some(sad), Some(relaxed), Some(0.1), Some(0.1), Some(0.1)];
    assert_eq!(choose(&ranks(0.80, 0.84), None), Some(1));
    assert_eq!(choose(&ranks(0.80, 0.84), Some(0)), Some(0), "by 0.04 it stays");
    assert_eq!(choose(&ranks(0.80, 0.86), Some(0)), Some(1), "by 0.06 it goes");
    assert_eq!(choose(&ranks(0.67, 0.10), Some(0)), Some(0), "nor does it leave for that little");
    assert_eq!(choose(&ranks(0.64, 0.10), Some(0)), None);
    assert_eq!(choose(&ranks(0.69, 0.10), None), None);
    // Through the library: 100 tracks, one of them level in two moods.
    let mut shelf = Shelf::new();
    let rows: Vec<i64> = (0..100).map(|at| shelf.add(&format!("A{at}"), [0.1, at as f32 / 100.0, at as f32 / 100.0, 0.1, 0.1, 0.1])).collect();
    let of = |shelf: &Shelf| moods_of(&shelf.library, &[rows[90]]).unwrap().remove(&rows[90]);
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    assert_eq!(of(&shelf), Some("mood.sad"), "the first of two that are level");
    shelf.hear(rows[90], 1, [0.1, 0.90, 0.935, 0.1, 0.1, 0.1]);
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    assert_eq!(of(&shelf), Some("mood.sad"), "three places more in the other");
    shelf.hear(rows[90], 1, [0.1, 0.90, 0.975, 0.1, 0.1, 0.1]);
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    assert_eq!(of(&shelf), Some("mood.relaxed"), "seven places more");
}

#[test]
fn a_recording_is_in_a_mood_once_by_its_best_copy_and_with_how_many_there_are() {
    let mut shelf = Shelf::new();
    let sad = shelf.stand_out(1, 30);
    shelf.stand_out(2, 100);
    // The same names, heard as something else; and one nobody has heard,
    // which is the best.
    let heard = shelf.copy(sad[0]);
    shelf.hear(heard, 1, high_in(2, 0));
    let best = shelf.copy(sad[0]);
    shelf.set(&format!("UPDATE tracks SET bit_depth = 16, sample_rate_hz = 44100 WHERE id IN ({}); UPDATE tracks SET bit_depth = 24, sample_rate_hz = 96000 WHERE id = {best}", sad[0]));
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    let shown = mood(&shelf.library, "mood.sad", 1).unwrap().tracks;
    assert_eq!((shown.len(), shown[0]), (30, Entry { track: best, copies: 3 }));
    assert!(!tracks(&shelf, "mood.relaxed").contains(&heard), "a copy is where its recording is");
    assert_eq!(shown[1], Entry { track: sad[1], copies: 1 });
}

/// "Not this one".
#[test]
fn what_is_turned_down_stays_out_through_a_new_version_and_a_new_scan_until_undone() {
    let mut shelf = Shelf::new();
    let sad = shelf.stand_out(1, 30);
    shelf.stand_out(2, 100);
    let copy = shelf.copy(sad[2]);
    shelf.hear(copy, 1, high_in(1, 2));
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    assert!(tracks(&shelf, "mood.sad").contains(&sad[2]));
    assert!(reject(&shelf.library, "mood.sad", copy).unwrap());
    let out = |shelf: &Shelf, when: &str| {
        let sad_now = tracks(shelf, "mood.sad");
        assert!(sad_now.len() == 29 && !sad_now.contains(&sad[2]) && !sad_now.contains(&copy), "{when}: {sad_now:?}");
    };
    out(&shelf, "at once");
    settle(&shelf.library, &model(1), false, &Turn::at_once()).unwrap();
    out(&shelf, "worked out again");
    // Another version hears the whole library.
    let all = shelf.number("SELECT max(id) FROM tracks");
    for track in 1..=all {
        shelf.hear(track, 2, if track <= 30 || track == copy { high_in(1, track as usize) } else { high_in(2, track as usize) });
    }
    settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap();
    assert_eq!(shelf.library.sonic_shown().unwrap(), Some(model(2)));
    out(&shelf, "another version");
    // Both files leave the library, and a scan brings one back as another row.
    shelf.set(&format!("DELETE FROM tracks WHERE id = {copy}; PRAGMA foreign_keys = OFF; UPDATE tracks SET id = 9000 WHERE id = {}; UPDATE sonic_results SET track_id = 9000 WHERE track_id = {0}; PRAGMA foreign_keys = ON", sad[2]));
    settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap();
    assert!(!tracks(&shelf, "mood.sad").contains(&9000), "a new scan");
    crate::forget(&shelf.library).unwrap();
    assert_eq!((shelf.number("SELECT count(*) FROM sonic_results"), shelf.number("SELECT count(*) FROM sonic_rejections")), (0, 1), "forgetting what was learned keeps it");
    for track in (1..=130).filter(|track| *track != sad[2]).chain([9000]) {
        shelf.hear(track, 2, if track <= 30 || track == 9000 { high_in(1, 2) } else { high_in(2, 2) });
    }
    settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap();
    assert!(!tracks(&shelf, "mood.sad").contains(&9000));
    assert!(undo(&shelf.library, "mood.sad", 9000).unwrap());
    assert!(tracks(&shelf, "mood.sad").contains(&9000), "back at once");
    settle(&shelf.library, &model(2), false, &Turn::at_once()).unwrap();
    assert!(tracks(&shelf, "mood.sad").contains(&9000), "and to stay");
    assert!(!undo(&shelf.library, "mood.sad", 9000).unwrap(), "nothing left to undo");
    assert!(!reject(&shelf.library, "mood.none", 9000).unwrap() && !reject(&shelf.library, "mood.sad", 12_345).unwrap());
}

#[test]
fn play_shuffles_and_no_artist_fills_a_stretch() {
    // One artist with a sixth of the tracks and others with a few each.
    let tracks: Vec<(i64, String)> = (0..300).map(|id| (id, if id % 7 == 0 { "Much".into() } else { format!("Artist {}", id % 60) })).collect();
    let order = order::shuffled(&tracks, 5);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..300).collect::<Vec<_>>(), "each track once");
    assert_ne!(order, sorted);
    assert_eq!(order, order::shuffled(&tracks, 5));
    assert_ne!(order, order::shuffled(&tracks, 6));
    for stretch in order.windows(25) {
        let mut by: HashMap<&str, usize> = HashMap::new();
        stretch.iter().for_each(|id| *by.entry(tracks[*id as usize].1.as_str()).or_default() += 1);
        assert!(by.values().all(|count| *count <= 4), "{by:?}");
    }
    // One with too many for that still plays whole.
    let alone: Vec<(i64, String)> = (0..40).map(|id| (id, "One".into())).collect();
    assert_eq!(order::shuffled(&alone, 1).len(), 40);
    assert!(order::shuffled::<String>(&[], 1).is_empty());
}

#[test]
fn tags_are_offered_the_same_moods() {
    let mut shelf = Shelf::new();
    five_moods(&mut shelf);
    let mut offered: Vec<(String, i64)> = suggestions(&shelf.library).unwrap().into_iter().map(|s| (s.tag_key, s.track)).collect();
    offered.sort();
    let mut kept: Vec<(String, i64)> = shelf.library.sonic_moods().unwrap().into_iter().map(|(track, mood)| (mood, track)).collect();
    kept.sort();
    assert_eq!((offered.len(), &offered), (110, &kept));
    let tag = shelf.library.word_tag("mood.sad", "Melancholic", "mood").unwrap();
    let first = tracks(&shelf, "mood.sad")[0];
    shelf.library.tag_tracks(tag, &[first], true, "hand").unwrap();
    let left = suggestions(&shelf.library).unwrap();
    assert!(left.len() == 109 && !left.iter().any(|s| s.track == first), "a track that has the word is not offered it");
}

/// What was worked out is written once whoever has the library lets go of it,
/// and counts for nothing if it has to be left before.
#[test]
fn the_moods_wait_for_a_library_that_is_taken() {
    use std::time::Duration;
    let folder = tempfile::tempdir().unwrap();
    let path = crate::job::tests::library(folder.path(), 10);
    let library = Library::open(&path).unwrap();
    for id in 1..=10 {
        assert!(library.hear_now(id, &model(1), high_in(1, id as usize), &[0.5; chilpa_library::store::sonic::VECTOR_LENGTH]).unwrap());
    }
    library.wait_at_most(Duration::from_millis(5)).unwrap();
    let taken = crate::job::tests::Taken::of(&path);
    let error = settle(&library, &model(1), false, &Turn::at_once()).unwrap_err();
    assert!(crate::turn::is_taken(&error));
    assert_eq!(library.sonic_shelf().unwrap(), None);
    let free = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(taken);
    });
    let turn = Turn::new(&|| false);
    assert!(settle(&library, &model(1), false, &turn).unwrap());
    assert!(turn.waited() >= Duration::from_millis(50), "{:?}, which is no part of working them out", turn.waited());
    assert_eq!(library.sonic_shelf().unwrap(), Some(model(1)));
    free.join().unwrap();
}
