//! Default genre images, fetched from the website and kept for good with the
//! listener's data (`pictures::for_good`): there are some 1,200, they never
//! change, and among the covers of a remote library they were evicted between
//! two visits. The bundled index gives each file's digest: bytes that do not
//! match are not kept.
//!
//! Four workers start on the first request. What is on screen goes first, at
//! most 32 at a time, each owning a cancellation handle; the rest of a page
//! that was read is fetched ahead behind it, once. Nothing polls. A failed
//! file is not asked again for ten minutes.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};

/// Files under it never change; a new set goes to a new version folder.
pub(crate) const BASE: &str = "https://chilpa.app/genre-art/v1/";
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
const QUEUE: usize = 32;
/// The most that waits to be fetched ahead: the pages read last.
const AHEAD: usize = 240;
const WORKERS: usize = 4;

pub struct GenreArtRequest(Arc<AtomicBool>);
impl Drop for GenreArtRequest { fn drop(&mut self) { self.0.store(false, Ordering::Release); } }

struct Job { address: String, digest: &'static str, card: bool, alive: Arc<AtomicBool>, done: Box<dyn FnOnce(String) + Send> }

fn failures() -> &'static Mutex<HashMap<String, Instant>> {
    static FAILED: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    FAILED.get_or_init(Default::default)
}

fn resolve(job: &Job) -> String {
    if let Some(path) = crate::pictures::kept_for_good(crate::pictures::GENRES, &job.address) { return path; }
    if chilpa_core::network::current().offline { return String::new(); }
    let mut failed = failures().lock().unwrap_or_else(|error| error.into_inner());
    if failed.get(&job.address).is_some_and(|at| at.elapsed() < RETRY_AFTER) { return String::new(); }
    drop(failed);
    match crate::pictures::keep_genre(&job.address, job.digest, job.card) {
        Some(path) => path,
        None => {
            failed = failures().lock().unwrap_or_else(|error| error.into_inner());
            if !chilpa_core::network::current().offline { failed.insert(job.address.clone(), Instant::now()); }
            String::new()
        }
    }
}

#[derive(Default)]
struct Waiting {
    shown: VecDeque<Job>,
    ahead: VecDeque<Job>,
    /// What a worker is fetching: nobody fetches it a second time meanwhile.
    going: HashSet<String>,
}

impl Waiting {
    fn next(&mut self) -> Option<Job> {
        let going = &self.going;
        let free = |jobs: &VecDeque<Job>| jobs.iter().position(|job| !going.contains(&job.address));
        let job = match free(&self.shown) {
            Some(at) => self.shown.remove(at),
            None => free(&self.ahead).and_then(|at| self.ahead.remove(at)),
        }?;
        self.going.insert(job.address.clone());
        Some(job)
    }
}

#[derive(Default)]
struct Queue { jobs: Mutex<Waiting>, ready: Condvar }
fn queue() -> &'static Arc<Queue> {
    static JOBS: OnceLock<Arc<Queue>> = OnceLock::new();
    JOBS.get_or_init(|| {
        let queue = Arc::new(Queue::default());
        for index in 0..WORKERS {
            let queue = queue.clone();
            let _ = std::thread::Builder::new().name(format!("chilpa-genre-art-{index}")).spawn(move || loop {
                let job = {
                    let mut jobs = queue.jobs.lock().unwrap_or_else(|error| error.into_inner());
                    loop {
                        if let Some(job) = jobs.next() { break job; }
                        jobs = queue.ready.wait(jobs).unwrap_or_else(|error| error.into_inner());
                    }
                };
                let path = if job.alive.load(Ordering::Acquire) { resolve(&job) } else { String::new() };
                queue.jobs.lock().unwrap_or_else(|error| error.into_inner()).going.remove(&job.address);
                queue.ready.notify_all();
                if job.alive.load(Ordering::Acquire) { (job.done)(path); }
            });
        }
        queue
    })
}

fn push(queue: &Queue, job: Job) -> bool {
    let mut jobs = queue.jobs.lock().unwrap_or_else(|error| error.into_inner());
    jobs.shown.retain(|job| job.alive.load(Ordering::Acquire));
    if jobs.shown.len() == QUEUE { return false; }
    jobs.shown.push_back(job);
    queue.ready.notify_one();
    true
}

