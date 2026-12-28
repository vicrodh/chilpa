use super::*;
use crate::model::{Kind, Origin};
use rand::rngs::StdRng;
use rand::SeedableRng;

fn target(reference: &str) -> ItemRef {
    ItemRef { kind: Kind::Album, origin: Origin::Plugin, provider: "plugin".into(), instance: "one".into(), reference: reference.into(), members: Vec::new() }
}

fn paths(names: &[&str]) -> Vec<String> { names.iter().map(|name| name.to_string()).collect() }

fn step(title: &str, found: Found) -> Step { Step { title: title.into(), found } }
fn here(title: &str, names: &[&str]) -> Step { step(title, Found::Tracks(paths(names))) }
fn asked(title: &str) -> Step { step(title, Found::Ask(target(title))) }
fn missing(title: &str, why: Why) -> Step { step(title, Found::Missing(why)) }

/// The places still to be answered.
fn pending(run: &Run) -> Vec<usize> { run.asks().into_iter().map(|(at, _)| at).collect() }

#[test]
fn the_first_item_does_not_wait_for_the_last() {
    let mut run = Run::new(vec![here("A", &["a1", "a2"]), here("B", &["b1"]), asked("C")]);
    assert_eq!(run.asks(), [(2, target("C"))]);
    assert_eq!(run.rest(), None, "nothing follows what has not begun");
    assert_eq!(run.head(), Some(paths(&["a1", "a2"])));
    assert_eq!((run.head(), run.rest()), (None, None), "the head is given once, and the rest waits for the last");
    run.settle(2, Ok(paths(&["c1"])));
    assert_eq!(run.rest(), Some(paths(&["b1", "c1"])));
    assert_eq!((run.head(), run.rest()), (None, None), "each is given once");
    assert_eq!((run.asks(), run.missed(), run.total()), (Vec::new(), Vec::new(), 3));
}

#[test]
fn the_rest_is_not_given_before_the_head() {
    let mut run = Run::new(vec![here("A", &["a1"]), here("B", &["b1"])]);
    assert_eq!(run.rest(), None);
    assert_eq!(run.head(), Some(paths(&["a1"])));
    assert_eq!(run.rest(), Some(paths(&["b1"])));
}

#[test]
fn an_item_that_fails_first_gives_its_place_to_the_next() {
    let mut run = Run::new(vec![missing("A", Why::Gone), asked("B"), asked("C"), here("D", &["d1"])]);
    assert_eq!(run.head(), None, "the second may still be the first to play");
    run.settle(1, Err(Why::TimedOut));
    assert_eq!(run.head(), None);
    run.settle(2, Ok(Vec::new()));
    assert_eq!(run.head(), Some(paths(&["d1"])));
    assert_eq!(run.rest(), Some(Vec::new()), "nothing follows, and that is said once");
    assert_eq!(run.rest(), None);
    assert_eq!(run.missed(), [("A".into(), Why::Gone), ("B".into(), Why::TimedOut), ("C".into(), Why::Empty)]);
}

#[test]
fn answers_out_of_order_keep_the_order_of_the_collection() {
    let mut run = Run::new(vec![asked("A"), here("B", &["b1"]), asked("C"), asked("D")]);
    assert_eq!(pending(&run), [0, 2, 3]);
    run.settle(3, Ok(paths(&["d1"])));
    assert_eq!((pending(&run), run.head()), (vec![0, 2], None), "what is ready does not go before what is not");
    run.settle(0, Ok(paths(&["a1"])));
    assert_eq!(run.head(), Some(paths(&["a1"])));
    assert_eq!((pending(&run), run.rest()), (vec![2], None));
    run.settle(2, Err(Why::Failed("no".into())));
    assert_eq!(run.rest(), Some(paths(&["b1", "d1"])));
    assert_eq!(run.missed(), [("C".into(), Why::Failed("no".into()))]);
}

#[test]
fn an_answer_nobody_waits_for_changes_nothing() {
    let mut run = Run::new(vec![asked("A"), here("B", &["b1"]), missing("C", Why::Off), asked("D")]);
    for at in [1, 2, 4, usize::MAX] {
        run.settle(at, Ok(paths(&["other"])));
        run.settle(at, Err(Why::Gone));
    }
    run.settle(0, Ok(paths(&["a1"])));
    run.settle(0, Ok(paths(&["again"])));
    assert_eq!(run.head(), Some(paths(&["a1"])));
    run.settle(0, Err(Why::TimedOut));
    run.settle(3, Err(Why::TimedOut));
    run.settle(3, Ok(paths(&["late"])));
    assert_eq!(run.missed(), [("C".into(), Why::Off), ("D".into(), Why::TimedOut)]);
    assert_eq!((run.rest(), run.head()), (Some(paths(&["b1"])), None));
}

