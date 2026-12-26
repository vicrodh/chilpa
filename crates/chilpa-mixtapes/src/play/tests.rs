use super::*;
use crate::model::{Kind, Origin};
use rand::rngs::StdRng;
use rand::SeedableRng;

/// A queue that keeps what it was told, in the order it was told.
#[derive(Default)]
struct Stand {
    did: Vec<String>,
    /// The paths asked about, a call each.
    sifted: Vec<Vec<String>>,
    refused: HashSet<String>,
    hidden: HashSet<String>,
    shuffles: bool,
    mark: u64,
    standing: Option<Standing>,
    error: String,
}

impl Stand {
    fn refusing(paths: &[&str]) -> Self { Self { refused: set(paths), ..Self::default() } }
    fn hiding(paths: &[&str]) -> Self { Self { hidden: set(paths), ..Self::default() } }
    fn put(&mut self, how: &str, paths: &[String]) { self.did.push(format!("{how} {}", paths.join(" "))); }
    /// What it was told since the last time this was asked.
    fn told(&mut self) -> Vec<String> { std::mem::take(&mut self.did) }
}

impl Player for Stand {
    fn sift(&mut self, paths: &[String]) -> Sifted {
        self.sifted.push(paths.to_vec());
        Sifted { refused: self.refused.clone(), hidden: self.hidden.clone() }
    }
    fn shuffles(&self) -> bool { self.shuffles }
    fn stop_shuffling(&mut self) { self.shuffles = false; self.did.push("in order".into()); }
    fn start(&mut self, paths: &[String]) { self.mark += 1; self.error.clear(); self.put("start", paths); }
    fn queue(&mut self, paths: &[String]) { self.put("queue", paths); }
    fn next(&mut self, paths: &[String]) { self.put("next", paths); }
    fn later(&mut self, paths: &[String], name: &str) { self.put(&format!("later [{name}]"), paths); }
    fn mark(&self) -> u64 { self.mark }
    fn standing(&self, mark: u64) -> Standing {
        if mark != self.mark { return Standing::Left; }
        self.standing.unwrap_or(Standing::Plays)
    }
    fn append(&mut self, paths: &[String]) { self.put("append", paths); }
    fn go_on(&mut self, paths: &[String]) { self.put("go on", paths); }
    fn error(&self) -> String { self.error.clone() }
    fn say(&mut self, notice: &str) { self.did.push(format!("say {notice}")); }
    fn count_play(&mut self, mixtape: i64) { self.did.push(format!("count {mixtape}")); }
}

const NOTHING: &str = "say Nothing in this collection can be played now.";

fn set(paths: &[&str]) -> HashSet<String> { paths.iter().map(|path| path.to_string()).collect() }
fn paths(names: &[&str]) -> Vec<String> { names.iter().map(|name| name.to_string()).collect() }
fn target(reference: &str) -> ItemRef {
    ItemRef { kind: Kind::Album, origin: Origin::Plugin, provider: "plugin".into(), instance: "one".into(), reference: reference.into(), members: Vec::new() }
}
fn here(title: &str, names: &[&str]) -> Step { Step { title: title.into(), found: Found::Tracks(paths(names)) } }
fn asked(title: &str) -> Step { Step { title: title.into(), found: Found::Ask(target(title)) } }
fn missing(title: &str) -> Step { Step { title: title.into(), found: Found::Missing(Why::Gone) } }

/// Begins a use of the mixtape 7. The places are those to ask for.
fn begin(action: Action, steps: Vec<Step>, player: &mut Stand) -> (Playing, Vec<usize>) {
    let (playing, asks) = Playing::begin(7, "Road trip".into(), action, steps, &mut StdRng::seed_from_u64(1), player);
    (playing, asks.into_iter().map(|(at, _)| at).collect())
}

#[test]
fn the_first_item_plays_while_another_is_pending() {
    let mut player = Stand::default();
    let (mut playing, asks) = begin(Action::Play, vec![here("A", &["a1", "a2"]), asked("B"), here("C", &["c1"]), asked("D")], &mut player);
    assert_eq!(asks, [1, 3]);
    assert_eq!(player.told(), ["start a1 a2", "count 7"], "what is known behind it waits too, to go in together");
    playing.answered(3, Ok(paths(&["d1"])), &mut player);
    assert_eq!(player.told(), Vec::<String>::new());
    assert!(!playing.over());
    playing.answered(1, Ok(paths(&["b1"])), &mut player);
    assert_eq!(player.told(), ["append b1 c1 d1"], "in the order of the collection, not of the answers");
    assert!(playing.over());
}

