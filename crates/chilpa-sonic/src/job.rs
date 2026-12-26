//! One pass over the tracks the analyzer has not heard, on its own thread.

use crate::analyzer::{listen, Analyzer, Fault, CALL};
use crate::moods;
use chilpa_library::store::analysis_runs::AnalysisRun;
use chilpa_library::store::mood;
use chilpa_library::{Library, StoredTrack};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Tracks in a row the analyzer may fail before the pass stops. A file that
/// cannot be read is not one of them.
const STRIKES: usize = 3;
/// The lists are made again after this many tracks heard, or this long,
/// whichever comes first.
const HEARD: usize = 50;
const MINUTE: Duration = Duration::from_secs(60);
/// And never before this many times what the last making took, so it stays
/// under a twentieth of the pass however large the library is.
const SPACING: u32 = 20;
/// How long an analyzer that ended is waited for. Its host starts it again
/// after 1, 2, 5 and then 30 seconds, and it may take 15 to answer.
const RETURN: Duration = Duration::from_secs(60);
/// Between two looks at whether it is back.
const LOOK: Duration = Duration::from_millis(100);
/// How long closing Chilpa waits for a pass to leave. One in the middle of a
/// call to the analyzer is left behind, with what it saved saved.
const LEAVE: Duration = Duration::from_secs(2);

pub enum Progress {
    Skipped,
    Cancelled,
    Counted { total: usize },
    Advanced { done: usize, total: usize, title: String },
    /// The lists were made again from what is analyzed so far, and are not
    /// what they were.
    Playlists,
    Done { analyzed: usize, failed: usize, playlists: usize },
    Failed(String),
}

pub struct Job {
    events: Receiver<Progress>,
    cancel: Arc<AtomicBool>,
    /// Nobody waits for this pass any more: Chilpa is closing.
    abandoned: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    run_id: Arc<AtomicI64>,
}

/// Reads an excerpt of a file as mono samples and their rate, or `None` when
/// the file cannot be read.
type Excerpt = Box<dyn Fn(&Path) -> Option<(Vec<f32>, u32)> + Send>;

/// What came of one track.
enum Outcome {
    Saved,
    Unreadable,
    /// The analyzer failed, or what it heard could not be kept.
    Fault(Fault),
    /// The pass was asked to stop in the middle of it.
    Left,
}

/// What the thread works with.
struct Pass {
    db_path: PathBuf,
    folder: Option<String>,
    analyzer: Box<dyn Analyzer>,
    excerpt: Excerpt,
    /// How long an analyzer that ended is waited for.
    patience: Duration,
    sender: Sender<Progress>,
    cancel: Arc<AtomicBool>,
    abandoned: Arc<AtomicBool>,
    run_id: Arc<AtomicI64>,
}

/// When the lists are made again during a pass.
struct Rebuilds {
    /// Tracks heard since they were.
    heard: usize,
    ended: Instant,
    took: Duration,
}

impl Rebuilds {
    fn due(&self, now: Instant) -> bool {
        let waited = now.saturating_duration_since(self.ended);
        self.heard > 0 && (self.heard >= HEARD || waited >= MINUTE) && waited >= self.took * SPACING
    }
}

impl Job {
    /// Analyzes what is missing in the library at `db_path`, or only under
    /// `folder` when one is given.
    pub fn start(
        db_path: PathBuf,
        folder: Option<String>,
        analyzer: impl Analyzer + 'static,
        excerpt: impl Fn(&Path) -> Option<(Vec<f32>, u32)> + Send + 'static,
    ) -> Self {
        Self::start_with(db_path, folder, Box::new(analyzer), Box::new(excerpt), RETURN)
    }

    fn start_with(db_path: PathBuf, folder: Option<String>, analyzer: Box<dyn Analyzer>, excerpt: Excerpt, patience: Duration) -> Self {
        let (sender, events) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let abandoned = Arc::new(AtomicBool::new(false));
        let run_id = Arc::new(AtomicI64::new(0));
        let pass = Pass {
            db_path,
            folder,
            analyzer,
            excerpt,
            patience,
            sender,
            cancel: cancel.clone(),
            abandoned: abandoned.clone(),
            run_id: run_id.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("chilpa-mood-analysis".into())
            .spawn(move || {
                if let Err(error) = pass.run() {
                    pass.say(Progress::Failed(error));
                }
            })
            .expect("the mood analysis thread starts");
        Self { events, cancel, abandoned, thread: Some(thread), run_id }
    }

    pub fn poll(&self) -> Vec<Progress> {
        self.events.try_iter().collect()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// The pass in the analysis history, 0 until it begins.
    pub fn run_id(&self) -> i64 {
        self.run_id.load(Ordering::Acquire)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.abandoned.store(true, Ordering::Relaxed);
        self.cancel();
        let Some(thread) = self.thread.take() else { return };
        let limit = Instant::now() + LEAVE;
        while !thread.is_finished() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
}

impl Pass {
    fn say(&self, progress: Progress) {
        let _ = self.sender.send(progress);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// What the analyzer says of itself. One that ended is waited for while
    /// its host starts it again, up to `patience`.
    fn status(&self) -> Result<Value, Fault> {
        let limit = Instant::now() + self.patience;
        loop {
            match self.analyzer.call("analysis.status", json!({}), CALL) {
                Err(Fault::Gone) if Instant::now() < limit && !self.cancelled() => std::thread::sleep(LOOK),
                answer => return answer,
            }
        }
    }

    /// The excerpt of one file. A decoder that panics on a broken file counts
    /// as a file that cannot be read.
    fn read(&self, path: &Path) -> Option<(Vec<f32>, u32)> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.excerpt)(path))).ok().flatten()
    }

