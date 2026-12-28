//! The Mood plugin and the player's decoder, lent to `chilpa-sonic` and
//! `chilpa-moods`, and what the window asks of them.

mod system;
pub(crate) use system::{pressed, turned_off, System};

use crate::natives::Natives;
use crate::{Chilpa, Reader};
use chilpa_library::store::sonic::ANALYZER;
use chilpa_library::Library;
use chilpa_plugin::native::NativeError;
use chilpa_sonic::{Fault, Job, Progress};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

pub use chilpa_moods::{shelf as mood_shelf, Editor as MoodEditor, Moods, Speed, Tracks};
pub use chilpa_sonic::{MOODS as MOOD_NAMES, Alike, Download, Entry, Mood, MoodCard, Pace, Readiness, Standing, State};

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

    /// Chilpa is closing. The track being heard can take longer than closing
    /// may, so its analyzer ends first: the track is heard another time.
    pub(crate) fn leave_moods(&mut self) {
        self.moods.desk.leave();
        self.natives.leave(ANALYZER);
    }

    /// Plays what was read of a mood, or of what sounds like a track.
    pub fn play_mood(&mut self, track: i64, key: &str, paths: &[String], shuffled: bool) {
        let route = crate::navigation::Route { screen: crate::navigation::Screen::Mood, id: track, key: key.into() };
        self.with_queue_origin(self.origin_for_route(&route), |api| api.start_list(paths, shuffled));
    }

    /// What a row of Settings says of Moods now.
    pub(crate) fn mood_row(&mut self, row: &mut crate::SettingsRow) {
        let Some(said) = self.moods.row(&row.key) else { return };
        if said.hidden { return row.control.clear(); }
        if !said.description.is_empty() { row.description = said.description; }
        row.action = said.action;
        row.value = if row.key == crate::infinite::KEY { self.infinite().to_string() } else { said.value };
        (row.values, row.options) = said.options.into_iter().map(|(value, label)| (value.to_owned(), label)).unzip();
    }

    pub(crate) fn mood_setting(&mut self, key: &str, value: &str) -> bool {
        if key == crate::infinite::KEY {
            self.set_infinite(value == "true");
            return true;
        }
        let Some(done) = self.moods.choose(key, value) else { return false };
        if let Err(error) = done { self.now.error = error; }
        true
    }

    pub(crate) fn mood_maintenance(&mut self, key: &str) -> Option<String> {
        self.moods.press(key).then(String::new)
    }

    /// Whether the switch of Moods is on.
    pub fn moods_on(&self) -> bool {
        self.moods.on() == Some(true)
    }

    /// What a page inside Moods is called: its mood, or the track it is like.
    pub(crate) fn mood_title(&mut self, track: i64, key: &str) -> String {
        if let Some((_, name)) = chilpa_sonic::MOODS.iter().find(|(known, _)| *known == key) { return chilpa_i18n::t(name); }
        let row = self.library().and_then(|library| library.tracks_by_ids(&[track]).ok()?.into_iter().next());
        row.map_or_else(|| chilpa_i18n::t("Moods"), |row| chilpa_i18n::t_args("Like {}", &[&row.title]))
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
        for event in said.events {
            // Of one that went on by itself, the page says it.
            if let Progress::Failed { asked: true, reason, .. } = event {
                self.now.error = chilpa_i18n::t_args("Mood analysis stopped: {}", &[&reason]);
            }
        }
    }
}

/// What a page shows, read off the window's thread.
impl Reader {
    /// The rows of those tracks, in that order, without the ones that are gone.
    pub fn tracks_in_order(&self, ids: &[i64]) -> Result<Vec<crate::TrackRow>, String> {
        let found = self.lib.tracks_by_ids(ids).map_err(|error| error.to_string())?;
        let mut rows: std::collections::HashMap<i64, _> = found.into_iter().map(|track| (track.id, crate::browse::row_of(track))).collect();
        Ok(ids.iter().filter_map(|id| rows.remove(id)).collect())
    }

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
