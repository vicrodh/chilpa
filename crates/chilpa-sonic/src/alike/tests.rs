use super::*;
use crate::fixtures::Shelf;

fn found(shelf: &Shelf, track: i64, limit: usize) -> Vec<(i64, bool)> {
    like(&shelf.library, track, limit).unwrap().unwrap().into_iter().map(|alike| (alike.track, alike.near)).collect()
}

/// Finding 5.
#[test]
fn only_the_closest_twentieth_counts_as_alike() {
    let mut shelf = Shelf::new();
    (0..10).for_each(|at| { shelf.add(&format!("A{at}"), [0.5; 6]); });
    let few = found(&shelf, 1, 50);
    assert_eq!(few.len(), 9);
    assert!(few.iter().all(|(_, near)| !near), "the nearest of ten may be nothing alike");
    assert_eq!(few[..2], [(2, false), (3, false)], "and they come by how close they are");
    (10..100).for_each(|at| { shelf.add(&format!("A{at}"), [0.5; 6]); });
    let many = found(&shelf, 1, 50);
    assert_eq!(many.iter().filter(|(_, near)| *near).map(|(track, _)| *track).collect::<Vec<_>>(), [2, 3, 4, 5, 6]);
    assert_eq!(many.len(), 50);
    let unheard = shelf.track("New");
    assert!(like(&shelf.library, unheard, 5).unwrap().is_none(), "nothing is known of it");
    assert!(like(&shelf.library, 77_777, 5).unwrap().is_none());
}

#[test]
fn a_recording_comes_once_and_never_its_own_copies_and_all_of_one_version() {
    let mut shelf = Shelf::new();
    (0..6).for_each(|at| { shelf.add(&format!("A{at}"), [0.5; 6]); });
    let own = shelf.copy(1);
    shelf.hear(own, 1, [0.5; 6]);
    let other = shelf.copy(2);
    shelf.hear(other, 1, [0.5; 6]);
    shelf.set(&format!("UPDATE tracks SET bit_depth = 24, sample_rate_hz = 48000 WHERE id = {other}"));
    // The next version has heard one of them so far.
    shelf.hear(3, 2, [0.5; 6]);
    let tracks: Vec<(i64, usize)> = like(&shelf.library, 1, 50).unwrap().unwrap().into_iter().map(|alike| (alike.track, alike.copies)).collect();
    assert_eq!(tracks, [(other, 2), (3, 1), (4, 1), (5, 1), (6, 1)]);
}

/// Copies.
#[test]
fn an_unheard_better_copy_of_what_is_played_is_the_seed_and_what_plays() {
    let mut shelf = Shelf::new();
    let played = shelf.add("One", [0.5; 6]);
    let less = shelf.add("Two", [0.5; 6]);
    // The better copy is neither played nor analyzed.
    let better = shelf.copy(played);
    shelf.set(&format!("UPDATE tracks SET bit_depth = 16, sample_rate_hz = 44100 WHERE id = {better};
        INSERT INTO track_rollup (track_id, plays, last_played) VALUES ({played}, 40, 1000), ({less}, 30, 2000)"));
    assert_eq!(like_seeds(&shelf.library).unwrap(), [better, less]);
    assert_eq!(found(&shelf, better, 5), [(less, false)], "it goes by the copy that was heard");
    assert_eq!(found(&shelf, less, 5), [(better, false)]);
}

#[test]
fn seeds_are_of_five_artists_by_what_was_played_of_every_copy() {
    let mut shelf = Shelf::new();
    let rows: Vec<i64> = ["A", "A", "B", "C", "D", "E", "F"].iter().map(|artist| shelf.add(artist, [0.5; 6])).collect();
    let copy = shelf.copy(rows[2]);
    let unheard = shelf.track("G");
    let month = 30 * 24 * 60 * 60;
    let plays = [(rows[0], 9, month), (rows[1], 8, month), (rows[2], 4, month), (copy, 6, month), (rows[3], 7, month + 5),
        (rows[4], 6, month), (rows[5], 5, month), (rows[6], 99, 1), (unheard, 50, month)];
    for (track, count, when) in plays {
        shelf.set(&format!("INSERT INTO track_rollup (track_id, plays, last_played) VALUES ({track}, {count}, {when})"));
    }
    assert_eq!(like_seeds(&shelf.library).unwrap(), [rows[2], rows[0], rows[3], rows[4], rows[5]],
        "four and six are ten; one of an artist; nothing not analyzed; and what is older than a month goes last");
    assert!(like_seeds(&Shelf::new().library).unwrap().is_empty());
}
