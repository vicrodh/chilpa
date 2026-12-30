use super::*;
use crate::{state, State};

fn parts(page: &Page) -> Vec<&'static str> {
    page.sections.iter().map(|section| match section {
        Section::Ready(_) => "ready",
        Section::Copies(_) => "copies",
        Section::Moods(_) => "moods",
        Section::Heard { first: true, .. } => "heard first",
        Section::Heard { first: false, .. } => "heard after",
    }).collect()
}

#[test]
fn the_page_has_four_faces() {
    let mut shelf = Shelf::new();
    shelf.mood("mood.sad", 20);
    let (_, tracks) = shelf.album("Dirt", 2, 100);
    let new = shelf.page(WITH);
    assert_eq!((new.state, parts(&new), new.mention_moods), (State::NewWithMoods, vec!["moods", "heard after"], false));
    let new = shelf.page(WITHOUT);
    assert_eq!((new.state, parts(&new), new.mention_moods), (State::New, vec!["heard first"], true));
    shelf.copy(tracks[0]);
    shelf.tag("Night", &tracks);
    let tags = shelf.page(WITH);
    assert_eq!((tags.state, parts(&tags), tags.mention_moods), (State::TagsWithMoods, vec!["ready"], false));
    let tags = shelf.page(WITHOUT);
    assert_eq!((tags.state, parts(&tags), tags.mention_moods), (State::Tags, vec!["copies"], true));
    assert!(tags.state.has_tags() && !new.state.has_tags());
    for given in [WITH, WITHOUT] {
        assert_eq!(state(&shelf.library, &given).unwrap(), shelf.page(given).state);
    }
}

#[test]
fn no_face_has_a_part_with_nothing_in_it() {
    let mut shelf = Shelf::new();
    for given in [WITH, WITHOUT] {
        assert_eq!(parts(&shelf.page(given)), Vec::<&str>::new(), "an empty library");
    }
    // Nineteen are not enough for a mood.
    shelf.mood("mood.sad", 19);
    shelf.album("Dirt", 1, 100);
    assert_eq!(parts(&shelf.page(WITH)), ["heard first"]);
    assert_eq!(parts(&shelf.page(WITHOUT)), ["heard first"]);
    shelf.tag("Night", &[]);
    for given in [WITH, WITHOUT] {
        assert_eq!(parts(&shelf.page(given)), Vec::<&str>::new());
    }
}

#[test]
fn without_suggestions_it_is_as_without_moods_and_says_nothing_of_them() {
    let mut shelf = Shelf::new();
    let sad = shelf.mood("mood.sad", 20);
    shelf.album("Dirt", 1, 100);
    let quiet = Given { suggest: false, ..WITH };
    assert_eq!((parts(&shelf.page(quiet)), shelf.page(quiet).mention_moods), (vec!["heard first"], false));
    shelf.copy(sad[0]);
    shelf.tag("Night", &sad[..1]);
    assert_eq!((parts(&shelf.page(quiet)), shelf.page(quiet).mention_moods), (vec!["copies"], false));
    assert!(!shelf.page(Given { mention: false, ..WITHOUT }).mention_moods, "for good");
}

