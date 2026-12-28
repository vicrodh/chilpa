use super::*;
use crate::asked::tests::{post, waits, Job};
use crate::play::tests::{asked, here, Stand, NOTHING};
use std::sync::mpsc::Receiver;

/// Runs what was sent to the window's thread.
fn told(host: &mut Stand, jobs: &Receiver<Job>) { while let Ok(job) = jobs.try_recv() { job(host); } }

fn wanted(host: &Stand, question: usize) -> bool { host.questions[question].1.strong_count() > 0 }

/// The record at that place has one track, of this name.
fn answers(host: &mut Stand, question: usize, at: usize, track: &str) { host.questions[question].0.answer(vec![(at, Ok(vec![track.into()]))]); }

/// A plugin that goes away takes with it whatever waited for its records.
#[test]
fn a_question_dropped_without_an_answer_ends_the_wait() {
    let (mut host, (post, jobs)) = (Stand::default(), post());
    use_items(&mut host, 7, String::new(), Action::Play, vec![asked("Gone")], &post);
    host.questions.clear();
    assert!(waits(&host) && host.told() == ["from 7"], "nothing is done where it was dropped");
    jobs.try_recv().expect("an answer is sent")(&mut host);
    assert!(!waits(&host) && jobs.try_recv().is_err());
    assert_eq!(host.told(), ["from 7", NOTHING]);
}

#[test]
fn an_answer_is_given_once_and_goes_in_from_its_page() {
    let (mut host, (post, jobs)) = (Stand::default(), post());
    use_items(&mut host, 7, String::new(), Action::Play, vec![here("A", &["a1"]), asked("B")], &post);
    assert!(wanted(&host, 0));
    answers(&mut host, 0, 1, "b1");
    jobs.try_recv().unwrap()(&mut host);
    assert!(!waits(&host) && !wanted(&host, 0));
    host.questions.clear();
    assert!(jobs.try_recv().is_err());
    assert_eq!(host.told(), ["from 7", "start a1", "count 7", "from 7", "add at the end: b1"]);
}

/// The busy cursor goes with the use, not with the last of its questions.
#[test]
fn a_use_that_is_over_waits_for_nobody_else() {
    let (mut host, (post, jobs)) = (Stand::default(), post());
    use_items(&mut host, 7, String::new(), Action::Play, vec![asked("A"), asked("B")], &post);
    assert_eq!((host.questions.len(), waits(&host)), (2, true));
    // The listener plays something else, and then the first one answers.
    host.plays_another();
    answers(&mut host, 0, 0, "a1");
    told(&mut host, &jobs);
    assert!(!waits(&host) && !wanted(&host, 1), "the other is still out");
    answers(&mut host, 1, 1, "b1");
    told(&mut host, &jobs);
    assert_eq!(host.told(), ["from 7", "from 7"], "neither goes in");
}

/// Nobody has to answer for it to be let go.
#[test]
fn what_a_newer_press_gave_up_is_wanted_no_more() {
    let rows: [(Action, fn(&mut Stand), bool); 5] = [
        (Action::Play, Stand::stops, false), (Action::Shuffle, Stand::plays_another, false),
        (Action::Play, |_| {}, true), (Action::Queue, Stand::stops, true), (Action::Later, Stand::plays_another, true),
    ];
    for (action, meanwhile, goes_on) in rows {
        let (mut host, (post, _jobs)) = (Stand::default(), post());
        use_items(&mut host, 7, String::new(), action, vec![asked("A"), asked("B")], &post);
        meanwhile(&mut host);
        follow(&mut host);
        assert_eq!((wanted(&host, 0), wanted(&host, 1), waits(&host)), (goes_on, goes_on, goes_on), "{action:?}");
        assert_eq!((host.questions.len(), host.awaits.len()), (2, usize::from(action == Action::Queue || action == Action::Later)), "and nothing is asked twice");
    }
}

/// What is in front once the first of it was started: that, a stop, or
/// another queue, which leaves it kept or not.
#[test]
fn the_rest_is_wanted_as_long_as_its_queue_is() {
    let begin = || {
        let (mut host, (post, jobs)) = (Stand::default(), post());
        use_items(&mut host, 7, String::new(), Action::Play, vec![here("A", &["a1"]), asked("B"), asked("C")], &post);
        host.told();
        (host, jobs)
    };
    let (mut host, _jobs) = begin();
    host.stops();
    follow(&mut host);
    assert!(wanted(&host, 0) && waits(&host), "stopped, it is still the one in front");

    let (mut host, _jobs) = begin();
    host.plays_another();
    follow(&mut host);
    assert!(!wanted(&host, 0) && !waits(&host) && host.awaits.is_empty());

    // Set aside, it is not lost.
    let (mut host, jobs) = begin();
    let (own, awaited) = (host.now, host.awaits.clone());
    host.kept.extend(own.queue);
    host.plays_another();
    answers(&mut host, 0, 1, "b1");
    told(&mut host, &jobs);
    follow(&mut host);
    assert!(!wanted(&host, 0) && !waits(&host));
    assert_eq!((host.told(), host.awaits.clone(), host.questions.len()), (Vec::new(), awaited, 2), "what came is not put in another");
    host.now.queue = own.queue;
    follow(&mut host);
    follow(&mut host);
    assert!(wanted(&host, 2) && waits(&host) && host.questions.len() == 4, "it is asked for again, once");
    // What was asked before and comes now is of no use.
    answers(&mut host, 1, 2, "old");
    told(&mut host, &jobs);
    assert!(host.told().is_empty());
    answers(&mut host, 2, 1, "b1");
    answers(&mut host, 3, 2, "c1");
    told(&mut host, &jobs);
    assert_eq!((host.told().pop().unwrap().as_str(), waits(&host), host.awaits.len()), ("add at the end: b1 c1", false, 0));
}
