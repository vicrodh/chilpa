use super::*;
use crate::asked::Asked;
use crate::using::UnderWay;
use crate::model::{Kind, Origin};
use rand::rngs::StdRng;
use rand::SeedableRng;
use std::sync::{Arc, Weak};

/// A queue that keeps what it was told, in the order it was told, and to
/// which the listener does things too.
pub(crate) struct Stand {
    pub(crate) did: Vec<String>,
    /// The paths asked about, a call each.
    pub(crate) sifted: Vec<Vec<String>>,
    pub(crate) refused: HashSet<String>,
    pub(crate) hidden: HashSet<String>,
    pub(crate) shuffles: bool,
    pub(crate) now: Standing,
    /// How many times each queue awaits more.
    pub(crate) awaits: Vec<u64>,
    pub(crate) error: String,
    /// The queues there are besides the one in front.
    pub(crate) kept: Vec<u64>,
    pub(crate) under_way: UnderWay<Stand>,
    /// Held once here, and once more by whatever keeps the busy cursor.
    pub(crate) busy: Arc<()>,
    /// The questions sent, each held as long as it is not answered.
    pub(crate) questions: Vec<(Asked<Stand>, Weak<()>)>,
}

impl Default for Stand {
    fn default() -> Self {
        Self {
            did: Vec::new(), sifted: Vec::new(), refused: HashSet::new(), hidden: HashSet::new(), shuffles: false,
            now: Standing { queue: Some(1), wishes: 0, begun: 0, sound: Sound::Off }, awaits: Vec::new(), error: String::new(),
            kept: Vec::new(), under_way: UnderWay::default(), busy: Arc::default(), questions: Vec::new(),
        }
    }
}

impl Stand {
    fn refusing(paths: &[&str]) -> Self { Self { refused: set(paths), ..Self::default() } }
    pub(crate) fn hiding(paths: &[&str]) -> Self { Self { hidden: set(paths), ..Self::default() } }
    fn put(&mut self, how: &str, place: Place, paths: &[String]) {
        let place = match place { Place::End => "at the end".to_string(), Place::Next => "next".into(), Place::Later(name) => format!("later [{name}]") };
        self.did.push(format!("{how} {place}: {}", paths.join(" ")));
    }
    /// What it was told since the last time this was asked.
    pub(crate) fn told(&mut self) -> Vec<String> { std::mem::take(&mut self.did) }

    // What the listener does, and what happens by itself.
    pub(crate) fn plays_another(&mut self) { self.now = Standing { queue: Some(self.now.queue.unwrap_or(1) + 100), wishes: self.now.wishes + 1, sound: Sound::On, ..self.now }; }
    /// Another queue, before what plays lets go.
    fn picks_another(&mut self) { self.now = Standing { queue: None, wishes: self.now.wishes + 1, sound: Sound::On, ..self.now }; }
    fn picks_a_track(&mut self) { self.now = Standing { wishes: self.now.wishes + 1, sound: Sound::On, ..self.now }; }
    pub(crate) fn stops(&mut self) { self.now = Standing { wishes: self.now.wishes + 1, sound: Sound::Off, ..self.now }; }
    fn queues(&mut self) {
        if self.now.sound != Sound::On { self.now = Standing { begun: self.now.begun + 1, sound: Sound::On, ..self.now }; }
    }
    fn ends(&mut self) { self.now.sound = Sound::RanOut; }
    /// Its output or its receiver goes, or it waits for an answer.
    fn is_silenced(&mut self) { self.now.sound = Sound::Off; }
}

