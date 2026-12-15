//! A server asked to read its own library again: the request, then its
//! status every `poll` until it says it is done, then the sync that brings
//! what it found.
//!
//! The wait runs on a thread of its own, one per server and only on the
//! listener's word, so the sync thread the servers share goes on with the
//! rest; it ends when the server says, when the sync is stopped, or after
//! `longest` (ADR-018). Nothing asks a server about its library otherwise.

use super::keys::Keys;
use super::net;
use chilpa_servers::{Failure, Net};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// What the wait says to the syncer, which orders the sync after it.
#[derive(Debug)]
pub(crate) enum Waited {
    /// The server is still reading: the row says so and the sync does not
    /// look stuck.
    Reading(i64),
    /// Done, or no longer waited for: the sync follows.
    Done(i64),
    /// The server was not asked: why, in the row; no sync follows.
    Refused(i64, Failure),
}

/// How the waiting goes. Tests shorten it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    /// Between two looks at the server's status.
    pub(crate) poll: Duration,
    /// A server asked a moment ago may not have begun: before this, one
    /// that says it is idle and was never seen reading is asked again.
    pub(crate) grace: Duration,
    /// The longest the sync waits; it reads what is there then.
    pub(crate) longest: Duration,
}

pub(crate) const PACE: Pace = Pace { poll: Duration::from_secs(5), grace: Duration::from_secs(15), longest: Duration::from_secs(20 * 60) };

/// The whole of one rescan, on its own thread: what it says goes to `said`.
pub(crate) fn run(
    source: i64,
    lib: Option<chilpa_library::Library>,
    net: &dyn Net,
    keys: &Keys,
    pace: Pace,
    said: &Sender<Waited>,
    stopped: &dyn Fn() -> bool,
) {
    let Some(lib) = lib else {
        let _ = said.send(Waited::Refused(source, Failure::Unexpected(chilpa_i18n::t("the library could not be opened"))));
        return;
    };
    let waiting = || {
        let _ = said.send(Waited::Reading(source));
    };
    let _ = said.send(match ask_and_wait(&lib, net, keys, source, pace, &waiting, stopped) {
        Ok(()) => Waited::Done(source),
        Err(failure) => Waited::Refused(source, failure),
    });
}

/// Asks the server to read its library again, then waits for it. An error
/// is why it was not asked; once it took the request, the sync follows
/// whatever its status says.
fn ask_and_wait(
    lib: &chilpa_library::Library,
    net: &dyn Net,
    keys: &Keys,
    source: i64,
    pace: Pace,
    waiting: &dyn Fn(),
    stopped: &dyn Fn() -> bool,
) -> Result<(), Failure> {
    let gone = || Failure::Gone(chilpa_i18n::t("that server is no longer in the library"));
    let stored = lib.server(source).ok().flatten().ok_or_else(gone)?;
    if !stored.enabled {
        return Err(Failure::Gone(chilpa_i18n::t("that server is disabled")));
    }
    let server = net::server(&stored).ok_or_else(gone)?;
    let key = net::key(keys, &stored).ok_or_else(|| Failure::Refused(chilpa_i18n::t_args("sign in to {} again", &[&stored.label])))?;
    chilpa_servers::rescan::rescan(net, &server, &key)?;
    eprintln!("chilpa-servers: source {source} was asked to read its library again");
    wait(pace, waiting, stopped, || chilpa_servers::rescan::scanning(net, &server, &key));
    Ok(())
}

/// Until the server says it finished, cannot say, stops answering, or
/// `longest` passes. `waiting` is said before each look, so the window shows
/// the server reading and the sync never looks stuck.
pub(crate) fn wait(pace: Pace, waiting: &dyn Fn(), stopped: &dyn Fn() -> bool, mut scanning: impl FnMut() -> Result<Option<bool>, Failure>) {
    let began = Instant::now();
    let mut seen = false;
    loop {
        waiting();
        if !rest(pace.poll, stopped) {
            return;
        }
        let settled = began.elapsed() >= pace.grace;
        match scanning() {
            Ok(Some(true)) => seen = true,
            Ok(Some(false)) if seen || settled => return,
            Ok(None) if settled => return,
            // What it answers now, the sync says.
            Err(_) => return,
            Ok(_) => {}
        }
        if began.elapsed() >= pace.longest {
            eprintln!("chilpa-servers: the server still reads its library after {}s; the sync goes on", pace.longest.as_secs());
            return;
        }
    }
}

/// Sleeps `time` in short steps; false as soon as the sync is stopped.
fn rest(time: Duration, stopped: &dyn Fn() -> bool) -> bool {
    let until = Instant::now() + time;
    loop {
        if stopped() {
            return false;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        std::thread::sleep(left.min(Duration::from_millis(200)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const FAST: Pace = Pace { poll: Duration::from_millis(1), grace: Duration::from_secs(3600), longest: Duration::from_secs(3600) };

    fn scripted(said: Vec<Result<Option<bool>, Failure>>, looks: &Cell<usize>) -> impl FnMut() -> Result<Option<bool>, Failure> + '_ {
        let mut said = said.into_iter();
        move || {
            looks.set(looks.get() + 1);
            said.next().unwrap_or(Ok(Some(false)))
        }
    }

    #[test]
    fn the_sync_waits_until_the_server_was_seen_reading_and_then_stopped() {
        let (looks, beats) = (Cell::new(0), Cell::new(0));
        let said = vec![Ok(Some(false)), Ok(Some(true)), Ok(Some(true)), Ok(Some(false)), Ok(Some(true))];
        wait(FAST, &|| beats.set(beats.get() + 1), &|| false, scripted(said, &looks));
        assert_eq!(looks.get(), 4, "idle before it began is not the end; idle after reading is");
        assert_eq!(beats.get(), 4, "the window hears from the wait before each look");
    }

    #[test]
    fn a_server_that_cannot_say_or_fails_does_not_hold_the_sync() {
        let looks = Cell::new(0);
        let quick = Pace { grace: Duration::ZERO, ..FAST };
        wait(quick, &|| {}, &|| false, scripted(vec![Ok(None)], &looks));
        assert_eq!(looks.get(), 1, "after the grace, cannot say is done");
        let looks = Cell::new(0);
        wait(FAST, &|| {}, &|| false, scripted(vec![Ok(Some(true)), Err(Failure::Unreachable("gone".into()))], &looks));
        assert_eq!(looks.get(), 2);
        let looks = Cell::new(0);
        let short = Pace { longest: Duration::ZERO, ..FAST };
        wait(short, &|| {}, &|| false, scripted(vec![Ok(Some(true)); 10], &looks));
        assert_eq!(looks.get(), 1, "the longest wait ends it");
    }

    #[test]
    fn a_stopped_sync_stops_waiting_without_asking() {
        let looks = Cell::new(0);
        wait(FAST, &|| {}, &|| true, scripted(vec![Ok(Some(true))], &looks));
        assert_eq!(looks.get(), 0);
    }
}
