//! The thread that finds lyrics, so whoever shows them never waits.
//!
//! A track that starts sends a request to one thread that owns the pipeline,
//! and the answer is picked up later. When tracks are skipped faster than
//! lyrics are found, only the last one is looked for: the ones in between
//! are no longer playing.

use crate::matching::Track;
use crate::pipeline::{Choices, Outcome, Pipeline, Request, Resolved};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

/// A result the listener says is wrong.
#[derive(Clone)]
pub struct Feedback {
    pub track: Track,
    pub provider: String,
    pub fingerprint: String,
    /// Whether the service gave it, and is told.
    pub remote: bool,
}

pub struct Job {
    pub generation: u64,
    pub request: Request,
    pub feedback: Option<Feedback>,
    /// Lyrics the listener chose for the track, to be kept.
    pub keep: Option<Box<Resolved>>,
}

#[derive(Clone, Copy)]
pub enum FeedbackStatus { Recorded, LocalOnly, Failed }
pub type Delivery = (u64, Outcome, Option<FeedbackStatus>);

/// What every source had for a track, shared with the thread that asks. A
/// new lookup starts another, so a late answer reaches nobody.
#[derive(Clone, Default)]
pub struct Found(Arc<Mutex<Choices>>);

impl Found {
    pub fn now(&self) -> Choices { self.0.lock().unwrap_or_else(|e| e.into_inner()).clone() }
    fn change(&self, change: impl FnOnce(&mut Choices)) { change(&mut self.0.lock().unwrap_or_else(|e| e.into_inner())); }
}

pub struct Worker {
    jobs: Sender<Job>,
    /// The generation of the last track asked about. Answers for older ones
    /// are dropped.
    wanted: Arc<AtomicU64>,
    delivered: Arc<Mutex<Option<Delivery>>>,
    /// One document to show or enrich without looking it up. Replaced on a
    /// newer request and released when taken; documents never queue in jobs.
    seed: Arc<Mutex<Option<(u64, Resolved)>>>,
    pipeline: Arc<OnceLock<Arc<Pipeline>>>,
}

