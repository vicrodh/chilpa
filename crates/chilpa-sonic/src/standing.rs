//! How the analysis of the library stands, for a line that says it.

use crate::Result;
use chilpa_library::store::sonic::ANALYZER;
use chilpa_library::Library;

/// What became of the last pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// There was none.
    Never,
    Running,
    /// The listener stopped it: it waits for them.
    Paused,
    /// Chilpa was closed on it: it goes on by itself the next time.
    Interrupted,
    /// It could not go on, and `reason` says why.
    Stopped,
    /// It went through everything it was asked for.
    Finished,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub state: State,
    pub reason: String,
    /// Tracks analyzed or given up on, of `total` on this computer.
    pub done: usize,
    pub given_up: usize,
    pub total: usize,
    /// Tracks of servers, which are not analyzed.
    pub on_servers: usize,
}

pub fn progress(library: &Library) -> Result<Standing> {
    let counts = library.sonic_counts(library.sonic_latest()?.as_ref())?;
    let (state, reason) = match library.last_analysis_run(ANALYZER)? {
        None => (State::Never, String::new()),
        Some((state, _, reason)) => (
            match state.as_str() {
                "running" => State::Running,
                "cancelled" => State::Paused,
                "interrupted" => State::Interrupted,
                "failed" => State::Stopped,
                _ => State::Finished,
            },
            reason,
        ),
    };
    Ok(Standing { state, reason, done: counts.done, given_up: counts.given_up, total: counts.total, on_servers: counts.on_servers })
}

/// Forgets what was heard, what failed and the moods, with the moods of every
/// model. What the listener turned down stays. A pass has to be stopped first.
pub fn forget(library: &Library) -> Result<()> {
    library.forget_sonic()
}
