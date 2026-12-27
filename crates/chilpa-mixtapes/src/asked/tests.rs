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