    /// Has the analyzer hear one track, once, and keeps what it heard.
    fn hear(&self, library: &Library, run: &AnalysisRun, version: i64, track: &StoredTrack) -> Outcome {
        let Some((pcm, rate)) = self.read(Path::new(&track.external_id)) else { return Outcome::Unreadable };
        let heard = match listen(self.analyzer.as_ref(), &pcm, rate, &|| self.cancelled()) {
            Ok(Some(heard)) => heard,
            Ok(None) => return Outcome::Left,
            Err(fault) => return Outcome::Fault(fault),
        };
        let saved = run.record(track.id, true, || library.save_mood_features(track.id, version, heard.scores, &heard.embedding));
        saved.map_or_else(|error| Outcome::Fault(Fault::Said(error.to_string())), |()| Outcome::Saved)
    }

    /// Makes the lists again, and says so.
    fn rebuild(&self, library: &Library, version: i64, rebuilds: &mut Rebuilds) -> Result<usize, String> {
        let start = Instant::now();
        let made = moods::rebuild(library, version);
        let ended = Instant::now();
        *rebuilds = Rebuilds { heard: 0, ended, took: ended - start };
        let made = made?;
        if made.changed {
            self.say(Progress::Playlists);
        }
        Ok(made.lists)
    }

    fn run(&self) -> Result<(), String> {
        let status = match self.status() {
            Err(_) if self.cancelled() => {
                self.say(Progress::Cancelled);
                return Ok(());
            }
            answer => answer.map_err(Fault::reason)?,
        };
        if status["enabled"] != true {
            self.say(Progress::Skipped);
            return Ok(());
        }
        if status["ready"] != true {
            return Err(not_ready());
        }
        let version = status["version"].as_i64().filter(|value| *value > 0).ok_or("The analyzer did not report a model version.")?;
        let library = Library::open(&self.db_path).map_err(said)?;
        let tracks = library.tracks_pending_mood_under(version, self.folder.as_deref()).map_err(said)?;
        let total = tracks.len();
        let mut run = library.begin_analysis_run(mood::ANALYZER, version, self.folder.as_deref(), total).map_err(said)?;
        self.run_id.store(run.id, Ordering::Release);
        self.say(Progress::Counted { total });
        let (mut analyzed, mut failed, mut strikes) = (0, 0, 0);
        let mut rebuilds = Rebuilds { heard: 0, ended: Instant::now(), took: Duration::ZERO };
        // Why the pass cannot go on.
        let mut stopped = None;
        for (index, track) in tracks.into_iter().enumerate() {
            if self.cancelled() || stopped.is_some() {
                break;
            }
            let outcome = self.hear(&library, &run, version, &track);
            match &outcome {
                Outcome::Left => break,
                Outcome::Saved => {
                    analyzed += 1;
                    rebuilds.heard += 1;
                    strikes = 0;
                }
                Outcome::Unreadable | Outcome::Fault(_) => {
                    failed += 1;
                    // A track that left the library meanwhile has nowhere to
                    // be written down, and that is no reason to stop.
                    if let Err(error) = run.record(track.id, false, || Ok(())) {
                        eprintln!("chilpa-sonic: the failure of track {} was not kept: {error}", track.id);
                    }
                }
            }
            if let Outcome::Fault(fault) = outcome {
                strikes += 1;
                let gone = matches!(fault, Fault::Gone);
                let reason = fault.reason();
                eprintln!("chilpa-sonic: track {} failed, {strikes} in a row: {reason}", track.id);
                if strikes == STRIKES {
                    stopped = Some(reason);
                } else if gone {
                    stopped = self.back().err();
                }
            }
            self.say(Progress::Advanced { done: index + 1, total, title: track.title });
            if stopped.is_none() && !self.cancelled() && rebuilds.due(Instant::now()) {
                if let Err(error) = self.rebuild(&library, version, &mut rebuilds) {
                    eprintln!("chilpa-sonic: the lists were not made this time: {error}");
                }
            }
        }
        if self.cancelled() {
            if rebuilds.heard > 0 && !self.abandoned.load(Ordering::Relaxed) {
                if let Err(error) = self.rebuild(&library, version, &mut rebuilds) {
                    eprintln!("chilpa-sonic: the lists were not made after cancelling: {error}");
                }
            }
            run.finish("cancelled", "").map_err(said)?;
            self.say(Progress::Cancelled);
            return Ok(());
        }
        let rebuilt = self.rebuild(&library, version, &mut rebuilds);
        if let Some(reason) = stopped.or_else(|| rebuilt.as_ref().err().cloned()) {
            let _ = run.finish("failed", &reason);
            return Err(reason);
        }
        run.finish("completed", "").map_err(said)?;
        self.say(Progress::Done { analyzed, failed, playlists: rebuilt.unwrap_or(0) });
        Ok(())
    }

    /// Waits for an analyzer that ended, and says why the pass cannot go on
    /// when it does not come back or comes back turned off.
    fn back(&self) -> Result<(), String> {
        match self.status() {
            Err(_) if self.cancelled() => Ok(()),
            Err(fault) => Err(fault.reason()),
            Ok(status) if status["enabled"] == true && status["ready"] == true => Ok(()),
            Ok(_) => Err(not_ready()),
        }
    }
}

fn not_ready() -> String {
    chilpa_i18n::t("The Mood models are not ready. Finish the download in Mood models first.")
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests;
