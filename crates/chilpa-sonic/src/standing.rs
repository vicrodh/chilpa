//! How the analysis of the library stands, for a line that says it.

use crate::Result;
use chilpa_library::store::sonic::passes::Asked;
use chilpa_library::store::sonic::ANALYZER;
use chilpa_library::Library;
use std::path::Path;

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
    /// All that is left cannot be reached now, `Standing::away` tracks: it
    /// goes on when they can.
    Away,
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
    /// Tracks that `State::Away` waits for. 0 in any other.
    pub away: usize,
}

/// Whether what one was asked for holds all of the other.
fn holds(one: &Asked, other: &Asked) -> bool {
    match (&one.scope.folder, &other.scope.folder) {
        (None, _) => !one.scope.only_played,
        (Some(one), Some(other)) => Path::new(other).starts_with(one),
        (Some(_), None) => false,
    }
}

/// How many tracks these wait for. One inside another counts nothing twice.
fn away(asked: &[&Asked]) -> usize {
    asked.iter().filter(|one| !asked.iter().any(|other| other.scope != one.scope && holds(other, one))).map(|one| one.away).sum()
}

pub fn progress(library: &Library) -> Result<Standing> {
    let latest = library.sonic_latest()?;
    let counts = library.sonic_counts(latest.as_ref())?;
    let asked = library.sonic_passes()?;
    let (last, why) = library.last_analysis_run(ANALYZER)?.map_or_else(Default::default, |(state, _, why)| (state, why));
    // A pass that ended says nothing of another that did not.
    let left: Vec<&Asked> = asked.iter().filter(|asked| !asked.paused).collect();
    let goes_on = !left.is_empty();
    let mut waits = 0;
    let (state, reason) = match last.as_str() {
        "running" if goes_on => (State::Running, String::new()),
        _ if goes_on && left.iter().all(|asked| asked.away > 0) => {
            waits = away(&left);
            (State::Away, String::new())
        }
        "failed" if goes_on => (State::Stopped, why),
        _ if goes_on => (State::Interrupted, String::new()),
        _ if !asked.is_empty() => (State::Paused, String::new()),
        "" => (State::Never, String::new()),
        _ if latest.is_none() && counts.total > 0 => (State::Never, String::new()),
        _ => (State::Finished, String::new()),
    };
    Ok(Standing { state, reason, done: counts.done, given_up: counts.given_up, total: counts.total, on_servers: counts.on_servers, away: waits })
}

/// Forgets what was heard, what failed, the moods of every model and what was
/// asked for, so nothing starts by itself. What the listener turned down stays. A pass has to be stopped first.
pub fn forget(library: &Library) -> Result<()> {
    library.forget_sonic()
}
