//! The Mood plugin and the player's decoder, lent to `chilpa-sonic`.

use crate::natives::Natives;
use chilpa_library::store::mood::ANALYZER;
use chilpa_plugin::native::NativeError;
use chilpa_sonic::Fault;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub(crate) use chilpa_sonic::{Job, Progress};

struct Plugin(Arc<Natives>);

impl chilpa_sonic::Analyzer for Plugin {
    /// A plugin whose process ended is started again by the first call that
    /// finds it so, on another thread; until it answers, calls say it is gone.
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault> {
        self.0.call_raw(ANALYZER, method, params, timeout).map_err(|error| match error {
            NativeError::Closed => Fault::Gone,
            other => Fault::Said(other.to_string()),
        })
    }
}

pub(crate) fn start(db_path: PathBuf, folder: Option<String>, natives: Arc<Natives>) -> Job {
    Job::start(db_path, folder, Plugin(natives), chilpa_core::analysis_job::mono_excerpt)
}
