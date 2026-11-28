//! A stream through an ASIO host process.
//!
//! `write` never waits on the host: frames go into a short local queue and
//! a writer thread hands them to the host's standard input. The host never
//! stops reading its pipe, so an order -- a pause, a flush, a drain, a
//! close -- reaches it as soon as it is sent. What keeps the host from
//! holding too much is this side: it sends only while the music it sent and
//! the host has not played stays under a budget, counted from the host's
//! own reports of what it read off the pipe and what it still holds.

use chilpa_asio_host::protocol::{Order, Report, Word};
use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::sink::{AudioSink, SinkError};
use std::collections::VecDeque;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// Keeps the host from opening a console window of its own.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long a driver gets to load and start.
const OPEN_LIMIT: Duration = Duration::from_secs(10);
/// How long a host gets to end once told to.
pub(crate) const END_LIMIT: Duration = Duration::from_secs(2);
/// Music held between this side and the host, in seconds.
const LOCAL_SECONDS: f64 = 0.1;
const HOST_SECONDS: f64 = 0.2;
/// Beyond the driver's own halves, what the host may hold so that a half
/// is always ready before the switch that asks for it.
const HOST_MARGIN_SECONDS: f64 = 0.05;
/// The music one message carries, in seconds.
const PIECE_SECONDS: f64 = 0.01;

/// The word the host is told, for a format the core writes.
pub fn word_of(format: SampleFormat) -> Option<Word> {
    Some(match format {
        SampleFormat::S16 => Word::S16,
        SampleFormat::S24Packed => Word::S24Packed,
        SampleFormat::S24In32 => Word::S24In32,
        SampleFormat::S32 => Word::S32,
        SampleFormat::F32 => Word::F32,
        SampleFormat::DsdU32Be => Word::DsdU32Be,
        SampleFormat::DsdU32Le => return None,
    })
}

/// Starts a host with its pipes, its error output forwarded to Chilpa's log.
pub fn spawn(host: &Path) -> Result<Child, SinkError> {
    let mut child = Command::new(host)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| SinkError::Backend(chilpa_i18n::t_args("the ASIO host would not start: {}", &[&e.to_string()])))?;
    if let Some(stderr) = child.stderr.take() {
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
                eprintln!("{line}");
            }
        });
    }
    Ok(child)
}

/// Waits for our own child to end, and ends it by its handle past the limit.
pub fn end(child: &mut Child, limit: Duration) {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
        }
    }
}

/// The music sent and not heard, in frames, and the most there may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Frames in the local queue.
    pub local: u64,
    /// Frames handed to the pipe since the stream opened.
    pub sent: u64,
    /// Frames the host has read off the pipe, as it last said.
    pub received: u64,
    /// Frames handed to the pipe when the last flush was sent: everything
    /// before that is thrown away by the host when it gets there.
    pub sent_at_flush: u64,
    /// Frames the host holds, as it last said after the last flush.
    pub host: u64,
}

impl Budget {
    /// Frames on their way through the pipe that will still be played.
    pub fn in_pipe(&self) -> u64 {
        self.sent.saturating_sub(self.received.max(self.sent_at_flush))
    }

    /// What has been written and not heard yet.
    pub fn held(&self) -> u64 {
        self.local + self.in_pipe() + self.host
    }

    /// Frames past the local queue that may be sent to the host now.
    pub fn sendable(&self, host_room: u64) -> u64 {
        host_room.saturating_sub(self.in_pipe() + self.host)
    }
}

struct Shared {
    local: Mutex<VecDeque<u8>>,
    /// The most bytes the local queue holds.
    room: usize,
    sent: AtomicU64,
    received: AtomicU64,
    sent_at_flush: AtomicU64,
    host_held: AtomicU64,
    /// Flushes sent, and the count the host has reported carrying out.
    flushes_sent: AtomicU32,
    drains_sent: AtomicU32,
    drained: AtomicU32,
    failed: Mutex<Option<SinkError>>,
    closing: AtomicBool,
}

