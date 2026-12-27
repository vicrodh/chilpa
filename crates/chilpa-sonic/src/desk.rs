//! What goes first among all that is asked of Mood: one pass runs at a time,
//! and nothing asked for is refused or forgotten because another runs.
//!
//! A folder just added goes before everything else. What runs then leaves
//! without being paused, the folder has its tempo and its moods analyzed, and
//! the rest goes on. One that nobody asked for, which only goes on with what
//! was left, gives way to anything.
//!
//! One that waits for tracks that cannot be reached holds back no other. It
//! goes on when Chilpa opens, when whoever has the scan says that what can be
//! reached may be other (`look_again`), or when the listener asks.
//!
//! The tempo analysis is not here: whoever has it says when it runs, and
//! starts it when `next_folder` gives one.

use crate::job::{Ask, Job, Pace, Progress};
use chilpa_library::store::sonic::pending::Scope;
use pause::Pause;
use std::collections::VecDeque;
use std::path::Path;

mod pause;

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
    /// The listener stopped it.
    stopped: bool,
    /// What can be reached may have changed since it began.
    outdated: bool,
}

#[derive(Default)]
pub struct Desk {
    now: Option<Current>,
    /// What waits for its turn.
    wanted: VecDeque<Scope>,
    /// Folders just added, to be analyzed whole.
    folders: Vec<String>,
    /// Something may have been left in the middle.
    goes_on: bool,
    /// The passes that wait for tracks that cannot be reached, as far as is
    /// known now.
    away: Vec<Scope>,
    pause: Option<Pause>,
    /// The listener stopped what had not begun, and is to be told so.
    called_off: bool,
    pace: Pace,
}

impl Desk {
    pub fn doing(&self) -> Doing {
        let now = self.now.as_ref().filter(|now| !now.leaving);
        if now.is_some_and(|now| now.hearing) {
            Doing::Hearing
        } else if now.is_some_and(|now| now.asked) || !self.wanted.is_empty() {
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
        self.away.retain(|away| away.folder != scope.folder);
        self.wanted.push_back(scope);
        true
    }

    /// The pass that comes after the tempo analysis of the same. It waits for
    /// its turn.
    pub fn follow(&mut self, scope: Scope) {
        if self.doing() == (Doing::Preparing { asked: false }) {
            self.make_way();
        }
        self.away.retain(|away| away.folder != scope.folder);
        if !self.wanted.contains(&scope) {
            self.wanted.push_back(scope);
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
            self.goes_on |= !now.stopped;
        }
    }

    /// The listener stops the passes over the library at `path`, asked for or
    /// not: the one that runs, even on its way out, and all that would go on
    /// after it. They wait for them. With nothing of that going it does
    /// nothing.
    pub fn cancel(&mut self, path: &Path) {
        if self.now.is_none() && !self.goes_on && self.wanted.is_empty() {
            return;
        }
        self.called_off |= !self.wanted.is_empty();
        self.goes_on = false;
        self.away.clear();
        if let Some(now) = &mut self.now {
            now.job.cancel();
            now.stopped = true;
        }
        self.pause = Some(Pause::everything(path, self.wanted.drain(..).collect(), self.pause.take()));
    }

    /// A scan ended, or a folder came or went: the passes that wait for tracks
    /// that could not be reached have another look.
    pub fn look_again(&mut self) {
        if let Some(now) = &mut self.now {
            now.outdated = true;
        }
        if !self.away.is_empty() {
            self.away.clear();
            self.goes_on = true;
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
        if std::mem::take(&mut self.called_off) {
            said.push(Progress::Cancelled);
        }
        if let Some(now) = &mut self.now {
            let mut over = false;
            for event in now.job.poll() {
                match event {
                    Progress::Counted { .. } => now.hearing = true,
                    Progress::Advanced { .. } | Progress::Moods => {}
                    // There may be another that was left.
                    Progress::Done { .. } => {
                        over = true;
                        self.goes_on |= !now.stopped;
                    }
                    Progress::Away { ref scope, .. } => {
                        over = true;
                        self.goes_on |= !now.stopped;
                        if !now.stopped && !now.outdated {
                            self.away.push(scope.clone());
                        }
                    }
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
        // What is asked for from now on is not to be paused by it.
        if self.now.is_some() || !free || self.pause.as_ref().is_some_and(|pause| !pause.is_written()) {
            return said;
        }
        self.pause = None;
        let ask = match self.wanted.pop_front() {
            Some(scope) => Ask { scope, pace: self.pace, ..Ask::default() },
            None if std::mem::take(&mut self.goes_on) => Ask { pace: self.pace, resume: true, skip: self.away.clone(), ..Ask::default() },
            None => return said,
        };
        let asked = !ask.resume;
        self.now = Some(Current { job: start(ask), asked, hearing: false, leaving: false, stopped: false, outdated: false });
        said
    }
}

#[cfg(test)]
mod left_tests;
#[cfg(test)]
mod random_tests;
#[cfg(test)]
mod stop_tests;
#[cfg(test)]
mod tests;