#[test]
fn shuffle_moves_items_and_keeps_each_album_whole() {
    let mut orders = std::collections::BTreeSet::new();
    for seed in 0..20 {
        let steps = vec![here("A", &["a1", "a2"]), asked("B"), here("C", &["c1", "c2"]), asked("D"), missing("E", Why::Off)];
        let mut run = Run::shuffled(steps, &mut StdRng::seed_from_u64(seed));
        assert_eq!((run.total(), run.missed()), (5, vec![("E".into(), Why::Off)]));
        for (at, target) in run.asks().into_iter().rev() {
            let name = target.reference.to_lowercase();
            run.settle(at, Ok(vec![format!("{name}1"), format!("{name}2")]));
        }
        let mut played = run.head().unwrap();
        assert_eq!(played.len(), 2, "one item");
        played.extend(run.rest().unwrap());
        let order: String = played.chunks(2).map(|album| {
            assert!(album[0][..1] == album[1][..1] && album[0].ends_with('1') && album[1].ends_with('2'), "{played:?}");
            &album[0][..1]
        }).collect();
        let mut each: Vec<char> = order.chars().collect();
        each.sort_unstable();
        assert_eq!(each, ['a', 'b', 'c', 'd'], "all of them, once");
        orders.insert(order);
    }
    assert!(orders.len() > 5, "{orders:?}");
}

#[test]
fn everything_missing_plays_nothing_and_names_each() {
    let mut run = Run::new(vec![missing("A", Why::Off), asked("B"), asked("C")]);
    run.settle(2, Err(Why::Failed("no answer".into())));
    run.settle(1, Ok(Vec::new()));
    assert_eq!((run.asks(), run.head(), run.rest()), (Vec::new(), None, None));
    assert_eq!(run.missed(), [("A".into(), Why::Off), ("B".into(), Why::Empty), ("C".into(), Why::Failed("no answer".into()))]);
    assert_eq!(run.total(), 3);
    let mut none = Run::new(Vec::new());
    assert_eq!((none.asks(), none.head(), none.rest(), none.missed(), none.total()), (Vec::new(), None, None, Vec::new(), 0));
}

#[test]
fn an_item_kept_twice_plays_twice() {
    let mut run = Run::new(vec![here("A", &["a1"]), asked("B"), here("A", &["a1"]), asked("B")]);
    assert_eq!(run.asks(), [(1, target("B")), (3, target("B"))], "each is asked for by its place");
    run.settle(1, Ok(paths(&["b1"])));
    run.settle(3, Ok(paths(&["b1"])));
    assert_eq!(run.head(), Some(paths(&["a1"])));
    assert_eq!(run.rest(), Some(paths(&["b1", "a1", "b1"])));
}

/// Whatever was answered by itself before stays as it was.
#[test]
fn what_is_the_same_is_answered_together() {
    let mut run = Run::new(vec![asked("A"), asked("B"), asked("A"), here("C", &["c1"]), asked("A")]);
    run.settle(2, Ok(paths(&["own"])));
    run.settle_alike(4, Ok(paths(&["a1"])));
    assert_eq!(pending(&run), [1]);
    run.settle_alike(0, Err(Why::TimedOut));
    run.settle_alike(3, Ok(paths(&["x"])));
    run.settle_alike(9, Ok(paths(&["x"])));
    run.settle_alike(1, Err(Why::Gone));
    assert_eq!((run.head(), run.rest()), (Some(paths(&["a1"])), Some(paths(&["own", "c1", "a1"]))));
    assert_eq!(run.missed(), [("B".into(), Why::Gone)]);
}

/// Each doubling of the records should double the time, and not more.
#[test]
#[ignore = "it measures, and nothing else is checked here"]
fn how_long_the_answers_of_many_records_take() {
    for records in [2_500, 5_000, 10_000, 20_000] {
        let mut run = Run::new((0..records).map(|at| asked(&format!("album:{at}"))).collect());
        let answers: Vec<_> = run.asks().into_iter().map(|(at, _)| (at, Ok(paths(&["one", "two"])))).collect();
        let start = std::time::Instant::now();
        for (at, answer) in answers { run.settle_alike(at, answer); }
        println!("{records} records: {:?}", start.elapsed());
        assert!(!run.pending());
    }
}
