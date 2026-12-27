//! How the analysis of the library stands, for a line that says it.

use crate::Result;
use chilpa_library::store::sonic::ANALYZER;
use chilpa_library::Library;

/// How what was asked for stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing ever was, or it was forgotten.
    Never,
    Running,
    /// The listener stopped it: it waits for them.
    Paused,
    /// It was left in the middle: it goes on by itself.
    Interrupted,
    /// It could not go on, and `reason` says why.
    Stopped,
    /// It went through everything.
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
    let latest = library.sonic_latest()?;
    let counts = library.sonic_counts(latest.as_ref())?;
    let asked = library.sonic_passes()?;
    let (last, why) = library.last_analysis_run(ANALYZER)?.map_or_else(Default::default, |(state, _, why)| (state, why));
    // A pass that ended says nothing of another that did not.
    let goes_on = asked.iter().any(|asked| !asked.paused);
    let (state, reason) = match last.as_str() {
        "running" if goes_on => (State::Running, String::new()),
        "failed" if goes_on => (State::Stopped, why),
        _ if goes_on => (State::Interrupted, String::new()),
        _ if !asked.is_empty() => (State::Paused, String::new()),
        "" => (State::Never, String::new()),
        _ if latest.is_none() && counts.total > 0 => (State::Never, String::new()),
        _ => (State::Finished, String::new()),
    };
    Ok(Standing { state, reason, done: counts.done, given_up: counts.given_up, total: counts.total, on_servers: counts.on_servers })
}

/// Forgets what was heard, what failed, the moods of every model and what was
/// asked for, so nothing starts by itself. What the listener turned down stays. A pass has to be stopped first.
pub fn forget(library: &Library) -> Result<()> {
    library.forget_sonic()
}