impl Shared {
    fn fail(&self, error: SinkError) {
        if let Ok(mut failed) = self.failed.lock() {
            failed.get_or_insert(error);
        }
    }

    fn failure(&self) -> Option<SinkError> {
        self.failed.lock().ok().and_then(|f| f.clone())
    }

    fn budget(&self, frame_bytes: usize) -> Budget {
        Budget {
            local: (self.local.lock().map(|l| l.len()).unwrap_or(0) / frame_bytes.max(1)) as u64,
            sent: self.sent.load(Ordering::Acquire),
            received: self.received.load(Ordering::Acquire),
            sent_at_flush: self.sent_at_flush.load(Ordering::Acquire),
            host: self.host_held.load(Ordering::Acquire),
        }
    }
}

enum Control {
    Order(Order),
    Wake,
}

/// One running host and the threads that talk to it.
struct Connection {
    child: Child,
    shared: Arc<Shared>,
    control: mpsc::Sender<Control>,
}

impl Connection {
    fn open(host: &Path, clsid: &str, format: StreamFormat, word: Word) -> Result<Connection, SinkError> {
        let mut child = spawn(host)?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            end(&mut child, END_LIMIT);
            return Err(SinkError::Closed);
        };
        let opening = Order::Open { clsid: clsid.to_string(), rate: format.sample_rate_hz, channels: format.channels, word };
        if let Err(e) = opening.write_to(&mut stdin) {
            end(&mut child, END_LIMIT);
            return Err(SinkError::Backend(e.to_string()));
        }
        let frame_bytes = word.bytes() * usize::from(format.channels);
        let per_second = f64::from(format.sample_rate_hz) * frame_bytes as f64;
        let shared = Arc::new(Shared {
            local: Mutex::new(VecDeque::new()),
            room: ((per_second * LOCAL_SECONDS) as usize / frame_bytes).max(1) * frame_bytes,
            sent: AtomicU64::new(0),
            received: AtomicU64::new(0),
            sent_at_flush: AtomicU64::new(0),
            host_held: AtomicU64::new(0),
            flushes_sent: AtomicU32::new(0),
            drains_sent: AtomicU32::new(0),
            drained: AtomicU32::new(0),
            failed: Mutex::new(None),
            closing: AtomicBool::new(false),
        });
        let (opened_tx, opened) = mpsc::channel();
        {
            let shared = shared.clone();
            std::thread::spawn(move || read_reports(stdout, shared, opened_tx));
        }
        let buffer = match opened.recv_timeout(OPEN_LIMIT) {
            Ok(Ok(buffer)) => u64::from(buffer),
            Ok(Err(why)) => {
                end(&mut child, END_LIMIT);
                return Err(SinkError::Backend(why));
            }
            Err(_) => {
                end(&mut child, Duration::ZERO);
                return Err(SinkError::Timeout(OPEN_LIMIT));
            }
        };
        let host_room = host_room(f64::from(format.sample_rate_hz), buffer);
        let piece = ((f64::from(format.sample_rate_hz) * PIECE_SECONDS) as usize).max(1) * frame_bytes;
        let (control, orders) = mpsc::channel();
        {
            let shared = shared.clone();
            std::thread::spawn(move || write_orders(stdin, orders, shared, frame_bytes, piece, host_room));
        }
        Ok(Connection { child, shared, control })
    }

    fn send(&self, order: Order) -> Result<(), SinkError> {
        self.control.send(Control::Order(order)).map_err(|_| SinkError::Closed)
    }

    /// Tells the host to end, and makes sure it does. The local queue is
    /// emptied after, so a writer stuck on the pipe never keeps this
    /// waiting on its lock.
    fn close(mut self) {
        self.shared.closing.store(true, Ordering::Release);
        let _ = self.control.send(Control::Order(Order::Close));
        end(&mut self.child, END_LIMIT);
        if let Ok(mut local) = self.shared.local.try_lock() {
            local.clear();
        }
    }
}

