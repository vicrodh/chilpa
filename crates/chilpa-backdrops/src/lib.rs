//! The wide picture behind the page of an artist, a composer, a conductor,
//! an orchestra or an ensemble, from fanart.tv through Chilpa's proxy.
//!
//! The picture belongs to a MusicBrainz identity, never to a name alone: a
//! name two artists share finds nothing. One worker reads one page at a
//! time and ends when nothing waits; a page that closes takes its request
//! with it. Network, disk and policy are the host's.
mod answer;
mod index;

use chilpa_meta::{artist, portrait, text::is_uuid, Net};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use std::time::Duration;

const PROXY: &str = "https://api.chilpa.app/fanart/music/";
/// Pages waiting for their picture. The oldest gives way to a new one.
const WAITING: usize = 4;
/// What an answer of twenty addresses takes, with room to spare.
const ANSWER: usize = 64 * 1024;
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
    fn http(&self) -> Box<dyn chilpa_meta::Http>;
    /// The picture at that address if it is on disk already.
    fn kept(&self, address: &str) -> Option<String>;
    /// Downloads it into the cache and says where it is.
    fn keep(&self, address: &str) -> Option<String>;
    /// Where the index of answers lives.
    fn index(&self) -> PathBuf;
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
    /// its tags may say who that is; on a source's page the same name can be
    /// somebody else. `done` gets a path on disk, on the worker's thread;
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
        let key = format!("{}:{}:{}", if job.own { "own" } else { "" }, job.id, job.name.to_lowercase());
        let known = self.indexed(|index| index.get(&key, !self.host.allowed()));
        let addresses = match known {
            Some(addresses) => addresses,
            None if self.host.allowed() => {
                let found = self.ask(job);
                if !job.wanted() || !self.host.allowed() { return None; }
                let transient = found.is_err();
                self.indexed(|index| {
                    index.put(key.clone(), found.unwrap_or_default(), transient);
                    index.get(&key, false)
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
        if !tried.is_empty() && self.host.allowed() { self.indexed(|index| index.rest(key)); }
        None
    }

    /// The addresses of the pictures, or `Err` when the answer may change if
    /// it is asked again soon.
    fn ask(&self, job: &Job) -> Result<Vec<String>, ()> {
        let http = self.host.http();
        let own = || job.own.then(|| self.host.known(&job.name)).flatten().filter(|id| is_uuid(id)).map(|id| id.to_ascii_lowercase());
        let id = if !job.id.is_empty() { job.id.clone() } else if let Some(id) = own() { id } else {
            if !self.host.identifies() { return Err(()); }
            match self.identify(http.as_ref(), &job.name)? { Some(id) => id, None => return Ok(Vec::new()) }
        };
        if !job.wanted() || !self.host.allowed() { return Err(()); }
        let net = Net::proxy(http.as_ref());
        net.pace.wait();
        let reply = http.get(&format!("{PROXY}{id}"), "application/json", Duration::from_secs(8), ANSWER).map_err(drop)?;
        if reply.status != 200 { return Err(()); }
        answer::addresses(&reply.body).ok_or(())
    }

    fn identify(&self, http: &dyn chilpa_meta::Http, name: &str) -> Result<Option<String>, ()> {
        let Some(url) = artist::search_url(name, 5) else { return Ok(None); };
        Net::musicbrainz(http).pace.wait();
        let reply = http.get(&url, "application/json", Duration::from_secs(8), 1024 * 1024).map_err(drop)?;
        if reply.status != 200 { return Err(()); }
        let found = serde_json::from_slice(&reply.body).map_err(drop)?;
        Ok(portrait::unique(&found, name))
    }

    fn indexed<T>(&self, with: impl FnOnce(&mut index::Index) -> T) -> T {
        let mut index = self.index.lock().unwrap_or_else(|error| error.into_inner());
        with(index.get_or_insert_with(|| index::Index::open(self.host.index())))
    }
}

#[cfg(test)]
mod tests;
