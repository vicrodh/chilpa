use super::pending::{Failure, Scope};
use super::*;
use crate::store::PlaylistEntry;
use std::collections::HashMap;

/// Local tracks by the artists given, in id order, with no folder behind
/// them.
fn by(artists: &[&str]) -> Library {
    let lib = Library::in_memory().unwrap();
    let local = lib.source_id("local", "default").unwrap();
    for (at, artist) in artists.iter().enumerate() {
        lib.db.execute(
            "INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?3, ?4, 60000, 1)",
            params![at as i64 + 1, local, format!("/music/{}.flac", at + 1), artist]).unwrap();
    }
    lib
}

fn first() -> Model {
    Model::new("a", 1)
}

fn second() -> Model {
    Model::new("a", 2)
}

fn towards(x: f32, y: f32) -> Vec<f32> {
    let mut vector = vec![0.0; VECTOR_LENGTH];
    (vector[0], vector[1]) = (x, y);
    vector
}

fn hear(lib: &Library, track: i64, model: &Model) {
    assert!(lib.hear_now(track, model, [0.5; 6], &towards(1.0, track as f32)).unwrap());
}

fn pending(lib: &Library, model: &Model) -> Vec<i64> {
    lib.sonic_pending(model, &Scope::default()).unwrap()
}

