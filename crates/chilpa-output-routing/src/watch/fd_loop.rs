//! The watcher's thread where events arrive on a file descriptor: it sleeps
//! in `poll` on the source and on the stop, with no timeout unless a burst
//! is waiting to be told.

use super::{Settle, Told};
use std::os::fd::RawFd;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// What reading the source found.
pub(super) enum Drained {
    /// At least one audio device event, or events were lost.
    Device,
    /// Nothing about an audio device.
    Nothing,
    /// The source cannot be read any more.
    Broken,
}

/// Runs until the stop descriptor is readable or the source breaks.
pub(super) fn run(source: RawFd, stop: RawFd, mut drain: impl FnMut() -> Drained, told: &Told) {
    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64;
    let mut settle = Settle::default();
    loop {
        let timeout = settle.wait_ms(now()).map_or(-1, |ms| ms.min(i32::MAX as u64) as i32);
        let mut fds = [
            libc::pollfd { fd: source, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: stop, events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: `fds` is a live array of two `pollfd`, and its length is passed.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        if fds[1].revents != 0 {
            return;
        }
        if fds[0].revents & libc::POLLNVAL != 0 {
            return;
        }
        if fds[0].revents != 0 {
            match drain() {
                Drained::Device => settle.event(now()),
                Drained::Nothing => {}
                Drained::Broken => return,
            }
        }
        while settle.due(now()) {
            told.fetch_add(1, Ordering::AcqRel);
        }
    }
}
