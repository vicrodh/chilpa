//! Playing through a Windows endpoint.
//!
//! One thread owns every COM object of a stream, as QBZ's render thread does
//! (`qbz-audio/src/wasapi_direct.rs`): the interfaces are not `Send`, the
//! sink has to be, and the thread that waits on the device's event is the
//! one that should hold it. The writer and that thread meet in a ring of
//! bytes with a limit, so a write takes what fits and says how much, and
//! the player waits when the ring is full instead of anything blocking on
//! the device.
//!
//! Shared mode opens the stream at the track's own format with
//! `AUTOCONVERTPCM`: Windows converts it to the mixer's rate and format,
//! which is the conversion shared mode means and the reason it is never
//! called bit-perfect. Exclusive mode gives the device to this stream and
//! passes the samples through: the format is the one the driver said yes to
//! when it was asked (`read::caps`), described the same way, and there is no
//! fallback to shared if it will not open. Chilpa hands over integers as they
//! are and no integer passes through a float on this side.
//!
//! Exclusive is QBZ's render thread (`wasapi_direct.rs:571-929`) on this
//! ring: the device's smallest period, rounded up to 128 bytes, and a fresh
//! client if the driver still says it is not aligned; a whole period written
//! on each event, padded with silence when the ring runs short; the buffer
//! filled with music before `Start`; `Stop` and `Reset` on a seek, keeping
//! the device.
//!
//! What QBZ learned that applies here: every wait has a limit (an event
//! timeout of 8 periods or 200 ms, never 2: that gave 10 % false timeouts),
//! the device is started only once something is in it, `Stop` is not
//! leaving, and a client that failed is never initialized again.

use crate::one_bit;
use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::sink::{AudioSink, SinkError};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HRESULT, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_E_DEVICE_INVALIDATED,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_BUFFER_TOO_LARGE, AUDCLNT_E_DEVICE_IN_USE,
    AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AUDCLNT_E_SERVICE_NOT_RUNNING, AUDCLNT_E_UNSUPPORTED_FORMAT,
    AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    WAVEFORMATEXTENSIBLE_0,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, ResetEvent, WaitForSingleObject,
};

/// The buffer asked of Windows in shared mode: 100 ms, in its 100 ns units.
/// The mixer runs on its own period whatever this says; this is how much
/// may sit queued in front of it.
const SHARED_BUFFER_HNS: i64 = 1_000_000;
/// How long `open` waits for the thread to say whether the device opened.
const OPEN_LIMIT: Duration = Duration::from_secs(5);
/// The longest the thread sleeps without looking at its orders.
const IDLE_WAIT_MS: u32 = 200;
/// How often a stopped device's thread looks for music to start with.
const STOPPED_WAIT_MS: u32 = 10;
/// The longest closing waits for the device's thread before letting it go.
const RELEASE_LIMIT: Duration = Duration::from_secs(1);

/// What the writer and the device's thread share.
struct Shared {
    /// Bytes written and not yet handed to Windows, whole frames only.
    ring: Mutex<VecDeque<u8>>,
    /// The most the ring holds, in bytes: a quarter of a second.
    room: usize,
    /// Frames Windows holds and has not played, as last read.
    padding: AtomicU64,
    paused: AtomicBool,
    /// Throw away what Windows' buffer holds. Set and read under the ring's
    /// lock, so new music written after a seek is never handed over before
    /// the old is thrown away and then thrown away with it.
    flush: AtomicBool,
    /// Why the stream cannot go on, once it cannot.
    failed: Mutex<Option<SinkError>>,
    /// A drain is waiting: an exclusive stream that never filled its first
    /// period starts with what it has, padded.
    draining: AtomicBool,
    /// The track being written is DSD in PCM words: a gap is filled with DSD
    /// silence under valid markers, never with zeros.
    dop: AtomicBool,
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

/// A stream to a Windows endpoint.
pub struct WasapiSink {
    id: String,
    stream: StreamFormat,
    exclusive: bool,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Tells this sink's current thread to leave. Each thread gets its own,
    /// so one let go of after a timeout never comes back to feed the ring
    /// beside its replacement.
    leave: Arc<AtomicBool>,
    /// Whether the device was let go in a long pause.
    suspended: bool,
}

impl WasapiSink {
    /// Opens that endpoint for that format, exclusive or through Windows'
    /// mixer. An exclusive stream that will not open says why; it is never
    /// opened shared in its place.
    pub fn open(id: &str, stream: StreamFormat, exclusive: bool) -> Result<Self, SinkError> {
        if stream.sample_format.is_dsd() {
            return Err(SinkError::Unsupported(chilpa_i18n::t("Windows' outputs take PCM, not native DSD")));
        }
        let frames = (stream.sample_rate_hz as usize / 4).max(4_096);
        let shared = Arc::new(Shared {
            ring: Mutex::new(VecDeque::with_capacity(frames * stream.frame_bytes())),
            room: frames * stream.frame_bytes(),
            padding: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            flush: AtomicBool::new(false),
            failed: Mutex::new(None),
            draining: AtomicBool::new(false),
            dop: AtomicBool::new(false),
        });
        let leave = Arc::new(AtomicBool::new(true));
        let mut sink = WasapiSink { id: id.to_string(), stream, exclusive, shared, thread: None, leave, suspended: false };
        sink.take()?;
        Ok(sink)
    }