fn push_ahead(queue: &Queue, wanted: impl Iterator<Item = Job>) {
    let mut jobs = queue.jobs.lock().unwrap_or_else(|error| error.into_inner());
    for job in wanted {
        if jobs.ahead.iter().any(|other| other.address == job.address) { continue; }
        if jobs.ahead.len() == AHEAD { jobs.ahead.pop_front(); }
        jobs.ahead.push_back(job);
    }
    queue.ready.notify_all();
}

fn job_of(key: &str, header: bool, done: Box<dyn FnOnce(String) + Send>) -> Option<Job> {
    let digest = crate::discovery::genre_art_digest(key, header)?;
    let address = format!("{BASE}{key}/{}.webp", if header { "header" } else { "card" });
    Some(Job { address, digest, card: !header, alive: Arc::new(AtomicBool::new(true)), done })
}

/// Fetches the cards of a page of genres that was read, the ones not on disk
/// yet, so they are there when they scroll into view. A genre with a picture
/// the listener chose needs none.
pub fn fetch_genre_art_ahead(page: &serde_json::Value) {
    if chilpa_core::network::current().offline { return; }
    let cards: Vec<Job> = page["items"].as_array().into_iter().flatten()
        .filter(|item| item["kind"] == "genre" && item["portraitChosen"] != true)
        .filter_map(|item| job_of(item["art"]["key"].as_str()?, false, Box::new(|_| ())))
        .filter(|job| crate::pictures::kept_for_good(crate::pictures::GENRES, &job.address).is_none())
        .collect();
    if !cards.is_empty() { push_ahead(queue(), cards.into_iter()); }
}

/// The card (or the header) of the genre whose image key is `key`, as a file
/// on disk: `done` gets its path, or an empty one when there is none to show.
/// Dropping the handle cancels the request.
pub fn request_genre_art(key: &str, header: bool, done: impl FnOnce(String) + Send + 'static) -> Option<GenreArtRequest> {
    let job = job_of(key, header, Box::new(done))?;
    let alive = job.alive.clone();
    if !push(queue(), job) { return None; }
    Some(GenreArtRequest(alive))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(key: &str) -> (Job, GenreArtRequest) {
        let job = job_of(key, false, Box::new(|_| panic!("no worker in this test"))).unwrap();
        let handle = GenreArtRequest(job.alive.clone());
        (job, handle)
    }

    #[test]
    fn only_indexed_keys_are_asked_and_the_queue_keeps_room_for_the_new_viewport() {
        assert!(request_genre_art("../rock", false, |_| ()).is_none());
        assert!(request_genre_art("not-a-genre", true, |_| ()).is_none());
        let queue = Queue::default();
        let mut handles = Vec::new();
        for _ in 0..QUEUE { let (job, handle) = job("rock"); assert!(push(&queue, job)); handles.push(handle); }
        let (overflow, _) = job("rock");
        assert!(!push(&queue, overflow));
        drop(handles);
        let (next, _handle) = job("rock");
        assert!(push(&queue, next));
        assert_eq!(queue.jobs.lock().unwrap().shown.len(), 1);
    }

    #[test]
    fn what_is_on_screen_goes_before_what_is_ahead_and_nothing_is_fetched_twice_at_once() {
        let queue = Queue::default();
        push_ahead(&queue, ["rock", "jazz", "jazz"].into_iter().map(|key| job(key).0));
        assert_eq!(queue.jobs.lock().unwrap().ahead.len(), 2);
        let (shown, _one) = job("jazz");
        let (same, _two) = job("jazz");
        push(&queue, shown);
        push(&queue, same);
        let mut jobs = queue.jobs.lock().unwrap();
        assert!(jobs.next().unwrap().address.ends_with("/jazz/card.webp"));
        assert!(jobs.next().unwrap().address.ends_with("/rock/card.webp"), "jazz is on its way already");
        assert!(jobs.next().is_none());
        jobs.going.clear();
        assert!(jobs.next().unwrap().address.ends_with("/jazz/card.webp"), "whoever waited for it gets it from disk");
    }
}
