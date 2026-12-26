//! One pass over the tracks the analyzer has not heard, on its own thread.

use crate::analyzer::{listen, Analyzer, CALL};
use chilpa_library::{store::mood, Library};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

pub enum Progress {
    Skipped,
    Cancelled,
    Counted { total: usize },
    Advanced { done: usize, total: usize, title: String },
    Done { analyzed: usize, failed: usize, playlists: usize },
    Failed(String),
}

pub struct Job {
    events: Receiver<Progress>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    run_id: Arc<AtomicI64>,
}

/// Reads an excerpt of a file as mono samples and their rate, or `None` when
/// the file cannot be read.
type Excerpt = Box<dyn Fn(&Path) -> Option<(Vec<f32>, u32)> + Send>;

/// What the thread works with.
struct Pass {
    db_path: PathBuf,
    folder: Option<String>,
    analyzer: Box<dyn Analyzer>,
    excerpt: Excerpt,
    sender: Sender<Progress>,
    cancel: Arc<AtomicBool>,
    run_id: Arc<AtomicI64>,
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
        let (sender, events) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let run_id = Arc::new(AtomicI64::new(0));
        let pass = Pass {
            db_path,
            folder,
            analyzer: Box::new(analyzer),
            excerpt: Box::new(excerpt),
            sender,
            cancel: cancel.clone(),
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
        Self { events, cancel, thread: Some(thread), run_id }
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
        self.cancel();
        if let Some(thread) = self.thread.take() {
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

    fn run(&self) -> Result<(), String> {
        let status = self.analyzer.call("analysis.status", json!({}), CALL)?;
        if status["enabled"] != true {
            self.say(Progress::Skipped);
            return Ok(());
        }
        if status["ready"] != true {
            return Err(chilpa_i18n::t("The Mood models are not ready. Finish the download in Mood models first."));
        }
        let version = status["version"].as_i64().filter(|value| *value > 0).ok_or("The analyzer did not report a model version.")?;
        let library = Library::open(&self.db_path).map_err(said)?;
        let tracks = library.tracks_pending_mood_under(version, self.folder.as_deref()).map_err(said)?;
        let total = tracks.len();
        let mut run = library.begin_analysis_run(mood::ANALYZER, version, self.folder.as_deref(), total).map_err(said)?;
        self.run_id.store(run.id, Ordering::Release);
        self.say(Progress::Counted { total });
        let (mut analyzed, mut failed) = (0, 0);
        for (index, track) in tracks.into_iter().enumerate() {
            if self.cancelled() {
                break;
            }
            let result = match (self.excerpt)(Path::new(&track.external_id)) {
                Some((pcm, rate)) => listen(self.analyzer.as_ref(), &pcm, rate).and_then(|heard| {
                    run.record(track.id, true, || library.save_mood_features(track.id, version, heard.scores, &heard.embedding)).map_err(said)?;
                    analyzed += 1;
                    Ok(())
                }),
                None => run.record(track.id, false, || Ok(())).map_err(said).map(|()| failed += 1),
            };
            if let Err(error) = result {
                let _ = run.record(track.id, false, || Ok(()));
                let _ = run.finish("failed", &error);
                return Err(error);
            }
            self.say(Progress::Advanced { done: index + 1, total, title: track.title });
        }
        if self.cancelled() {
            run.finish("cancelled", "").map_err(said)?;
            self.say(Progress::Cancelled);
            return Ok(());
        }
        let playlists = match library.rebuild_mood_playlists(version) {
            Ok(playlists) => playlists,
            Err(error) => {
                let _ = run.finish("failed", &error.to_string());
                return Err(error.to_string());
            }
        };
        run.finish("completed", "").map_err(said)?;
        self.say(Progress::Done { analyzed, failed, playlists });
        Ok(())
    }
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests;
