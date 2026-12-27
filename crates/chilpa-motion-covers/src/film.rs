//! A video moving as a cover. It is decoded by a program of its own that
//! ends with it: what decoding needs stays loaded in whoever used it once,
//! some hundred megabytes, and only the end of a process gives that back.
use crate::reel::Alive;
use crate::wire::receive;
pub use crate::wire::Picture;
use crate::GoOn;
use std::fs::File;
use std::io::Write;
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Default)]
struct State {
    paused: bool,
    stopped: bool,
    /// The last picture was drawn while it was held: the next one is asked
    /// for when it goes on.
    owed: bool,
    line: Option<UnixStream>,
}

impl State {
    fn ask(&mut self) {
        self.owed = false;
        // An error means that the program ended: its thread says so.
        let _ = self.line.as_mut().map(|line| line.write_all(&[1]));
    }
}

/// Dropping it ends the program, and never waits for it.
pub struct Film(Arc<Mutex<State>>);

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Film {
    /// Plays what `find` returns with `program`, on the card at `node`.
    /// `show` is called from a thread of its own, once with `None` when
    /// there is nothing to show or no more of it, and no more after that.
    /// `None` is also the answer here when too many threads are stuck.
    pub fn start(
        program: PathBuf,
        node: PathBuf,
        find: impl FnOnce(GoOn) -> Option<PathBuf> + Send + 'static,
        mut show: impl FnMut(Option<Picture>) + Send + 'static,
    ) -> Option<Self> {
        let alive = Alive::one()?;
        let state = Arc::new(Mutex::new(State::default()));
        let own = state.clone();
        std::thread::Builder::new()
            .name("moving-film".into())
            .spawn(move || {
                let _alive = alive;
                play(&own, &program, &node, find, &mut show);
                if !lock(&own).stopped {
                    show(None);
                }
            })
            .ok()?;
        Some(Self(state))
    }

    #[cfg(test)]
    pub(crate) fn on(line: UnixStream) -> Self {
        Self(Arc::new(Mutex::new(State { line: Some(line), ..State::default() })))
    }

    /// Holds the picture that is shown, or goes on from it. Held, the
    /// program waits and decodes nothing.
    pub fn pause(&self, paused: bool) {
        let mut state = lock(&self.0);
        state.paused = paused;
        if !paused && state.owed {
            state.ask();
        }
    }

    /// The picture handed over was drawn: the next one may come.
    pub fn taken(&self) {
        let mut state = lock(&self.0);
        if state.paused {
            state.owed = true;
        } else {
            state.ask();
        }
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        let mut state = lock(&self.0);
        state.stopped = true;
        if let Some(line) = state.line.take() {
            let _ = line.shutdown(Shutdown::Both);
        }
    }
}

fn play(state: &Mutex<State>, program: &Path, node: &Path, find: impl FnOnce(GoOn) -> Option<PathBuf>, show: &mut dyn FnMut(Option<Picture>)) {
    let go_on = || !lock(state).stopped;
    let Some(video) = find(&go_on).and_then(|path| File::open(path).ok()) else { return };
    let Ok((ours, theirs)) = UnixStream::pair() else { return };
    {
        let mut state = lock(state);
        if state.stopped {
            return;
        }
        state.line = ours.try_clone().ok();
        if state.line.is_none() {
            return;
        }
    }
    // The video is what it reads, and the socket is where it writes: it is
    // given nothing else, and never learns where the file is.
    let child = Command::new(program).arg(node).stdin(Stdio::from(video)).stdout(Stdio::from(OwnedFd::from(theirs))).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return };
    while let Some(picture) = receive(&ours) {
        if !go_on() {
            break;
        }
        show(Some(picture));
    }
    let _ = child.kill();
    let _ = child.wait();
}