/// The size the scan keeps for a file.
fn sized(lib: &Library, track: i64, size: i64) {
    lib.db.execute_batch("INSERT OR IGNORE INTO roots(id, source_id, path) SELECT 1, id, '/music' FROM sources WHERE kind = 'local'").unwrap();
    lib.db.execute("INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES (1, ?1, 1, ?2, ?3, 1)
        ON CONFLICT(path) DO UPDATE SET size = excluded.size", params![format!("/music/{track}.flac"), size, track]).unwrap();
}

#[test]
fn what_is_pending_respects_the_folder_the_model_and_what_is_on_this_computer() {
    let lib = by(&["A", "B", "C", "D"]);
    let remote = lib.source_id("remote", "account").unwrap();
    lib.db.execute("UPDATE tracks SET source_id = ?1 WHERE id = 4", [remote]).unwrap();
    hear(&lib, 1, &first());
    assert_eq!(pending(&lib, &first()), [2, 3]);
    assert_eq!(pending(&lib, &second()), [1, 2, 3], "another version has heard nothing");
    assert_eq!(pending(&lib, &Model::new("b", 1)), [1, 2, 3], "nor has another model");
    let under = |folder: &str| lib.sonic_pending(&first(), &Scope { folder: Some(folder.into()), only_played: false }).unwrap();
    assert_eq!((under("/music").len(), under("/mus").len()), (2, 0));
    assert!(!lib.hear_now(4, &first(), [0.5; 6], &towards(1.0, 0.0)).unwrap(), "nothing is kept of a server's track");
    assert!(lib.hear_now(2, &first(), [0.5; 6], &[1.0]).is_err());
}

#[test]
fn what_is_played_is_analyzed_first_and_its_artists_take_turns() {
    let lib = by(&["Z", "A", "A", "A", "B", "B", "C", "", "a ", ""]);
    lib.db.execute("INSERT INTO track_rollup (track_id, plays) VALUES (2, 9), (3, 30), (4, 20), (5, 5), (6, 7), (1, 0)", []).unwrap();
    assert_eq!(pending(&lib, &first()), [3, 6, 4, 5, 2, 9, 1, 7, 8, 10],
        "played with the artists in turns, then the rest of those artists, then the others");
    let only = Scope { folder: None, only_played: true };
    assert_eq!(lib.sonic_pending(&first(), &only).unwrap(), [3, 6, 4, 5, 2, 9]);
}

#[test]
fn favorites_and_playlists_come_after_what_is_played() {
    let lib = by(&["Z", "Y", "X", "X", "W", "V", "U", "Y", "W", "Z"]);
    let local = lib.source_id("local", "default").unwrap();
    lib.db.execute("INSERT INTO track_rollup (track_id, plays) VALUES (7, 1)", []).unwrap();
    lib.db.execute("INSERT INTO track_favorites (track_id, added_at) VALUES (4, 1)", []).unwrap();
    let mine = lib.create_playlist(local, "Mine", "").unwrap();
    lib.set_playlist_entries(mine, &[PlaylistEntry { track_id: Some(9), source_id: Some(local), external_id: String::new() }]).unwrap();
    assert_eq!(pending(&lib, &first()), [7, 4, 9, 3, 5, 1, 2, 6, 8, 10], "played, kept, the artists of both, the rest");
}

#[test]
fn a_track_that_failed_once_goes_last_and_twice_never_until_its_file_changes() {
    let lib = by(&["A", "B", "C"]);
    sized(&lib, 1, 100);
    lib.db.execute("INSERT INTO track_rollup (track_id, plays) VALUES (1, 9)", []).unwrap();
    let fail = |model: &Model| lib.save_sonic_failure(&lib.sonic_waiting(1).unwrap().unwrap(), model, Failure::Answered, "no").unwrap();
    fail(&first());
    assert_eq!(pending(&lib, &first()), [2, 3, 1], "last, however much it is played");
    fail(&first());
    assert_eq!(pending(&lib, &first()), [2, 3]);
    assert_eq!(pending(&lib, &second()), [1, 2, 3], "another version may do better");
    assert_eq!(lib.sonic_counts(Some(&first())).unwrap(), pending::Counts { done: 1, given_up: 1, total: 3, on_servers: 0, played: 1, played_done: 1 });
    sized(&lib, 1, 101);
    assert_eq!(pending(&lib, &first()), [1, 2, 3], "another file");
    fail(&first());
    assert_eq!(pending(&lib, &first()), [2, 3, 1], "which failed once so far");
    fail(&first());
    lib.db.execute("UPDATE tracks SET duration_ms = 60001 WHERE id = 1", []).unwrap();
    assert_eq!(pending(&lib, &first()), [1, 2, 3], "another length");
    hear(&lib, 1, &first());
    assert_eq!(lib.db.query_row("SELECT count(*) FROM sonic_failures", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

fn lasts(lib: &Library, track: i64, ms: i64) {
    lib.db.execute("UPDATE tracks SET duration_ms = ?2 WHERE id = ?1", params![track, ms]).unwrap();
}

/// The tracks whose result counts, asked every way there is.
fn used(lib: &Library) -> Vec<i64> {
    let mut heard = Vec::new();
    lib.sonic_vectors(&first(), |track, _| heard.push(track)).unwrap();
    heard.sort_unstable();
    let scored: Vec<i64> = lib.sonic_scored(&first()).unwrap().iter().map(|s| s.track).collect();
    let one_by_one: Vec<i64> = lib.sonic_vectors_of(&first(), &[1, 2]).unwrap().into_iter().map(|(track, _)| track).collect();
    assert_eq!((&scored, &one_by_one), (&heard, &heard));
    assert_eq!((lib.sonic_count(&first()).unwrap(), lib.analysis_inventory(1, "mood", "", 0).unwrap().mood), (heard.len(), heard.len()));
    let waiting = pending(lib, &first());
    assert!((1..=2).all(|track| waiting.contains(&track) != heard.contains(&track)), "analyzed or pending, {heard:?} and {waiting:?}");
    heard
}

#[test]
fn saving_tags_changes_the_size_and_the_result_still_counts() {
    let lib = by(&["A", "B"]);
    sized(&lib, 1, 100);
    let read_before = lib.sonic_waiting(1).unwrap().unwrap();
    hear(&lib, 1, &first());
    hear(&lib, 2, &first());
    sized(&lib, 1, 9_100);
    lib.db.execute("UPDATE tracks SET title = 'Corrected' WHERE id = 1", []).unwrap();
    assert_eq!(used(&lib), [1, 2]);
    // And while it was being heard, or moved to another folder meanwhile.
    lib.db.execute("DELETE FROM sonic_results WHERE track_id = 1", []).unwrap();
    lib.db.execute("UPDATE tracks SET external_id = '/music/moved.flac' WHERE id = 1", []).unwrap();
    assert!(lib.save_sonic_result(&read_before, &first(), [0.5; 6], &towards(1.0, 0.0)).unwrap(), "the same music");
    assert_eq!(used(&lib), [1, 2]);
}

#[test]
fn another_file_at_the_same_path_is_pending_and_its_old_result_is_not_used() {
    let lib = by(&["A", "B"]);
    sized(&lib, 1, 100);
    hear(&lib, 1, &first());
    hear(&lib, 2, &first());
    let read_before = lib.sonic_waiting(1).unwrap().unwrap();
    for near in [59_000, 61_000] {
        lasts(&lib, 1, near);
        assert_eq!(used(&lib), [1, 2], "within a second it is the same music");
    }
    for other in [58_999, 61_001] {
        lasts(&lib, 1, other);
        assert_eq!(used(&lib), [2], "another length");
    }
    assert!(!lib.save_sonic_result(&read_before, &first(), [0.5; 6], &towards(1.0, 0.0)).unwrap(), "heard in the file that is gone");
}

#[test]
fn a_file_of_unknown_length_is_told_by_its_size() {
    let lib = by(&["A", "B"]);
    sized(&lib, 1, 100);
    lasts(&lib, 1, 0);
    let read_before = lib.sonic_waiting(1).unwrap().unwrap();
    hear(&lib, 1, &first());
    hear(&lib, 2, &first());
    assert_eq!(used(&lib), [1, 2]);
    lasts(&lib, 1, 60_000);
    assert_eq!(used(&lib), [1, 2], "its length is known now, and the file is the same");
    lasts(&lib, 1, 0);
    sized(&lib, 1, 101);
    assert_eq!(used(&lib), [2]);
    assert!(!lib.save_sonic_result(&read_before, &first(), [0.5; 6], &towards(1.0, 0.0)).unwrap());
}

#[test]
fn a_folder_that_cannot_be_reached_waits_and_is_not_finished() {
    let lib = by(&["A", "B"]);
    hear(&lib, 1, &first());
    lib.db.execute("UPDATE tracks SET reachable = 0 WHERE id = 2", []).unwrap();
    assert!(pending(&lib, &first()).is_empty() && !lib.sonic_finished(&first(), false).unwrap());
    assert!(lib.sonic_finished(&first(), true).unwrap(), "nobody plays the other");
}

#[test]
fn what_is_shown_is_of_the_model_the_moods_were_made_from() {
    let lib = by(&["A", "B", "C"]);
    assert_eq!((lib.sonic_shown().unwrap(), lib.sonic_latest().unwrap()), (None, None));
    [1, 2].iter().for_each(|track| hear(&lib, *track, &first()));
    hear(&lib, 1, &second());
    assert_eq!(lib.sonic_shown().unwrap(), Some(first()), "the one with the most");
    assert_eq!(lib.set_sonic_moods(&second(), &HashMap::from([(1, "mood.sad")]), &[]).unwrap(), Some(true));
    assert_eq!(lib.sonic_shown().unwrap(), Some(second()));
    assert_eq!(lib.set_sonic_moods(&second(), &HashMap::from([(1, "mood.sad")]), &[]).unwrap(), Some(false), "nothing changed");
    lib.drop_other_sonic_models(&second()).unwrap();
    assert_eq!((lib.sonic_count(&first()).unwrap(), lib.sonic_count(&second()).unwrap()), (0, 1));
    lib.ask_sonic_pass(&Scope::default()).unwrap();
    lib.forget_sonic().unwrap();
    assert!(lib.sonic_passes().unwrap().is_empty());
    assert_eq!((lib.sonic_shown().unwrap(), lib.sonic_moods().unwrap().len(), pending(&lib, &second()).len()), (None, 0, 3));
}

#[test]
fn moods_worked_out_before_a_rejection_are_not_written() {
    let lib = by(&["A"]);
    hear(&lib, 1, &first());
    let before = lib.sonic_rejections().unwrap();
    lib.reject_sonic("mood.sad", 1, &[1]).unwrap();
    assert_eq!(lib.set_sonic_moods(&first(), &HashMap::from([(1, "mood.sad")]), &before).unwrap(), None);
    assert!(lib.sonic_moods().unwrap().is_empty());
}

/// The one undone was the last, and its id would be the next one's.
#[test]
fn moods_worked_out_before_a_rejection_was_undone_and_another_made_are_not_written() {
    let lib = by(&["A", "B"]);
    [1, 2].iter().for_each(|track| hear(&lib, *track, &first()));
    lib.reject_sonic("mood.sad", 1, &[1]).unwrap();
    let before = lib.sonic_rejections().unwrap();
    lib.restore_sonic(&[before[0].id], &first(), "mood.sad", &[1]).unwrap();
    lib.reject_sonic("mood.sad", 2, &[2]).unwrap();
    assert_ne!(lib.sonic_rejections().unwrap()[0].id, before[0].id);
    assert_eq!(lib.set_sonic_moods(&first(), &HashMap::from([(2, "mood.sad")]), &before).unwrap(), None);
}

#[test]
fn what_is_left_says_what_cannot_be_reached_and_what_failed() {
    let lib = by(&["A", "B", "C", "D"]);
    hear(&lib, 1, &first());
    let fail = |track: i64| lib.save_sonic_failure(&lib.sonic_waiting(track).unwrap().unwrap(), &first(), Failure::Answered, "no").unwrap();
    fail(3);
    lib.db.execute_batch("UPDATE tracks SET reachable = 0 WHERE id = 4; UPDATE tracks SET present = 0 WHERE id = 2").unwrap();
    let left = || lib.sonic_left(&first(), &Scope::default()).unwrap().iter().map(|left| (left.track, left.reachable, left.failed)).collect::<Vec<_>>();
    assert_eq!(left(), [(4, false, false), (3, true, true)]);
    assert_eq!([1, 2, 4].map(|track| lib.sonic_holds(track).unwrap()), [true, false, true]);
    fail(3);
    assert_eq!(left(), [(4, false, false)], "given up");
}

#[test]
fn what_was_played_on_a_source_that_is_off_says_nothing() {
    let lib = by(&["Z", "A", "B", "A"]);
    let server = lib.source_id("subsonic", "home").unwrap();
    lib.db.execute_batch(&format!("UPDATE sources SET kind = 'server' WHERE id = {server}; UPDATE tracks SET source_id = {server} WHERE id = 4;
        INSERT INTO track_rollup (track_id, plays, last_played) VALUES (4, 9, 9), (3, 1, 1)")).unwrap();
    let only = |lib: &Library| lib.sonic_pending(&first(), &Scope { folder: None, only_played: true }).unwrap();
    let played = |lib: &Library| lib.sonic_played(9).unwrap().iter().map(|played| played.track).collect::<Vec<_>>();
    assert_eq!((only(&lib), played(&lib)), (vec![3, 2], vec![4, 3]));
    lib.db.execute("UPDATE sources SET enabled = 0 WHERE id = ?1", [server]).unwrap();
    assert_eq!((only(&lib), played(&lib)), (vec![3], vec![3]));
}

#[test]
fn a_vector_keeps_its_direction_in_half_the_room() {
    let vector: Vec<f32> = (0..VECTOR_LENGTH).map(|at| ((at * 37 % 101) as f32 - 20.0) / 61.0).collect();
    let packed = vector::pack(&vector).unwrap();
    assert_eq!(packed.len(), VECTOR_LENGTH * 2);
    let mut whole = vector.clone();
    assert!(vector::normalize(&mut whole));
    assert!((vector::dot(&vector::unit(&packed).unwrap(), &whole) - 1.0).abs() < 1e-5);
    assert!(vector::unit(&vector::pack(&[0.0; VECTOR_LENGTH]).unwrap()).is_none(), "points nowhere");
    assert!(vector::pack(&[f32::NAN; VECTOR_LENGTH]).is_none() && vector::pack(&[1.0]).is_none() && vector::unit(&[0, 1]).is_none());
}

/// Counting and reading scores go by the index that has them, never through
/// the rows, which are mostly vectors.
#[test]
fn counting_and_reading_scores_do_not_pass_through_the_vectors() {
    let lib = by(&["A"]);
    let plan = |sql: &str| -> String {
        let mut stmt = lib.db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let rows = stmt.query_map([], |row| row.get::<_, String>(3)).unwrap();
        rows.map(Result::unwrap).filter(|step| step.contains(" r ") || step.ends_with(" r") || step.contains("sonic_results")).collect::<Vec<_>>().join("; ")
    };
    let joined = concat!("FROM sonic_results r INDEXED BY sonic_results_scores CROSS JOIN tracks t ON t.id = r.track_id WHERE r.model = 'a' AND r.version = 1 AND ",
        playable!("t"), " AND ", same_music!("r", "t"));
    for sql in [
        format!("SELECT count(*) {joined}"),
        format!("SELECT r.track_id, r.happy, r.sad, r.relaxed, r.aggressive, r.party, r.danceability {joined} ORDER BY r.track_id"),
        "SELECT model, version FROM sonic_results GROUP BY model, version ORDER BY count(*) DESC, max(analyzed_at) DESC LIMIT 1".into(),
        "SELECT model, version, max(analyzed_at) FROM sonic_results HAVING count(*) > 0".into(),
        concat!("SELECT t.id FROM tracks t WHERE NOT EXISTS (SELECT 1 FROM sonic_results r INDEXED BY sonic_results_scores WHERE r.track_id = t.id AND r.model = 'a' AND r.version = 1 AND ",
            same_music!("r", "t"), ")").into(),
    ] {
        let plan = plan(&sql);
        assert!(plan.contains("COVERING INDEX sonic_results_scores"), "{sql}\n{plan}");
    }
}

#[test]
fn what_was_played_is_counted_apart() {
    let lib = by(&["A", "B", "C", "D", "E"]);
    let remote = lib.source_id("remote", "account").unwrap();
    lib.db.execute_batch("INSERT INTO play_events (track_id, source_id, started_at, played_ms, duration_ms) SELECT id, source_id, id, duration_ms, duration_ms FROM tracks WHERE id > 1").unwrap();
    lib.db.execute("UPDATE tracks SET source_id = ?1 WHERE id = 5", [remote]).unwrap();
    let played = |model: Option<&Model>| lib.sonic_counts(model).map(|counts| (counts.played_done, counts.played)).unwrap();
    assert_eq!(played(None), (0, 3), "neither the one never played nor the one of a server");
    hear(&lib, 1, &first());
    hear(&lib, 2, &first());
    assert_eq!(played(Some(&first())), (1, 3));
    let track = lib.sonic_waiting(3).unwrap().unwrap();
    for attempt in 0..pending::ATTEMPTS {
        assert_eq!(played(Some(&first())), (1, 3), "after {attempt} failures");
        lib.save_sonic_failure(&track, &first(), Failure::Unreadable, "").unwrap();
    }
    assert_eq!(played(Some(&first())), (2, 3), "one given up on is not waited for");
    assert_eq!(played(Some(&second())), (0, 3), "another model has heard nothing");
    lasts(&lib, 2, 90_000);
    assert_eq!(played(Some(&first())), (1, 3), "it has other music now");
}

#[test]
fn the_space_it_takes_is_about_what_forgetting_it_frees() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("library.db");
    let lib = Library::open(&path).unwrap();
    let local = lib.source_id("local", "default").unwrap();
    for id in 1..=600 {
        lib.db.execute("INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?3, 'A', 60000, 1)",
            params![id, local, format!("/music/{id}.flac")]).unwrap();
    }
    assert_eq!(lib.sonic_bytes().unwrap(), 0);
    let used = || {
        let number = |pragma: &str| lib.db.query_row(pragma, [], |row| row.get::<_, i64>(0)).unwrap();
        (number("PRAGMA page_count") - number("PRAGMA freelist_count")) * number("PRAGMA page_size")
    };
    let before = used();
    (1..=600).for_each(|id| hear(&lib, id, &first()));
    let (said, took) = (lib.sonic_bytes().unwrap() as f64, (used() - before) as f64);
    assert!((0.9..1.1).contains(&(said / took)), "it says {said} and takes {took}");
    lib.forget_sonic().unwrap();
    assert_eq!(lib.sonic_bytes().unwrap(), 0);
}
