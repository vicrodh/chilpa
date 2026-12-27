use super::*;
use crate::{take, undo};
use chilpa_library::store::tags::TagRule;

#[test]
fn what_is_taken_is_what_was_shown() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 20);
    let idea = shelf.ideas(WITH).remove(0);
    // Two more come, and one gets the word by hand, before it is pressed.
    shelf.mood("mood.sad", 2);
    let taken = take(&shelf.library, &idea).unwrap();
    assert!(taken.made);
    assert_eq!((sorted(&taken.tracks), shelf.tagged(taken.tag)), (sad.clone(), sad));
    let tag = shelf.library.tags().unwrap().remove(0);
    assert_eq!((tag.name.as_str(), tag.group.as_str(), tag.word_key.as_deref()), ("Melancholic", "mood", Some("mood.sad")));
    assert_eq!(shelf.ideas(WITH)[0].tracks.len(), 2, "what came later is offered apart");
}

#[test]
fn undoing_leaves_what_others_put() {
    let mut shelf = Shelf::new();
    shelf.mood("mood.sad", 20);
    let idea = shelf.ideas(WITH).remove(0);
    let taken = take(&shelf.library, &idea).unwrap();
    undo(&shelf.library, &taken).unwrap();
    assert!(shelf.library.tags().unwrap().is_empty(), "the tag goes with them");
    assert_eq!(shelf.ideas(WITH)[0].tracks, idea.tracks, "and it is offered again");
    let taken = take(&shelf.library, &idea).unwrap();
    let mine = shelf.track();
    shelf.library.tag_tracks(taken.tag, &[mine], true, "hand").unwrap();
    undo(&shelf.library, &taken).unwrap();
    assert_eq!(shelf.tagged(taken.tag), [mine], "it has another track by now");
    // Of one that had some by hand, only what was added comes off.
    shelf.library.tag_tracks(taken.tag, &idea.tracks[..3], true, "hand").unwrap();
    let taken = take(&shelf.library, &idea).unwrap();
    assert!(!taken.made && taken.tracks.len() == 17);
    undo(&shelf.library, &taken).unwrap();
    assert_eq!(shelf.tagged(taken.tag).len(), 4);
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
    let taken = take(&shelf.library, &idea).unwrap();
    assert_eq!(held(&shelf), 2);
    undo(&shelf.library, &taken).unwrap();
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
    assert!(take(&shelf.library, &idea).is_err());
    assert!(shelf.library.tags().unwrap().is_empty());
}
