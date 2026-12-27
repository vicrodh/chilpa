use super::*;
use crate::play::tests::{asked, here, missing, set, Stand, NOTHING};
use crate::play::Sound;
use rand::rngs::StdRng;
use rand::SeedableRng;

/// Every track of the stand-in is a song of its own name; one that ends in
/// ".iso" holds two.
impl Mixer for Stand {
    fn tracks(&self, paths: &[String]) -> Vec<String> {
        paths.iter().flat_map(|path| match path.strip_suffix(".iso") {
            Some(disc) => vec![format!("{disc}#1"), format!("{disc}#2")],
            None => vec![path.clone()],
        }).collect()
    }
    fn songs(&mut self, paths: Vec<String>) -> Vec<Song> {
        paths.into_iter().map(|path| Song { title: path.clone(), artist: "Ana".into(), path, ..Song::default() }).collect()
    }
}

fn rng() -> StdRng { StdRng::seed_from_u64(1) }
fn names(count: usize) -> Vec<String> { (0..count).map(|at| format!("n{at}")).collect() }
fn open(mixes: &mut Mixes, steps: Vec<Step>, player: &mut Stand) -> (u64, Vec<usize>) {
    let (ticket, questions) = mixes.open(7, steps, &mut rng(), player);
    (ticket, questions.into_iter().flatten().map(|(at, _)| at).collect())
}
fn answer(mixes: &mut Mixes, ticket: u64, at: usize, paths: Vec<String>, player: &mut Stand) { mixes.answered(ticket, vec![(at, Ok(paths))], &mut rng(), player); }
fn read(mixes: &mut Mixes) -> Value { serde_json::from_str(&mixes.answer()).unwrap() }

#[test]
fn it_is_told_once_when_every_item_was_answered() {
    let (mut mixes, mut player) = (Mixes::default(), Stand::default());
    let (ticket, asks) = open(&mut mixes, vec![here("A", &["a1", "a2"]), asked("B"), missing("C"), asked("D")], &mut player);
    assert_eq!((asks.len(), mixes.counting(), mixes.answer()), (2, true, String::new()));
    answer(&mut mixes, ticket, 1, names(50), &mut player);
    assert_eq!((mixes.counting(), mixes.answer()), (true, String::new()));
    mixes.answered(ticket, vec![(3, Err(Why::TimedOut))], &mut rng(), &mut player);
    assert!(!mixes.counting());
    assert_eq!(read(&mut mixes), json!({ "ticket": ticket, "distinct": 52, "sizes": [50, 52], "missed": 2, "error": "" }));
    assert_eq!(mixes.answer(), "", "once");
    assert_eq!(player.told(), Vec::<String>::new(), "the listener is told by the window, and nothing plays");
    assert_eq!(player.now.wishes, 0, "opening it is no press");
}

#[test]
fn what_stays_out_of_a_queue_is_not_counted() {
    let (mut mixes, mut player) = (Mixes::default(), Stand { refused: set(&["a1", "disc#1", "n0"]), hidden: set(&["a2", "h1", "n1"]), ..Stand::default() });
    let (ticket, _) = open(&mut mixes, vec![here("A", &["a1", "a2", "a3"]), here("H", &["h1"]), here("Disc", &["disc.iso"]), here("R", &["a1"]), asked("B")], &mut player);
    answer(&mut mixes, ticket, 4, names(4), &mut player);
    assert_eq!(read(&mut mixes), json!({ "ticket": ticket, "distinct": 4, "sizes": [4], "missed": 1, "error": "" }), "of what the blacklist hides nothing is said");
    assert_eq!(player.sifted.len(), 2, "one question for what is known together");
    assert_eq!(mixes.play(ticket, 4, &mut rng(), &mut player), 4);
    let told = player.told();
    let mut played: Vec<&str> = told[1].split(' ').skip(1).collect();
    played.sort_unstable();
    assert_eq!((told[0].as_str(), played, told[2].as_str()), ("in order", vec!["a3", "disc#2", "n2", "n3"], "count 7"));
    assert!(!player.shuffles);
}

#[test]
fn it_plays_as_many_as_were_asked_and_is_over() {
    let (mut mixes, mut player) = (Mixes::default(), Stand::default());
    let songs = names(120);
    let (ticket, _) = open(&mut mixes, vec![here("A", &songs.iter().map(String::as_str).collect::<Vec<_>>())], &mut player);
    assert_eq!(mixes.play(ticket, 0, &mut rng(), &mut player), 0);
    assert_eq!(mixes.play(ticket + 1, 50, &mut rng(), &mut player), 0);
    // What cannot be played since it was counted leaves its place to another.
    player.refused = set(&["n0", "n1"]);
    assert_eq!(mixes.play(ticket, 50, &mut rng(), &mut player), 50);
    let told = player.told();
    assert!(told[1].starts_with("start ") && !told[1].split(' ').any(|path| path == "n0" || path == "n1"));
    assert!(player.now.wishes > 0 && player.now.sound == Sound::On);
    assert_eq!((mixes.play(ticket, 50, &mut rng(), &mut player), player.told().len()), (0, 0), "a second press does nothing");
}

#[test]
fn a_mix_that_is_over_changes_nothing() {
    let (mut mixes, mut player) = (Mixes::default(), Stand::default());
    let (closed, _) = open(&mut mixes, vec![asked("A")], &mut player);
    assert_eq!(mixes.play(closed, 50, &mut rng(), &mut player), 0, "not before it is counted");
    mixes.close(closed + 1);
    assert!(mixes.counting());
    mixes.close(closed);
    answer(&mut mixes, closed, 0, names(3), &mut player);
    assert_eq!((mixes.counting(), mixes.answer(), mixes.play(closed, 3, &mut rng(), &mut player)), (false, String::new(), 0));
    let (older, _) = open(&mut mixes, vec![asked("A")], &mut player);
    let (newer, _) = open(&mut mixes, vec![asked("B")], &mut player);
    mixes.close(older);
    answer(&mut mixes, older, 0, names(3), &mut player);
    assert!(mixes.counting() && newer != older, "an answer to another is none of its own");
    answer(&mut mixes, newer, 0, names(2), &mut player);
    assert_eq!(mixes.play(older, 2, &mut rng(), &mut player), 0);
    assert_eq!(read(&mut mixes)["distinct"], 2);
    assert_eq!((player.told().len(), player.sifted.len(), player.now.wishes), (0, 1, 0));
    assert_eq!(mixes.play(newer, 2, &mut rng(), &mut player), 2);
}

#[test]
fn nothing_that_plays_is_told_in_the_answer() {
    let (mut mixes, mut player) = (Mixes::default(), Stand::hiding(&["h1"]));
    for (steps, missed) in [(vec![], 0), (vec![here("H", &["h1"])], 0), (vec![missing("A"), missing("B")], 2)] {
        let (ticket, _) = open(&mut mixes, steps, &mut player);
        assert_eq!(read(&mut mixes), json!({ "ticket": ticket, "distinct": 0, "sizes": [], "missed": missed, "error": NOTHING.trim_start_matches("say ") }));
        assert_eq!(player.told(), Vec::<String>::new());
    }
    let (ticket, _) = open(&mut mixes, vec![here("A", &["a1"])], &mut player);
    player.refused = set(&["a1"]);
    assert_eq!((mixes.play(ticket, 1, &mut rng(), &mut player), player.told()), (0, vec![NOTHING.to_string()]), "gone since it was counted");
    assert_eq!(player.now.wishes, 1, "it was a press all the same");
}
