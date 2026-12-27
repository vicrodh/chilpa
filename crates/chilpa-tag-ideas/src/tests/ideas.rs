use super::*;
use crate::{dismiss, offer_again, Reason};

fn names(ideas: &[Idea]) -> Vec<&str> {
    ideas.iter().map(|idea| idea.name.as_str()).collect()
}

#[test]
fn copies_come_by_the_name_of_their_tag_and_in_shelf_order() {
    let mut shelf = Shelf::new();
    for name in ["B10", "b2", "B1"] {
        let (_, tracks) = shelf.album(&format!("Dirt {name}"), 3, 0);
        // Copied from the last to the first, on a record of their own.
        let copies: Vec<i64> = tracks.iter().rev().map(|track| shelf.copy(*track)).collect();
        shelf.set(&format!("INSERT INTO albums (id, title, album_artist) VALUES ({}, 'Best {name}', 'Band')", copies[0]));
        for (at, copy) in copies.iter().enumerate() {
            shelf.set(&format!("UPDATE tracks SET artist = 'Band', album_id = {}, track_number = {} WHERE id = {copy}; UPDATE tracks SET artist = 'Band' WHERE id = {}", copies[0], 9 + copies.len() - at, tracks[tracks.len() - 1 - at]));
        }
        shelf.tag(name, &tracks);
    }
    let ideas = shelf.ideas(WITHOUT);
    assert_eq!(names(&ideas), ["B1", "b2", "B10"]);
    for idea in ideas {
        assert_eq!((idea.reason, idea.tracks.len()), (Reason::Copy, 3));
        assert!(idea.tracks.is_sorted_by(|a, b| a > b), "by their number: {:?}", idea.tracks);
    }
}

#[test]
fn a_copy_that_cannot_be_heard_is_not_counted() {
    let mut shelf = Shelf::new();
    let track = shelf.track();
    let copies = [shelf.copy(track), shelf.copy(track), shelf.copy(track)];
    shelf.tag("Night", &[track]);
    shelf.set(&format!("UPDATE tracks SET reachable = 0 WHERE id = {}; UPDATE tracks SET present = 0 WHERE id = {}", copies[0], copies[1]));
    assert_eq!(shelf.ideas(WITHOUT)[0].tracks, [copies[2]]);
}

#[test]
fn a_code_of_a_source_counts_when_one_recording_has_it() {
    let mut shelf = Shelf::new();
    let (one, other) = (shelf.track(), shelf.track());
    let copy = shelf.copy(one);
    let tag = shelf.tag("Night", &[]);
    shelf.set("UPDATE tracks SET isrc = 'us-aaa-00-00001'");
    shelf.tag_item(tag, "s", "USAAA0000001");
    assert!(shelf.ideas(WITHOUT).is_empty(), "it may be any of the two songs");
    shelf.set(&format!("UPDATE tracks SET isrc = NULL WHERE id = {other}"));
    assert_eq!(sorted(&shelf.ideas(WITHOUT)[0].tracks), [one, copy]);
}

#[test]
fn a_no_is_for_every_copy_of_the_recording() {
    let mut shelf = Shelf::new();
    let track = shelf.track();
    let copy = shelf.copy(track);
    let tag = shelf.tag("Night", &[track]);
    let idea = shelf.ideas(WITHOUT).remove(0);
    assert_eq!(idea.tracks, [copy]);
    dismiss(&shelf.library, &idea).unwrap();
    assert!(shelf.ideas(WITHOUT).is_empty());
    let later = shelf.copy(track);
    assert!(shelf.ideas(WITHOUT).is_empty(), "nor one that came later: {later}");
    let other = shelf.track();
    let another = shelf.copy(other);
    shelf.library.tag_tracks(tag, &[other], true, "hand").unwrap();
    assert_eq!(shelf.ideas(WITHOUT)[0].tracks, [another], "it says nothing of the others");
}

/// A no kept by an earlier version is of one track alone.
#[test]
fn a_no_said_of_one_copy_covers_the_mood_and_what_sounds_alike() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 25);
    let copy = shelf.copy(sad[0]);
    shelf.library.dismiss_suggestion("mood.sad", &format!("track:{copy}")).unwrap();
    assert_eq!(sorted(&shelf.ideas(WITH)[0].tracks), sad[1..]);
    let mut shelf = Shelf::new();
    let tag = shelf.learned("Night", 0.0);
    let (near, other) = (shelf.track(), shelf.track());
    shelf.hear(near, 0.02);
    shelf.hear(other, 0.03);
    let copy = shelf.copy(near);
    shelf.library.dismiss_suggestion(&format!("tag:{tag}"), &format!("track:{copy}")).unwrap();
    assert_eq!(shelf.ideas(WITH)[0].tracks, [other]);
}