#[test]
fn what_is_all_known_starts_as_one_list() {
    let mut player = Stand::default();
    let (playing, asks) = begin(Action::Play, vec![here("A", &["a1"]), here("B", &["b1"])], &mut player);
    assert_eq!(player.told(), ["start a1 b1", "count 7"]);
    assert!(asks.is_empty() && playing.over());
}

#[test]
fn a_run_of_one_item_plays_it() {
    let mut player = Stand::default();
    let (playing, asks) = begin(Action::Play, vec![here("A", &["a1"])], &mut player);
    assert_eq!((player.told(), asks.len(), playing.over()), (paths(&["start a1", "count 7"]), 0, true));
    let (mut playing, asks) = begin(Action::Play, vec![asked("A")], &mut player);
    assert_eq!((player.told(), asks, playing.over()), (Vec::new(), vec![0], false));
    playing.answered(0, Ok(paths(&["a1"])), &mut player);
    assert_eq!((player.told(), playing.over()), (paths(&["start a1", "count 7"]), true));
}

#[test]
fn general_shuffle_mixes_the_whole_list() {
    let mut player = Stand { shuffles: true, ..Stand::default() };
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1"]), asked("B"), asked("C")], &mut player);
    playing.answered(1, Ok(paths(&["b1"])), &mut player);
    assert_eq!(player.told(), Vec::<String>::new(), "tracks of the last item may come first");
    playing.answered(2, Ok(paths(&["c1"])), &mut player);
    assert_eq!(player.told(), ["start a1 b1 c1", "count 7"]);
    assert!(player.shuffles && playing.over(), "the shuffle of the listener stays on");
}

#[test]
fn shuffle_moves_items_and_leaves_the_next_play_in_order() {
    let mut orders = HashSet::new();
    for seed in 0..20 {
        let mut player = Stand { shuffles: true, ..Stand::default() };
        let steps = vec![here("A", &["a1", "a2"]), here("B", &["b1", "b2"]), here("C", &["c1", "c2"])];
        let (playing, _) = Playing::begin(7, String::new(), Action::Shuffle, steps, &mut StdRng::seed_from_u64(seed), &mut player);
        assert!(!player.shuffles && playing.over());
        let told = player.told();
        assert_eq!((told[0].as_str(), told.len()), ("in order", 3), "before anything starts");
        for album in ["a1 a2", "b1 b2", "c1 c2"] { assert!(told[1].contains(album), "{told:?}"); }
        orders.insert(told[1].clone());
    }
    assert!(orders.len() > 2, "{orders:?}");
}

#[test]
fn shuffle_does_not_wait_for_the_last_item() {
    let (mut player, steps) = (Stand::default(), (0..6).map(|at| if at < 3 { asked(&format!("{at}")) } else { here("H", &["h1"]) }).collect::<Vec<_>>());
    let (mut playing, mut asks) = begin(Action::Shuffle, steps, &mut player);
    while player.did.is_empty() { playing.answered(asks.remove(0), Ok(paths(&["x1"])), &mut player); }
    assert!(!playing.over() && player.told()[1].starts_with("start "), "one of them started before all answered");
}

#[test]
fn what_goes_behind_waits_for_all_and_goes_in_once() {
    for (action, told) in [(Action::Queue, "queue a1 b1 c1"), (Action::Next, "next a1 b1 c1"), (Action::Later, "later [Road trip] a1 b1 c1")] {
        let mut player = Stand { shuffles: true, ..Stand::default() };
        let (mut playing, _) = begin(action, vec![here("A", &["a1"]), asked("B"), here("C", &["c1"])], &mut player);
        assert_eq!(player.told(), Vec::<String>::new(), "{action:?}");
        playing.answered(1, Ok(paths(&["b1"])), &mut player);
        assert_eq!(player.told(), [told, "count 7"]);
        assert!(playing.over() && player.shuffles);
    }
}

