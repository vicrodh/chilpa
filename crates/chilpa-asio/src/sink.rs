//! A stream through an ASIO host process.
//!
//! `write` never waits on the host: frames go into a short local queue and
//! a writer thread hands them to the host's standard input, where the pipe
//! holds Chilpa back once the host's own queues are full. Orders that must
//! not overtake music written before them -- a flush, a pause, a drain --
//! travel through the same writer, after whatever it already took.

use chilpa_asio_host::protocol::{Order, Report, Word};
use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::sink::{AudioSink, SinkError};
use std::collections::VecDeque;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// Keeps the host from opening a console window of its own.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long a driver gets to load and start.
const OPEN_LIMIT: Duration = Duration::from_secs(10);
/// How long closing waits for the host before ending it.
const CLOSE_LIMIT: Duration = Duration::from_secs(2);
/// Music held on this side of the pipe, in seconds.
const LOCAL_SECONDS: f64 = 0.1;
/// The most music one message carries.
const PIECE: usize = 32 * 1024;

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

/// Starts a host and returns it with its pipes, its error output forwarded
/// to Chilpa's log.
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

struct Shared {
    local: Mutex<VecDeque<u8>>,
    room: usize,
    /// Frames the host holds, as it last said.
    host_held: AtomicU64,
    drained: AtomicBool,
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
}

enum Control {
    Order(Order),
    Wake,
}

pub struct AsioSink {
    format: StreamFormat,
    frame_bytes: usize,
    child: Option<Child>,
    shared: Arc<Shared>,
    control: Option<mpsc::Sender<Control>>,
}

impl AsioSink {
    pub fn open(host: &Path, clsid: &str, format: StreamFormat) -> Result<AsioSink, SinkError> {
        let word = word_of(format.sample_format).ok_or_else(|| {
            SinkError::Unsupported(chilpa_i18n::t("this ASIO output takes one-bit audio with the earliest sample first in memory"))
        })?;
        let mut child = spawn(host)?;
        let mut stdin = child.stdin.take().ok_or(SinkError::Closed)?;
        let stdout = child.stdout.take().ok_or(SinkError::Closed)?;
        Order::Open { clsid: clsid.to_string(), rate: format.sample_rate_hz, channels: format.channels, word }
            .write_to(&mut stdin)
            .map_err(|e| SinkError::Backend(e.to_string()))?;
        let frame_bytes = word.bytes() * usize::from(format.channels);
        let per_second = format.sample_rate_hz as f64 * frame_bytes as f64;
        let shared = Arc::new(Shared {
            local: Mutex::new(VecDeque::new()),
            room: ((per_second * LOCAL_SECONDS) as usize / frame_bytes).max(1) * frame_bytes,
            host_held: AtomicU64::new(0),
            drained: AtomicBool::new(false),
            failed: Mutex::new(None),
            closing: AtomicBool::new(false),
        });
        let (opened_tx, opened) = mpsc::channel();
        {
            let shared = shared.clone();
            std::thread::spawn(move || read_reports(stdout, shared, opened_tx));
        }
        let answer = opened.recv_timeout(OPEN_LIMIT);
        match answer {
            Ok(Ok(())) => {}
            Ok(Err(why)) => {
                let _ = child.wait();
                return Err(SinkError::Backend(why));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(SinkError::Timeout(OPEN_LIMIT));
            }
        }
        let (control, orders) = mpsc::channel();
        {
            let shared = shared.clone();
            std::thread::spawn(move || write_orders(stdin, orders, shared, frame_bytes));
        }
        Ok(AsioSink { format, frame_bytes, child: Some(child), shared, control: Some(control) })
    }

    fn send(&self, order: Order) -> Result<(), SinkError> {
        self.control.as_ref().ok_or(SinkError::Closed)?.send(Control::Order(order)).map_err(|_| SinkError::Closed)
    }
}

