//! The wide picture behind the page of an artist, a composer, a conductor,
//! an orchestra or an ensemble, from fanart.tv through Chilpa's proxy.
//!
//! The picture belongs to a MusicBrainz identity, never to a name alone: a
//! name two artists share finds nothing, unless the listener's records tell
//! them apart. A picture found stays. What one page of a name found
//! serves the other pages of it, the library's and each source's, unless
//! they say they are of different people. One worker reads one page at a
//! time and ends when nothing waits; a page that closes takes its request
//! with it. Network, disk and policy are the host's.
mod index;

use chilpa_meta::{fanart, portrait, text::is_uuid, Net};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};

/// Pages waiting for their picture. The oldest gives way to a new one.
const WAITING: usize = 4;
/// Pictures tried for one page before it stays without one.
const TRIES: usize = 2;

/// What the application lends: its network, its picture cache, its policy.
pub trait Host: Send + Sync + 'static {
    /// Whether the proxy may be asked now.
    fn allowed(&self) -> bool;
    /// Whether MusicBrainz may be asked who a name is.
    fn identifies(&self) -> bool;
    /// The identity the listener's own files give that name, if only one.
    fn known(&self, name: &str) -> Option<String>;
    /// The identity an earlier search found for that name, asking nobody.
    fn found(&self, name: &str) -> Option<String>;
    /// Titles of the records the listener has of that artist.
    fn records(&self, name: &str) -> Vec<String>;
    fn http(&self) -> Box<dyn chilpa_meta::Http>;
    /// The picture at that address if it is on disk already.
    fn kept(&self, address: &str) -> Option<String>;
    /// Downloads it into the cache and says where it is.
    fn keep(&self, address: &str) -> Option<String>;
    /// Where the index of answers lives.
    fn index(&self) -> PathBuf;
    /// The index before that one, whose pictures are taken over.
    fn before(&self) -> Option<PathBuf> { None }
}

/// A page's hold on its picture: dropping it cancels the work.
pub struct Request(Arc<AtomicBool>);
impl Drop for Request {
    fn drop(&mut self) { self.0.store(false, Ordering::Release); }
}

struct Job { name: String, id: String, own: bool, alive: Arc<AtomicBool>, done: Box<dyn FnOnce(String) + Send> }
impl Job {
    fn wanted(&self) -> bool { self.alive.load(Ordering::Acquire) }
}

#[derive(Default)]
struct Queue { jobs: VecDeque<Job>, running: bool }

struct Shared { host: Box<dyn Host>, queue: Mutex<Queue>, index: Mutex<Option<index::Index>> }

#[derive(Clone)]
pub struct Backdrops(Arc<Shared>);

impl Backdrops {
    pub fn new(host: Box<dyn Host>) -> Self {
        Self(Arc::new(Shared { host, queue: Mutex::default(), index: Mutex::new(None) }))
    }

    /// Finds the picture of who `name` is, or of the MusicBrainz artist `id`
    /// when it is known. `own` says the page is of the listener's library, so
    /// its tags may say who that is. `done` gets a path on disk, on the worker's thread;
    /// it is not called when there is none or the request was dropped.
    pub fn request(&self, name: &str, id: &str, own: bool, done: impl FnOnce(String) + Send + 'static) -> Option<Request> {
        let name = name.trim();
        if name.is_empty() || name.len() > 512 { return None; }
        let id = if is_uuid(id) { id.to_ascii_lowercase() } else { String::new() };
        let alive = Arc::new(AtomicBool::new(true));
        let job = Job { name: name.into(), id, own, alive: alive.clone(), done: Box::new(done) };
        let mut queue = self.0.queue.lock().unwrap_or_else(|error| error.into_inner());
        queue.jobs.retain(Job::wanted);
        if queue.jobs.len() == WAITING { queue.jobs.pop_front(); }
        queue.jobs.push_back(job);
        if !queue.running {
            let shared = self.0.clone();
            queue.running = std::thread::Builder::new().name("chilpa-backdrops".into()).spawn(move || shared.work()).is_ok();
            if !queue.running { queue.jobs.clear(); return None; }
        }
        Some(Request(alive))
    }
}