    /// Starts the device's thread and waits for it to say the device opened.
    fn take(&mut self) -> Result<(), SinkError> {
        let (said, told) = mpsc::channel();
        let (id, stream, exclusive, shared) = (self.id.clone(), self.stream, self.exclusive, self.shared.clone());
        if let Ok(mut failed) = shared.failed.lock() {
            *failed = None;
        }
        self.leave = Arc::new(AtomicBool::new(false));
        let leave = self.leave.clone();
        let thread = std::thread::Builder::new()
            .name("chilpa-wasapi".into())
            .spawn(move || render(&id, stream, exclusive, &shared, &leave, &said))
            .map_err(|e| SinkError::Backend(e.to_string()))?;
        match told.recv_timeout(OPEN_LIMIT) {
            Ok(Ok(())) => {
                self.thread = Some(thread);
                Ok(())
            }
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                // A device that does not answer is let go of, not waited on:
                // the thread ends on its own once it gets anywhere.
                self.leave.store(true, Ordering::SeqCst);
                Err(SinkError::Timeout(OPEN_LIMIT))
            }
        }
    }

    /// Ends the device's thread, which stops the device and lets it go.
    ///
    /// The thread looks at its orders at least every 200 ms, so it is
    /// normally gone well inside the limit. A driver stuck inside a call is
    /// not waited on past it: closing never waits for the device to answer
    /// (the contract of `close`), and the thread is let go to end on its own.
    fn release(&mut self) {
        self.leave.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let limit = Instant::now() + RELEASE_LIMIT;
            while !thread.is_finished() && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(5));
            }
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }

    fn frame_bytes(&self) -> usize {
        self.stream.frame_bytes().max(1)
    }
}

impl AudioSink for WasapiSink {
    fn format(&self) -> StreamFormat {
        self.stream
    }

    fn write(&mut self, frames: &[u8]) -> Result<usize, SinkError> {
        if let Some(error) = self.shared.failure() {
            return Err(error);
        }
        if self.thread.is_none() {
            return Err(SinkError::Closed);
        }
        let frame_bytes = self.frame_bytes();
        let Ok(mut ring) = self.shared.ring.lock() else { return Err(SinkError::Closed) };
        let free = self.shared.room.saturating_sub(ring.len()) / frame_bytes;
        let take = free.min(frames.len() / frame_bytes);
        ring.extend(&frames[..take * frame_bytes]);
        Ok(take)
    }

    fn set_dop(&mut self, dop: bool) {
        self.shared.dop.store(dop, Ordering::SeqCst);
    }

    fn held(&self) -> u64 {
        let queued = self.shared.ring.lock().map(|r| r.len()).unwrap_or(0) / self.frame_bytes();
        queued as u64 + self.shared.padding.load(Ordering::SeqCst)
    }

