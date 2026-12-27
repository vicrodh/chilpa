//! The Mood plugin and the player's decoder, lent to `chilpa-sonic`, and what
//! the window asks of it.

use crate::natives::Natives;
use crate::{Chilpa, Reader};
use chilpa_library::store::sonic::pending::Scope;
use chilpa_library::store::sonic::ANALYZER;
use chilpa_library::Library;
use chilpa_plugin::native::NativeError;
use chilpa_sonic::{Desk, Doing, Fault, Job, Progress};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub use chilpa_sonic::{Alike, Download, Entry, Mood, MoodCard, Pace, Readiness, Standing, State};

struct Plugin(Arc<Natives>);

impl chilpa_sonic::Analyzer for Plugin {
    /// A plugin whose process ended is started again by the first call that
    /// finds it so, on another thread; until it answers, calls say it is gone.
    /// One that was turned off or removed is not known any more, and nothing
    /// starts it.
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault> {
        self.0.call_raw(ANALYZER, method, params, timeout).map_err(|error| match error {
            NativeError::Closed if self.0.collection_generation(ANALYZER) == 0 => Fault::Off,
            error => fault(error),
        })
    }
}

/// What went wrong with a call, by the reason the plugin gives beside its
/// message when it gives one.
fn fault(error: NativeError) -> Fault {
    match error {
        NativeError::Closed => Fault::Gone,
        NativeError::Rpc { message, data, .. } => Fault::told(data.as_ref().and_then(|data| data["reason"].as_str()), message),
        other => Fault::Said(other.to_string()),
    }
}

/// The passes over the library, and how many times what they show changed.
#[derive(Default)]
pub(crate) struct Moods {
    pub(crate) desk: Desk,
    revision: Arc<AtomicU64>,
}

impl Chilpa {
    /// Has Mood hear the local tracks it has not, without the tempo analysis.
    pub fn start_mood_analysis(&mut self) {
        if self.analysis.is_some() || self.moods.desk.busy() {
            self.now.error = chilpa_i18n::t("an analysis is already running");
            return;
        }
        if !self.natives.is_native(ANALYZER) {
            self.analysis_status = crate::AnalysisStatus {
                mood_requested: true,
                last: chilpa_i18n::t("Install and enable the Mood plugin first."),
                ..Default::default()
            };
            return;
        }
        self.analysis_status = Default::default();
        self.moods.desk.ask(&Library::default_path(), Scope::default());
        self.advance_moods();
    }

    /// The same under one folder, or whole, after the tempo analysis of it.
    pub(crate) fn follow_with_moods(&mut self, folder: Option<String>) {
        if self.natives.is_native(ANALYZER) {
            self.moods.desk.follow(&Library::default_path(), Scope { folder, ..Scope::default() });
        }
    }

    /// Goes on with what was left in the middle, once the plugins are up or
    /// known not to be. Nothing is said of it until there is something to go
    /// on with.
    pub(crate) fn resume_moods(&mut self) {
        self.moods.desk.go_on(&Library::default_path());
    }

    /// How much of the computer Mood takes, from the next pass on.
    pub fn set_mood_pace(&mut self, pace: Pace) {
        self.moods.desk.set_pace(pace);
    }

