//! Writes down what the listener asks for and what they stop, in the order
//! they do it. Nobody else writes either, so a stop is never of what was asked
//! for after it, and nothing asked for is known to the desk alone: Chilpa may
//! close before its turn comes.
//!
//! The library may be taken for minutes. What is asked for waits for it, and
//! is lost if Chilpa closes meanwhile. A stop leaves its mark first, and
//! whoever finds the mark pauses everything before anything else.

use super::mark::Mark;
use crate::job::{unusable, LEAVE};
use crate::turn::{is_taken, Turn, WAIT};
use chilpa_library::store::sonic::pending::Scope;
use chilpa_library::Library;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Something asked for that could not be written down, and why.
pub(super) type Unwritten = (Scope, String);

enum Entry {
    Asked(Scope),
    /// Everything asked for until then waits for the listener.
    Stopped,
    /// Nothing new: only what a mark says.
    Look,
}

/// What the threads of a ledger share.
#[derive(Default)]
struct Shared {
    /// Stops that are not written yet. The mark is theirs until none is left.
    stops: Mutex<usize>,
    /// Chilpa is closing: nobody waits for the library any more.
    closing: AtomicBool,
    /// It closed, or the library was still taken then: nothing is written.
    closed: AtomicBool,
    /// Whether there is a stop to write, when the mark could not be made to
    /// say so.
    instead: Mutex<Option<bool>>,
}

impl Shared {
    fn stops(&self) -> MutexGuard<'_, usize> {
        self.stops.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn instead(&self) -> MutexGuard<'_, Option<bool>> {
        self.instead.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether everything asked for until now is to be paused first.
    fn stands(&self, mark: &Mark) -> bool {
        self.instead().unwrap_or_else(|| mark.stands())
    }

    /// Has the mark say whether there is a stop to write, or remembers it.
    fn say(&self, mark: &Mark, stop: bool) {
        let said = if stop { mark.put() } else { mark.lift() };
        *self.instead() = said.is_err().then_some(stop);
        if let Err(error) = said {
            eprintln!("chilpa-sonic: the mark of a stop could not be {}: {error}", if stop { "left" } else { "taken away" });
        }
    }

    /// Writes an entry, after what a mark says.
    fn write(&self, path: &Path, mark: &Mark, entry: &Entry) -> rusqlite::Result<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY), None));
        }
        let library = Library::open_existing_waiting(path, WAIT)?;
        let stopped = matches!(entry, Entry::Stopped);
        if stopped || self.stands(mark) {
            library.pause_sonic_passes()?;
            // Another stop on its way needs it still.
            let stops = self.stops();
            if *stops == usize::from(stopped) {
                self.say(mark, false);
            }
        }
        match entry {
            Entry::Asked(scope) => library.ask_sonic_pass(scope),
            Entry::Stopped | Entry::Look => Ok(()),
        }
    }

    /// Everything there is to do for an entry, on its own thread.
    fn enter(&self, path: &Path, entry: Entry, before: Option<JoinHandle<Vec<Unwritten>>>) -> Vec<Unwritten> {
        let mark = Mark::beside(path);
        // Before it waits for anybody.
        if matches!(entry, Entry::Stopped) && path.exists() {
            self.say(&mark, true);
        }
        let mut unwritten = before.map_or_else(Vec::new, |thread| thread.join().unwrap_or_default());
        // Without a library there is nothing to hear.
        let idle = !path.exists() || (matches!(entry, Entry::Look) && !self.stands(&mark));
        let written = if idle { Ok(()) } else { Turn::new(&|| self.closing.load(Ordering::SeqCst)).keep(|| self.write(path, &mark, &entry)) };
        if written.as_ref().is_err_and(is_taken) {
            self.closed.store(true, Ordering::SeqCst);
        }
        match (entry, written) {
            (Entry::Asked(scope), written) => {
                // What came of the last time it was asked for is what counts.
                unwritten.retain(|(other, _)| *other != scope);
                unwritten.extend(written.err().map(|error| (scope, unusable(&error))));
            }
            (entry, written) => {
                if let Err(error) = written {
                    eprintln!("chilpa-sonic: that the passes were stopped was not written, and is to be: {error}");
                }
                if matches!(entry, Entry::Stopped) {
                    // Nobody waits for what was asked for before it.
                    unwritten.clear();
                    *self.stops() -= 1;
                }
            }
        }
        unwritten
    }
}

/// It waits for the library on a thread of its own, one for each entry.
#[derive(Default)]
pub(super) struct Ledger {
    path: Option<PathBuf>,
    last: Option<JoinHandle<Vec<Unwritten>>>,
    shared: Arc<Shared>,
}

impl Ledger {
    pub fn asked(&mut self, path: &Path, scope: Scope) {
        self.path = Some(path.into());
        self.enter(Entry::Asked(scope));
    }

