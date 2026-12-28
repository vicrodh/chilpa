//! The Mood plugin and the player's decoder, lent to `chilpa-sonic` and
//! `chilpa-moods`, and what the window asks of them.

mod system;
pub(crate) use system::{pressed, turned_off, System};

use crate::natives::Natives;
use crate::{Chilpa, Reader};
use chilpa_library::store::sonic::pending::Scope;
use chilpa_library::store::sonic::ANALYZER;
use chilpa_library::Library;
use chilpa_plugin::native::NativeError;
use chilpa_sonic::{Doing, Fault, Job, Progress};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

pub use chilpa_moods::{Editor as MoodEditor, Moods, Speed, Tracks};
pub use chilpa_sonic::{Alike, Download, Entry, Mood, MoodCard, Pace, Readiness, Standing, State};

/// Moods as it was left, for a Chilpa that opens.
pub(crate) fn moods(system: &Arc<System>) -> Moods {
    Moods::new(system.clone(), Arc::new(system::Kept), Library::default_path)
}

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

impl Chilpa {
    /// Moods: whether it is on, how it goes and what the listener does with
    /// it. Nothing asked of it here waits. The moods themselves are read with
    /// a `Reader`.
    pub fn moods(&mut self) -> &mut Moods {
        &mut self.moods
    }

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

    /// Takes in what the pass said since the last look, and starts the next.
    pub(crate) fn advance_moods(&mut self) {
        let natives = &self.natives;
        let said = self.moods.advance(self.analysis.is_none(), |ask| {
            Job::start(Library::default_path(), ask, Plugin(natives.clone()), chilpa_core::analysis_job::mono_excerpt)
        });
        // Never for somebody who chose.
        if said.began && self.preference(crate::infinite::KEY).is_none() {
            self.set_infinite(true);
        }
        let status = &mut self.analysis_status;
        for event in said.events {
            match &event {
                Progress::Counted { total } => {
                    (status.running, status.mood_requested) = (true, true);
                    (status.done, status.total) = (0, *total);
                }
                Progress::Advanced { done, total, .. } => (status.done, status.total) = (*done, *total),
                Progress::Done { failed, .. } | Progress::Away { failed, .. } => {
                    status.failed += failed;
                    status.mood_done = true;
                }
                _ => {}
            }
            let Some(said) = chilpa_moods::line(&event) else { continue };
            // Of one that went on by itself the line says it.
            if matches!(event, Progress::Failed { asked: true, .. }) {
                self.now.error = said.clone();
            }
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
    /// `Moods::is_hearing`.
    pub fn mood_progress(&self, running: bool) -> Result<Standing, String> {
        chilpa_sonic::progress(&self.lib, running).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod line_tests;