impl Worker {
    /// `make` runs on the thread: the pipeline it owns, and who tells the
    /// service that a result is wrong, answering whether it was told.
    pub fn start<Tell: Fn(&Feedback) -> bool>(make: impl FnOnce() -> Option<(Pipeline, Tell)> + Send + 'static) -> Worker {
        let (worker, rx) = Worker::idle();
        let (thread_wanted, thread_delivered, thread_seed, made) = (worker.wanted.clone(), worker.delivered.clone(), worker.seed.clone(), worker.pipeline.clone());
        let spawned = std::thread::Builder::new().name("lyrics".into()).spawn(move || {
            let Some((pipeline, tell)) = make() else { return };
            let pipeline = made.get_or_init(|| Arc::new(pipeline)).clone();
            while let Ok(mut job) = rx.recv() {
                let mut feedback = Vec::new();
                if let Some(chosen) = job.keep.take() { pipeline.keep(&job.request, &chosen); }
                if let Some(report) = job.feedback.take() { feedback.push((job.generation, report)); }
                while let Ok(mut newer) = rx.try_recv() {
                    // So is a choice: it is kept though the track changed.
                    if let Some(chosen) = newer.keep.take() { pipeline.keep(&newer.request, &chosen); }
                    if let Some(report) = newer.feedback.take() { feedback.push((newer.generation, report)); }
                    job = newer;
                }
                // Feedback is explicit user data, including for a track
                // skipped meanwhile. Coalescing lookups never discards it.
                let mut reported = None;
                let mut local_failed = false;
                for (generation, report) in feedback {
                    let kept = pipeline.reject_result(&report.track, &report.provider, &report.fingerprint).is_ok();
                    let sent = kept && (!report.remote || tell(&report));
                    if generation == job.generation { reported = Some(if !kept { FeedbackStatus::Failed } else if sent { FeedbackStatus::Recorded } else { FeedbackStatus::LocalOnly }); }
                    if !kept && generation == job.generation {
                        local_failed = true;
                    }
                }
                if local_failed {
                    *thread_delivered.lock().unwrap_or_else(|e| e.into_inner()) = Some((job.generation,
                        Outcome { resolved: None, failed: true, refresh: false }, Some(FeedbackStatus::Failed)));
                    continue;
                }
                if job.generation != thread_wanted.load(Ordering::SeqCst) {
                    continue;
                }
                let shown = {
                    let mut seed = thread_seed.lock().unwrap_or_else(|e| e.into_inner());
                    if seed.as_ref().is_some_and(|(generation, _)| *generation == job.generation) {
                        seed.take().map(|(_, document)| document)
                    } else { None }
                };
                let already = shown.is_some() && reported.is_none();
                let outcome = match shown {
                    Some(document) => Outcome { resolved: Some(document), failed: false, refresh: false },
                    None => pipeline.resolve(&job.request, false),
                };
                let deliver = |answer: Outcome| {
                    if job.generation == thread_wanted.load(Ordering::SeqCst) {
                        *thread_delivered.lock().unwrap_or_else(|e| e.into_inner()) = Some((job.generation, answer, reported));
                    }
                };
                if !already { deliver(outcome.clone()); }
                // A translation the lyrics lack comes after them, in the
                // same place. A track that stopped playing meanwhile is not
                // translated.
                let enriched = |resolved: &Option<Resolved>| {
                    if !job.request.romanize && !job.request.translate { return; }
                    let Some(original) = resolved.as_ref() else { return };
                    let mut enriched: Option<Resolved> = None;
                    for pronunciation in [true, false] {
                        if job.generation != thread_wanted.load(Ordering::SeqCst) { return; }
                        let document = &enriched.as_ref().unwrap_or(original).document;
                        let layer = if pronunciation { pipeline.romanize(&job.request, document) }
                            else { pipeline.translate(&job.request, document) };
                        if let Some(layer) = layer {
                            let found = enriched.get_or_insert_with(|| original.clone());
                            found.document.layers.push(layer);
                            deliver(Outcome { resolved: Some(found.clone()), failed: false, refresh: false });
                        }
                    }
                };
                enriched(&outcome.resolved);
                if outcome.refresh && job.generation == thread_wanted.load(Ordering::SeqCst) {
                    // What the cache had is old: it was shown, and now the
                    // source and the service are asked again. What they
                    // say now replaces it.
                    let again = pipeline.resolve(&job.request, true);
                    if again.resolved.is_some() && again.resolved != outcome.resolved {
                        deliver(again.clone());
                        enriched(&again.resolved);
                    }
                }
            }
        });
        if let Err(e) = spawned {
            eprintln!("lyrics: the thread did not start: {e}");
        }
        worker
    }

    /// One with no thread: its jobs come out of the receiver.
    #[doc(hidden)]
    pub fn idle() -> (Worker, Receiver<Job>) {
        let (jobs, rx) = mpsc::channel();
        (Worker { jobs, wanted: Arc::default(), delivered: Arc::default(), seed: Arc::default(), pipeline: Arc::default() }, rx)
    }

    #[doc(hidden)]
    pub fn deliver(&self, delivery: Delivery) {
        *self.delivered.lock().unwrap_or_else(|e| e.into_inner()) = Some(delivery);
    }

    /// Asks for a track's lyrics. `generation` grows with every track that
    /// starts; [`Worker::take`] gives back the answer for it. With `shown`
    /// nothing is looked up: that document is there to take at once, whatever
    /// the thread is doing, and is enriched later. It is kept for the track
    /// when the listener chose it.
    pub fn request(&self, generation: u64, request: Request, feedback: Option<Feedback>, shown: Option<Resolved>, keep: bool) {
        self.cancel(generation);
        let keep = shown.as_ref().filter(|_| keep).map(|chosen| Box::new(chosen.clone()));
        if let (Some(document), None) = (&shown, &feedback) {
            self.deliver((generation, Outcome { resolved: Some(document.clone()), failed: false, refresh: false }, None));
        }
        *self.seed.lock().unwrap_or_else(|e| e.into_inner()) = shown.map(|document| (generation, document));
        let _ = self.jobs.send(Job { generation, request, feedback, keep });
    }