#[test]
fn what_was_turned_down_leaves_its_room_to_the_next() {
    let mut shelf = Shelf::new();
    shelf.learned("Night", 0.0);
    let near: Vec<i64> = (0..40).map(|at| { let track = shelf.track(); shelf.hear(track, 0.025 + at as f32 / 10_000.0); track }).collect();
    let first = shelf.ideas(WITH).remove(0);
    assert_eq!((first.reason, sorted(&first.tracks)), (Reason::Similar, near[..25].to_vec()));
    dismiss(&shelf.library, &first).unwrap();
    assert_eq!(sorted(&shelf.ideas(WITH)[0].tracks), near[25..]);
}

#[test]
fn a_recording_is_offered_once_and_not_when_a_copy_has_the_tag() {
    let mut shelf = Shelf::new();
    let tag = shelf.learned("Night", 0.0);
    let own = shelf.tagged(tag)[0];
    let same = shelf.copy(own);
    let near = shelf.track();
    let twice = shelf.copy(near);
    for track in [same, near, twice] {
        shelf.hear(track, 0.02);
    }
    let far = shelf.track();
    shelf.hear(far, 30.0);
    assert_eq!(shelf.ideas(WITH)[0].tracks, [near]);
    let few = shelf.track();
    shelf.hear(few, 30.0);
    shelf.tag("Few", &[few]);
    assert_eq!(names(&shelf.ideas(WITH)), ["Night"], "one track teaches nothing");
}

#[test]
fn three_are_ready_at_most_the_tags_there_are_before_the_moods() {
    let mut shelf = Shelf::new();
    shelf.mood("mood.sad", 20);
    shelf.mood("mood.happy", 30);
    // Each far from the others, with as many to offer.
    for (at, name) in ["B10", "B2"].into_iter().enumerate() {
        let away = 10.0f32.powi(at as i32 + 1);
        shelf.learned(name, away);
        let near = shelf.track();
        shelf.hear(near, away + 0.02);
    }
    let ideas = shelf.ideas(WITH);
    assert_eq!(names(&ideas), ["B2", "B10", "Happy"]);
    assert_eq!((ideas[2].tag, ideas[2].word.as_deref(), ideas[2].tracks.len()), (None, Some("mood.happy"), 30));
    shelf.set("DELETE FROM tags WHERE name <> 'B2'");
    assert_eq!(names(&shelf.ideas(WITH)), ["B2", "Happy", "Melancholic"], "the one with the most first");
}

#[test]
fn a_mood_that_is_a_tag_is_offered_only_what_it_lacks() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 22);
    let twice = shelf.copy(sad[3]);
    let tag = shelf.library.word_tag("mood.sad", "Melancholic", "mood").unwrap();
    shelf.library.tag_tracks(tag, &sad[..20], true, "accepted").unwrap();
    shelf.library.tag_tracks(tag, &[sad[3]], false, "accepted").unwrap();
    shelf.library.tag_tracks(tag, &[twice], true, "hand").unwrap();
    let ideas = shelf.ideas(WITH);
    assert_eq!((ideas.len(), ideas[0].tag.map(|tag| tag.number), ideas[0].reason), (1, Some(tag), Reason::Mood));
    assert_eq!(sorted(&ideas[0].tracks), sad[20..], "a copy has it for the recording");
}

#[test]
fn moods_come_in_their_order_and_play_shuffled() {
    let mut shelf = Shelf::new();
    shelf.mood("mood.party", 40);
    let sad = shelf.mood("mood.sad", 20);
    let ideas = shelf.ideas(WITH);
    assert_eq!(names(&ideas), ["Melancholic", "Party"]);
    assert_eq!(sorted(&ideas[0].tracks), sad);
    assert_ne!(ideas[0].tracks, sad);
    assert_ne!(ideas[0].tracks, shelf.ideas(Given { seed: 2, ..WITH })[0].tracks);
}

#[test]
fn what_the_blacklist_hides_is_offered_nowhere() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 21);
    let copy = shelf.copy(sad[0]);
    shelf.block(&format!("Artist {}", sad[0]));
    assert_eq!(sorted(&shelf.ideas(WITH)[0].tracks), sad[1..]);
    shelf.tag("Night", &sad[..1]);
    assert!(shelf.ideas(WITHOUT).is_empty(), "{copy}");
}

