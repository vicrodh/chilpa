//! The Mood plugin and the player's decoder, lent to `chilpa-sonic`.

use crate::natives::Natives;
use chilpa_library::store::mood::ANALYZER;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub(crate) use chilpa_sonic::{Job, Progress};

struct Plugin(Arc<Natives>);

impl chilpa_sonic::Analyzer for Plugin {
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.0.call(ANALYZER, method, params, timeout)
    }
}

pub(crate) fn start(db_path: PathBuf, folder: Option<String>, natives: Arc<Natives>) -> Job {
    Job::start(db_path, folder, Plugin(natives), chilpa_core::analysis_job::mono_excerpt)
}