/// Reads the host's reports for as long as it runs.
/// What the host may hold, in frames: a fifth of a second, or enough for
/// the half playing, the next one and a queued one with a margin when the
/// driver's halves are long.
fn host_room(rate: f64, buffer: u64) -> u64 {
    let floor = (rate * HOST_SECONDS) as u64;
    let halves = 3 * buffer + (rate * HOST_MARGIN_SECONDS) as u64;
    floor.max(halves).max(1)
}

fn read_reports(mut stdout: std::process::ChildStdout, shared: Arc<Shared>, opened: mpsc::Sender<Result<u32, String>>) {
    let mut open = false;
    loop {
        match Report::read_from(&mut stdout) {
            Ok(Some(Report::Opened { buffer })) => {
                open = true;
                let _ = opened.send(Ok(buffer));
            }
            Ok(Some(Report::Failed(why))) => {
                if open {
                    shared.fail(SinkError::Backend(why));
                } else {
                    let _ = opened.send(Err(why));
                }
            }
            Ok(Some(Report::Level { held, received, flushes, .. })) => {
                shared.received.fetch_max(received, Ordering::AcqRel);
                // What it held before the last flush is not held any more.
                // Under the local queue's lock, which `flush` holds while it
                // counts the flush and empties this: a report read before
                // the flush is never stored after it.
                if let Ok(_local) = shared.local.lock() {
                    if flushes >= shared.flushes_sent.load(Ordering::Acquire) {
                        shared.host_held.store(held, Ordering::Release);
                    }
                }
            }
            Ok(Some(Report::Drained { drains })) => {
                shared.drained.fetch_max(drains, Ordering::AcqRel);
            }
            Ok(Some(Report::Lost(why))) => {
                eprintln!("asio: the stream was lost: {why}");
                shared.fail(SinkError::DeviceLost);
            }
            Ok(Some(Report::Caps(_))) => {}
            Ok(None) | Err(_) => {
                if !open {
                    let _ = opened.send(Err(chilpa_i18n::t("the ASIO host stopped before the stream opened")));
                } else if !shared.closing.load(Ordering::Acquire) {
                    shared.fail(SinkError::Backend(chilpa_i18n::t("the ASIO host stopped")));
                }
                return;
            }
        }
    }
}