impl Player for Stand {
    fn sift(&mut self, paths: &[String]) -> Sifted {
        self.sifted.push(paths.to_vec());
        Sifted { refused: self.refused.clone(), hidden: self.hidden.clone() }
    }
    fn shuffles(&self) -> bool { self.shuffles }
    fn stop_shuffling(&mut self) { self.shuffles = false; self.did.push("in order".into()); }
    fn standing(&self) -> Standing { self.now }
    fn keeps(&self, queue: u64) -> bool { self.kept.contains(&queue) }
    fn wish(&mut self) { self.now.wishes += 1; }
    fn start(&mut self, paths: &[String], more: bool) -> u64 {
        let queue = self.now.queue.unwrap_or(1) + 1;
        self.now = Standing { queue: Some(queue), wishes: self.now.wishes + 1, sound: Sound::On, ..self.now };
        if more { self.await_more(queue); }
        self.error.clear();
        self.did.push(format!("start {}", paths.join(" ")));
        queue
    }
    fn queue(&mut self, paths: &[String], place: Place) { self.queues(); self.put("queue", place, paths); }
    fn add(&mut self, paths: &[String], place: Place) { self.put("add", place, paths); }
    fn go_on(&mut self, paths: &[String]) { self.now.sound = Sound::On; self.did.push(format!("go on {}", paths.join(" "))); }
    fn await_more(&mut self, queue: u64) { self.awaits.push(queue); }
    fn no_more(&mut self, queue: u64) {
        let at = self.awaits.iter().position(|awaited| *awaited == queue).expect("it awaited more");
        self.awaits.swap_remove(at);
    }
    fn error(&self) -> String { self.error.clone() }
    fn say(&mut self, notice: &str) { self.did.push(format!("say {notice}")); }
    fn count_play(&mut self, mixtape: i64) { self.did.push(format!("count {mixtape}")); }
}

pub(crate) const NOTHING: &str = "say Nothing in this collection can be played now.";

pub(crate) fn set(paths: &[&str]) -> HashSet<String> { paths.iter().map(|path| path.to_string()).collect() }
fn paths(names: &[&str]) -> Vec<String> { names.iter().map(|name| name.to_string()).collect() }
fn target(reference: &str) -> ItemRef {
    ItemRef { kind: Kind::Album, origin: Origin::Plugin, provider: "plugin".into(), instance: "one".into(), reference: reference.into(), members: Vec::new() }
}
pub(crate) fn here(title: &str, names: &[&str]) -> Step { Step { title: title.into(), found: Found::Tracks(paths(names)) } }
pub(crate) fn asked(title: &str) -> Step { Step { title: title.into(), found: Found::Ask(target(title)) } }
pub(crate) fn missing(title: &str) -> Step { Step { title: title.into(), found: Found::Missing(Why::Gone) } }

/// Begins a use of the mixtape 7. The places are those to ask for.
fn begin(action: Action, steps: Vec<Step>, player: &mut Stand) -> (Playing, Vec<usize>) {
    let (playing, questions) = Playing::begin(7, "Road trip".into(), action, steps, &mut StdRng::seed_from_u64(1), player);
    (playing, questions.into_iter().flatten().map(|(at, _)| at).collect())
}

fn answer(playing: &mut Playing, at: usize, answer: Result<Vec<String>, Why>, player: &mut Stand) { playing.answered(vec![(at, answer)], player); }

#[test]
fn the_first_item_plays_while_another_is_pending() {
    let mut player = Stand::default();
    let (mut playing, asks) = begin(Action::Play, vec![here("A", &["a1", "a2"]), asked("B"), here("C", &["c1"]), asked("D")], &mut player);
    assert_eq!(asks, [1, 3]);
    assert_eq!(player.told(), ["start a1 a2", "count 7"], "what is known behind it waits too, to go in together");
    answer(&mut playing, 3, Ok(paths(&["d1"])), &mut player);
    assert_eq!(player.told(), Vec::<String>::new());
    assert!(!playing.over());
    answer(&mut playing, 1, Ok(paths(&["b1"])), &mut player);
    assert_eq!(player.told(), ["add at the end: b1 c1 d1"], "in the order of the collection, not of the answers");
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
    answer(&mut playing, 0, Ok(paths(&["a1"])), &mut player);
    assert_eq!((player.told(), playing.over()), (paths(&["start a1", "count 7"]), true));
}

