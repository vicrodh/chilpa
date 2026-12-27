use super::*;
use crate::play::tests::{asked, here, Stand, NOTHING};
use std::sync::mpsc::{channel, Receiver};

impl Asker for Stand {
    type Page = i64;
    type Busy = Arc<()>;
    fn page_of(&self, mixtape: i64) -> i64 { mixtape }
    fn busy(&self) -> Arc<()> { self.busy.clone() }
    fn from_page<T>(&mut self, page: i64, act: impl FnOnce(&mut Self) -> T) -> T {
        self.did.push(format!("from {page}"));
        act(self)
    }
    fn open_mix(&mut self) -> &mut OpenMix<Self> { &mut self.mix }
    fn ask(&mut self, _: Vec<(usize, ItemRef)>, asked: Asked<Self>, wanted: Option<Weak<()>>) { self.questions.push((asked, wanted)); }
}

type Job = Box<dyn FnOnce(&mut Stand) + Send>;

/// What is sent to the window's thread waits here until it is run.
fn post() -> (Post<Stand>, Receiver<Job>) {
    let (sent, jobs) = channel();
    let sent = Mutex::new(sent);
    (Arc::new(move |job| { let _ = sent.lock().unwrap().send(job); }), jobs)
}

fn waits(host: &Stand) -> bool { Arc::strong_count(&host.busy) > 1 }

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
    let (mut question, wanted) = host.questions.pop().unwrap();
    assert!(wanted.is_none(), "a use is wanted to its end");
    question.answer(vec![(1, Ok(vec!["b1".into()]))]);
    drop(question);
    jobs.try_recv().unwrap()(&mut host);
    assert!(!waits(&host) && jobs.try_recv().is_err());
    assert_eq!(host.told(), ["from 7", "start a1", "count 7", "from 7", "add at the end: b1"]);
}

/// The busy cursor goes with the use, not with the last of its questions.
#[test]
fn a_use_that_is_over_waits_for_nobody_else() {
    let (mut host, (post, jobs)) = (Stand::default(), post());
    use_items(&mut host, 7, String::new(), Action::Play, vec![asked("A"), asked("B")], &post);
    assert_eq!((host.questions.len(), waits(&host)), (2, true));
    // The listener plays something else, and then the first one answers.
    host.now.wishes += 1;
    host.questions[0].0.answer(vec![(0, Ok(vec!["a1".into()]))]);
    jobs.try_recv().unwrap()(&mut host);
    assert!(!waits(&host), "the other is still out");
    host.questions[1].0.answer(vec![(1, Ok(vec!["b1".into()]))]);
    jobs.try_recv().unwrap()(&mut host);
    assert_eq!(host.told(), ["from 7", "from 7"], "neither goes in");
}

#[test]
fn a_mix_is_wanted_until_it_is_counted_or_closed() {
    let (mut host, (post, jobs)) = (Stand::default(), post());
    let wanted = |host: &Stand| host.questions.last().unwrap().1.as_ref().unwrap().upgrade().is_some();
    let ticket = OpenMix::open(&mut host, 7, vec![asked("A")], &post);
    assert!(wanted(&host) && waits(&host));
    OpenMix::close(&mut host, ticket + 1);
    assert!(wanted(&host) && waits(&host), "another one was closed");
    OpenMix::close(&mut host, ticket);
    assert!(!wanted(&host) && !waits(&host));

    let ticket = OpenMix::open(&mut host, 7, vec![asked("A")], &post);
    host.questions[1].0.answer(vec![(0, Ok(vec!["a1".into()]))]);
    assert!(wanted(&host) && host.mix.answer().is_empty(), "not until the window has it");
    jobs.try_recv().unwrap()(&mut host);
    assert!(!wanted(&host) && !waits(&host) && host.mix.answer().contains("\"distinct\":1"));
    assert_eq!((OpenMix::play(&mut host, ticket, 1), host.told()[0].as_str()), (1, "from 7"));

    // All of it known, the window is told the same way.
    OpenMix::open(&mut host, 8, vec![here("A", &["a1"])], &post);
    assert!(!waits(&host) && jobs.try_recv().is_ok());
}

/// Where an export leaves its tracks.
fn given() -> (Arc<Mutex<Vec<Resolved>>>, Ready) {
    let given = Arc::new(Mutex::new(Vec::new()));
    let slot = given.clone();
    (given, Box::new(move |found| slot.lock().unwrap().push(found)))
}

#[test]
fn an_export_gives_its_tracks_once_and_through_the_window() {
    let (mut host, (post, jobs)) = (Stand::default(), post());
    let (found, ready) = given();
    // All of it known, it is heard of as if it had been asked for.
    let _wanted = resolve(&mut host, vec![here("A", &["a1"])], &post, ready);
    assert!(host.questions.is_empty() && found.lock().unwrap().is_empty(), "never before it returns");
    jobs.try_recv().unwrap()(&mut host);
    assert_eq!(found.lock().unwrap().as_slice(), [Resolved { paths: vec!["a1".into()], missed: String::new() }]);

    let (found, ready) = given();
    let _wanted = resolve(&mut host, vec![asked("A"), here("B", &["b1"]), asked("C")], &post, ready);
    assert_eq!(host.questions.len(), 2);
    host.questions[1].0.answer(vec![(2, Ok(vec!["c1".into()]))]);
    jobs.try_recv().unwrap()(&mut host);
    assert!(found.lock().unwrap().is_empty(), "one is still to be answered");
    // Its plugin goes away with the question.
    host.questions.clear();
    jobs.try_recv().unwrap()(&mut host);
    assert!(jobs.try_recv().is_err());
    assert_eq!(found.lock().unwrap().as_slice(), [Resolved { paths: vec!["b1".into(), "c1".into()], missed: "1 of 3 items could not be opened: A".into() }]);
    assert!(host.told().is_empty() && !waits(&host), "nothing plays, and no cursor is busy");
}

#[test]
fn an_export_given_up_is_not_asked_for_nor_given() {
    let (mut host, (post, jobs)) = (Stand::default(), post());
    let (found, ready) = given();
    let wanted = resolve(&mut host, vec![asked("A")], &post, ready);
    let asking = |host: &Stand| host.questions[0].1.as_ref().unwrap().upgrade().is_some();
    assert!(asking(&host));
    host.questions[0].0.answer(vec![(0, Ok(vec!["a1".into()]))]);
    drop(wanted);
    assert!(!asking(&host));
    jobs.try_recv().unwrap()(&mut host);
    // The same when nothing had to be asked for.
    drop(resolve(&mut host, vec![here("A", &["a1"])], &post, given().1));
    jobs.try_recv().unwrap()(&mut host);
    assert!(found.lock().unwrap().is_empty());
}