    fn flush(&mut self) -> Result<(), SinkError> {
        // All under the ring's lock: the thread reads the order under it
        // too, so it either hands over old music before this or throws away
        // Windows' buffer before it hands over anything new.
        if let Ok(mut ring) = self.shared.ring.lock() {
            ring.clear();
            self.shared.flush.store(true, Ordering::SeqCst);
            self.shared.padding.store(0, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Waits for Windows to play what is queued: the ring and its own buffer,
    /// a third of a second at most, and a second more before giving up on a
    /// device that stopped taking it.
    fn drain(&mut self, give_up: &dyn Fn() -> bool) -> Result<(), SinkError> {
        let limit = Instant::now() + Duration::from_millis(1_350);
        self.shared.draining.store(true, Ordering::SeqCst);
        let mut outcome = Ok(());
        while Instant::now() < limit && !give_up() {
            if let Some(error) = self.shared.failure() {
                outcome = Err(error);
                break;
            }
            if self.held() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.shared.draining.store(false, Ordering::SeqCst);
        outcome
    }

    fn set_paused(&mut self, paused: bool) -> Result<(), SinkError> {
        // The thread stops the device and keeps what it holds, so a pause is
        // not heard as the last of the music played out first.
        self.shared.paused.store(paused, Ordering::SeqCst);
        Ok(())
    }

    fn suspend(&mut self) -> Result<(), SinkError> {
        if let Ok(mut ring) = self.shared.ring.lock() {
            ring.clear();
        }
        self.release();
        self.shared.padding.store(0, Ordering::SeqCst);
        self.suspended = true;
        Ok(())
    }

    fn wake(&mut self) -> Result<(), SinkError> {
        if !self.suspended {
            return Ok(());
        }
        self.take()?;
        self.suspended = false;
        Ok(())
    }

    fn close(&mut self) -> Result<(), SinkError> {
        self.release();
        Ok(())
    }
}

impl Drop for WasapiSink {
    fn drop(&mut self) {
        // Whatever path got here, the device goes back.
        self.release();
    }
}

/// What a failed call means for whoever plays: a device that went away is
/// not a format it refused, and neither is the end of a track.
fn error_of(what: &str, code: HRESULT) -> SinkError {
    // ERROR_NOT_FOUND as an HRESULT: the endpoint is not there any more,
    // whether finding it or activating it said so.
    const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
    if code == AUDCLNT_E_DEVICE_INVALIDATED || code == AUDCLNT_E_SERVICE_NOT_RUNNING || code == NOT_FOUND {
        SinkError::DeviceLost
    } else if code == AUDCLNT_E_DEVICE_IN_USE || code == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED {
        SinkError::Busy(chilpa_i18n::t("another program has this output to itself"))
    } else if code == AUDCLNT_E_UNSUPPORTED_FORMAT {
        SinkError::Unsupported(chilpa_i18n::t("Windows would not take this format on this output"))
    } else {
        SinkError::Backend(chilpa_i18n::t_args("Windows audio failed at {} ({})", &[what, &format!("0x{:08X}", code.0)]))
    }
}

/// The format description of a stream, as Windows takes it.
///
/// Extensible, because anything above 16 bits or two channels has to be,
/// with the word and the valid bits apart: `S24In32` and `S24Packed` carry
/// the same 24 bits and are different formats to a driver.
pub(crate) fn wave_format(stream: StreamFormat) -> WAVEFORMATEXTENSIBLE {
    let (valid, container, float) = match stream.sample_format {
        SampleFormat::S16 => (16, 16, false),
        SampleFormat::S24Packed => (24, 24, false),
        SampleFormat::S24In32 => (24, 32, false),
        SampleFormat::S32 => (32, 32, false),
        SampleFormat::F32 => (32, 32, true),
        // Refused before this is reached.
        SampleFormat::DsdU32Be | SampleFormat::DsdU32Le => (32, 32, false),
    };
    let channels = stream.channels.max(1);
    let block_align = channels * container / 8;
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: channels,
            nSamplesPerSec: stream.sample_rate_hz,
            nAvgBytesPerSec: stream.sample_rate_hz * u32::from(block_align),
            nBlockAlign: block_align,
            wBitsPerSample: container,
            cbSize: (std::mem::size_of::<WAVEFORMATEXTENSIBLE>() - std::mem::size_of::<WAVEFORMATEX>()) as u16,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: valid },
        dwChannelMask: match channels {
            1 => 0x4, // front centre
            2 => 0x3, // front left and front right
            _ => 0,   // Windows' own order for the count
        },
        SubFormat: if float { KSDATAFORMAT_SUBTYPE_IEEE_FLOAT } else { KSDATAFORMAT_SUBTYPE_PCM },
    }
}

/// COM for this thread, undone when it ends.
struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// An event handle, closed when it goes.
struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The thread's "Pro Audio" scheduling, given back when it ends.
struct Priority(HANDLE);

impl Drop for Priority {
    fn drop(&mut self) {
        let _ = unsafe { AvRevertMmThreadCharacteristics(self.0) };
    }
}

/// The device's thread: opens the stream, says whether it opened, then feeds
/// Windows from the ring until it is told to leave.
fn render(id: &str, stream: StreamFormat, exclusive: bool, shared: &Shared, leave: &AtomicBool, said: &mpsc::Sender<Result<(), SinkError>>) {
    let opened = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if opened.is_err() {
        let _ = said.send(Err(error_of("CoInitializeEx", opened)));
        return;
    }
    let _com = Apartment;
    // Best effort, as in QBZ: without it the thread still plays, at the
    // scheduler's ordinary priority.
    let mut task = 0u32;
    let _priority = unsafe { AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut task) }.ok().map(Priority);
    let stream_open = match open_stream(id, stream, exclusive) {
        Ok(open) => open,
        Err(error) => {
            let _ = said.send(Err(error));
            return;
        }
    };
    let _ = said.send(Ok(()));
    let fed = if exclusive { feed_exclusive(&stream_open, stream, shared, leave) } else { feed(&stream_open, stream, shared, leave) };
    if let Err(error) = fed {
        shared.fail(error);
    }
    let _ = unsafe { stream_open.client.Stop() };
}

/// A stream that opened.
struct Open {
    client: IAudioClient,
    render: IAudioRenderClient,
    event: Event,
    /// Frames Windows' buffer holds; in exclusive mode, one period.
    buffer: u32,
    /// The device's period in exclusive mode, in milliseconds.
    period_ms: u32,
}

/// 100 ns units to frames, rounded to the nearest (QBZ `hns_to_frames`).
fn hns_to_frames(hns: i64, rate: u32) -> u32 {
    ((hns as f64 * f64::from(rate) / 10_000_000.0) + 0.5) as u32
}

/// Frames to 100 ns units, rounded to the nearest (QBZ `frames_to_hns`).
fn frames_to_hns(frames: u32, rate: u32) -> i64 {
    ((f64::from(frames) * 10_000_000.0 / f64::from(rate)) + 0.5) as i64
}

/// A period rounded up to a whole number of 128-byte blocks (QBZ
/// `aligned_period_hns`). Asking aligned is what keeps
/// `AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED` from firing at all; the retry stays
/// for the Intel HDA parts that still need it.
fn aligned_period_hns(requested_hns: i64, rate: u32, block_align: u16) -> i64 {
    let frames = hns_to_frames(requested_hns, rate).max(1);
    let bytes = u64::from(frames) * u64::from(block_align);
    let aligned_frames = (bytes.div_ceil(128) * 128 / u64::from(block_align)) as u32;
    frames_to_hns(aligned_frames, rate)
}

fn open_stream(id: &str, stream: StreamFormat, exclusive: bool) -> Result<Open, SinkError> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|e| error_of("MMDeviceEnumerator", e.code()))?;
    let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    let device = unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) }.map_err(|e| error_of("GetDevice", e.code()))?;
    let mut client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| error_of("Activate", e.code()))?;
    let format = wave_format(stream);
    let mut period_ms = 0;
    if exclusive {
        let (mut default_hns, mut minimum_hns) = (0i64, 0i64);
        unsafe { client.GetDevicePeriod(Some(&mut default_hns), Some(&mut minimum_hns)) }
            .map_err(|e| error_of("GetDevicePeriod", e.code()))?;
        let mut period = aligned_period_hns(minimum_hns.max(1), stream.sample_rate_hz, format.Format.nBlockAlign);
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        let first = unsafe { client.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, flags, period, period, &format.Format, None) };
        if let Err(error) = first {
            if error.code() != AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
                return Err(error_of("Initialize", error.code()));
            }
            // The size the driver wants, and a new client to ask with: one
            // that failed `Initialize` cannot be initialized again.
            let frames = unsafe { client.GetBufferSize() }.map_err(|e| error_of("GetBufferSize", e.code()))?;
            period = frames_to_hns(frames, stream.sample_rate_hz);
            client = unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| error_of("Activate", e.code()))?;
            unsafe { client.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, flags, period, period, &format.Format, None) }
                .map_err(|e| error_of("Initialize", e.code()))?;
        }
        period_ms = (period / 10_000).max(1) as u32;
    } else {
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SHARED_BUFFER_HNS, 0, &format.Format, None) }
            .map_err(|e| error_of("Initialize", e.code()))?;
    }
    let event = Event(unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.map_err(|e| error_of("CreateEvent", e.code()))?);
    unsafe { client.SetEventHandle(event.0) }.map_err(|e| error_of("SetEventHandle", e.code()))?;
    let buffer = unsafe { client.GetBufferSize() }.map_err(|e| error_of("GetBufferSize", e.code()))?;
    let render: IAudioRenderClient = unsafe { client.GetService() }.map_err(|e| error_of("GetService", e.code()))?;
    Ok(Open { client, render, event, buffer, period_ms })
}