#[test]
fn what_was_heard_is_five_records_without_a_tag_the_last_one_first() {
    let mut shelf = Shelf::new();
    let titles = |shelf: &Shelf| match &shelf.page(WITHOUT).sections[..] {
        [Section::Heard { albums, .. }] => albums.iter().map(|album| album.title.clone()).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    shelf.album("Never heard", 1, 0);
    for title in ["B10", "B2", "B1"] {
        shelf.album(title, 1, 100);
    }
    let gone = shelf.album("Not here", 1, 400).1[0];
    shelf.set(&format!("UPDATE tracks SET reachable = 0 WHERE id = {gone}"));
    assert_eq!(titles(&shelf), ["B1", "B2", "B10"]);
    let (whole, _) = shelf.album("Whole", 2, 300);
    let (_, one) = shelf.album("One of them", 2, 301);
    for at in 0..5 {
        shelf.album(&format!("C{at}"), 1, 200 + at);
    }
    assert_eq!(titles(&shelf), ["One of them", "Whole", "C4", "C3", "C2"]);
    // A tag anywhere on it is enough, read here as the page with none does.
    let tag = shelf.library.create_tag("Night", "mine").unwrap();
    shelf.library.tag_albums(tag, &[whole], true, "hand").unwrap();
    shelf.library.tag_tracks(tag, &one[1..], true, "hand").unwrap();
    let left: Vec<String> = crate::heard::heard(&shelf.library).unwrap().into_iter().map(|album| album.title).collect();
    assert_eq!(left, ["C4", "C3", "C2", "C1", "C0"]);
}

#[test]
fn many_tagged_records_do_not_hide_the_ones_heard_before_them() {
    let mut shelf = Shelf::new();
    let old = shelf.album("Old", 1, 1).0;
    let tag = shelf.library.create_tag("Night", "mine").unwrap();
    for at in 0..100 {
        let id = shelf.album(&format!("R{at}"), 1, 10 + at).0;
        shelf.library.tag_albums(tag, &[id], true, "hand").unwrap();
    }
    let left: Vec<i64> = crate::heard::heard(&shelf.library).unwrap().into_iter().map(|album| album.id).collect();
    assert_eq!(left, [old]);
}

/// On the disk and with its last ids far off, as a large one has them.
fn large(folder: &std::path::Path) -> Shelf {
    let mut shelf = Shelf::at(&folder.join("library.db"));
    let sad = shelf.mood("mood.sad", 25);
    shelf.mood("mood.happy", 21);
    shelf.copy(sad[0]);
    shelf.learned("Night", 0.0);
    let near = shelf.track();
    shelf.hear(near, 0.02);
    shelf.next = 100_000;
    let far = shelf.track();
    shelf.hear(far, 0.021);
    shelf.put(far, "mood.happy");
    shelf.album("Dirt", 2, 100);
    shelf
}

#[test]
fn a_large_one_has_the_same_page_as_when_nobody_helps_to_read_it() {
    let folder = tempfile::tempdir().unwrap();
    let shelf = large(folder.path());
    for tags in [true, false] {
        for given in [WITH, WITHOUT] {
            let page = shelf.page(given);
            // Nobody else would see what is being written.
            shelf.set("BEGIN");
            assert_eq!(page, shelf.page(given));
            shelf.set("COMMIT");
            assert_eq!(page.state.has_tags(), tags);
        }
        shelf.set("DELETE FROM tags");
    }
    assert_eq!(parts(&shelf.page(WITH)), ["moods", "heard after"]);
}

// Closed to others and not moved away: on a Mac, SQLite stops reading a
// database that is renamed while it is open.
#[cfg(unix)]
#[test]
fn it_is_read_all_the_same_when_no_other_can_open_it() {
    let folder = tempfile::tempdir().unwrap();
    let shelf = large(folder.path());
    let page = shelf.page(WITH);
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(folder.path().join("library.db"), std::fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(shelf.page(WITH), page);
}

#[test]
fn a_library_of_a_few_tracks_has_its_page() {
    let mut shelf = Shelf::new();
    let tag = shelf.learned("Night", 0.0);
    let near = shelf.track();
    shelf.hear(near, 0.02);
    let copy = shelf.copy(near);
    let ideas = shelf.ideas(WITH);
    assert_eq!((ideas.len(), ideas[0].tracks.as_slice()), (1, &[near][..]));
    shelf.library.tag_tracks(tag, &[near], true, "hand").unwrap();
    assert!(shelf.ideas(WITH).is_empty());
    assert_eq!(shelf.ideas(WITHOUT)[0].tracks, [copy]);
}

#[test]
fn it_is_read_again_once_when_the_model_changes_meanwhile() {
    let mut shelf = Shelf::new();
    let track = shelf.track();
    shelf.put(track, "mood.sad");
    let reads = std::cell::Cell::new(0);
    let read = |changes: usize| {
        reads.set(0);
        crate::page::of_one_model(&shelf.library, || {
            reads.set(reads.get() + 1);
            if reads.get() <= changes {
                shelf.library.set_sonic_moods(&Model::new("model", 10 * changes as i64 + reads.get() as i64), &HashMap::<i64, &str>::new(), &[])?;
            }
            Ok(())
        }).unwrap();
        reads.get()
    };
    assert_eq!((read(0), read(1), read(5)), (1, 2, 2));
}