    /// The same once more, for one whose turn has not come: a pass that went
    /// through everything takes out all that was asked for.
    pub fn still_asked(&mut self, scope: Scope) {
        self.enter(Entry::Asked(scope));
    }

    pub fn stopped(&mut self, path: &Path) {
        self.path = Some(path.into());
        *self.shared.stops() += 1;
        self.enter(Entry::Stopped);
    }

    /// Before anything goes on, in the library at `path`.
    pub fn look(&mut self, path: &Path) {
        self.path = Some(path.into());
        self.look_again();
    }

    /// The same in the one it knows.
    pub fn look_again(&mut self) {
        self.enter(Entry::Look);
    }

    /// Once what came before is written.
    fn enter(&mut self, entry: Entry) {
        let Some(path) = self.path.clone() else { return };
        let (shared, before) = (self.shared.clone(), self.last.take());
        let thread = std::thread::Builder::new().name("chilpa-mood-ledger".into()).spawn(move || shared.enter(&path, entry, before));
        self.last = Some(thread.expect("the thread that writes what was asked for starts"));
    }

    /// `None` while something is not written yet. Then, once, what was asked
    /// for and could not be.
    pub fn settled(&mut self) -> Option<Vec<Unwritten>> {
        if !self.is_written() {
            return None;
        }
        Some(self.last.take().map_or_else(Vec::new, |thread| thread.join().unwrap_or_default()))
    }

    pub fn is_written(&self) -> bool {
        self.last.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Whether a stop could not be written in the library yet.
    pub fn is_marked(&self) -> bool {
        self.path.as_deref().is_some_and(|path| self.shared.stands(&Mark::beside(path)))
    }
}

impl Drop for Ledger {
    /// What is left is tried once, and not after that.
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::SeqCst);
        let limit = Instant::now() + LEAVE;
        while !self.is_written() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.shared.closed.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::tests::{asked, library, numbers};

    fn write(ledger: &mut Ledger) -> Vec<Unwritten> {
        let limit = Instant::now() + Duration::from_secs(20);
        loop {
            assert!(Instant::now() < limit);
            if let Some(unwritten) = ledger.settled() {
                return unwritten;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Chilpa may close before the last of them is written.
    #[test]
    fn a_mark_stays_while_another_stop_is_on_its_way() {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 1);
        asked(&path, &Scope::default());
        let mark = Mark::beside(&path);
        let mut ledger = Ledger::default();
        // One that is told of and has not got to the library.
        *ledger.shared.stops() += 1;
        ledger.stopped(&path);
        assert!(write(&mut ledger).is_empty());
        assert_eq!((numbers(&path, "SELECT paused FROM sonic_passes"), mark.stands()), (vec![1], true));
        ledger.asked(&path, Scope::default());
        assert!(write(&mut ledger).is_empty());
        assert_eq!((numbers(&path, "SELECT paused FROM sonic_passes"), mark.stands()), (vec![0], true));
        *ledger.shared.stops() -= 1;
        ledger.stopped(&path);
        assert!(write(&mut ledger).is_empty());
        assert_eq!((numbers(&path, "SELECT paused FROM sonic_passes"), mark.stands()), (vec![1], false));
    }

    /// Why it cannot be written is another each time.
    #[test]
    fn of_what_could_not_be_written_twice_the_last_reason_is_told() {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 1);
        let run = |sql: &str| Library::open_existing(&path).unwrap().connection().execute_batch(sql).unwrap();
        let mut ledger = Ledger::default();
        for reason in ["first", "last"] {
            run(&format!("DROP TRIGGER IF EXISTS refuses; CREATE TRIGGER refuses BEFORE INSERT ON sonic_passes BEGIN SELECT RAISE(ABORT, '{reason}'); END"));
            ledger.asked(&path, Scope::default());
            while !ledger.is_written() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let unwritten = write(&mut ledger);
        assert!(unwritten.len() == 1 && unwritten[0].0 == Scope::default() && unwritten[0].1.contains("last"), "{unwritten:?}");
        ledger.asked(&path, Scope::default());
        while !ledger.is_written() {
            std::thread::sleep(Duration::from_millis(1));
        }
        run("DROP TRIGGER refuses");
        ledger.asked(&path, Scope::default());
        assert!(write(&mut ledger).is_empty());
    }

    /// The one before it takes longer than closing waits, and another Chilpa
    /// may have the library by then.
    #[test]
    fn what_was_not_written_when_it_closed_never_is() {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 1);
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let mut ledger = Ledger::default();
        ledger.last = Some(std::thread::spawn(move || {
            let _ = gate.recv();
            Vec::new()
        }));
        let shared = ledger.shared.clone();
        ledger.asked(&path, Scope::default());
        drop(ledger);
        go.send(()).unwrap();
        let limit = Instant::now() + Duration::from_secs(20);
        while Arc::strong_count(&shared) > 1 {
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(numbers(&path, "SELECT count(*) FROM sonic_passes"), [0]);
    }
}