/// Whether a stopped device starts now: when it is not paused and Windows'
/// buffer holds something. Not "when something was just handed over": a
/// resume that finds the buffer full from the pause hands nothing, and
/// waiting for a hand-over left the device stopped for good.
fn starts_now(paused: bool, running: bool, held_by_windows: u32) -> bool {
    !paused && !running && held_by_windows > 0
}

/// Hands Windows what the ring holds, as Windows makes room for it.
fn feed(open: &Open, stream: StreamFormat, shared: &Shared, leave: &AtomicBool) -> Result<(), SinkError> {
    let frame_bytes = stream.frame_bytes().max(1);
    let mut running = false;
    while !leave.load(Ordering::SeqCst) {
        let paused = shared.paused.load(Ordering::SeqCst);
        if paused && running {
            unsafe { open.client.Stop() }.map_err(|e| error_of("Stop", e.code()))?;
            running = false;
        }
        // One pass under the ring's lock: the flush order, what Windows
        // holds, what it is handed, and what that leaves it holding. A writer
        // that flushes and writes waits for the pass, so new music is never
        // handed over and then thrown away by the flush meant for the old,
        // and `held` never reads the ring without what just left it.
        let padding = {
            let Ok(mut ring) = shared.ring.lock() else { return Err(SinkError::Closed) };
            if shared.flush.swap(false, Ordering::SeqCst) {
                // Reset only works on a stopped client; it is started again
                // once something new is in it.
                unsafe { open.client.Stop() }.map_err(|e| error_of("Stop", e.code()))?;
                unsafe { open.client.Reset() }.map_err(|e| error_of("Reset", e.code()))?;
                running = false;
            }
            let mut padding = unsafe { open.client.GetCurrentPadding() }.map_err(|e| error_of("GetCurrentPadding", e.code()))?;
            if !paused {
                let room = open.buffer.saturating_sub(padding) as usize;
                let frames = room.min(ring.len() / frame_bytes);
                if frames > 0 {
                    let data = unsafe { open.render.GetBuffer(frames as u32) }.map_err(|e| error_of("GetBuffer", e.code()))?;
                    let bytes = frames * frame_bytes;
                    // SAFETY: Windows handed out room for `frames` whole
                    // frames of the stream's format at `data`, which stays
                    // valid until ReleaseBuffer below.
                    let out = unsafe { std::slice::from_raw_parts_mut(data, bytes) };
                    for (slot, byte) in out.iter_mut().zip(ring.drain(..bytes)) {
                        *slot = byte;
                    }
                    unsafe { open.render.ReleaseBuffer(frames as u32, 0) }.map_err(|e| error_of("ReleaseBuffer", e.code()))?;
                    padding += frames as u32;
                }
            }
            shared.padding.store(u64::from(padding), Ordering::SeqCst);
            padding
        };
        // Started once something is in Windows' buffer: started empty, the
        // first period is heard as a dropout. A resume with the buffer still
        // full from the pause starts it too, or nothing would ever make room.
        if starts_now(paused, running, padding) {
            unsafe { open.client.Start() }.map_err(|e| error_of("Start", e.code()))?;
            running = true;
        }
        // The event says Windows took a period. A stopped device sends none,
        // so the first music and a resume are looked for every 10 ms; a
        // running one that stops sending is looked at every 200 ms.
        let _ = unsafe { WaitForSingleObject(open.event.0, if running { IDLE_WAIT_MS } else { STOPPED_WAIT_MS }) };
    }
    Ok(())
}

