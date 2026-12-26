//! What goes first among all that is asked of Mood: one pass runs at a time,
//! and nothing asked for is refused or forgotten because another runs.
//!
//! A folder just added goes before everything else. What runs then leaves
//! without being paused, the folder has its tempo and its moods analyzed, and
//! the rest goes on. One that nobody asked for, which only goes on with what
//! was left, gives way to anything.
//!
//! The tempo analysis is not here: whoever has it says when it runs, and
//! starts it when `next_folder` gives one.

use crate::job::{Ask, Job, Pace, Progress};
use chilpa_library::store::sonic::pending::Scope;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Nothing,
    /// Nothing is heard yet. `asked` is false for one that goes on by itself,
    /// which is not worth telling anyone of until it hears something.
    Preparing { asked: bool },
    Hearing,
}

struct Current {
    job: Job,
    asked: bool,
    hearing: bool,
    /// It was told to make way and is on its way out.
    leaving: bool,
}

#[derive(Default)]
pub struct Desk {
    now: Option<Current>,
    /// What waits for its turn, and whether the listener stopped it before it
    /// came.
    wanted: VecDeque<(Scope, bool)>,
    /// Folders just added, to be analyzed whole.
    folders: Vec<String>,
    /// Something may have been left in the middle.
    goes_on: bool,
    pace: Pace,
}

impl Desk {
    pub fn doing(&self) -> Doing {
        let now = self.now.as_ref().filter(|now| !now.leaving);
        if now.is_some_and(|now| now.hearing) {
            Doing::Hearing
        } else if now.is_some_and(|now| now.asked) || self.wanted.iter().any(|(_, stopped)| !stopped) {
            Doing::Preparing { asked: true }
        } else if now.is_some() || self.goes_on {
            Doing::Preparing { asked: false }
        } else {
            Doing::Nothing
        }
    }

    /// Whether a pass has the library open, even one on its way out.
    pub fn is_open(&self) -> bool {
        self.now.is_some()
    }

    /// The pass in the analysis history.
    pub fn run_id(&self) -> Option<i64> {
        self.now.as_ref().map(|now| now.job.run_id())
    }

    /// How much of the computer the passes take from the next one on.
    pub fn set_pace(&mut self, pace: Pace) {
        self.pace = pace;
    }

    /// The listener asks for a pass. `false` while there is one they would
    /// have to stop first.
    pub fn ask(&mut self, scope: Scope) -> bool {
        if matches!(self.doing(), Doing::Hearing | Doing::Preparing { asked: true }) {
            return false;
        }
        self.make_way();
        self.wanted.push_back((scope, false));
        true
    }

    /// The pass that comes after the tempo analysis of the same. It waits for
    /// its turn.
    pub fn follow(&mut self, scope: Scope) {
        if self.doing() == (Doing::Preparing { asked: false }) {
            self.make_way();
        }
        if !self.wanted.contains(&(scope.clone(), false)) {
            self.wanted.push_back((scope, false));
        }
    }

    /// Goes on with what was left in the middle, when nothing else is to be
    /// done.
    pub fn go_on(&mut self) {
        self.goes_on = true;
    }

    /// The pass that runs leaves, to go on later.
    pub fn make_way(&mut self) {
        if let Some(now) = self.now.as_mut().filter(|now| !now.leaving) {
            now.job.interrupt();
            now.leaving = true;
            self.goes_on = true;
        }
    }

    /// The listener stops the passes, asked for or not, and they wait for
    /// them.
    pub fn cancel(&mut self) {
        self.goes_on = false;
        self.wanted.iter_mut().for_each(|(_, stopped)| *stopped = true);
        if let Some(now) = self.now.as_ref().filter(|now| !now.leaving) {
            now.job.cancel();
        }
    }

    /// A folder to be analyzed as soon as it can be.
    pub fn add_folder(&mut self, folder: &str) {
        if !self.folders.iter().any(|waiting| waiting == folder) {
            self.folders.push(folder.to_owned());
        }
    }

    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub fn drop_folders(&mut self) {
        self.folders.clear();
    }

    /// The folder whose tempo is analyzed now, for whoever is `free` to. The
    /// pass that runs makes way for it.
    pub fn next_folder(&mut self, free: bool) -> Option<String> {
        if !free || self.folders.is_empty() {
            return None;
        }
        self.make_way();
        Some(self.folders.remove(0))
    }

    /// Takes in what the pass said since the last look, and starts the next
    /// one when there is none and `free` says it may. What one that makes way
    /// says of itself is of no interest any more.
    pub fn advance(&mut self, free: bool, start: impl FnOnce(Ask) -> Job) -> Vec<Progress> {
        let mut said = Vec::new();
        if let Some(now) = &mut self.now {
            let mut over = false;
            for event in now.job.poll() {
                match event {
                    Progress::Counted { .. } => now.hearing = true,
                    Progress::Advanced { .. } | Progress::Moods => {}
                    // There may be another that was left.
                    Progress::Done { .. } => (over, self.goes_on) = (true, true),
                    _ => over = true,
                }
                if !now.leaving || matches!(event, Progress::Moods) {
                    said.push(event);
                }
            }
            if over {
                self.now = None;
            }
        }
        if self.now.is_some() || !free {
            return said;
        }
        let (ask, stopped) = match self.wanted.pop_front() {
            Some((scope, stopped)) => (Ask { scope, pace: self.pace, resume: false }, stopped),
            None if std::mem::take(&mut self.goes_on) => (Ask { scope: Scope::default(), pace: self.pace, resume: true }, false),
            None => return said,
        };
        let asked = !ask.resume;
        let job = start(ask);
        if stopped {
            // It writes down that it was asked for and waits.
            job.cancel();
        }
        self.now = Some(Current { job, asked, hearing: false, leaving: false });
        said
    }
}

#[cfg(test)]
mod tests;
