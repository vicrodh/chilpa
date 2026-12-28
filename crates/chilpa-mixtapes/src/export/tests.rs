use super::*;
use crate::play::tests::{asked, here, missing, set, Stand};

fn names(names: &[&str]) -> Vec<String> { names.iter().map(|name| name.to_string()).collect() }

#[test]
fn its_tracks_come_once_and_in_order_when_every_item_was_answered() {
    let mut player = Stand::default();
    let (mut export, questions) = Export::begin(vec![asked("A"), here("B", &["b1", "b2"]), missing("C"), asked("D"), asked("A")], &mut player);
    let places: Vec<usize> = questions.into_iter().flatten().map(|(at, _)| at).collect();
    assert_eq!(places, [0, 3], "what is there twice is asked for once");
    assert_eq!(export.resolved(), None);
    export.answered(vec![(3, Err(Why::TimedOut))], &mut player);
    assert_eq!(export.resolved(), None);
    export.answered(vec![(0, Ok(names(&["a1"])))], &mut player);
    let found = export.resolved().unwrap();
    assert_eq!(found.paths, names(&["a1", "b1", "b2", "a1"]));
    assert_eq!(found.missed, "2 of 5 items could not be opened: C, D");
    assert_eq!(export.resolved(), None, "once");
    assert!(player.told().is_empty() && player.now.wishes == 0, "nothing plays, and it is no press");
}

#[test]
fn what_stays_out_of_a_queue_stays_out_of_the_file() {
    let mut player = Stand { refused: set(&["a1", "r1"]), hidden: set(&["h1"]), ..Stand::default() };
    let (mut export, _) = Export::begin(vec![here("A", &["a1", "a2"]), here("H", &["h1"]), here("R", &["r1"])], &mut player);
    let found = export.resolved().unwrap();
    assert_eq!(found.paths, names(&["a2"]));
    assert_eq!(found.missed, "1 of 3 items could not be opened: R", "of what the blacklist hides nothing is said");
}

#[test]
fn one_with_nothing_in_it_has_no_tracks() {
    let (mut export, questions) = Export::begin(Vec::new(), &mut Stand::default());
    assert!(questions.is_empty());
    assert_eq!(export.resolved(), Some(Resolved::default()));
}

#[test]
fn what_was_kept_names_only_a_track_without_a_title() {
    let kept = [("one".to_string(), ("Kept".to_string(), "Eva".to_string()))].into();
    let sheet = Sheet { name: String::new(), description: String::new(), kept };
    assert_eq!(sheet.named("one", "").map(|(title, artist)| (title.as_str(), artist.as_str())), Some(("Kept", "Eva")));
    assert_eq!((sheet.named("one", "Said now"), sheet.named("two", "")), (None, None));
}
