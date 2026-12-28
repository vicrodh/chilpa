use super::*;
use chilpa_library::store::tags::TagRule;

#[test]
fn what_is_taken_is_what_was_shown() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 20);
    let idea = shelf.ideas(WITH).remove(0);
    // Two more come, and one gets the word by hand, before it is pressed.
    shelf.mood("mood.sad", 2);
    let taken = shelf.take(&idea).unwrap();
    assert_eq!(taken.made.as_deref(), Some("Melancholic"));
    assert_eq!((sorted(&taken.tracks), shelf.tagged(taken.tag.number)), (sad.clone(), sad));
    let tag = shelf.library.tags().unwrap().remove(0);
    assert_eq!((tag.name.as_str(), tag.group.as_str(), tag.word_key.as_deref()), ("Melancholic", "mood", Some("mood.sad")));
    assert_eq!(shelf.ideas(WITH)[0].tracks.len(), 2, "what came later is offered apart");
}

#[test]
fn undoing_leaves_what_others_put() {
    let mut shelf = Shelf::new();
    shelf.mood("mood.sad", 20);
    let idea = shelf.ideas(WITH).remove(0);
    let taken = shelf.take(&idea).unwrap();
    assert!(shelf.undo(&taken));
    assert!(shelf.library.tags().unwrap().is_empty(), "the tag goes with them");
    assert_eq!(shelf.ideas(WITH)[0].tracks, idea.tracks, "and it is offered again");
    let taken = shelf.take(&idea).unwrap();
    let mine = shelf.track();
    shelf.library.tag_tracks(taken.tag.number, &[mine], true, "hand").unwrap();
    assert!(shelf.undo(&taken));
    assert_eq!(shelf.tagged(taken.tag.number), [mine], "it has another track by now");
    // Of one that had some by hand, only what was added comes off.
    shelf.library.tag_tracks(taken.tag.number, &idea.tracks[..3], true, "hand").unwrap();
    let taken = shelf.take(&idea).unwrap();
    assert!(taken.made.is_none() && taken.tracks.len() == 17);
    assert!(shelf.undo(&taken));
    assert_eq!(shelf.tagged(taken.tag.number).len(), 4);
}

#[test]
fn the_lists_made_of_the_tag_follow() {
    let mut shelf = Shelf::new();
    let track = shelf.track();
    let copy = shelf.copy(track);
    let tag = shelf.tag("Night", &[track]);
    let list = shelf.library.save_tag_list(None, "Road", &TagRule { all_of: vec![tag], ..Default::default() }, None, None).unwrap();
    let held = |shelf: &Shelf| shelf.library.playlist_entries(list).unwrap().len();
    let idea = shelf.ideas(WITHOUT).remove(0);
    assert_eq!(idea.tracks, [copy]);
    let taken = shelf.take(&idea).unwrap();
    assert_eq!(held(&shelf), 2);
    assert!(shelf.undo(&taken));
    assert_eq!(held(&shelf), 1);
}

#[test]
fn an_idea_of_a_tag_that_is_gone_puts_nothing() {
    let mut shelf = Shelf::new();
    let track = shelf.track();
    shelf.copy(track);
    let tag = shelf.tag("Night", &[track]);
    let idea = shelf.ideas(WITHOUT).remove(0);
    shelf.library.delete_tag(tag).unwrap();
    assert!(shelf.take(&idea).is_none());
    assert!(shelf.library.tags().unwrap().is_empty());
}

/// "Night" with a copy to offer, gone, and another tag with its number.
fn replaced() -> (Shelf, Idea, i64) {
    let mut shelf = Shelf::new();
    let track = shelf.track();
    shelf.copy(track);
    let night = shelf.tag("Night", &[track]);
    let idea = shelf.ideas(WITHOUT).remove(0);
    shelf.library.delete_tag(night).unwrap();
    let other = shelf.tag("Morning", &[]);
    assert_eq!(other, night, "the number is given again");
    (shelf, idea, other)
}

#[test]
fn another_tag_with_the_number_of_one_that_is_gone_gets_nothing() {
    let (shelf, idea, other) = replaced();
    assert!(shelf.take(&idea).is_none(), "it says so");
    assert!(shelf.tagged(other).is_empty());
    assert!(!shelf.dismiss(&idea), "and so does turning it down");
    assert_eq!(shelf.refused(), 0);
}

#[test]
fn undoing_does_not_touch_another_tag_with_the_same_number() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 20);
    let taken = shelf.take(&shelf.ideas(WITH)[0]).unwrap();
    let made = shelf.library.tags().unwrap()[0].id;
    shelf.library.delete_tag(made).unwrap();
    let other = shelf.tag("Morning", &[]);
    assert_eq!(other, made, "the number is given again");
    shelf.library.tag_tracks(other, &sad, true, "accepted").unwrap();
    assert!(!shelf.undo(&taken), "it says so");
    assert_eq!(shelf.tagged(other), sad);
    // Nor is an empty one taken for the one it made.
    shelf.library.tag_tracks(other, &sad, false, "accepted").unwrap();
    assert!(!shelf.undo(&taken));
    assert_eq!(shelf.library.tags().unwrap().len(), 1);
}

