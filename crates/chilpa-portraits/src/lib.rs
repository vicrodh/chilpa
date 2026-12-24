//! Freely licensed portraits of artists, found by their identity.
//!
//! Visible portraits share two workers and a queue of at most 32 jobs.
//! Each mounted image owns a cancellation handle; there is no polling.
//! Network, disk and policy are the host's.
mod cache;
use chilpa_meta::{Http, Reply};
use std::sync::{Arc, Mutex, Condvar, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

#[derive(Default)]
pub struct PortraitImage { pub path: String, pub info: chilpa_meta::portrait::Portrait }

pub struct PortraitRequest(Arc<AtomicBool>);
impl Drop for PortraitRequest { fn drop(&mut self) { self.0.store(false, Ordering::Release); } }

/// What the application lends: its network, its picture cache, its policy.
pub trait Host: Send + Sync + 'static {
    /// Whether MusicBrainz and what it links to may be asked now.
    fn allowed(&self) -> bool;
    fn http(&self) -> Box<dyn Http>;
    /// The picture at that address if it is on disk already.
    fn kept(&self, address: &str) -> Option<String>;
    /// Downloads it into the cache, from one of `domains` only.
    fn keep(&self, address: &str, domains: &[String]) -> Option<String>;
    /// Where the index of identities lives.
    fn index(&self) -> std::path::PathBuf;
}

struct Job {
    name: String, id: String, alive: Arc<AtomicBool>,
    done: Box<dyn FnOnce(PortraitImage) + Send>,
}

struct Network<'a> { alive: Arc<AtomicBool>, host: &'a dyn Host, http: Box<dyn Http> }
impl Http for Network<'_> {
    fn get(&self, url: &str, accept: &str, timeout: Duration, max_bytes: usize) -> Result<Reply, String> {
        if !self.alive.load(Ordering::Acquire) || !self.host.allowed() { return Err("portrait request cancelled".into()); }
        self.http.get(url, accept, timeout, max_bytes)
    }
}

fn resolve(job: &Job, host: &dyn Host, cache: &cache::Cache) -> PortraitImage {
    let key = format!("{}:{}", job.id, job.name.trim().to_lowercase());
    let cached = cache.get(&key, !host.allowed());
    let info = match cached {
        Some(info) => info,
        None if host.allowed() => {
            let http = Network { alive:job.alive.clone(), host, http:host.http() };
            let result = chilpa_meta::portrait::lookup(&chilpa_meta::Net::musicbrainz(&http), &job.name, Some(&job.id));
            if !job.alive.load(Ordering::Acquire) || !host.allowed() { return PortraitImage::default(); }
            match result {
                Ok(info) => { cache.put(key, info.clone(), false); info }
                Err(_) => { cache.put(key, None, true); None }
            }
        }
        None => None,
    };
    let Some(info) = info else { return PortraitImage::default(); };
    if !job.alive.load(Ordering::Acquire) { return PortraitImage::default(); }
    let path = host.kept(&info.image).or_else(|| {
        host.allowed().then(|| host.keep(&info.image,
            &["upload.wikimedia.org".into(),"thumb.wikimedia.org".into()])).flatten()
    }).unwrap_or_default();
    PortraitImage { path, info }
}

struct Queue { jobs:Mutex<std::collections::VecDeque<Job>>, ready:Condvar }

/// The two workers and what waits for them.
pub struct Portraits(Arc<Queue>);

impl Portraits {
    pub fn new(host: Box<dyn Host>) -> Self {
        let cache = cache::Cache::new(host.index());
        let lent = Arc::new((host, cache));
        let queue = Arc::new(Queue { jobs:Mutex::new(std::collections::VecDeque::new()), ready:Condvar::new() });
        for index in 0..2 {
            let (queue, lent) = (queue.clone(), lent.clone());
            let _ = std::thread::Builder::new().name(format!("chilpa-portraits-{index}")).spawn(move || loop {
                let job = {
                    let mut jobs = queue.jobs.lock().unwrap_or_else(|error| error.into_inner());
                    while jobs.is_empty() { jobs = queue.ready.wait(jobs).unwrap_or_else(|error| error.into_inner()); }
                    jobs.pop_front().unwrap()
                };
                if !job.alive.load(Ordering::Acquire) { continue; }
                let result = resolve(&job, lent.0.as_ref(), &lent.1);
                if job.alive.load(Ordering::Acquire) { (job.done)(result); }
            });
        }
        Self(queue)
    }

    /// Asks for the portrait of an artist; `None` when the queue is full.
    pub fn request(&self, name: &str, id: &str, done: impl FnOnce(PortraitImage) + Send + 'static) -> Option<PortraitRequest> {
        if name.trim().is_empty() || name.len() > 512 || id.len() > 36 { return None; }
        let alive = Arc::new(AtomicBool::new(true));
        let job = Job { name:name.trim().into(), id:id.into(), alive:alive.clone(), done:Box::new(done) };
        push(&self.0, job).then(|| PortraitRequest(alive))
    }
}

fn push(queue: &Queue, job: Job) -> bool {
    let mut jobs = queue.jobs.lock().unwrap_or_else(|error| error.into_inner());
    jobs.retain(|job| job.alive.load(Ordering::Acquire));
    if jobs.len() == 32 { return false; }
    jobs.push_back(job);
    queue.ready.notify_one();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portrait_queue_is_bounded_and_cancelled_rows_leave_room_for_the_new_viewport() {
        let queue = Queue { jobs:Mutex::new(std::collections::VecDeque::new()),ready:Condvar::new() };
        let job = || {
            let alive = Arc::new(AtomicBool::new(true));
            (Job { name:"Artist".into(),id:String::new(),alive:alive.clone(),done:Box::new(|_| panic!("no worker in this test")) },PortraitRequest(alive))
        };
        let mut handles = Vec::new();
        for _ in 0..32 { let (job,handle) = job(); assert!(push(&queue,job)); handles.push(handle); }
        let (overflow,_) = job();
        assert!(!push(&queue,overflow));
        drop(handles);
        let (next,handle) = job();
        assert!(push(&queue,next));
        assert_eq!(queue.jobs.lock().unwrap().len(),1);
        drop(handle);
        assert!(!queue.jobs.lock().unwrap()[0].alive.load(Ordering::Acquire));
    }
}
