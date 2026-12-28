//! The missing portraits of a whole library, one person at a time on one
//! thread. What the window asks for goes first; what is known already asks
//! nobody, so a sweep cut short goes on where it was the next time.
use super::{resolve, Job, Portraits, Reach};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// People in a row nobody could say anything of: the service is down, and
/// the sweep rests before it goes on. It ends after some of those rests.
const SILENT: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress { pub running: bool, pub done: usize, pub total: usize, pub found: usize }

/// A sweep on its way. Dropping it stops it.
pub struct Sweep { alive: Arc<AtomicBool>, progress: Arc<Mutex<Progress>> }
impl Sweep {
    pub fn progress(&self) -> Progress { *self.progress.lock().unwrap_or_else(|error| error.into_inner()) }
}
impl Drop for Sweep {
    fn drop(&mut self) { self.alive.store(false, Ordering::Release); }
}

impl Portraits {
    /// Looks for the portrait of everybody `names` gives, which is asked on
    /// the sweep's own thread.
    pub fn sweep(&self, names: impl FnOnce() -> Vec<String> + Send + 'static) -> Sweep {
        let alive = Arc::new(AtomicBool::new(true));
        let progress = Arc::new(Mutex::new(Progress { running: true, ..Default::default() }));
        let (queue, lent, going, told) = (self.queue.clone(), self.lent.clone(), alive.clone(), progress.clone());
        let tell = move |change: &dyn Fn(&mut Progress)| change(&mut told.lock().unwrap_or_else(|error| error.into_inner()));
        let stopped = tell.clone();
        let spawned = std::thread::Builder::new().name("chilpa-portrait-sweep".into()).spawn(move || {
            let names = names();
            tell(&|progress| progress.total = names.len());
            let (rest, outage, outages) = lent.0.rests();
            let wait = |time: Duration| {
                let until = Instant::now() + time;
                while going.load(Ordering::Acquire) && Instant::now() < until { std::thread::sleep(Duration::from_millis(100).min(time)); }
            };
            // Whoever was asked for while the service was down goes once more, at the end.
            let mut names: VecDeque<(String, bool)> = names.into_iter().map(|name| (name, false)).collect();
            let (mut silent, mut down) = (0, 0);
            while let Some((name, second)) = names.pop_front() {
                while going.load(Ordering::Acquire) && !queue.jobs.lock().unwrap_or_else(|error| error.into_inner()).is_empty() {
                    std::thread::sleep(Duration::from_millis(200));
                }
                if !going.load(Ordering::Acquire) || !lent.0.allowed() { break; }
                let job = Job { name: name.trim().into(), id: String::new(), alive: going.clone(), reach: Reach::Asked, done: Box::new(|_| {}) };
                let known = lent.0.held(&job.name, "").is_some() || super::known(&job.key(), lent.0.as_ref(), &lent.1).is_some();
                let (image, busy) = resolve(&job, lent.0.as_ref(), &lent.1);
                if busy && !second { names.push_back((name, true)); }
                else { tell(&|progress| { progress.done += 1; progress.found += usize::from(!image.path.is_empty()); }); }
                if known { continue; }
                (silent, down) = if busy { (silent + 1, down) } else { (0, 0) };
                if silent == SILENT {
                    if down == outages { break; }
                    (silent, down) = (0, down + 1);
                    wait(outage);
                } else { wait(rest); }
            }
            tell(&|progress| progress.running = false);
        });
        if spawned.is_err() { stopped(&|progress| progress.running = false); }
        Sweep { alive, progress }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Host;
    use chilpa_meta::{Http, Reply};

    /// MusicBrainz knows nobody, or does not answer.
    struct Fake { up: bool, folder: std::path::PathBuf, asked: Arc<Mutex<usize>> }
    struct Wire(bool, Arc<Mutex<usize>>);
    impl Http for Wire {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            *self.1.lock().unwrap() += 1;
            let status = if self.0 { 200 } else { 500 };
            Ok(Reply { status, headers: Default::default(), body: br#"{"artists":[]}"#.to_vec() })
        }
    }
    impl Host for Fake {
        fn allowed(&self) -> bool { true }
        fn proxied(&self) -> bool { false }
        fn http(&self) -> Box<dyn Http> { Box::new(Wire(self.up, self.asked.clone())) }
        fn kept(&self, _: &str) -> Option<String> { None }
        fn keep(&self, _: &str, _: &[String]) -> Option<String> { None }
        fn rests(&self) -> (Duration, Duration, usize) { (Duration::ZERO, Duration::from_millis(5), 1) }
        fn index(&self) -> std::path::PathBuf { self.folder.join("portraits.db") }
    }
    fn swept(portraits: &Portraits, names: &[&str]) -> Progress {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        let sweep = portraits.sweep(move || names);
        for _ in 0..1_200 {
            if !sweep.progress().running { return sweep.progress(); }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the sweep never ended");
    }

    #[test]
    fn everybody_is_asked_for_once() {
        let folder = tempfile::tempdir().unwrap();
        let asked = Arc::new(Mutex::new(0));
        let portraits = Portraits::new(Box::new(Fake { up: true, folder: folder.path().into(), asked: asked.clone() }));
        assert_eq!(swept(&portraits, &["One", "Two"]), Progress { running: false, done: 2, total: 2, found: 0 });
        assert_eq!(*asked.lock().unwrap(), 2);
        assert_eq!(swept(&portraits, &["One", "Two"]).done, 2);
        assert_eq!(*asked.lock().unwrap(), 2, "what is known asks nobody");
    }

    #[test]
    fn a_service_that_stays_down_ends_the_sweep_after_its_rests() {
        let folder = tempfile::tempdir().unwrap();
        let asked = Arc::new(Mutex::new(0));
        let portraits = Portraits::new(Box::new(Fake { up: false, folder: folder.path().into(), asked: asked.clone() }));
        let names: Vec<String> = (0..40).map(|n| format!("Artist {n}")).collect();
        let progress = swept(&portraits, &names.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!((progress.running, progress.done, progress.total), (false, 0, 40));
        assert!(*asked.lock().unwrap() >= SILENT * 2, "it rested once and went on");
    }
}