#[test]
fn general_shuffle_mixes_the_whole_list() {
    let mut player = Stand { shuffles: true, ..Stand::default() };
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1"]), asked("B"), asked("C")], &mut player);
    answer(&mut playing, 1, Ok(paths(&["b1"])), &mut player);
    assert_eq!(player.told(), Vec::<String>::new(), "tracks of the last item may come first");
    answer(&mut playing, 2, Ok(paths(&["c1"])), &mut player);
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
    while player.did.is_empty() { answer(&mut playing, asks.remove(0), Ok(paths(&["x1"])), &mut player); }
    assert!(!playing.over() && player.told()[1].starts_with("start "), "one of them started before all answered");
}

#[test]
fn what_goes_behind_waits_for_all_and_goes_in_once() {
    for (action, told) in [(Action::Queue, "queue at the end: a1 b1 c1"), (Action::Next, "queue next: a1 b1 c1"), (Action::Later, "queue later [Road trip]: a1 b1 c1")] {
        let mut player = Stand { shuffles: true, ..Stand::default() };
        let (mut playing, _) = begin(action, vec![here("A", &["a1"]), asked("B"), here("C", &["c1"])], &mut player);
        assert_eq!(player.told(), Vec::<String>::new(), "{action:?}");
        answer(&mut playing, 1, Ok(paths(&["b1"])), &mut player);
        assert_eq!(player.told(), [told, "count 7"]);
        assert!(playing.over() && player.shuffles);
    }
}

type Meanwhile = fn(&mut Stand);

#[test]
fn a_press_that_waits_holds_until_the_listener_does_something_newer() {
    let started = ["start b1 c1", "count 7"];
    let nothing: [(&str, Meanwhile); 6] = [
        ("another list started", Stand::plays_another), ("another queue chosen", Stand::picks_another), ("a track chosen", Stand::picks_a_track),
        ("a stop", Stand::stops), ("a stop and then something queued", |player| { player.stops(); player.queues(); }),
        ("a mixtape pressed, though it still waits", |player| { begin(Action::Shuffle, vec![asked("X")], player); }),
    ];
    let plays: [(&str, Meanwhile); 6] = [
        ("nothing", |_| {}), ("the end of what played", Stand::ends), ("something queued", Stand::queues),
        ("an output or a receiver lost or chosen", Stand::is_silenced), ("something queued, which ended", |player| { player.queues(); player.ends(); }),
        ("a mixtape queued", |player| { begin(Action::Queue, vec![asked("X")], player); }),
    ];
    for before in [Sound::On, Sound::RanOut, Sound::Off] {
        for action in [Action::Play, Action::Shuffle] {
            let rows = nothing.iter().map(|row| (row, false)).chain(plays.iter().map(|row| (row, true)));
            for ((what, meanwhile), goes_on) in rows {
                // Queued with nothing playing, something else began: see below.
                if *what == "something queued" && before != Sound::On { continue; }
                let mut player = Stand::default();
                player.now.sound = before;
                let (mut playing, asks) = begin(action, vec![missing("A"), asked("B")], &mut player);
                meanwhile(&mut player);
                player.told();
                let sifted = player.sifted.len();
                answer(&mut playing, asks[0], Ok(paths(&["b1", "c1"])), &mut player);
                let mut told = player.told();
                told.retain(|told| told != "in order");
                assert!(playing.over());
                if goes_on {
                    assert_eq!(told[..2], started, "{action:?} after {before:?} and {what}");
                } else {
                    assert_eq!((told.len(), player.sifted.len()), (0, sifted), "{action:?} after {before:?} and {what}: {told:?}");
                }
            }
        }
    }
}

#[test]
fn what_the_listener_queued_and_began_to_play_is_not_cut_off() {
    for before in [Sound::RanOut, Sound::Off] {
        let mut player = Stand::default();
        player.now.sound = before;
        let (mut playing, _) = begin(Action::Play, vec![asked("A"), asked("B")], &mut player);
        player.queues();
        answer(&mut playing, 0, Ok(paths(&["a1"])), &mut player);
        assert_eq!((player.told(), player.awaits.len()), (paths(&["add at the end: a1", "count 7"]), 1));
        player.ends();
        answer(&mut playing, 1, Ok(paths(&["b1"])), &mut player);
        assert_eq!((player.told(), player.awaits.len(), playing.over()), (paths(&["go on b1"]), 0, true), "and it is the queue of both");
    }
}