/// Hands the device one whole period from the ring, padded with silence
/// where the ring runs short, and says how many frames of it were music.
/// Exclusive mode takes nothing less than the period on each event.
/// `None` when the device has no free period after all: an event left
/// over from before a `Stop` wakes the thread once more than the device
/// asked, and Windows answers that `GetBuffer` with `BUFFER_TOO_LARGE`.
fn write_period(open: &Open, stream: StreamFormat, shared: &Shared, ring: &mut VecDeque<u8>, marker: &mut u8) -> Result<Option<u32>, SinkError> {
    let frame_bytes = stream.frame_bytes().max(1);
    let period = open.buffer as usize;
    let dop = shared.dop.load(Ordering::SeqCst);
    let (word, channels) = (stream.sample_format.bytes(), usize::from(stream.channels.max(1)));
    let first = if dop { one_bit::opening_marker(|at| ring.get(at).copied(), word, channels) } else { None };
    let (lead, music) = one_bit::period_split(period, ring.len() / frame_bytes, first, *marker);
    let data = match unsafe { open.render.GetBuffer(open.buffer) } {
        Ok(data) => data,
        Err(e) if e.code() == AUDCLNT_E_BUFFER_TOO_LARGE => return Ok(None),
        Err(e) => return Err(error_of("GetBuffer", e.code())),
    };
    if music == 0 && !dop {
        // The cheap path Windows documents for a period of nothing.
        unsafe { open.render.ReleaseBuffer(open.buffer, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) }
            .map_err(|e| error_of("ReleaseBuffer", e.code()))?;
        return Ok(Some(0));
    }
    // SAFETY: Windows handed out room for a whole period of the stream's
    // format at `data`, valid until ReleaseBuffer below.
    let out = unsafe { std::slice::from_raw_parts_mut(data, period * frame_bytes) };
    let start = lead * frame_bytes;
    let bytes = start + music * frame_bytes;
    if lead > 0 {
        *marker = one_bit::fill_dop_silence(&mut out[..start], word, channels, *marker);
    }
    for (slot, byte) in out[start..bytes].iter_mut().zip(ring.drain(..bytes - start)) {
        *slot = byte;
    }
    if dop {
        if music > 0 {
            *marker = out[bytes - 1];
        }
        *marker = one_bit::fill_dop_silence(&mut out[bytes..], word, channels, *marker);
    } else {
        // Zero is silence in every integer format here and in float.
        out[bytes..].fill(0);
    }
    unsafe { open.render.ReleaseBuffer(open.buffer, 0) }.map_err(|e| error_of("ReleaseBuffer", e.code()))?;
    Ok(Some(music as u32))
}

/// Whether the period an event freed is written now. Always, paused or not,
/// as QBZ does: the pause is taken at the top of the loop after it. Skipped,
/// the freed half kept music from two periods back, and a resume played it
/// again. Only a seek skips it, because the `Reset` that follows throws the
/// buffer away.
fn writes_on_event(flush_pending: bool, _paused: bool) -> bool {
    !flush_pending
}

/// Whether a stopped exclusive stream fills its first period: with a whole
/// period of music, or with what there is once a drain waits for it (the end
/// of a track shorter than a period).
fn primes_now(paused: bool, running: bool, primed: bool, ring_frames: usize, period: usize, draining: bool) -> bool {
    !paused && !running && !primed && (ring_frames >= period || (draining && ring_frames > 0))
}

