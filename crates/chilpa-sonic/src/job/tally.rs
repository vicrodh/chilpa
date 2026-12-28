//! Whether a pass is over. The library says it, not the line: a track leaves
//! the line for many reasons that are not having been heard.

use super::{unwritten, Going, Pass, Stop, STRIKES};
use chilpa_library::store::sonic::pending::Left;
use std::collections::HashSet;

/// What became of the tracks of a pass, for the model it is for.
#[derive(Default)]
pub(super) struct Tally {
    /// Handed to the analyzer, or put in the line a second time. None of them
    /// comes back to the line from here, so a pass always ends.
    given: HashSet<i64>,
    failed: HashSet<i64>,
    /// Neither heard nor failed, and still in the total.
    passed_over: HashSet<i64>,
}

impl Tally {
    pub fn give(&mut self, track: i64) {
        self.given.insert(track);
    }

    pub fn fail(&mut self, track: i64) {
        self.failed.insert(track);
    }

    pub fn has_failed(&self, track: i64) -> bool {
        self.failed.contains(&track)
    }

    /// Of what is left in the library, what the pass can still hear, and how
    /// many it has to wait for: they cannot be reached, their file was not
    /// there, or it changed while it was heard. One that failed in this pass
    /// is left for another.
    fn sort(&mut self, left: Vec<Left>) -> (Vec<i64>, usize) {
        let (mut more, mut away) = (Vec::new(), 0);
        for one in left {
            if one.failed && self.failed.contains(&one.track) {
                continue;
            }
            if one.reachable && self.given.insert(one.track) {
                more.push(one.track);
            } else {
                away += 1;
            }
        }
        (more, away)
    }
}

impl Pass {
    /// With the line empty, asks the library what is left. `false` when the
    /// pass is over, with `going.away` tracks to wait for.
    pub(super) fn has_more(&self, going: &mut Going) -> Result<bool, Stop> {
        let (library, scope) = (going.library, going.scope);
        let left = self.keep(|| library.sonic_left(&going.model, scope)).map_err(|error| unwritten(&error))?;
        let (more, away) = going.tally.sort(left);
        if more.is_empty() {
            // The moods take a while, and a scan may add something meanwhile.
            if going.rounds.stale {
                self.round(going);
                return Ok(true);
            }
            going.away = away;
            return Ok(false);
        }
        if going.strikes >= STRIKES {
            return Err(Stop::Because(going.struck.clone()));
        }
        going.total += more.iter().filter(|track| !going.tally.passed_over.remove(track)).count();
        going.line.add(more);
        // It may have ended on the last one, and nobody waited for it then.
        match self.back()?.model() {
            Some(model) if model != going.model => self.turn_to(going, model)?,
            _ => {}
        }
        Ok(true)
    }

    /// A track that was neither heard nor failed. It is not done, and one that
    /// left the library is not to be done any more either.
    pub(super) fn pass_over(&self, going: &mut Going, track: i64) -> Result<(), Stop> {
        let library = going.library;
        if self.keep(|| library.sonic_holds(track)).map_err(|error| unwritten(&error))? {
            going.tally.passed_over.insert(track);
        } else {
            going.total = going.total.saturating_sub(1);
        }
        Ok(())
    }
}