/// Hands music and orders to the host in the order they were given, music
/// only while the host has room for it.
fn write_orders(
    mut stdin: ChildStdin,
    orders: mpsc::Receiver<Control>,
    shared: Arc<Shared>,
    frame_bytes: usize,
    piece: usize,
    host_room: u64,
) {
    loop {
        let sendable = shared.budget(frame_bytes).sendable(host_room) as usize * frame_bytes;
        // Orders are collected under the queue's lock, where a flush is
        // given, so music written after a flush is never taken before it;
        // they are written to the pipe after it is let go, so a host that
        // stopped reading never holds the lock and everything waiting on it.
        let mut pending = Vec::new();
        let mut disconnected = false;
        let music: Vec<u8> = match shared.local.lock() {
            Ok(mut local) => {
                loop {
                    match orders.try_recv() {
                        Ok(Control::Order(order)) => pending.push(order),
                        Ok(Control::Wake) => {}
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                let close = pending.iter().any(|o| *o == Order::Close);
                let take = if close || disconnected { 0 } else { local.len().min(piece).min(sendable) };
                let music: Vec<u8> = local.drain(..take).collect();
                // Counted under the queue's lock, so `held` never sees it in
                // neither place.
                shared.sent.fetch_add((music.len() / frame_bytes) as u64, Ordering::AcqRel);
                music
            }
            Err(_) => return,
        };
        for order in pending {
            let close = order == Order::Close;
            if order.write_to(&mut stdin).is_err() || close {
                return;
            }
        }
        if disconnected {
            return;
        }
        if music.is_empty() {
            match orders.recv_timeout(Duration::from_millis(5)) {
                Ok(Control::Order(order)) => {
                    let close = order == Order::Close;
                    if order.write_to(&mut stdin).is_err() || close {
                        return;
                    }
                }
                Ok(Control::Wake) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            continue;
        }
        if Order::Data(music).write_to(&mut stdin).is_err() {
            if !shared.closing.load(Ordering::Acquire) {
                shared.fail(SinkError::Backend(chilpa_i18n::t("the ASIO host stopped")));
            }
            return;
        }
        let _ = stdin.flush();
    }
}

pub struct AsioSink {
    host: PathBuf,
    clsid: String,
    format: StreamFormat,
    word: Word,
    frame_bytes: usize,
    connection: Option<Connection>,
    /// Let go of the device in a long pause; taken again on `wake` or on
    /// the next write.
    suspended: bool,
    paused: bool,
}

impl AsioSink {
    pub fn open(host: &Path, clsid: &str, format: StreamFormat) -> Result<AsioSink, SinkError> {
        let word = word_of(format.sample_format).ok_or_else(|| {
            SinkError::Unsupported(chilpa_i18n::t("this ASIO output takes one-bit audio with the earliest sample first in memory"))
        })?;
        let connection = Connection::open(host, clsid, format, word)?;
        Ok(AsioSink {
            host: host.to_path_buf(),
            clsid: clsid.to_string(),
            format,
            word,
            frame_bytes: word.bytes() * usize::from(format.channels),
            connection: Some(connection),
            suspended: false,
            paused: false,
        })
    }

    fn connection(&self) -> Result<&Connection, SinkError> {
        self.connection.as_ref().ok_or(SinkError::Closed)
    }

    fn reopen(&mut self) -> Result<(), SinkError> {
        let connection = Connection::open(&self.host, &self.clsid, self.format, self.word)?;
        if self.paused {
            connection.send(Order::Pause(true))?;
        }
        self.connection = Some(connection);
        self.suspended = false;
        Ok(())
    }
}

impl AudioSink for AsioSink {
    fn format(&self) -> StreamFormat {
        self.format
    }

    fn write(&mut self, frames: &[u8]) -> Result<usize, SinkError> {
        if self.suspended {
            self.reopen()?;
        }
        let connection = self.connection()?;
        if let Some(error) = connection.shared.failure() {
            return Err(error);
        }
        let shared = &connection.shared;
        let Ok(mut local) = shared.local.lock() else { return Err(SinkError::Closed) };
        let free = shared.room.saturating_sub(local.len()) / self.frame_bytes;
        let take = free.min(frames.len() / self.frame_bytes);
        local.extend(&frames[..take * self.frame_bytes]);
        drop(local);
        if take > 0 {
            let _ = connection.control.send(Control::Wake);
        }
        Ok(take)
    }

    fn held(&self) -> u64 {
        self.connection.as_ref().map_or(0, |c| c.shared.budget(self.frame_bytes).held())
    }

    fn flush(&mut self) -> Result<(), SinkError> {
        let Some(connection) = self.connection.as_ref() else { return Ok(()) };
        let shared = &connection.shared;
        // Under the queue's lock: the writer counts what it takes under it
        // too, so everything sent before this flush is behind it on the pipe.
        if let Ok(mut local) = shared.local.lock() {
            local.clear();
            shared.sent_at_flush.store(shared.sent.load(Ordering::Acquire), Ordering::Release);
            shared.flushes_sent.fetch_add(1, Ordering::AcqRel);
            shared.host_held.store(0, Ordering::Release);
            connection.send(Order::Flush)?;
        }
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) -> Result<(), SinkError> {
        self.paused = paused;
        match &self.connection {
            Some(connection) => connection.send(Order::Pause(paused)),
            None => Ok(()),
        }
    }

    fn drain(&mut self, give_up: &dyn Fn() -> bool) -> Result<(), SinkError> {
        self.drain_observed(give_up, &|_| {})
    }

    fn drain_observed(&mut self, give_up: &dyn Fn() -> bool, held: &dyn Fn(u64)) -> Result<(), SinkError> {
        let Some(connection) = self.connection.as_ref() else { return Ok(()) };
        let shared = connection.shared.clone();
        let started = Instant::now();
        let limit = Duration::from_secs_f64(self.held() as f64 / f64::from(self.format.sample_rate_hz.max(1))) + Duration::from_secs(2);
        // The local queue reaches the pipe first, so the drain follows all
        // the music.
        while shared.local.lock().map(|l| !l.is_empty()).unwrap_or(false) {
            held(self.held());
            if give_up() || started.elapsed() > limit {
                return Ok(());
            }
            if let Some(error) = shared.failure() {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let asked = shared.drains_sent.fetch_add(1, Ordering::AcqRel) + 1;
        connection.send(Order::Drain)?;
        loop {
            held(self.held());
            if shared.drained.load(Ordering::Acquire) >= asked || give_up() || started.elapsed() > limit {
                return Ok(());
            }
            if let Some(error) = shared.failure() {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn suspend(&mut self) -> Result<(), SinkError> {
        if let Some(connection) = self.connection.take() {
            connection.close();
        }
        self.suspended = true;
        Ok(())
    }

    fn wake(&mut self) -> Result<(), SinkError> {
        if self.suspended {
            self.reopen()?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), SinkError> {
        if let Some(connection) = self.connection.take() {
            connection.close();
        }
        self.suspended = false;
        Ok(())
    }
}

impl Drop for AsioSink {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_the_core_writes_has_its_word_but_little_endian_dsd() {
        assert_eq!(word_of(SampleFormat::DsdU32Be), Some(Word::DsdU32Be));
        assert_eq!(word_of(SampleFormat::DsdU32Le), None, "its bytes are reversed in memory; the host takes them in time order");
        assert_eq!(word_of(SampleFormat::S24Packed), Some(Word::S24Packed));
        for format in [SampleFormat::S16, SampleFormat::S24In32, SampleFormat::S32, SampleFormat::F32] {
            assert_eq!(word_of(format).map(|w| w.bytes()), Some(format.bytes()), "{format:?}");
        }
    }

    #[test]
    fn what_is_held_counts_the_queue_the_pipe_and_the_host() {
        let budget = Budget { local: 100, sent: 1000, received: 900, sent_at_flush: 0, host: 400 };
        assert_eq!(budget.in_pipe(), 100);
        assert_eq!(budget.held(), 600);
    }

    #[test]
    fn music_sent_before_a_flush_is_not_held_once_flushed() {
        // 300 frames were in the pipe when the flush went: the host throws
        // them away when it reaches the flush, so they are not held.
        let budget = Budget { local: 0, sent: 1000, received: 700, sent_at_flush: 1000, host: 0 };
        assert_eq!(budget.in_pipe(), 0);
        assert_eq!(budget.held(), 0);
        let after = Budget { sent: 1200, ..budget };
        assert_eq!(after.in_pipe(), 200, "only what went after the flush");
    }

    #[test]
    fn the_host_s_room_follows_long_driver_halves() {
        assert_eq!(host_room(44_100.0, 512), 8_820, "short halves: a fifth of a second");
        // 4096-frame halves (93 ms at 44.1 kHz): the playing half, the next
        // and a queued one, with 50 ms more.
        assert_eq!(host_room(44_100.0, 4_096), 3 * 4_096 + 2_205);
        assert_eq!(host_room(88_200.0, 1_764), 17_640, "the Macaron in DSD64: 20 ms halves");
    }

    #[test]
    fn nothing_more_is_sent_than_the_host_has_room_for() {
        let full = Budget { local: 50, sent: 1000, received: 800, sent_at_flush: 0, host: 300 };
        assert_eq!(full.sendable(500), 0, "a paused host that plays nothing gets nothing more");
        let room = Budget { host: 100, ..full };
        assert_eq!(room.sendable(500), 200);
    }
}
