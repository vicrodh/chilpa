//! The missing portraits of a whole library, one person at a time on one
//! thread. What the window asks for goes first; what is known already asks
//! nobody, so a sweep cut short goes on where it was the next time.
use super::{resolve, Job, Portraits};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use std::time::Duration;

/// People in a row nobody could say anything of before the sweep gives up:
/// the service is down, and the next sweep tries again.
const SILENT: usize = 5;
/// The rest after a person the network was asked about: the window and the
/// scrobbler share the services' and the proxy's allowance.
const REST: Duration = Duration::from_millis(1_500);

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
            let mut silent = 0;
            for name in names {
                while going.load(Ordering::Acquire) && !queue.jobs.lock().unwrap_or_else(|error| error.into_inner()).is_empty() {
                    std::thread::sleep(Duration::from_millis(200));
                }
                if !going.load(Ordering::Acquire) || !lent.0.allowed() { break; }
                let job = Job { name: name.trim().into(), id: String::new(), alive: going.clone(), done: Box::new(|_| {}) };
                let known = lent.1.get(&job.key(), false).is_some();
                let (image, busy) = resolve(&job, lent.0.as_ref(), &lent.1);
                silent = if busy { silent + 1 } else { 0 };
                if silent == SILENT { break; }
                tell(&|progress| { progress.done += 1; progress.found += usize::from(!image.path.is_empty()); });
                let until = std::time::Instant::now() + REST;
                while !known && going.load(Ordering::Acquire) && std::time::Instant::now() < until { std::thread::sleep(Duration::from_millis(100)); }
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
        fn index(&self) -> std::path::PathBuf { self.folder.join("portraits.db") }
    }
    fn swept(portraits: &Portraits, names: &[&str]) -> Progress {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        let sweep = portraits.sweep(move || names);
        for _ in 0..600 {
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
    fn a_service_that_is_down_ends_the_sweep() {
        let folder = tempfile::tempdir().unwrap();
        let portraits = Portraits::new(Box::new(Fake { up: false, folder: folder.path().into(), asked: Arc::default() }));
        let names: Vec<String> = (0..40).map(|n| format!("Artist {n}")).collect();
        let progress = swept(&portraits, &names.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!((progress.running, progress.done, progress.total), (false, SILENT - 1, 40));
    }
}