/// `A` plays, the listener does something, and then `B` arrives and `C`,
/// which failed, would be named.
fn after(meanwhile: impl FnOnce(&mut Stand)) -> Vec<String> {
    let mut player = Stand::default();
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1"]), asked("B"), missing("C")], &mut player);
    player.told();
    meanwhile(&mut player);
    playing.answered(1, Ok(paths(&["b1"])), &mut player);
    assert!(playing.over());
    player.told()
}

#[test]
fn what_arrives_goes_in_only_behind_the_queue_that_was_started() {
    const NAMED: &str = "say 1 of 3 items could not be opened: C";
    assert_eq!(after(|_| {}), ["append b1", NAMED]);
    assert_eq!(after(|player| player.standing = Some(Standing::RanOut)), ["go on b1", NAMED]);
    assert_eq!(after(|player| player.standing = Some(Standing::Left)), Vec::<String>::new(), "stopped: nothing, and nothing is said");
    assert_eq!(after(|player| player.start(&paths(&["other"]))), ["start other"], "another queue is left alone");
    assert_eq!(after(|player| player.queue(&paths(&["mine"]))), ["queue mine", "append b1", NAMED], "what the listener queued cancels nothing");
}

#[test]
fn a_queue_that_was_left_is_not_told_what_failed() {
    for (standing, told) in [(Standing::Left, vec![]), (Standing::RanOut, vec!["say 1 of 2 items could not be opened: B".to_string()])] {
        let mut player = Stand { standing: Some(standing), ..Stand::default() };
        let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1"]), asked("B")], &mut player);
        player.told();
        playing.answered(1, Err(Why::Off), &mut player);
        assert_eq!((player.told(), playing.over()), (told, true));
    }
}

#[test]
fn each_thing_is_asked_for_once_and_the_one_that_would_play_first_leads() {
    let mut player = Stand::default();
    let (mut playing, asks) = begin(Action::Play, vec![missing("A"), asked("B"), asked("C"), asked("B")], &mut player);
    assert_eq!(asks, [1, 2]);
    playing.answered(1, Ok(paths(&["b1"])), &mut player);
    assert_eq!(player.told(), ["start b1", "count 7"]);
    playing.answered(2, Ok(paths(&["c1"])), &mut player);
    assert_eq!(player.told(), ["append c1 b1", "say 1 of 4 items could not be opened: A"], "one answer is for both");
    let (_, asks) = Playing::begin(7, String::new(), Action::Shuffle, (0..9).map(|at| asked(&at.to_string())).collect(), &mut StdRng::seed_from_u64(3), &mut player);
    assert_eq!(asks.iter().map(|(at, _)| *at).collect::<Vec<_>>(), (0..9).collect::<Vec<_>>(), "in the order of the run");
    assert_ne!(asks.iter().map(|(_, target)| target.reference.clone()).collect::<Vec<_>>(), (0..9).map(|at| at.to_string()).collect::<Vec<_>>());
}

#[test]
fn every_path_is_sifted_once() {
    let mut player = Stand::default();
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1", "a2"]), asked("B"), here("C", &["c1"])], &mut player);
    playing.answered(1, Ok(paths(&["b1"])), &mut player);
    assert_eq!(player.sifted, [paths(&["a1", "a2", "c1"]), paths(&["b1"])]);
}

#[test]
fn a_first_item_hidden_whole_gives_its_place_without_a_word() {
    let mut player = Stand::hiding(&["a1", "a2", "b1", "d1"]);
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1", "a2"]), here("B", &["b1", "b2"]), here("C", &["c1"]), asked("D")], &mut player);
    assert_eq!(player.told(), ["start b2", "count 7"], "and a track is left out of the item that plays");
    playing.answered(3, Ok(paths(&["d1"])), &mut player);
    assert_eq!((player.told(), playing.over()), (paths(&["append c1"]), true));
}

#[test]
fn an_item_out_of_reach_is_named_and_a_track_of_one_is_not() {
    let mut player = Stand::refusing(&["a1", "a2", "b1", "d1"]);
    player.hidden = set(&["a2"]);
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1", "a2"]), here("B", &["b1", "b2"]), asked("D")], &mut player);
    assert_eq!(player.told(), ["start b2", "count 7"]);
    playing.answered(2, Ok(paths(&["d1"])), &mut player);
    assert_eq!(player.told(), ["say 2 of 3 items could not be opened: A, D"]);
}

