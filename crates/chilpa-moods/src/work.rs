//! The thread that carries out what the listener wants of Moods, one order at
//! a time and in the order they came. It waits on the network, on the plugin
//! and on the library, so the window never does.

use crate::board::{Board, Order, Seen, Want};
use crate::prefs::{Held, Speed, Tracks};
use crate::setup::{Setup, State};
use crate::will::{Click, Will};
use chilpa_library::Library;
use chilpa_sonic::{Pace, Scope, Standing, State as Pass};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

/// How long a pass that was stopped is waited for before its plugin is ended
/// under it. It leaves between two calls to the plugin.
const LEAVING: Duration = Duration::from_secs(10);
/// The same once the plugin is gone, before what it learned is deleted.
const LEFT: Duration = Duration::from_secs(60);
/// When an off that could not be saved is tried again, and no more after.
const AGAIN: [u64; 5] = [2, 10, 30, 60, 300];

/// What the thread is told.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Task {
    /// Chilpa opened, with its plugins loaded.
    Opened(Click),
    On(Click),
    Accept(Click, u64),
    Decline(u64),
    Off,
    /// Something happened to the plugin in Plugins, or it came back.
    LookOver(Click),
    /// A scan added to the library, `stops` as it was then.
    Grew(u64),
    Scope(u64),
    Forget,
}

pub(crate) struct Worker {
    pub(crate) setup: Setup,
    pub(crate) will: Arc<Will>,
    pub(crate) board: Arc<Board>,
    pub(crate) path: PathBuf,
    /// Goes up when the moods are not what they were.
    pub(crate) moods: Arc<AtomicU64>,
}

impl Worker {
    pub(crate) fn run(mut self, tasks: &Receiver<Task>) {
        let mut tried = 0;
        loop {
            let task = match AGAIN.get(tried).filter(|_| self.unsaved()) {
                Some(wait) => match tasks.recv_timeout(Duration::from_secs(*wait)) {
                    Err(RecvTimeoutError::Timeout) => {
                        tried += 1;
                        if self.will.save().is_ok() {
                            self.board.change(|_| {});
                        }
                        continue;
                    }
                    task => task.ok(),
                },
                None => tasks.recv().ok(),
            };
            let Some(task) = task else { return };
            tried = 0;
            self.carry_out(task);
        }
    }

    fn unsaved(&self) -> bool {
        self.will.on() == Some(false) && self.will.unsaved()
    }

    pub(crate) fn carry_out(&mut self, task: Task) {
        self.board.change(|seen| seen.trouble.clear());
        let stops = self.board.seen().stops;
        let board = self.board.clone();
        // What the listener paused waits for them, over an off and an on.
        let held = self.will.prefs().held();
        let begins = matches!(task, Task::On(_) | Task::Accept(..)) && held != Held::Listener;
        // What turning it off paused is not any more once it is ready, even
        // when Chilpa closed on the way there.
        let shown = move |seen: &mut Seen, state: &State| {
            if *state != State::Ready || seen.stops != stops {
                return;
            }
            if begins {
                seen.told(true);
            } else if held == Held::Off {
                seen.freed();
            }
        };
        let tell = |click: Click| move |state: &State| board.change(|seen| {
            shown(seen, state);
            seen.setup = Some((click, state.clone()));
        });
        let (state, want) = match task {
            Task::Opened(click) => (self.setup.resume(click, &mut tell(click)), Want::GoOn),
            Task::LookOver(click) => (self.setup.look_over(click, &mut tell(click)), Want::GoOn),
            Task::On(click) => (self.setup.turn_on(click, &mut tell(click)), Want::Begin),
            Task::Accept(click, revision) => (self.setup.accept(click, revision, &mut tell(click)), Want::Begin),
            Task::Decline(revision) => (self.setup.decline(revision), Want::GoOn),
            Task::Off => {
                // It holds already; saved before anything that waits.
                let _ = self.will.save();
                self.board.wait_closed(LEAVING);
                (self.setup.turned_off(), Want::GoOn)
            }
            Task::Forget => {
                self.forget();
                (self.setup.last().1.clone(), Want::GoOn)
            }
            Task::Grew(stops) => return self.want(Want::Grew, stops),
            Task::Scope(stops) => return self.want(Want::Scope, stops),
        };
        let last = self.setup.last().clone();
        self.board.change(|seen| {
            if !matches!(task, Task::Off | Task::Forget | Task::Decline(_)) {
                shown(seen, &state);
            }
            seen.setup = Some(last);
            seen.stale = true;
        });
        // An answer to a click that did nothing has nothing begin either.
        if state == State::Ready && !matches!(task, Task::Off | Task::Forget | Task::Decline(_)) {
            if self.will.prefs().promised() {
                self.board.change(|seen| seen.began = true);
            }
            self.want(want, stops);
        }
    }