/// Reads the host's reports for as long as it runs.
fn read_reports(mut stdout: std::process::ChildStdout, shared: Arc<Shared>, opened: mpsc::Sender<Result<(), String>>) {
    let mut open = false;
    loop {
        match Report::read_from(&mut stdout) {
            Ok(Some(Report::Opened { .. })) => {
                open = true;
                let _ = opened.send(Ok(()));
            }
            Ok(Some(Report::Failed(why))) => {
                if open {
                    shared.fail(SinkError::Backend(why));
                } else {
                    let _ = opened.send(Err(why));
                }
            }
            Ok(Some(Report::Level { held, .. })) => shared.host_held.store(held, Ordering::Release),
            Ok(Some(Report::Drained)) => shared.drained.store(true, Ordering::Release),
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

/// Hands music and orders to the host in the order they were given.
fn write_orders(mut stdin: ChildStdin, orders: mpsc::Receiver<Control>, shared: Arc<Shared>, frame_bytes: usize) {
    let piece = (PIECE / frame_bytes).max(1) * frame_bytes;
    loop {
        // Orders first: one given after music this thread already took
        // still follows it on the pipe.
        loop {
            match orders.try_recv() {
                Ok(Control::Order(order)) => {
                    let close = order == Order::Close;
                    if order.write_to(&mut stdin).is_err() || close {
                        return;
                    }
                }
                Ok(Control::Wake) => {}
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }
        let music: Vec<u8> = match shared.local.lock() {
            Ok(mut local) => {
                let take = local.len().min(piece);
                local.drain(..take).collect()
            }
            Err(_) => return,
        };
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

impl AudioSink for AsioSink {
    fn format(&self) -> StreamFormat {
        self.format
    }

    fn write(&mut self, frames: &[u8]) -> Result<usize, SinkError> {
        if let Some(error) = self.shared.failure() {
            return Err(error);
        }
        if self.control.is_none() {
            return Err(SinkError::Closed);
        }
        let Ok(mut local) = self.shared.local.lock() else { return Err(SinkError::Closed) };
        let free = self.shared.room.saturating_sub(local.len()) / self.frame_bytes;
        let take = free.min(frames.len() / self.frame_bytes);
        local.extend(&frames[..take * self.frame_bytes]);
        drop(local);
        if take > 0 {
            if let Some(control) = &self.control {
                let _ = control.send(Control::Wake);
            }
        }
        Ok(take)
    }

    fn held(&self) -> u64 {
        let local = self.shared.local.lock().map(|l| l.len()).unwrap_or(0) / self.frame_bytes;
        local as u64 + self.shared.host_held.load(Ordering::Acquire)
    }

    fn flush(&mut self) -> Result<(), SinkError> {
        // Cleared here and then told: whatever the writer already took goes
        // down the pipe before the flush and is thrown away with it.
        if let Ok(mut local) = self.shared.local.lock() {
            local.clear();
            self.send(Order::Flush)?;
        }
        self.shared.host_held.store(0, Ordering::Release);
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) -> Result<(), SinkError> {
        self.send(Order::Pause(paused))
    }

    fn drain(&mut self, give_up: &dyn Fn() -> bool) -> Result<(), SinkError> {
        self.drain_observed(give_up, &|_| {})
    }

    fn drain_observed(&mut self, give_up: &dyn Fn() -> bool, held: &dyn Fn(u64)) -> Result<(), SinkError> {
        self.shared.drained.store(false, Ordering::Release);
        // Waits for the local queue to reach the pipe before asking, so the
        // drain follows all the music.
        let started = Instant::now();
        let limit = Duration::from_secs_f64(self.held() as f64 / f64::from(self.format.sample_rate_hz.max(1))) + Duration::from_secs(2);
        while self.shared.local.lock().map(|l| !l.is_empty()).unwrap_or(false) {
            if give_up() || started.elapsed() > limit {
                return Ok(());
            }
            if let Some(error) = self.shared.failure() {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.send(Order::Drain)?;
        loop {
            held(self.held());
            if self.shared.drained.load(Ordering::Acquire) || give_up() || started.elapsed() > limit {
                return Ok(());
            }
            if let Some(error) = self.shared.failure() {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn close(&mut self) -> Result<(), SinkError> {
        self.shared.closing.store(true, Ordering::Release);
        if let Ok(mut local) = self.shared.local.lock() {
            local.clear();
        }
        if let Some(control) = self.control.take() {
            let _ = control.send(Control::Order(Order::Close));
        }
        if let Some(mut child) = self.child.take() {
            let started = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if started.elapsed() < CLOSE_LIMIT => std::thread::sleep(Duration::from_millis(10)),
                    _ => {
                        // Our own child, ended by its handle.
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
        }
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
}