#[test]
fn one_source_down_plays_the_others_and_names_it() {
    let mut player = Stand::default();
    let (mut playing, _) = begin(Action::Play, vec![asked("A"), asked("B"), here("C", &["c1"])], &mut player);
    playing.answered(0, Err(Why::Failed("no answer".into())), &mut player);
    assert_eq!(player.told(), Vec::<String>::new(), "the second may still be the first to play");
    playing.answered(1, Err(Why::TimedOut), &mut player);
    assert_eq!(player.told(), ["start c1", "count 7", "say 2 of 3 items could not be opened: A, B"]);
}

#[test]
fn nothing_that_plays_is_said_and_not_counted() {
    for action in [Action::Play, Action::Shuffle, Action::Queue, Action::Next, Action::Later] {
        let mut player = Stand { hidden: set(&["h1"]), refused: set(&["r1"]), ..Stand::default() };
        let (mut playing, _) = begin(action, vec![missing("A"), asked("B"), here("H", &["h1"]), here("R", &["r1"])], &mut player);
        assert_eq!(player.told(), Vec::<String>::new(), "{action:?}");
        let at = (0..4).find(|at| playing.run.waits(*at)).unwrap();
        playing.answered(at, Err(Why::Off), &mut player);
        assert_eq!((player.told(), playing.over()), (paths(&[NOTHING]), true), "{action:?}");
        let (playing, _) = begin(action, Vec::new(), &mut player);
        assert_eq!((player.told(), playing.over()), (paths(&[NOTHING]), true), "an empty one, {action:?}");
    }
}

#[test]
fn a_notice_names_three_and_counts_them_all() {
    let mut player = Stand::default();
    begin(Action::Play, vec![missing("A"), missing("B"), here("X", &["x1"]), missing("C")], &mut player);
    assert_eq!(player.told()[2], "say 3 of 4 items could not be opened: A, B, C");
    begin(Action::Play, vec![missing("A"), missing("B"), here("X", &["x1"]), missing("C"), missing("D")], &mut player);
    assert_eq!(player.told()[2], "say 4 of 5 items could not be opened: A, B, C…");
}

#[test]
fn a_notice_never_covers_what_playback_said_since_the_press() {
    let left = "say 1 of 2 items could not be opened: B";
    // What stood there before is old news, whether or not something starts.
    for action in [Action::Play, Action::Queue] {
        let mut player = Stand { error: "old".into(), ..Stand::default() };
        begin(action, vec![here("A", &["a1"]), missing("B")], &mut player);
        assert_eq!(player.told()[2..], [left], "{action:?}");
    }
    let mut player = Stand { error: "old".into(), ..Stand::default() };
    begin(Action::Queue, vec![missing("B")], &mut player);
    assert_eq!(player.told(), [NOTHING]);
    // The same words as before are new ones once something started.
    let mut player = Stand { error: "The output failed".into(), ..Stand::default() };
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1"]), asked("B")], &mut player);
    player.told();
    player.error = "The output failed".into();
    playing.answered(1, Err(Why::Off), &mut player);
    assert_eq!((player.told(), playing.over()), (Vec::new(), true));
}

#[test]
fn an_answer_that_comes_late_or_twice_does_nothing() {
    let mut player = Stand::default();
    let (mut playing, _) = begin(Action::Play, vec![asked("A"), asked("B")], &mut player);
    playing.answered(0, Ok(paths(&["a1"])), &mut player);
    playing.answered(0, Ok(paths(&["again"])), &mut player);
    playing.answered(9, Err(Why::Gone), &mut player);
    playing.answered(1, Err(Why::TimedOut), &mut player);
    playing.answered(1, Ok(paths(&["late"])), &mut player);
    assert_eq!(player.told(), ["start a1", "count 7", "say 1 of 2 items could not be opened: B"]);
    assert_eq!(player.sifted, [paths(&["a1"])]);
}

#[test]
fn only_the_five_actions_have_a_name() {
    let named: Vec<_> = ["play", "shuffle", "queue", "next", "later", "", "Play", "buffer:new"].into_iter().map(Action::from_name).collect();
    assert_eq!(named, [Some(Action::Play), Some(Action::Shuffle), Some(Action::Queue), Some(Action::Next), Some(Action::Later), None, None, None]);
}
