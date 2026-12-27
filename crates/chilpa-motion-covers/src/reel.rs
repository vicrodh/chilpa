//! A cover moving: a thread that finds it, converts it if it was not yet and
//! hands over each frame when its time comes.
use crate::{GoOn, Kept};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// Threads alive at once. One left behind ends at its next step, unless the
/// disk it reads from does not answer: then it stays, and so few may.
const MOST: usize = 4;
static ALIVE: AtomicUsize = AtomicUsize::new(0);

/// A square of `side` pixels: red, green, blue and an opaque alpha each.
#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub side: u32,
    pub pixels: Vec<u8>,
}

#[derive(Default)]
struct State {
    paused: bool,
    stopped: bool,
    /// A frame was handed over and nobody has said it was taken.
    waiting: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn change(&self, how: impl FnOnce(&mut State)) {
        how(&mut self.state());
        self.changed.notify_all();
    }
}

/// Dropping it stops it, and never waits for it.
pub struct Reel(Arc<Shared>);

/// Counts a thread for as long as it lives.
pub(crate) struct Alive;
impl Alive {
    /// `None` when there are as many as there may be.
    pub(crate) fn one() -> Option<Self> {
        ALIVE.fetch_update(Ordering::AcqRel, Ordering::Acquire, |alive| (alive < MOST).then_some(alive + 1)).ok().map(|_| Self)
    }
}
impl Drop for Alive {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Reel {
    /// Shows the first of what `find` returns that moves, `side` pixels wide.
    /// `show` is called from the reel's thread, once with `None` when there
    /// is nothing to show or no more of it, and no more after that. `None`
    /// is also the answer here when too many threads are stuck.
    pub fn start(
        kept: Arc<Kept>,
        side: u32,
        find: impl FnOnce(GoOn) -> Vec<PathBuf> + Send + 'static,
        mut show: impl FnMut(Option<Frame>) + Send + 'static,
    ) -> Option<Self> {
        let alive = Alive::one()?;
        let shared = Arc::new(Shared::default());
        let own = shared.clone();
        std::thread::Builder::new()
            .name("moving-cover".into())
            .spawn(move || {
                let _alive = alive;
                run(&own, &kept, side, find, &mut show);
                if !own.state().stopped {
                    show(None);
                }
            })
            .ok()?;
        Some(Self(shared))
    }

    /// Holds the frame that is shown, or goes on from it.
    pub fn pause(&self, paused: bool) {
        self.0.change(|state| state.paused = paused);
    }

    /// The frame handed over was taken: the next one may come. Without this
    /// a window that is busy would find a pile of them.
    pub fn taken(&self) {
        self.0.change(|state| state.waiting = false);
    }
}

impl Drop for Reel {
    fn drop(&mut self) {
        self.0.change(|state| state.stopped = true);
    }
}

/// Returns when it was stopped, or when there is nothing more to show.
fn run(shared: &Shared, kept: &Kept, side: u32, find: impl FnOnce(GoOn) -> Vec<PathBuf>, show: &mut dyn FnMut(Option<Frame>)) {
    let go_on = || !shared.state().stopped;
    let Some(mut strip) = find(&go_on).iter().find_map(|source| kept.strip(source, side, &go_on)) else { return };
    let (mut at, mut due) = (0, Instant::now());
    loop {
        let mut frame = Frame { side: strip.side(), pixels: vec![0; strip.side() as usize * strip.side() as usize * 4] };
        if strip.read(at, &mut frame.pixels).is_err() || !wait(shared, due) {
            return;
        }
        show(Some(frame));
        // Late by a pause or a slow disk, it goes on from now: it never runs
        // to catch up. A little late is made up for, to keep the pace.
        let (now, stays) = (Instant::now(), strip.delay(at));
        due = if now.saturating_duration_since(due) > stays { now + stays } else { due + stays };
        at = (at + 1) % strip.frames();
    }
}

/// Until the frame due at `due` may be shown; `false` when it was stopped.
fn wait(shared: &Shared, due: Instant) -> bool {
    let mut state = shared.state();
    loop {
        if state.stopped {
            return false;
        }
        let left = due.saturating_duration_since(Instant::now());
        state = if state.paused || state.waiting {
            shared.changed.wait(state).unwrap_or_else(PoisonError::into_inner)
        } else if left.is_zero() {
            state.waiting = true;
            return true;
        } else {
            shared.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0
        };
    }
}
