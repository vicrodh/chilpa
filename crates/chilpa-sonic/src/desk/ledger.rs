//! Writes down what the listener asks for and what they stop, in the order
//! they do it. Nobody else writes either, so a stop is never of what was asked
//! for after it, and nothing asked for is known to the desk alone: Chilpa may
//! close before its turn comes.

use crate::job::{keep, unusable, LEAVE};
use chilpa_library::store::sonic::pending::Scope;
use chilpa_library::Library;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

type Written = Result<(), String>;

enum Entry {
    Asked(Scope),
    /// Everything asked for until then waits for the listener.
    Stopped,
}

/// It waits for the library on a thread of its own, one for each entry, and
/// closing Chilpa waits for the last as long as for a pass.
#[derive(Default)]
pub(super) struct Ledger {
    path: PathBuf,
    last: Option<(JoinHandle<Written>, Instant)>,
}

impl Ledger {
    pub fn asked(&mut self, path: &Path, scope: Scope) {
        self.path = path.into();
        self.write(Entry::Asked(scope));
    }

    /// The same once more, for one whose turn has not come: a pass that went
    /// through everything takes out all that was asked for.
    pub fn still_asked(&mut self, scope: Scope) {
        self.write(Entry::Asked(scope));
    }

    pub fn stopped(&mut self, path: &Path) {
        self.path = path.into();
        self.write(Entry::Stopped);
    }

    /// Once what came before is written.
    fn write(&mut self, entry: Entry) {
        let (path, before) = (self.path.clone(), self.last.take());
        let thread = std::thread::Builder::new().name("chilpa-mood-ledger".into()).spawn(move || {
            let before = before.map_or(Ok(()), |(thread, _)| thread.join().unwrap_or(Ok(())));
            // Without a library there is nothing to hear.
            if !path.exists() {
                return before;
            }
            let written = keep(|| {
                let library = Library::open_existing(&path)?;
                match &entry {
                    Entry::Asked(scope) => library.ask_sonic_pass(scope),
                    Entry::Stopped => library.pause_sonic_passes(),
                }
            });
            match (entry, written) {
                (Entry::Asked(_), written) => before.and(written.map_err(|error| unusable(&error))),
                (Entry::Stopped, Err(error)) => {
                    eprintln!("chilpa-sonic: that the passes were stopped was not written: {error}");
                    Ok(())
                }
                (Entry::Stopped, Ok(())) => Ok(()),
            }
        });
        self.last = Some((thread.expect("the thread that writes what was asked for starts"), Instant::now()));
    }

    /// `None` while something is not written yet. Then, once, why something
    /// asked for could not be.
    pub fn settled(&mut self) -> Option<Written> {
        if !self.is_written() {
            return None;
        }
        Some(self.last.take().map_or(Ok(()), |(thread, _)| thread.join().unwrap_or(Ok(()))))
    }

    pub fn is_written(&self) -> bool {
        self.last.as_ref().is_none_or(|(thread, _)| thread.is_finished())
    }
}

impl Drop for Ledger {
    fn drop(&mut self) {
        while !self.is_written() && self.last.as_ref().is_some_and(|(_, began)| began.elapsed() < LEAVE) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
