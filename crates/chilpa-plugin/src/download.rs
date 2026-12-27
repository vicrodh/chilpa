//! A plugin package on its way over the network, however long it takes.
//!
//! This crate has no HTTP client: whoever has one opens the address and
//! hands over the body. Here it is read, on a thread of its own, because a
//! read that never returns cannot be given an end from outside. So a package
//! of any size arrives over any connection, one that goes quiet is given up,
//! and the listener can leave at any moment.

use std::io::Read;
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

/// How long nothing may come before it is given up: the connection, the
/// answer and each piece of the body.
pub const SILENCE: Duration = Duration::from_secs(30);
/// How often it is asked whether to go on while nothing comes.
const LOOK: Duration = Duration::from_millis(100);
const PIECE: usize = 64 * 1024;
const AHEAD: usize = 8;

/// What the address answered.
pub struct Reply {
    /// The bytes it says the body has.
    pub length: Option<u64>,
    pub body: Box<dyn Read>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halt {
    /// It was told to stop.
    Left,
    /// The reason, for the listener.
    Failed(String),
}

pub struct Limits {
    pub silence: Duration,
    pub bytes: usize,
}

enum Piece {
    Length(Option<u64>),
    Bytes(Vec<u8>),
    End,
    Failed(String),
}

/// Reads what `open` answers, whole or not at all. `told` is given the bytes
/// that have come, at least ten times a second, and answers whether to go on.
pub fn download(
    open: impl FnOnce() -> Result<Reply, String> + Send + 'static,
    limits: Limits,
    told: &mut dyn FnMut(u64) -> bool,
) -> Result<Vec<u8>, Halt> {
    let too_large = || Halt::Failed(chilpa_i18n::t("The plugin package is too large."));
    let cut = || Halt::Failed(chilpa_i18n::t("The plugin download was cut short."));
    let (tell, pieces) = sync_channel(AHEAD);
    // One that is left is dropped with the channel, at its next piece.
    std::thread::Builder::new().name("chilpa-plugin-download".into()).spawn(move || read(open, &tell))
        .map_err(|error| Halt::Failed(error.to_string()))?;
    let (mut bytes, mut length) = (Vec::new(), None);
    let mut heard = Instant::now();
    loop {
        if !told(bytes.len() as u64) {
            return Err(Halt::Left);
        }
        match pieces.recv_timeout(LOOK.min(limits.silence)) {
            Ok(Piece::Length(said)) => {
                if said.is_some_and(|said| said > limits.bytes as u64) {
                    return Err(too_large());
                }
                length = said;
            }
            Ok(Piece::Bytes(piece)) => {
                if bytes.len() + piece.len() > limits.bytes {
                    return Err(too_large());
                }
                bytes.extend(piece);
            }
            Ok(Piece::End) if length.is_none_or(|length| length == bytes.len() as u64) => return Ok(bytes),
            Ok(Piece::End) | Err(RecvTimeoutError::Disconnected) => return Err(cut()),
            Ok(Piece::Failed(reason)) => return Err(Halt::Failed(reason)),
            Err(RecvTimeoutError::Timeout) if heard.elapsed() < limits.silence => continue,
            Err(RecvTimeoutError::Timeout) => return Err(Halt::Failed(chilpa_i18n::t("The plugin download stopped arriving."))),
        }
        heard = Instant::now();
    }
}

fn read(open: impl FnOnce() -> Result<Reply, String>, tell: &SyncSender<Piece>) {
    let mut reply = match open() {
        Ok(reply) => reply,
        Err(reason) => {
            let _ = tell.send(Piece::Failed(reason));
            return;
        }
    };
    if tell.send(Piece::Length(reply.length)).is_err() {
        return;
    }
    loop {
        let mut piece = vec![0; PIECE];
        let (message, last) = match reply.body.read(&mut piece) {
            Ok(0) => (Piece::End, true),
            Ok(read) => {
                piece.truncate(read);
                (Piece::Bytes(piece), false)
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => (Piece::Failed(chilpa_i18n::t("The plugin download was cut short.")), true),
        };
        if tell.send(message).is_err() || last {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    /// A body that gives what it is sent, and ends when nobody sends more.
    struct Fed(Receiver<Vec<u8>>);

    impl Read for Fed {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let Ok(piece) = self.0.recv() else { return Ok(0) };
            into[..piece.len()].copy_from_slice(&piece);
            Ok(piece.len())
        }
    }

    fn limits(silence: u64, bytes: usize) -> Limits {
        Limits { silence: Duration::from_millis(silence), bytes }
    }

    fn body(length: Option<u64>, bytes: &'static [u8]) -> impl FnOnce() -> Result<Reply, String> + Send {
        move || Ok(Reply { length, body: Box::new(bytes) })
    }

    #[test]
    fn it_comes_whole_and_says_how_far_it_is() {
        let mut most = 0;
        let bytes = download(body(Some(4), b"abcd"), limits(5_000, 4), &mut |come| {
            assert!(come >= most);
            most = come;
            true
        });
        assert_eq!((bytes.unwrap(), most), (b"abcd".to_vec(), 4));
        assert_eq!(download(body(None, b"abcd"), limits(5_000, 9), &mut |_| true).unwrap(), b"abcd", "a length nobody gave is not missed");
    }

    #[test]
    fn more_than_the_most_is_refused_whether_it_was_announced_or_not() {
        for length in [Some(5), None, Some(2)] {
            let halt = download(body(length, b"abcde"), limits(5_000, 4), &mut |_| true).unwrap_err();
            assert_eq!(halt, Halt::Failed("The plugin package is too large.".into()), "{length:?}");
        }
    }

    #[test]
    fn a_body_shorter_than_announced_is_not_taken() {
        assert!(matches!(download(body(Some(9), b"abcde"), limits(5_000, 99), &mut |_| true), Err(Halt::Failed(_))));
    }

    #[test]
    fn one_that_goes_quiet_is_given_up_and_a_slow_one_is_not() {
        let (feed, fed) = channel();
        // Slower in all than the silence it is allowed.
        std::thread::spawn(move || {
            for _ in 0..8 {
                std::thread::sleep(Duration::from_millis(100));
                feed.send(b"ab".to_vec()).unwrap();
            }
        });
        let slow = download(move || Ok(Reply { length: Some(16), body: Box::new(Fed(fed)) }), limits(600, 99), &mut |_| true);
        assert_eq!(slow.unwrap().len(), 16);

        let (feed, fed) = channel();
        feed.send(b"ab".to_vec()).unwrap();
        let began = Instant::now();
        let quiet = download(move || Ok(Reply { length: None, body: Box::new(Fed(fed)) }), limits(150, 99), &mut |_| true);
        assert_eq!(quiet, Err(Halt::Failed("The plugin download stopped arriving.".into())));
        assert!(began.elapsed() < Duration::from_secs(4), "{:?}", began.elapsed());
        drop(feed);
    }

    #[test]
    fn it_can_be_left_while_nothing_answers() {
        let (hold, held) = channel::<()>();
        let mut looks = 0;
        let left = download(move || { let _ = held.recv(); Err("late".into()) }, limits(60_000, 9), &mut |_| {
            looks += 1;
            looks < 4
        });
        assert_eq!((left, looks), (Err(Halt::Left), 4));
        drop(hold);
    }

    #[test]
    fn why_it_did_not_open_is_said() {
        assert_eq!(download(|| Err("no such host".into()), limits(5_000, 9), &mut |_| true), Err(Halt::Failed("no such host".into())));
    }
}