    /// Has the window start a pass, when there is reason to.
    fn want(&self, want: Want, stops: u64) {
        let (click, state) = self.setup.last();
        if *state != State::Ready || !self.will.stands(*click) {
            return;
        }
        let prefs = self.will.prefs();
        let scope = Scope { folder: None, only_played: prefs.tracks() == Tracks::Played };
        let held = prefs.held();
        let want = match want {
            // It is asked for whatever the library says.
            Want::Begin if held != Held::Listener => Want::Begin,
            // A library that cannot be read now is the pass's to complain of.
            other => match self.standing(&scope) {
                Ok((standing, left)) => match reason(other, held, &standing, left) {
                    Some(want) => want,
                    None => return,
                },
                Err(_) => other,
            },
        };
        let order = Order { want, scope, pace: pace(prefs.speed()), stops };
        self.board.change(|seen| seen.orders.push(order));
    }

    /// How the library stands, and whether anything of `scope` is left in it.
    fn standing(&self, scope: &Scope) -> Result<(Standing, bool), String> {
        let read = || -> chilpa_sonic::Result<_> {
            let library = Library::open_read_only(&self.path)?;
            let standing = chilpa_sonic::progress(&library, false)?;
            let left = match library.sonic_latest()? {
                Some(model) => !library.sonic_finished(&model, scope.only_played)?,
                None => standing.total > 0,
            };
            Ok((standing, left))
        };
        read().map_err(|error| error.to_string())
    }

    /// Ends the pass, deletes what it learned and then the models, with Moods
    /// off since before.
    fn forget(&mut self) {
        self.board.change(|seen| seen.forgetting = true);
        let _ = self.will.save();
        self.board.wait_closed(LEAVING);
        self.setup.turned_off();
        let done = if self.board.wait_closed(LEFT) {
            Library::open(&self.path).and_then(|library| chilpa_sonic::forget(&library)).map_err(|error| error.to_string())
        } else {
            Err(String::new())
        };
        self.moods.fetch_add(1, Ordering::Relaxed);
        // One part that could not be deleted does not keep the other.
        let trouble = [done, self.setup.erase()].into_iter().find_map(Result::err);
        self.board.change(|seen| {
            seen.forgetting = false;
            seen.stale = true;
            if let Some(trouble) = trouble {
                seen.trouble = if trouble.is_empty() { "busy".into() } else { trouble };
            }
        });
    }
}

pub(crate) fn pace(speed: Speed) -> Pace {
    match speed {
        Speed::Quiet => Pace::Quiet,
        Speed::Faster => Pace::Faster,
    }
}

/// What to do about a library that stands so, with something `left` in it to
/// hear or not. What the listener paused waits
/// for them, what turning Moods off stopped goes on once it is ready, and what
/// failed is not tried again because of a scan.
fn reason(want: Want, held: Held, standing: &Standing, left: bool) -> Option<Want> {
    match (want, standing.state) {
        (Want::GoOn, Pass::Paused) if held == Held::Off => Some(Want::Begin),
        // It finds nothing that is not paused.
        (Want::Begin, _) => Some(Want::GoOn),
        (Want::Grew | Want::Scope, Pass::Paused) => None,
        (Want::Grew, Pass::Stopped) => None,
        (Want::Grew, _) => left.then_some(Want::Grew),
        // Added while Chilpa was closed, or before there was a Moods.
        (Want::GoOn, Pass::Never | Pass::Finished) if left => Some(Want::Grew),
        (want, _) => Some(want),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_paused_waits_for_the_listener_and_the_rest_goes_on() {
        let held = |want, held, state, left| {
            let standing = Standing { state, reason: String::new(), done: 0, given_up: 0, total: 9, played: 0, played_done: 0, on_servers: 0, away: 0 };
            reason(want, held, &standing, left)
        };
        let of = |want, state, left| held(want, Held::Nobody, state, left);
        assert_eq!(of(Want::Grew, Pass::Paused, true), None);
        assert_eq!(of(Want::Scope, Pass::Paused, true), None);
        assert_eq!(of(Want::GoOn, Pass::Paused, true), Some(Want::GoOn), "it finds nothing that is not paused");
        assert_eq!(of(Want::Grew, Pass::Stopped, true), None);
        assert_eq!(of(Want::Grew, Pass::Finished, true), Some(Want::Grew));
        assert_eq!(of(Want::Grew, Pass::Running, false), None);
        assert_eq!(of(Want::GoOn, Pass::Never, true), Some(Want::Grew));
        assert_eq!(of(Want::GoOn, Pass::Finished, true), Some(Want::Grew));
        assert_eq!(of(Want::GoOn, Pass::Finished, false), Some(Want::GoOn));
        assert_eq!(of(Want::GoOn, Pass::Interrupted, true), Some(Want::GoOn));
        assert_eq!(of(Want::Scope, Pass::Running, true), Some(Want::Scope));
        assert_eq!(held(Want::GoOn, Held::Off, Pass::Paused, true), Some(Want::Begin), "nobody but the off paused it");
        assert_eq!(held(Want::GoOn, Held::Listener, Pass::Paused, true), Some(Want::GoOn));
        assert_eq!(held(Want::Begin, Held::Listener, Pass::Paused, true), Some(Want::GoOn));
    }
}