/// What a page's answer is kept under: whose page it is, who it is of and
/// the name it shows.
fn key_of(own: bool, id: &str, name: &str) -> String { format!("{}:{id}:{name}", if own { "own" } else { "" }) }

impl Shared {
    fn work(&self) {
        loop {
            let job = {
                let mut queue = self.queue.lock().unwrap_or_else(|error| error.into_inner());
                let Some(job) = queue.jobs.pop_front() else { queue.running = false; return; };
                job
            };
            if !job.wanted() { continue; }
            // A panic must not leave the queue marked as running with nobody in it.
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.resolve(&job))).ok().flatten();
            if let Some(path) = found.filter(|_| job.wanted()) { (job.done)(path); }
        }
    }

    fn resolve(&self, job: &Job) -> Option<String> {
        // Who it is comes first: an error or a "none" kept for the name alone
        // does not hold once somebody found the identity.
        let id = self.identity(job);
        let name = job.name.to_lowercase();
        let mine = key_of(job.own, &id, &name);
        let mut key = mine.clone();
        let known = self.indexed(|index| {
            let own = index.get(&key);
            if own.as_ref().is_some_and(|addresses| !addresses.is_empty()) { return own; }
            let Some((other, addresses)) = index.shared(&name, &id) else { return own; };
            key = other;
            Some(addresses)
        });
        let addresses = match known {
            Some(addresses) => addresses,
            None if self.host.allowed() => {
                let found = self.ask(job, id);
                if !job.wanted() || !self.host.allowed() { return None; }
                let transient = found.is_err();
                // Pictures are kept under whose they are too, for the other
                // pages; what the page knew keeps it from asking every visit.
                let (who, found) = found.unwrap_or_default();
                if !found.is_empty() { key = key_of(job.own, &who, &name); }
                self.indexed(|index| {
                    if key != mine { index.put(mine.clone(), found.clone(), transient); }
                    index.put(key.clone(), found, transient);
                    index.get(&key)
                })?
            }
            None => return None,
        };
        let tried = &addresses[..addresses.len().min(TRIES)];
        if let Some(path) = tried.iter().find_map(|address| self.host.kept(address)) { return Some(path); }
        for address in tried {
            if !job.wanted() || !self.host.allowed() { return None; }
            if let Some(path) = self.host.keep(address) { return Some(path); }
        }
        // None of them can be kept: the next visits do not download them again.
        if !tried.is_empty() && self.host.allowed() { self.indexed(|index| {
            if key != mine { index.rest(mine); }
            index.rest(key);
        }); }
        None
    }

    /// Who the page is of, as far as it is known here, or nothing.
    fn identity(&self, job: &Job) -> String {
        if !job.id.is_empty() { return job.id.clone(); }
        job.own.then(|| self.host.known(&job.name)).flatten().filter(|id| is_uuid(id))
            .or_else(|| self.host.found(&job.name).filter(|id| is_uuid(id)))
            .map(|id| id.to_ascii_lowercase()).unwrap_or_default()
    }

    /// Whose pictures they are and their addresses, or `Err` when the answer may change if
    /// it is asked again soon.
    fn ask(&self, job: &Job, id: String) -> Result<(String, Vec<String>), ()> {
        let http = self.host.http();
        let id = if !id.is_empty() { id } else {
            if !self.host.identifies() { return Err(()); }
            match portrait::identify(&Net::musicbrainz(http.as_ref()), &job.name, &|| self.host.records(&job.name), &|| !job.wanted()) {
                Ok(Some(id)) => id,
                Ok(None) => return Ok(Default::default()),
                // The page's portrait asks at the same time and may have been told.
                Err(_) => Some(self.identity(job)).filter(|id| !id.is_empty()).ok_or(())?,
            }
        };
        if !job.wanted() || !self.host.allowed() { return Err(()); }
        let backgrounds = fanart::pictures(&Net::proxy(http.as_ref()), &id)?.backgrounds;
        Ok((id, backgrounds))
    }

    fn indexed<T>(&self, with: impl FnOnce(&mut index::Index) -> T) -> T {
        let mut index = self.index.lock().unwrap_or_else(|error| error.into_inner());
        with(index.get_or_insert_with(|| index::Index::open(self.host.index(), self.host.before())))
    }
}

#[cfg(test)]
mod tests;