#[test]
fn a_mood_whose_tag_was_deleted_does_not_make_it_again() {
    let mut shelf = Shelf::new();
    shelf.mood("mood.sad", 20);
    let tag = shelf.library.word_tag("mood.sad", "Melancholic", "mood").unwrap();
    let idea = shelf.ideas(WITH).remove(0);
    shelf.library.delete_tag(tag).unwrap();
    assert!(shelf.take(&idea).is_none());
    assert!(!shelf.dismiss(&idea));
    assert_eq!((shelf.library.tags().unwrap().len(), shelf.refused()), (0, 0));
}

#[test]
fn a_mood_that_was_no_tag_goes_to_the_one_made_since() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 20);
    let idea = shelf.ideas(WITH).remove(0);
    let own = shelf.tag("melancholic", &[]);
    let taken = shelf.take(&idea).unwrap();
    assert_eq!((shelf.tagged(own), shelf.library.tags().unwrap().len()), (sad, 1));
    assert!(shelf.undo(&taken));
    assert_eq!(shelf.library.tags().unwrap().len(), 1, "it was not made for this");
}

#[test]
fn what_was_turned_down_for_a_tag_goes_with_it() {
    let mut shelf = Shelf::new();
    shelf.mood("mood.sad", 20);
    let tag = shelf.library.word_tag("mood.sad", "Melancholic", "mood").unwrap();
    assert!(shelf.dismiss(&shelf.ideas(WITH)[0]));
    assert_eq!((shelf.refused(), shelf.ideas(WITH).len()), (20, 0));
    shelf.library.delete_tag(tag).unwrap();
    assert_eq!((shelf.refused(), shelf.ideas(WITH).len()), (0, 1));
}

/// The no was said before the tag was made, so it is not of what is undone.
#[test]
fn undoing_leaves_what_was_turned_down_before() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 25);
    shelf.library.turn_down_offer(None, "mood.sad", &sad[..3]).unwrap();
    let idea = shelf.ideas(WITH).remove(0);
    let taken = shelf.take(&idea).unwrap();
    assert!(shelf.undo(&taken));
    assert!(shelf.library.tags().unwrap().is_empty());
    assert_eq!(sorted(&shelf.ideas(WITH)[0].tracks), sad[3..]);
}

#[test]
fn a_tag_they_renamed_is_theirs_and_stays() {
    let mut shelf = Shelf::new();
    shelf.mood("mood.sad", 20);
    let taken = shelf.take(&shelf.ideas(WITH)[0]).unwrap();
    let made = shelf.library.tags().unwrap()[0].id;
    shelf.library.rename_tag(made, "Rainy").unwrap();
    assert!(shelf.undo(&taken));
    assert!(shelf.tagged(made).is_empty());
    assert_eq!(shelf.library.tags().unwrap()[0].name, "Rainy");
}

#[test]
fn a_tag_in_use_by_a_record_or_a_list_stays() {
    for of_a_record in [true, false] {
        let mut shelf = Shelf::new();
        shelf.mood("mood.sad", 20);
        let taken = shelf.take(&shelf.ideas(WITH)[0]).unwrap();
        let made = shelf.library.tags().unwrap()[0].id;
        let (record, tracks) = shelf.album("Dirt", 2, 0);
        if of_a_record {
            shelf.library.tag_albums(made, &[record], true, "hand").unwrap();
        } else {
            shelf.library.save_tag_list(None, "Road", &TagRule { none_of: vec![made], any_of: vec![made], ..Default::default() }, None, None).unwrap();
        }
        assert!(shelf.undo(&taken));
        assert_eq!(shelf.tagged(made), if of_a_record { tracks } else { Vec::new() });
        assert_eq!(shelf.library.tags().unwrap().len(), 1);
    }
}

/// Taken twice, with the tag off one of them in between.
#[test]
fn undoing_takes_off_only_what_that_time_put() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 20);
    let idea = shelf.ideas(WITH).remove(0);
    let first = shelf.take(&idea).unwrap();
    let made = shelf.library.tags().unwrap()[0].id;
    shelf.library.tag_tracks(made, &sad[..2], false, "hand").unwrap();
    shelf.library.tag_tracks(made, &sad[..1], true, "hand").unwrap();
    let second = shelf.take(&shelf.ideas(WITH)[0]).unwrap();
    assert!(shelf.undo(&first));
    assert_eq!(shelf.tagged(made), sad[..2]);
    assert!(shelf.undo(&second));
    assert_eq!(shelf.tagged(made), sad[..1]);
}