/// The exclusive stream: a whole period on each event, as the device asks.
fn feed_exclusive(open: &Open, stream: StreamFormat, shared: &Shared, leave: &AtomicBool) -> Result<(), SinkError> {
    let frame_bytes = stream.frame_bytes().max(1);
    let period = open.buffer as usize;
    // Generous on purpose, as QBZ measured: twice the period gave 10 % false
    // timeouts; this one only notices a device that stopped.
    let event_wait = open.period_ms.saturating_mul(8).max(IDLE_WAIT_MS);
    let mut running = false;
    // Whether the device's buffer holds music that a `Start` would play: true
    // from the first fill until a seek resets it, across pauses.
    let mut primed = false;
    // Music frames of the last two periods handed over: the one playing and
    // the one queued behind it.
    let mut in_device = [0u32; 2];
    // The marker of the last DoP frame handed over.
    let mut marker = 0u8;
    while !leave.load(Ordering::SeqCst) {
        let paused = shared.paused.load(Ordering::SeqCst);
        if paused && running {
            unsafe { open.client.Stop() }.map_err(|e| error_of("Stop", e.code()))?;
            running = false;
        }
        {
            let Ok(mut ring) = shared.ring.lock() else { return Err(SinkError::Closed) };
            if shared.flush.swap(false, Ordering::SeqCst) {
                unsafe { open.client.Stop() }.map_err(|e| error_of("Stop", e.code()))?;
                unsafe { open.client.Reset() }.map_err(|e| error_of("Reset", e.code()))?;
                // An event signalled before the `Stop` would wake the next
                // start once more than the device asks.
                let _ = unsafe { ResetEvent(open.event.0) };
                (running, primed, in_device) = (false, false, [0, 0]);
            }
            let draining = shared.draining.load(Ordering::SeqCst);
            if primes_now(paused, running, primed, ring.len() / frame_bytes, period, draining) {
                // Filled before `Start`: started empty, the first periods are
                // heard as dropouts (QBZ measured two on every start).
                if let Some(music) = write_period(open, stream, shared, &mut ring, &mut marker)? {
                    in_device = [music, 0];
                    primed = true;
                }
            }
            if !paused && !running && primed {
                // A first start, or a resume: the period kept through the
                // pause plays first.
                unsafe { open.client.Start() }.map_err(|e| error_of("Start", e.code()))?;
                running = true;
            }
            shared.padding.store(u64::from(in_device[0] + in_device[1]), Ordering::SeqCst);
        }
        if !running {
            if unsafe { WaitForSingleObject(open.event.0, STOPPED_WAIT_MS) } == WAIT_FAILED {
                return Err(error_of("WaitForSingleObject", HRESULT::from_win32(unsafe { GetLastError() }.0)));
            }
            continue;
        }
        let waited = unsafe { WaitForSingleObject(open.event.0, event_wait) };
        if waited == WAIT_FAILED {
            return Err(error_of("WaitForSingleObject", HRESULT::from_win32(unsafe { GetLastError() }.0)));
        }
        if waited != WAIT_OBJECT_0 {
            // No event in eight periods. A device that went away stops
            // sending them and is only heard of by asking it something.
            unsafe { open.client.GetCurrentPadding() }.map_err(|e| error_of("GetCurrentPadding", e.code()))?;
            continue;
        }
        if leave.load(Ordering::SeqCst) {
            break;
        }
        let Ok(mut ring) = shared.ring.lock() else { return Err(SinkError::Closed) };
        if !writes_on_event(shared.flush.load(Ordering::SeqCst), shared.paused.load(Ordering::SeqCst)) {
            continue;
        }
        if let Some(music) = write_period(open, stream, shared, &mut ring, &mut marker)? {
            in_device = [music, in_device[0]];
            shared.padding.store(u64::from(in_device[0] + in_device[1]), Ordering::SeqCst);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_format_says_its_word_and_its_valid_bits_apart() {
        let in32 = wave_format(StreamFormat::new(SampleFormat::S24In32, 96_000, 2));
        assert_eq!({ in32.Format.wBitsPerSample }, 32);
        assert_eq!(unsafe { in32.Samples.wValidBitsPerSample }, 24);
        assert_eq!({ in32.Format.nBlockAlign }, 8);
        assert_eq!({ in32.Format.nAvgBytesPerSec }, 96_000 * 8);
        let packed = wave_format(StreamFormat::new(SampleFormat::S24Packed, 44_100, 2));
        assert_eq!({ packed.Format.wBitsPerSample }, 24);
        assert_eq!({ packed.Format.nBlockAlign }, 6);
    }

    #[test]
    fn a_float_stream_is_named_float_and_an_integer_one_pcm() {
        assert_eq!({ wave_format(StreamFormat::new(SampleFormat::F32, 48_000, 2)).SubFormat }, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT);
        assert_eq!({ wave_format(StreamFormat::new(SampleFormat::S16, 48_000, 2)).SubFormat }, KSDATAFORMAT_SUBTYPE_PCM);
    }

    #[test]
    fn the_channel_mask_follows_the_count() {
        assert_eq!({ wave_format(StreamFormat::new(SampleFormat::S16, 44_100, 1)).dwChannelMask }, 0x4);
        assert_eq!({ wave_format(StreamFormat::new(SampleFormat::S16, 44_100, 2)).dwChannelMask }, 0x3);
    }

    #[test]
    fn a_resume_with_windows_buffer_full_starts_the_device() {
        // The case the first version missed: resumed, nothing handed over
        // because the buffer is still full from the pause. Its rule was
        // "start when something was handed over", false here.
        let full = 4_800;
        assert!(starts_now(false, false, full), "a full buffer after a resume has to start");
        assert!(!starts_now(true, false, full), "paused stays stopped");
        assert!(!starts_now(false, true, full), "running is not started again");
        assert!(!starts_now(false, false, 0), "nothing to play, nothing to start");
    }

    #[test]
    fn a_device_that_went_away_is_lost_and_one_taken_is_busy() {
        assert_eq!(error_of("x", AUDCLNT_E_DEVICE_INVALIDATED), SinkError::DeviceLost);
        assert!(matches!(error_of("x", AUDCLNT_E_DEVICE_IN_USE), SinkError::Busy(_)));
        assert!(matches!(error_of("x", AUDCLNT_E_UNSUPPORTED_FORMAT), SinkError::Unsupported(_)));
    }

    /// Plays one second of silence through a real output and checks Windows
    /// took it. Silence, never a tone: it runs against the DAC on the desk.
    /// Run on purpose, with `CHILPA_WASAPI_TEST_DEVICE` naming the endpoint
    /// id, or on the default output without it.
    #[test]
    #[ignore = "plays through a real output"]
    fn a_second_of_silence_goes_through_a_real_output() {
        let id = std::env::var("CHILPA_WASAPI_TEST_DEVICE")
            .ok()
            .or_else(|| crate::read::default_output().ok().flatten())
            .expect("an output to play through");
        let format = StreamFormat::new(SampleFormat::S16, 44_100, 2);
        let mut sink = WasapiSink::open(&id, format, false).expect("the output opens in shared mode");
        let silence = vec![0u8; 44_100 * format.frame_bytes()];
        let (mut offset, started) = (0, Instant::now());
        while offset < silence.len() {
            let taken = sink.write(&silence[offset..]).expect("the write is taken");
            offset += taken * format.frame_bytes();
            if taken == 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(started.elapsed() < Duration::from_secs(5), "Windows stopped taking samples");
        }
        sink.drain(&|| false).expect("the queue plays out");
        assert_eq!(sink.held(), 0, "everything written was played");
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(700), "one second of audio played in {took:?}");
        sink.close().expect("the output closes");
    }

    /// Writes silence until the sink has taken `frames` frames, or fails.
    fn write_silence(sink: &mut WasapiSink, frames: usize) -> Result<(), SinkError> {
        let format = sink.format();
        let silence = vec![0u8; frames * format.frame_bytes()];
        let (mut offset, started) = (0, Instant::now());
        while offset < silence.len() {
            let taken = sink.write(&silence[offset..])?;
            offset += taken * format.frame_bytes();
            if taken == 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
            if started.elapsed() > Duration::from_secs(5) {
                return Err(SinkError::Timeout(started.elapsed()));
            }
        }
        Ok(())
    }

    /// A pause longer than the thread's idle wait, a resume, a seek while
    /// playing and one while paused, a suspend and a wake, and the stream
    /// still takes music. It walks the paths the fixes touched on a real
    /// output; the race it cannot force on demand (a resume with Windows'
    /// buffer full) is `a_resume_with_windows_buffer_full_starts_the_device`.
    /// Silence only.
    #[test]
    #[ignore = "plays through a real output"]
    fn a_pause_a_resume_and_seeks_keep_the_stream_taking_music() {
        let id = std::env::var("CHILPA_WASAPI_TEST_DEVICE")
            .ok()
            .or_else(|| crate::read::default_output().ok().flatten())
            .expect("an output to play through");
        let format = StreamFormat::new(SampleFormat::S16, 48_000, 2);
        let mut sink = WasapiSink::open(&id, format, false).expect("the output opens in shared mode");
        write_silence(&mut sink, 24_000).expect("half a second is taken");
        sink.set_paused(true).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        sink.set_paused(false).unwrap();
        write_silence(&mut sink, 24_000).expect("music is taken after a resume");
        sink.flush().unwrap();
        write_silence(&mut sink, 12_000).expect("music is taken after a seek");
        sink.set_paused(true).unwrap();
        sink.flush().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        sink.set_paused(false).unwrap();
        write_silence(&mut sink, 12_000).expect("music is taken after a seek while paused");
        sink.drain(&|| false).expect("the queue plays out");
        assert_eq!(sink.held(), 0, "everything written was played");
        sink.suspend().unwrap();
        sink.wake().expect("the output is had back after a long pause");
        write_silence(&mut sink, 12_000).expect("music is taken after waking");
        sink.drain(&|| false).expect("the queue plays out");
        let closing = Instant::now();
        sink.close().unwrap();
        assert!(closing.elapsed() < Duration::from_millis(1_100), "closing waited {:?}", closing.elapsed());
    }

    #[test]
    fn a_period_is_rounded_up_to_whole_128_byte_blocks() {
        // 3 ms at 44.1 kHz, stereo S16: 132 frames, 528 bytes, up to 640.
        assert_eq!(hns_to_frames(aligned_period_hns(30_000, 44_100, 4), 44_100), 160);
        // Already aligned stays: 48 kHz S24In32 stereo, 3 ms is 144 frames, 1152 bytes.
        assert_eq!(hns_to_frames(aligned_period_hns(30_000, 48_000, 8), 48_000), 144);
        // Packed 24 bit, 6 bytes a frame.
        let packed = hns_to_frames(aligned_period_hns(frames_to_hns(60, 48_000), 48_000, 6), 48_000);
        assert_eq!(packed * 6 % 128, 0, "{packed} frames of 6 bytes");
    }

    #[test]
    fn a_pause_still_fills_the_period_the_device_just_freed() {
        // The first version skipped it: on resume the device played that
        // half again, music from two periods back. Its rule was
        // `!flush && !paused`, false here.
        assert!(writes_on_event(false, true), "paused during the wait, the freed period is still written");
        assert!(writes_on_event(false, false), "running, it is written");
        assert!(!writes_on_event(true, false), "a seek throws the buffer away; nothing is written into it");
        assert!(!writes_on_event(true, true));
    }

    #[test]
    fn an_exclusive_stream_starts_on_a_whole_period_or_a_drain() {
        assert!(primes_now(false, false, false, 480, 480, false), "a whole period starts it");
        assert!(!primes_now(false, false, false, 100, 480, false), "less than a period waits for more");
        assert!(primes_now(false, false, false, 100, 480, true), "the end of a short track starts on the drain");
        assert!(!primes_now(false, false, false, 0, 480, true), "nothing to play, nothing to fill");
        assert!(!primes_now(true, false, false, 480, 480, false), "paused fills nothing");
        assert!(!primes_now(false, false, true, 480, 480, false), "a resume plays the kept period, it does not fill another");
    }

    #[test]
    fn the_open_asks_for_the_format_the_probe_asked_about() {
        // The probe's yes is only worth something if the open asks about the
        // same description, byte for byte.
        let raw = |f: &WAVEFORMATEXTENSIBLE| -> Vec<u8> {
            // SAFETY: reads the struct's own bytes.
            unsafe { std::slice::from_raw_parts((f as *const WAVEFORMATEXTENSIBLE).cast::<u8>(), std::mem::size_of::<WAVEFORMATEXTENSIBLE>()) }.to_vec()
        };
        for (format, bits, container) in [(SampleFormat::S16, 16, 16), (SampleFormat::S24Packed, 24, 24), (SampleFormat::S24In32, 24, 32), (SampleFormat::S32, 32, 32)] {
            for rate in [44_100, 96_000, 384_000] {
                let opened = wave_format(StreamFormat::new(format, rate, 2));
                let probed = crate::read::extensible(rate, bits, container, 2);
                assert_eq!(raw(&opened), raw(&probed), "{format:?} at {rate}");
            }
        }
    }

    /// One second of silence through a real output in exclusive mode, with a
    /// pause, a seek and the drain. Silence only. Needs nothing else holding
    /// that output to itself.
    #[test]
    #[ignore = "plays through a real output"]
    fn a_second_of_silence_goes_through_a_real_output_in_exclusive_mode() {
        let id = std::env::var("CHILPA_WASAPI_TEST_DEVICE")
            .ok()
            .or_else(|| crate::read::default_output().ok().flatten())
            .expect("an output to play through");
        let cases = crate::read::cases(&id).expect("the driver says what it takes");
        let format = cases.into_iter().find(|f| f.channels == 2).expect("a stereo format the driver takes");
        let started = Instant::now();
        let mut sink = WasapiSink::open(&id, format, true).expect("the output opens exclusive");
        let rate = format.sample_rate_hz as usize;
        write_silence(&mut sink, rate / 2).expect("half a second is taken");
        sink.set_paused(true).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        sink.set_paused(false).unwrap();
        sink.flush().unwrap();
        write_silence(&mut sink, rate / 2).expect("music is taken after a seek");
        sink.drain(&|| false).expect("the queue plays out");
        assert_eq!(sink.held(), 0, "everything written was played");
        assert!(started.elapsed() >= Duration::from_millis(700), "a second played in {:?}", started.elapsed());
        let closing = Instant::now();
        sink.close().unwrap();
        assert!(closing.elapsed() < Duration::from_millis(1_100), "closing waited {:?}", closing.elapsed());
    }
}