#[test]
fn what_is_queued_goes_where_it_would_now_and_starts_nothing_after_a_stop() {
    // What was heard at the press, what happened since, and whether it starts.
    let rows: [(Sound, &str, Meanwhile, bool); 13] = [
        (Sound::Off, "nothing", |_| {}, true),
        (Sound::RanOut, "nothing", |_| {}, true),
        (Sound::On, "nothing", |_| {}, false),
        (Sound::On, "the end of what played", Stand::ends, true),
        (Sound::On, "a stop", Stand::stops, false),
        (Sound::RanOut, "a stop", Stand::stops, false),
        (Sound::Off, "a stop", Stand::stops, false),
        (Sound::On, "its output lost", Stand::is_silenced, false),
        (Sound::On, "another list started", Stand::plays_another, false),
        (Sound::On, "another queue chosen", Stand::picks_another, false),
        (Sound::Off, "another list played to its end", |player| { player.plays_another(); player.ends(); }, true),
        (Sound::Off, "something queued", Stand::queues, false),
        (Sound::Off, "something queued, whose output was lost", |player| { player.queues(); player.is_silenced(); }, false),
    ];
    for (action, place) in [(Action::Queue, "at the end"), (Action::Next, "next"), (Action::Later, "later [Road trip]")] {
        for (before, what, meanwhile, starts) in rows {
            let mut player = Stand::default();
            player.now.sound = before;
            let (mut playing, _) = begin(action, vec![asked("A"), here("B", &["b1"])], &mut player);
            assert_eq!(player.awaits, [1], "more is to come to the queue there is");
            meanwhile(&mut player);
            answer(&mut playing, 0, Ok(paths(&["a1"])), &mut player);
            let how = if starts { "queue" } else { "add" };
            assert_eq!(player.told(), [format!("{how} {place}: a1 b1"), "count 7".into()], "{action:?} after {before:?} and {what}");
            assert!(player.awaits.is_empty() && playing.over());
        }
    }
}

/// `A` plays, something happens, and then `B` arrives and `C`, which failed,
/// would be named.
fn after(meanwhile: Meanwhile) -> Vec<String> {
    let mut player = Stand::default();
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1"]), asked("B"), missing("C")], &mut player);
    player.told();
    assert_eq!(player.awaits, [2], "more is to come to the queue that was started");
    meanwhile(&mut player);
    answer(&mut playing, 1, Ok(paths(&["b1"])), &mut player);
    assert!(playing.over() && player.awaits.is_empty());
    player.told()
}

#[test]
fn the_rest_belongs_to_the_queue_that_was_started() {
    const NAMED: &str = "say 1 of 3 items could not be opened: C";
    let left: [(&str, Meanwhile); 3] = [
        ("another list started", Stand::plays_another), ("another queue chosen", Stand::picks_another),
        ("another list, stopped", |player| { player.plays_another(); player.stops(); }),
    ];
    for (what, meanwhile) in left { assert_eq!(after(meanwhile), Vec::<String>::new(), "{what}"); }
    assert_eq!(after(Stand::ends), ["go on b1", NAMED]);
    let silent: [(&str, Meanwhile); 6] = [
        ("nothing", |_| {}), ("a stop", Stand::stops), ("its end and then a stop", |player| { player.ends(); player.stops(); }),
        ("silenced", Stand::is_silenced), ("another track of it chosen", Stand::picks_a_track), ("something queued", Stand::queues),
    ];
    for (what, meanwhile) in silent { assert_eq!(after(meanwhile), ["add at the end: b1", NAMED], "{what}"); }
}

#[test]
fn only_who_still_has_the_queue_is_told_what_failed() {
    let named = vec!["say 1 of 2 items could not be opened: B".to_string()];
    let rows: [(Meanwhile, Vec<String>); 4] = [(Stand::plays_another, vec![]), (Stand::picks_another, vec![]), (Stand::ends, named.clone()), (Stand::stops, named)];
    for (meanwhile, told) in rows {
        let mut player = Stand::default();
        let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1"]), asked("B")], &mut player);
        player.told();
        meanwhile(&mut player);
        answer(&mut playing, 1, Err(Why::Off), &mut player);
        assert_eq!((player.told(), playing.over(), player.awaits.len()), (told, true, 0));
    }
}