/// The one hidden is the best of the recording, and nobody heard it.
#[test]
fn a_copy_the_blacklist_hides_leaves_its_place_to_the_next_one() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 20);
    let hidden = shelf.better(sad[0]);
    let away = shelf.better(sad[0]);
    shelf.set(&format!("UPDATE tracks SET reachable = 0 WHERE id = {away}"));
    shelf.block(&format!("Artist {hidden}"));
    let ideas = shelf.ideas(WITH);
    assert_eq!(ideas.iter().map(|idea| sorted(&idea.tracks)).collect::<Vec<_>>(), [sad]);

    let mut shelf = Shelf::new();
    shelf.learned("Night", 0.0);
    let near = shelf.track();
    shelf.hear(near, 0.02);
    let hidden = shelf.better(near);
    shelf.block(&format!("Artist {hidden}"));
    assert_eq!(shelf.ideas(WITH).iter().map(|idea| idea.tracks.clone()).collect::<Vec<_>>(), [[near]]);
}

/// And the only one that was heard may be the one hidden.
#[test]
fn a_hidden_copy_speaks_for_the_ones_that_are_not() {
    let mut shelf = Shelf::new();
    let mut sad = shelf.mood("mood.sad", 20);
    let shown = shelf.better(sad[0]);
    shelf.set(&format!("UPDATE tracks SET bit_depth = 8 WHERE id = {shown}"));
    shelf.set(&format!("UPDATE tracks SET bit_depth = 24, sample_rate_hz = 96000 WHERE id = {}", sad[0]));
    shelf.block(&format!("Artist {}", sad[0]));
    sad[0] = shown;
    assert_eq!(shelf.ideas(WITH).iter().map(|idea| sorted(&idea.tracks)).collect::<Vec<_>>(), [sorted(&sad)]);
}

#[test]
fn a_tag_of_their_own_named_as_a_mood_is_the_tag_of_that_mood() {
    for name in ["mELANCHOLIC", "Melancólica"] {
        let mut shelf = Shelf::new();
        chilpa_i18n::set_language("es");
        let own: Vec<i64> = (0..6).map(|_| { let track = shelf.track(); shelf.hear(track, 0.0); track }).collect();
        let tag = shelf.tag(name, &own);
        let sad = shelf.mood("mood.sad", 25);
        sad.iter().for_each(|track| shelf.hear(*track, 0.0));
        let sad = { shelf.put(own[0], "mood.sad"); sad };
        let ideas = shelf.ideas(WITH);
        assert_eq!(names(&ideas), [name], "one line, by the name it was given");
        assert_eq!((sorted(&ideas[0].tracks), ideas[0].reason), (sad.clone(), Reason::Mood));
        shelf.take(&ideas[0]).unwrap();
        assert_eq!(shelf.library.tags().unwrap().len(), 1, "no other is made");
        assert_eq!(shelf.tagged(tag).len(), 31);
        // Turned down as that tag, and not offered again as the mood.
        shelf.library.tag_tracks(tag, &sad, false, "hand").unwrap();
        assert!(shelf.dismiss(&ideas[0]));
        assert!(shelf.ideas(WITH).is_empty());
    }
}

#[test]
fn what_is_left_of_a_mood_has_to_be_enough_to_make_a_tag() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 20);
    assert_eq!(shelf.ideas(WITH).len(), 1);
    shelf.block(&format!("Artist {}", sad[0]));
    assert!(shelf.ideas(WITH).is_empty(), "nineteen can be heard");
    let tag = shelf.library.word_tag("mood.sad", "Melancholic", "mood").unwrap();
    shelf.library.tag_tracks(tag, &sad[1..18], true, "hand").unwrap();
    assert_eq!(sorted(&shelf.ideas(WITH)[0].tracks), sad[18..], "a tag there is grows by any number");
}

#[test]
fn what_is_turned_down_by_mistake_is_offered_again() {
    let mut shelf = Shelf::new();
    let track = shelf.track();
    let copies = [shelf.copy(track), shelf.copy(track)];
    let tag = shelf.tag("Night", &[track]);
    shelf.library.dismiss_suggestion(&format!("tag:{tag}"), "track:900").unwrap();
    let idea = shelf.ideas(WITHOUT).remove(0);
    let refused = dismiss(&shelf.library, &idea).unwrap().unwrap();
    assert!(shelf.ideas(WITHOUT).is_empty());
    assert!(offer_again(&shelf.library, &refused).unwrap());
    assert_eq!((sorted(&shelf.ideas(WITHOUT)[0].tracks), shelf.refused()), (copies.to_vec(), 1));
    // For one that has gone there is nothing to take back.
    let refused = dismiss(&shelf.library, &idea).unwrap().unwrap();
    shelf.library.delete_tag(tag).unwrap();
    assert!(!offer_again(&shelf.library, &refused).unwrap());
}