    pub fn cancel(&self, generation: u64) {
        self.wanted.store(generation, Ordering::SeqCst);
        self.seed.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.delivered.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// The result for that generation, a failed lookup included.
    pub fn take(&self, generation: u64) -> Option<(Outcome, Option<FeedbackStatus>)> {
        let mut delivered = self.delivered.lock().unwrap_or_else(|e| e.into_inner());
        match delivered.as_ref() {
            Some((g, _, _)) if *g == generation => delivered.take().map(|(_, r, reported)| (r, reported)),
            _ => None,
        }
    }

    /// Asks every source for a track's lyrics, in a thread of its own.
    /// `before` is what an earlier look found: while it runs, or once all
    /// could say, it stands; otherwise only the missing ones are asked.
    pub fn look(&self, request: Request, providers: Vec<String>, shown: Resolved, before: Option<Found>) -> Found {
        let mut known = Choices::default();
        if let Some(before) = before {
            let was = before.now();
            if was.looking || !was.failed { return before; }
            known.found = was.found;
        }
        known.add(shown);
        known.looking = true;
        let ids: Vec<String> = known.found.iter().map(|one| one.origin.provider.clone()).collect();
        let found = Found(Arc::new(Mutex::new(known)));
        let (asking, pipeline) = (found.clone(), self.pipeline.clone());
        let spawned = std::thread::Builder::new().name("lyrics-sources".into()).spawn(move || {
            let complete = pipeline.get().is_some_and(|pipeline| pipeline.choices(&request, &providers, &ids, &|one| asking.change(|choices| choices.add(one))));
            asking.change(|choices| (choices.looking, choices.failed) = (false, !complete));
        });
        if spawned.is_err() { found.change(|choices| (choices.looking, choices.failed) = (false, true)); }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::{Cache, Origin};
    use crate::matching::Claim;
    use crate::model::Provenance;
    use crate::pipeline::{Answer, Limits, Remote};
    use std::time::{Duration, Instant};

    /// Finds nothing, and the first lookup takes until the gate opens.
    struct Slow(Sender<()>, Mutex<Receiver<()>>);
    impl Remote for Slow {
        fn id(&self) -> &str { "service" }
        fn name(&self) -> &str { "Service" }
        fn resolve(&self, _: &Track, _: Option<&str>, _: Option<&[String]>, _: Duration) -> Answer {
            let _ = self.0.send(());
            let _ = self.1.lock().unwrap().recv_timeout(Duration::from_secs(5));
            Answer::None
        }
    }

    fn request(title: &str) -> Request {
        let track = Track { title: title.into(), artist: "Someone".into(), duration_ms: Some(200_000), ..Track::default() };
        Request { track, path: None, source: None, language: None, translate: false, romanize: false, allow_remote: true, offline: false, remote_providers: None }
    }

    fn chosen() -> Resolved {
        let mut document = crate::lrc::parse("[00:01.00]Chosen");
        let claim = Claim { title: Some("Song".into()), artist: Some("Someone".into()), duration_ms: Some(200_000), ..Claim::default() };
        document.source = Some(Provenance { provider: "two".into(), name: "TWO".into(), claim: Some(claim), result_id: None });
        Resolved { document, origin: Origin { provider: "two".into(), name: "TWO".into() } }
    }

    fn wait(worker: &Worker, generation: u64) -> Outcome {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some((outcome, _)) = worker.take(generation) { return outcome; }
            assert!(Instant::now() < until, "nothing came for {generation}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_choice_shows_at_once_and_is_kept_though_the_track_changes() {
        let (started, starts) = mpsc::channel();
        let (open, gate) = mpsc::channel();
        let limit = Duration::from_secs(8);
        let worker = Worker::start(move || {
            let pipeline = Pipeline::new(Cache::in_memory().unwrap(), Some(Arc::new(Slow(started, Mutex::new(gate)))), Limits { source: limit, remote: limit, translate: limit });
            Some((pipeline, |_: &Feedback| true))
        });
        worker.request(1, request("Another"), None, None, false);
        starts.recv_timeout(Duration::from_secs(5)).unwrap();
        // The thread is busy: the choice does not wait for it.
        worker.request(2, request("Song"), None, Some(chosen()), true);
        assert_eq!(worker.take(2).map(|(outcome, _)| outcome.resolved), Some(Some(chosen())));
        // Skipped before the thread got to it, it is kept all the same.
        worker.request(3, request("A third"), None, None, false);
        for _ in 0..3 { let _ = open.send(()); }
        assert_eq!(wait(&worker, 3).resolved, None);
        worker.request(4, request("Song"), None, None, false);
        assert_eq!(wait(&worker, 4).resolved, Some(chosen()));
    }
}