#[test]
fn of_two_that_wait_the_last_press_is_the_one() {
    for first_answered in [0, 1] {
        let mut player = Stand::default();
        let mut pressed: Vec<_> = ["A", "B"].map(|title| begin(Action::Play, vec![asked(title)], &mut player).0).into();
        for at in [first_answered, 1 - first_answered] { answer(&mut pressed[at], 0, Ok(paths(&[["a1", "b1"][at]])), &mut player); }
        assert_eq!(player.told(), ["start b1", "count 7"]);
        assert!(pressed.iter().all(Playing::over));
    }
}

#[test]
fn what_is_answered_together_is_sifted_together() {
    let mut player = Stand::hiding(&["c1"]);
    player.refused = set(&["d1"]);
    let (mut playing, _) = begin(Action::Play, ["A", "B", "C", "D", "E"].map(asked).into(), &mut player);
    answer(&mut playing, 0, Ok(paths(&["a1"])), &mut player);
    playing.answered(vec![(1, Ok(paths(&["b1"]))), (2, Ok(paths(&["c1", "c2"]))), (3, Ok(paths(&["d1"]))), (4, Err(Why::Gone))], &mut player);
    assert_eq!(player.sifted, [paths(&["a1"]), paths(&["b1", "c1", "c2", "d1"])]);
    assert_eq!(player.told(), ["start a1", "count 7", "add at the end: b1 c2", "say 2 of 5 items could not be opened: D, E"]);
}

#[test]
fn the_first_is_asked_for_alone_and_the_others_a_plugin_at_a_time() {
    let of = |title: &str, plugin: &str| Step { title: title.into(), found: Found::Ask(ItemRef { instance: plugin.into(), ..target(title) }) };
    let steps = vec![here("H", &["h1"]), of("A", "one"), of("B", "two"), of("C", "one"), of("D", "two"), of("A", "one"), of("E", "one")];
    let (_, questions) = Playing::begin(7, String::new(), Action::Play, steps, &mut StdRng::seed_from_u64(1), &mut Stand::default());
    let titles: Vec<Vec<_>> = questions.iter().map(|question| question.iter().map(|(at, target)| (*at, target.reference.as_str())).collect()).collect();
    assert_eq!(titles, [vec![(1, "A")], vec![(2, "B"), (4, "D")], vec![(3, "C"), (6, "E")]]);
}

#[test]
fn each_thing_is_asked_for_once_and_the_one_that_would_play_first_leads() {
    let mut player = Stand::default();
    let (mut playing, asks) = begin(Action::Play, vec![missing("A"), asked("B"), asked("C"), asked("B")], &mut player);
    assert_eq!(asks, [1, 2]);
    answer(&mut playing, 1, Ok(paths(&["b1"])), &mut player);
    assert_eq!(player.told(), ["start b1", "count 7"]);
    answer(&mut playing, 2, Ok(paths(&["c1"])), &mut player);
    assert_eq!(player.told(), ["add at the end: c1 b1", "say 1 of 4 items could not be opened: A"], "one answer is for both");
    let (_, questions) = Playing::begin(7, String::new(), Action::Shuffle, (0..9).map(|at| asked(&at.to_string())).collect(), &mut StdRng::seed_from_u64(3), &mut player);
    let asks = questions.concat();
    assert_eq!(asks.iter().map(|(at, _)| *at).collect::<Vec<_>>(), (0..9).collect::<Vec<_>>(), "in the order of the run");
    assert_ne!(asks.iter().map(|(_, target)| target.reference.clone()).collect::<Vec<_>>(), (0..9).map(|at| at.to_string()).collect::<Vec<_>>());
}