    /// Takes in what the pass said since the last look, and starts the next.
    pub(crate) fn advance_moods(&mut self) {
        let natives = &self.natives;
        let said = self.moods.desk.advance(self.analysis.is_none(), |ask| {
            Job::start(Library::default_path(), ask, Plugin(natives.clone()), chilpa_core::analysis_job::mono_excerpt)
        });
        let status = &mut self.analysis_status;
        for event in said {
            let said = match event {
                Progress::Counted { total } => {
                    (status.running, status.mood_requested) = (true, true);
                    (status.done, status.total) = (0, total);
                    chilpa_i18n::t("Analyzing Mood")
                }
                Progress::Advanced { done, total, title } => {
                    (status.done, status.total) = (done, total);
                    format!("Mood · {title}")
                }
                Progress::Moods => {
                    self.moods.revision.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                Progress::NothingToResume | Progress::NotNow => continue,
                Progress::Skipped => chilpa_i18n::t("Mood is off. Enable it in Mood models."),
                Progress::Cancelled => chilpa_i18n::t("Mood analysis cancelled."),
                Progress::Done { analyzed, failed } => {
                    status.failed += failed;
                    status.mood_done = true;
                    chilpa_i18n::tf("Mood: {} track analyzed", "Mood: {} tracks analyzed", analyzed as i64, &[&analyzed.to_string()])
                }
                Progress::Away { failed, away, .. } => {
                    status.failed += failed;
                    status.mood_done = true;
                    chilpa_i18n::tf("{} track cannot be reached now. Moods goes on when it is.", "{} tracks cannot be reached now. Moods goes on when they are.",
                        away as i64, &[&away.to_string()])
                }
                Progress::Failed { asked, reason, .. } => {
                    let said = chilpa_i18n::t_args("Mood analysis stopped: {}", &[&reason]);
                    // Of one that went on by itself the line says it.
                    if asked {
                        self.now.error = said.clone();
                    }
                    said
                }
            };
            status.last = said;
        }
        if self.analysis.is_some() {
            return;
        }
        match self.moods.desk.doing() {
            Doing::Hearing => status.running = true,
            Doing::Preparing { asked: true } => {
                (status.running, status.mood_requested, status.mood_done) = (true, true, false);
                (status.done, status.total) = (0, 0);
                status.last = chilpa_i18n::t("Preparing Mood analysis");
            }
            Doing::Preparing { asked: false } | Doing::Nothing => status.running = false,
        }
    }

    /// Goes up each time the moods may not be what they were. A page that
    /// shows them compares it when it opens; one that is open stays as it is.
    pub fn moods_revision(&self) -> u64 {
        self.moods.revision.load(Ordering::Relaxed)
    }

    /// Whether a pass has the library open, for `Reader::mood_progress`.
    pub fn mood_is_running(&self) -> bool {
        self.moods.desk.is_open()
    }

    /// Whether Mood can work, to be asked on a thread that may wait.
    pub fn mood_models(&self) -> MoodModels {
        MoodModels(Plugin(self.natives.clone()))
    }

    /// What the listener changes of the moods, to be done on a thread that
    /// may wait.
    pub fn mood_editor(&self) -> MoodEditor {
        MoodEditor { path: Library::default_path(), revision: self.moods.revision.clone(), hearing: self.moods.desk.is_open() || self.moods.desk.busy() }
    }
}

/// The models Mood hears with.
pub struct MoodModels(Plugin);

impl MoodModels {
    /// Whether they are there, missing or on their way, and how far. Without
    /// the plugin it is off.
    pub fn readiness(&self) -> Result<Readiness, String> {
        match chilpa_sonic::readiness(&self.0) {
            Err(Fault::Off) => Ok(Readiness::Off),
            answer => answer.map_err(Fault::reason),
        }
    }
}

/// Writes what the listener decides about the moods.
pub struct MoodEditor {
    path: PathBuf,
    revision: Arc<AtomicU64>,
    /// A pass was running, or about to, when this was asked for.
    hearing: bool,
}

impl MoodEditor {
    /// "Not this one": takes the track, and every copy of it, out of the mood
    /// for good. `false` when there is no such mood or track.
    pub fn reject(&self, mood: &str, track: i64) -> Result<bool, String> {
        self.write(|library| chilpa_sonic::reject(library, mood, track))
    }

    /// Takes that back.
    pub fn undo(&self, mood: &str, track: i64) -> Result<bool, String> {
        self.write(|library| chilpa_sonic::undo(library, mood, track))
    }

    /// Forgets everything Mood learned, but not what was turned down. `false`
    /// while a pass runs: it has to be stopped first.
    pub fn forget(&self) -> Result<bool, String> {
        if self.hearing {
            return Ok(false);
        }
        self.write(|library| chilpa_sonic::forget(library).map(|()| true))
    }

    fn write(&self, work: impl Fn(&Library) -> chilpa_sonic::Result<bool>) -> Result<bool, String> {
        let done = Library::open(&self.path).and_then(|library| work(&library)).map_err(|error| error.to_string())?;
        if done {
            self.revision.fetch_add(1, Ordering::Relaxed);
        }
        Ok(done)
    }
}

/// What a page shows, read off the window's thread.
impl Reader {
    /// The five moods, with how many tracks and four covers each. Their names
    /// come in English, to be translated by whoever shows them.
    pub fn moods(&self) -> Result<Vec<MoodCard>, String> {
        chilpa_sonic::moods(&self.lib).map_err(|error| error.to_string())
    }

    /// One mood by its key: its tracks, and the order Play takes them in,
    /// shuffled by `seed`.
    pub fn mood(&self, key: &str, seed: u64) -> Result<Mood, String> {
        chilpa_sonic::mood(&self.lib, key, seed).map_err(|error| error.to_string())
    }

    /// Up to five tracks heard lately, by different artists, to offer more
    /// like them.
    pub fn like_seeds(&self) -> Result<Vec<i64>, String> {
        chilpa_sonic::like_seeds(&self.lib).map_err(|error| error.to_string())
    }

    /// Up to `limit` recordings by how close they sound to a track, or `None`
    /// when it is not analyzed.
    pub fn sounds_like(&self, track: i64, limit: usize) -> Result<Option<Vec<Alike>>, String> {
        chilpa_sonic::like(&self.lib, track, limit).map_err(|error| error.to_string())
    }

    /// How far the analysis is, and how the last pass ended. `running` is
    /// `Chilpa::mood_is_running`.
    pub fn mood_progress(&self, running: bool) -> Result<Standing, String> {
        chilpa_sonic::progress(&self.lib, running).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod line_tests;
