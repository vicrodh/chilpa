//! Waiting for the library. Only one writes to it at a time, and a scan does
//! for minutes: that it is taken is no failure, it is a turn that has not
//! come.

use rusqlite::ErrorCode;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// How long SQLite waits for its turn before whoever asked can leave.
pub(crate) const WAIT: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 250 });
/// Between two times it is asked, for the few answers that it does not wait
/// for.
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 2 } else { 25 });
/// Before something that went wrong is tried a second time.
const AGAIN: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 250 });
/// Waiting for longer than this is worth a line in the log.
const LONG: Duration = Duration::from_secs(5);

/// Whether somebody else has the library.
pub(crate) fn is_taken(error: &rusqlite::Error) -> bool {
    matches!(error.sqlite_error_code(), Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked))
}

/// Waits for the library until whoever it is for has to leave.
pub(crate) struct Turn<'a> {
    leaves: &'a dyn Fn() -> bool,
    waited: Cell<Duration>,
}

impl<'a> Turn<'a> {
    pub fn new(leaves: &'a dyn Fn() -> bool) -> Self {
        Self { leaves, waited: Cell::default() }
    }

    /// For whoever does not wait more than SQLite does.
    pub fn at_once() -> Turn<'static> {
        Turn::new(&|| true)
    }

    /// For how long it did, in all.
    pub fn waited(&self) -> Duration {
        self.waited.get()
    }

    /// Does something once the library is free. The one error of a library
    /// that is taken comes back only when it has to leave, after one try.
    pub fn wait<T>(&self, mut work: impl FnMut() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let (start, mut told) = (Instant::now(), false);
        loop {
            let waited = start.elapsed();
            match work() {
                Err(error) if is_taken(&error) && !(self.leaves)() => {
                    if !told && waited > LONG {
                        eprintln!("chilpa-sonic: waiting for the library, which is taken: {error}");
                        told = true;
                    }
                    std::thread::sleep(PAUSE);
                }
                done => {
                    self.waited.set(self.waited.get() + waited);
                    return done;
                }
            }
        }
    }

    /// The same, and once more when anything else went wrong with the library.
    pub fn keep<T>(&self, mut work: impl FnMut() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        match self.wait(&mut work) {
            Err(error) if error.sqlite_error().is_some() && !is_taken(&error) => {
                eprintln!("chilpa-sonic: the library could not be used, trying once more: {error}");
                std::thread::sleep(AGAIN);
                self.wait(work)
            }
            done => done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::{ffi, Error};

    fn error(code: i32) -> Error {
        Error::SqliteFailure(ffi::Error::new(code), None)
    }

    #[test]
    fn a_library_that_is_taken_is_waited_for_until_it_has_to_leave() {
        for code in [ffi::SQLITE_BUSY, ffi::SQLITE_LOCKED, ffi::SQLITE_BUSY_SNAPSHOT] {
            let tries = Cell::new(0);
            let work = || {
                tries.set(tries.get() + 1);
                if tries.get() < 20 { Err(error(code)) } else { Ok(tries.get()) }
            };
            let turn = Turn::new(&|| false);
            assert_eq!(turn.keep(work).unwrap(), 20);
            assert!(turn.waited() >= PAUSE * 19);
            tries.set(0);
            assert!(is_taken(&Turn::new(&|| tries.get() == 5).keep(work).unwrap_err()));
            assert_eq!(tries.get(), 5);
            tries.set(0);
            assert!(is_taken(&Turn::at_once().keep(work).unwrap_err()));
            assert_eq!(tries.get(), 1, "one that leaves tries once");
        }
    }

    #[test]
    fn anything_else_is_tried_twice() {
        let tries = Cell::new(0);
        let work = |code: i32| {
            tries.set(tries.get() + 1);
            Err::<(), _>(error(code))
        };
        let turn = Turn::new(&|| false);
        assert!(turn.keep(|| work(ffi::SQLITE_FULL)).is_err());
        assert_eq!(tries.replace(0), 2);
        assert!(turn.wait(|| work(ffi::SQLITE_FULL)).is_err());
        assert_eq!(tries.replace(0), 1);
        // The second time it may be taken.
        assert!(turn.keep(|| match tries.get() {
            0 => work(ffi::SQLITE_FULL),
            1..4 => work(ffi::SQLITE_BUSY),
            _ => Ok(()),
        }).is_ok());
        let answers = Cell::new(0);
        assert!(turn.keep(|| { answers.set(answers.get() + 1); Err::<(), _>(Error::QueryReturnedNoRows) }).is_err());
        assert_eq!(answers.get(), 1, "an answer, and not a failure");
    }
}