#[test]
fn every_path_is_sifted_once() {
    let mut player = Stand::default();
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1", "a2"]), asked("B"), here("C", &["c1"])], &mut player);
    answer(&mut playing, 1, Ok(paths(&["b1"])), &mut player);
    assert_eq!(player.sifted, [paths(&["a1", "a2", "c1"]), paths(&["b1"])]);
}

#[test]
fn a_first_item_hidden_whole_gives_its_place_without_a_word() {
    let mut player = Stand::hiding(&["a1", "a2", "b1", "d1"]);
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1", "a2"]), here("B", &["b1", "b2"]), here("C", &["c1"]), asked("D")], &mut player);
    assert_eq!(player.told(), ["start b2", "count 7"], "and a track is left out of the item that plays");
    answer(&mut playing, 3, Ok(paths(&["d1"])), &mut player);
    assert_eq!((player.told(), playing.over()), (paths(&["add at the end: c1"]), true));
}

#[test]
fn an_item_out_of_reach_is_named_and_a_track_of_one_is_not() {
    let mut player = Stand::refusing(&["a1", "a2", "b1", "d1"]);
    player.hidden = set(&["a2"]);
    let (mut playing, _) = begin(Action::Play, vec![here("A", &["a1", "a2"]), here("B", &["b1", "b2"]), asked("D")], &mut player);
    assert_eq!(player.told(), ["start b2", "count 7"]);
    answer(&mut playing, 2, Ok(paths(&["d1"])), &mut player);
    assert_eq!(player.told(), ["say 2 of 3 items could not be opened: A, D"]);
}

#[test]
fn one_source_down_plays_the_others_and_names_it() {
    let mut player = Stand::default();
    let (mut playing, _) = begin(Action::Play, vec![asked("A"), asked("B"), here("C", &["c1"])], &mut player);
    answer(&mut playing, 0, Err(Why::Failed("no answer".into())), &mut player);
    assert_eq!(player.told(), Vec::<String>::new(), "the second may still be the first to play");
    answer(&mut playing, 1, Err(Why::TimedOut), &mut player);
    assert_eq!(player.told(), ["start c1", "count 7", "say 2 of 3 items could not be opened: A, B"]);
}

#[test]
fn nothing_that_plays_is_said_and_not_counted() {
    for action in [Action::Play, Action::Shuffle, Action::Queue, Action::Next, Action::Later] {
        let mut player = Stand { hidden: set(&["h1"]), refused: set(&["r1"]), ..Stand::default() };
        let (mut playing, _) = begin(action, vec![missing("A"), asked("B"), here("H", &["h1"]), here("R", &["r1"])], &mut player);
        assert_eq!(player.told(), Vec::<String>::new(), "{action:?}");
        let at = (0..4).find(|at| playing.run.waits(*at)).unwrap();
        answer(&mut playing, at, Err(Why::Off), &mut player);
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
    answer(&mut playing, 1, Err(Why::Off), &mut player);
    assert_eq!((player.told(), playing.over()), (Vec::new(), true));
}

#[test]
fn an_answer_that_comes_late_or_twice_does_nothing() {
    let mut player = Stand::default();
    let (mut playing, _) = begin(Action::Play, vec![asked("A"), asked("B")], &mut player);
    answer(&mut playing, 0, Ok(paths(&["a1"])), &mut player);
    answer(&mut playing, 0, Ok(paths(&["again"])), &mut player);
    answer(&mut playing, 9, Err(Why::Gone), &mut player);
    answer(&mut playing, 1, Err(Why::TimedOut), &mut player);
    answer(&mut playing, 1, Ok(paths(&["late"])), &mut player);
    assert_eq!(player.told(), ["start a1", "count 7", "say 1 of 2 items could not be opened: B"]);
    assert_eq!(player.sifted, [paths(&["a1"])]);
}

#[test]
fn only_the_five_actions_have_a_name() {
    let named: Vec<_> = ["play", "shuffle", "queue", "next", "later", "", "Play", "buffer:new"].into_iter().map(Action::from_name).collect();
    assert_eq!(named, [Some(Action::Play), Some(Action::Shuffle), Some(Action::Queue), Some(Action::Next), Some(Action::Later), None, None, None]);
}
