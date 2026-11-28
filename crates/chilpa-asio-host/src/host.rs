//! Holding one driver for one stream.
//!
//! The first order decides what this process is for: a `Probe` asks the
//! driver what it plays and leaves; an `Open` starts a stream that lives
//! until `Close` or until Chilpa closes the pipe. The driver is loaded and
//! called on this process's main thread, which pumps window messages the
//! way a driver written for a desktop host expects. Orders and music arrive
//! on a reader thread that never waits: Chilpa sends only as much music as
//! the host's reports leave room for, so a pause, a flush or a close is
//! read as soon as it arrives, whatever the driver is doing. The driver's
//! own thread takes the music in `buffer_switch`.
//!
//! In one-bit mode the interface does not say what its buffer size counts.
//! Until the first switches have been timed the buffers carry silence only,
//! written for the size read as samples, eight to a byte -- the reading that
//! never writes past what the driver allocated. A timing that says the size
//! counts bytes stops the stream rather than switch: the halves would have
//! played seven eighths of whatever the driver left in them meanwhile.

use chilpa_asio_host::asio::{self, BufferInfo, Callbacks, Driver, Iasio};
use chilpa_asio_host::protocol::{Caps, Order, Report, Word};
use chilpa_asio_host::stream::{self, Queues, Unit};
use std::ffi::c_void;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::System::Com::{
    CLSIDFromString, CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetDesktopWindow, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};

const PCM_RATES: &[u32] = &[44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000];
/// DSD64 to DSD512, in samples per second per channel.
const DSD_RATES: &[u32] = &[2_822_400, 5_644_800, 11_289_600, 22_579_200];
/// The most outputs a stream uses.
const MAX_CHANNELS: usize = 8;
/// Buffer switches let pass before timing starts, then timed.
const UNTIMED_SWITCHES: u64 = 2;
const TIMED_SWITCHES: u64 = 8;
/// How often the main thread reports and looks at its orders.
const TICK: Duration = Duration::from_millis(20);
/// A driver that has not asked for audio in this long has stopped.
const SILENT_DRIVER: Duration = Duration::from_secs(1);
/// The most bytes of music split into the queues under one lock.
const PUSH_PIECE: usize = 4096;
/// Switches of silence played before the driver is stopped.
const CLOSING_SWITCHES: u64 = 2;
const CLOSING_LIMIT: Duration = Duration::from_millis(500);

/// What the reader thread and the driver's thread share.
struct Shared {
    queues: Mutex<Queues>,
    paused: AtomicBool,
    /// Play silence whatever is queued: the stream is closing.
    hushed: AtomicBool,
    /// Stop the driver at once on closing, without switches of silence.
    abrupt: AtomicBool,
    /// Bytes per channel given to the driver as music.
    played: AtomicU64,
    /// Bytes per channel of music given at the last two switches: what the
    /// driver may still be playing.
    recent: [AtomicU64; 2],
    switches: AtomicU64,
    /// Frames of music read off the pipe.
    received: AtomicU64,
    flushes: AtomicU32,
    /// Drain orders read.
    drains: AtomicU32,
    /// Why the stream cannot go on, once it cannot.
    lost: Mutex<Option<String>>,
}

impl Shared {
    fn lose(&self, why: &str) {
        if let Ok(mut lost) = self.lost.lock() {
            lost.get_or_insert_with(|| why.to_string());
        }
    }
}

/// The running stream, as the driver's callbacks see it.
struct Engine {
    driver: Arc<Driver>,
    shared: Arc<Shared>,
    /// Each output's two half buffers, as the driver allocated them.
    buffers: Vec<[usize; 2]>,
    size: i32,
    word: Word,
    /// The rate set on the driver.
    rate: f64,
    /// Bytes per channel written at each switch.
    half: AtomicUsize,
    /// Set once the buffer's unit is known; until then only silence goes.
    settled: AtomicBool,
    /// When timing started, the switch count then, the last timed switch,
    /// and how many intervals in a row each read as bytes.
    timing: Mutex<Option<(Instant, u64, Instant, u32)>>,
    unit: Mutex<Option<Unit>>,
    ready: bool,
}

static ENGINE: Mutex<Option<Arc<Engine>>> = Mutex::new(None);
/// Set by a driver that asks to be reset; read by the main thread.
static RESET: AtomicBool = AtomicBool::new(false);
/// The rate set on the driver, as bits of an `f64`, for `sample_rate_did_change`.
static RATE: AtomicU64 = AtomicU64::new(0);

fn engine() -> Option<Arc<Engine>> {
    ENGINE.lock().ok().and_then(|e| e.clone())
}

impl Engine {
    fn switch(&self, index: i32) {
        let side = (index & 1) as usize;
        let switches = self.shared.switches.load(Ordering::Acquire);
        if !self.settled.load(Ordering::Acquire) {
            self.time_switch(switches);
        }
        let half = self.half.load(Ordering::Acquire);
        let channels = self.buffers.len().min(MAX_CHANNELS);
        // SAFETY: the driver allocated each half buffer for the size it was
        // asked to create, `half` never exceeds that size in its unit, every
        // pointer was checked non-null at open, and the driver does not touch
        // the half it handed over until the next switch.
        let mut outputs: [&mut [u8]; MAX_CHANNELS] = std::array::from_fn(|c| {
            if c < channels {
                unsafe { std::slice::from_raw_parts_mut(self.buffers[c][side] as *mut u8, half) }
            } else {
                &mut []
            }
        });
        let outputs = &mut outputs[..channels];
        let quiet = !self.settled.load(Ordering::Acquire)
            || self.shared.paused.load(Ordering::Acquire)
            || self.shared.hushed.load(Ordering::Acquire);
        let mut given = 0u64;
        match self.shared.queues.lock() {
            Ok(mut queues) if !quiet => {
                given = queues.fill(outputs) as u64;
                self.shared.played.fetch_add(given, Ordering::AcqRel);
            }
            Ok(queues) => {
                let silence = queues.silence();
                outputs.iter_mut().for_each(|o| o.fill(silence));
            }
            Err(_) => outputs.iter_mut().for_each(|o| o.fill(stream::silence(self.word, false))),
        }
        self.shared.recent[(switches & 1) as usize].store(given, Ordering::Release);
        if self.ready {
            self.driver.output_ready();
        }
        self.shared.switches.fetch_add(1, Ordering::AcqRel);
    }

    /// Times the switches of a one-bit stream until its unit is known: the
    /// time from the first timed switch to the last over their number, so
    /// a driver that calls in pairs averages out.
    fn time_switch(&self, switches: u64) {
        if self.word.is_dsd() == false {
            self.settled.store(true, Ordering::Release);
            return;
        }
        if switches < UNTIMED_SWITCHES {
            return;
        }
        let Ok(mut timing) = self.timing.lock() else { return };
        let now = Instant::now();
        let Some((started, at, last, bytes_in_a_row)) = *timing else {
            *timing = Some((now, switches, now, 0));
            return;
        };
        let counted = switches - at;
        if counted == 0 {
            return;
        }
        let measured = (now - started).as_secs_f64() / counted as f64;
        // Eight times the expected interval is plain from two intervals in
        // a row that each read so, and one slow start-up switch is not two:
        // a driver whose size counts bytes is stopped before its halves have
        // played much of what it left in them.
        let this_one = stream::unit_from_interval((now - last).as_secs_f64(), self.rate, self.size);
        let bytes_in_a_row = if this_one == Some(Unit::Bytes) { bytes_in_a_row + 1 } else { 0 };
        *timing = Some((started, at, now, bytes_in_a_row));
        if bytes_in_a_row >= 2 {
            self.counts_bytes();
            return;
        }
        if counted < TIMED_SWITCHES {
            return;
        }
        match stream::unit_from_interval(measured, self.rate, self.size) {
            Some(Unit::Samples) => {
                if let Ok(mut known) = self.unit.lock() {
                    *known = Some(Unit::Samples);
                }
                self.settled.store(true, Ordering::Release);
            }
            Some(Unit::Bytes) => self.counts_bytes(),
            None => self.shared.lose(&format!(
                "the driver's buffer switches came every {:.3} ms, which matches neither reading of its size ({})",
                measured * 1000.0,
                self.size
            )),
        }
    }
}

impl Engine {
    /// A driver whose size counts bytes has been playing seven eighths of
    /// each half unwritten: it is stopped without the closing switches.
    fn counts_bytes(&self) {
        self.shared.abrupt.store(true, Ordering::Release);
        self.shared.lose(&format!(
            "the driver's buffer size ({}) counts bytes; this host plays only drivers whose size counts samples",
            self.size
        ));
    }
}

extern "C" fn buffer_switch(index: i32, _direct: i32) {
    if let Some(engine) = engine() {
        // A panic must not cross into the driver.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.switch(index)));
    }
}

extern "C" fn sample_rate_did_change(rate: f64) {
    // Some drivers say so to confirm the rate they were set to.
    let set = f64::from_bits(RATE.load(Ordering::Acquire));
    if (rate - set).abs() > 0.5 {
        RESET.store(true, Ordering::Release);
    }
}

extern "C" fn asio_message(selector: i32, value: i32, _message: *mut c_void, _opt: *mut f64) -> i32 {
    match selector {
        asio::SELECTOR_SUPPORTED => i32::from(matches!(
            value,
            asio::ENGINE_VERSION | asio::RESET_REQUEST | asio::RESYNC_REQUEST | asio::LATENCIES_CHANGED
        )),
        asio::ENGINE_VERSION => 2,
        asio::RESET_REQUEST => {
            RESET.store(true, Ordering::Release);
            1
        }
        asio::RESYNC_REQUEST | asio::LATENCIES_CHANGED => 1,
        _ => 0,
    }
}

extern "C" fn buffer_switch_time_info(time: *mut c_void, index: i32, direct: i32) -> *mut c_void {
    buffer_switch(index, direct);
    time
}

static CALLBACKS: Callbacks = Callbacks { buffer_switch, sample_rate_did_change, asio_message, buffer_switch_time_info };

/// Sends a report; a closed pipe means Chilpa has gone, and so does this.
fn tell(report: &Report) -> bool {
    let mut out = io::stdout().lock();
    report.write_to(&mut out).is_ok()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Loads and initializes the driver registered under that CLSID.
fn load(clsid: &str) -> Result<Driver, String> {
    let name = wide(clsid);
    let mut guid: GUID = unsafe { std::mem::zeroed() };
    if unsafe { CLSIDFromString(name.as_ptr(), &mut guid) } < 0 {
        return Err(format!("{clsid} is not a class id"));
    }
    let mut raw: *mut c_void = std::ptr::null_mut();
    // ASIO drivers expect their own CLSID as the interface id.
    let hr = unsafe { CoCreateInstance(&guid, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &guid, &mut raw) };
    if hr < 0 || raw.is_null() {
        return Err(format!("the driver would not load (0x{:08X})", hr as u32));
    }
    // SAFETY: `raw` is the driver's interface with the reference
    // `CoCreateInstance` gave us.
    let driver = unsafe { Driver::from_raw(raw.cast::<Iasio>()) };
    if !driver.init(unsafe { GetDesktopWindow() } as *mut c_void) {
        let why = driver.error_message();
        return Err(if why.is_empty() { "the driver would not start".into() } else { why });
    }
    Ok(driver)
}

fn probe(clsid: &str) -> i32 {
    let driver = match load(clsid) {
        Ok(driver) => driver,
        Err(why) => {
            tell(&Report::Failed(why));
            return 1;
        }
    };
    let mut caps = Caps { name: driver.name(), ..Caps::default() };
    caps.outputs = driver.channels().map(|(_, out)| out.clamp(0, i32::from(u16::MAX)) as u16).unwrap_or(0);
    driver.set_io_format(asio::PCM_FORMAT);
    caps.pcm_type = driver.output_type(0).unwrap_or(0);
    caps.pcm_rates = PCM_RATES.iter().copied().filter(|&r| driver.can_sample_rate(f64::from(r))).collect();
    if driver.can_do_io_format(asio::DSD_FORMAT) && driver.set_io_format(asio::DSD_FORMAT) {
        caps.dsd_rates = DSD_RATES.iter().copied().filter(|&r| driver.can_sample_rate(f64::from(r))).collect();
        // Some drivers describe their outputs in one-bit terms only once a
        // one-bit rate is set, which is also how a stream opens.
        if let Some(&first) = caps.dsd_rates.first() {
            driver.set_sample_rate(f64::from(first));
        }
        caps.dsd_type = driver.output_type(0).unwrap_or(0);
        driver.set_io_format(asio::PCM_FORMAT);
        // Back in PCM, at a PCM rate, as the device was found.
        if let Some(&first) = caps.pcm_rates.first() {
            driver.set_sample_rate(f64::from(first));
        }
    }
    tell(&Report::Caps(caps));
    0
}

/// Whether the driver's sample type carries that word untouched, and for
/// one-bit audio whether it wants the earliest sample in the low bit.
fn matches(word: Word, sample_type: i32) -> Option<bool> {
    match (word, sample_type) {
        (Word::DsdU32Be, asio::DSD_INT8_MSB1) => Some(false),
        (Word::DsdU32Be, asio::DSD_INT8_LSB1) => Some(true),
        (Word::S32 | Word::S24In32, asio::INT32_LSB)
        | (Word::S24Packed, asio::INT24_LSB)
        | (Word::S16, asio::INT16_LSB)
        | (Word::F32, asio::FLOAT32_LSB) => Some(false),
        _ => None,
    }
}

/// Puts a driver switched to one-bit mode back in PCM unless the stream
/// opened: one that keeps its mode in the device would otherwise be left in
/// DSD for every other program.
struct BackToPcm(Option<Arc<Driver>>);

impl BackToPcm {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for BackToPcm {
    fn drop(&mut self) {
        if let Some(driver) = self.0.take() {
            driver.set_io_format(asio::PCM_FORMAT);
        }
    }
}

fn open(clsid: &str, rate: u32, channels: u16, word: Word) -> Result<(Arc<Driver>, Arc<Engine>), String> {
    if channels == 0 || usize::from(channels) > MAX_CHANNELS {
        return Err(format!("a stream of {channels} channels"));
    }
    let driver = Arc::new(load(clsid)?);
    let mut back_to_pcm = BackToPcm(None);
    let dsd = word.is_dsd();
    if dsd {
        if !driver.can_do_io_format(asio::DSD_FORMAT) || !driver.set_io_format(asio::DSD_FORMAT) {
            return Err("this driver plays no native DSD".into());
        }
        back_to_pcm = BackToPcm(Some(driver.clone()));
    } else {
        driver.set_io_format(asio::PCM_FORMAT);
    }
    let driver_rate = if dsd { f64::from(rate) * 32.0 } else { f64::from(rate) };
    if !driver.can_sample_rate(driver_rate) || driver.set_sample_rate(driver_rate) != asio::ASE_OK {
        return Err(format!("the driver does not play {driver_rate} Hz"));
    }
    RATE.store(driver_rate.to_bits(), Ordering::Release);
    let outputs = driver.channels().map_err(|e| format!("the driver would not count its outputs ({e})"))?.1;
    if outputs < i32::from(channels) {
        return Err(format!("the driver has {outputs} outputs and the stream {channels} channels"));
    }
    let sample_type = driver.output_type(0).map_err(|e| format!("the driver would not describe its outputs ({e})"))?;
    for channel in 1..i32::from(channels) {
        if driver.output_type(channel) != Ok(sample_type) {
            return Err("the driver's outputs do not share one sample type".into());
        }
    }
    let low_bit_first = matches(word, sample_type)
        .ok_or_else(|| format!("the driver takes sample type {sample_type}, which does not carry this stream untouched"))?;
    let size = driver.buffer_size().map_err(|e| format!("the driver would not say its buffer size ({e})"))?.2;
    if size <= 0 || (dsd && size % 8 != 0) {
        return Err(format!("the driver asks for a buffer of {size}"));
    }
    let mut infos: Vec<BufferInfo> = (0..i32::from(channels))
        .map(|channel_num| BufferInfo { is_input: 0, channel_num, buffers: [std::ptr::null_mut(); 2] })
        .collect();
    let made = driver.create_buffers(&mut infos, size, &CALLBACKS);
    if made != asio::ASE_OK {
        return Err(format!("the driver would not make its buffers: {}", asio::explain(made, &driver.error_message())));
    }
    let buffers: Vec<[usize; 2]> = infos.iter().map(|i| [i.buffers[0] as usize, i.buffers[1] as usize]).collect();
    if buffers.iter().flatten().any(|&b| b == 0) {
        driver.dispose_buffers();
        return Err("the driver made a buffer that is not there".into());
    }
    let half = stream::half_bytes(word, size, Unit::Samples);
    let queues = Queues::new(usize::from(channels), word, low_bit_first);
    for pair in &buffers {
        for &buffer in pair {
            // SAFETY: as in `switch`: `half` is within what was allocated.
            unsafe { std::slice::from_raw_parts_mut(buffer as *mut u8, half) }.fill(queues.silence());
        }
    }
    let shared = Arc::new(Shared {
        queues: Mutex::new(queues),
        paused: AtomicBool::new(false),
        hushed: AtomicBool::new(false),
        abrupt: AtomicBool::new(false),
        played: AtomicU64::new(0),
        recent: [AtomicU64::new(0), AtomicU64::new(0)],
        switches: AtomicU64::new(0),
        received: AtomicU64::new(0),
        flushes: AtomicU32::new(0),
        drains: AtomicU32::new(0),
        lost: Mutex::new(None),
    });
    let engine = Arc::new(Engine {
        driver: driver.clone(),
        shared,
        buffers,
        size,
        word,
        rate: driver_rate,
        half: AtomicUsize::new(half),
        settled: AtomicBool::new(!dsd),
        timing: Mutex::new(None),
        unit: Mutex::new(None),
        ready: driver.output_ready(),
    });
    if let Ok(mut slot) = ENGINE.lock() {
        *slot = Some(engine.clone());
    }
    let started = driver.start();
    if started != asio::ASE_OK {
        ENGINE.lock().ok().map(|mut slot| slot.take());
        driver.dispose_buffers();
        return Err(format!("the driver would not start the stream: {}", asio::explain(started, &driver.error_message())));
    }
    back_to_pcm.keep();
    Ok((driver, engine))
}

/// What the reader thread hands the main thread.
enum Event {
    Drain,
    Close,
}

/// Reads orders until the pipe closes. It never waits on the driver: music
/// goes into the queues in small pieces, so the driver's thread is never
/// kept long from them, and the next order is read straight after.
fn read_orders(shared: Arc<Shared>, events: mpsc::Sender<Event>) {
    let mut input = io::stdin().lock();
    loop {
        let order = match Order::read_from(&mut input) {
            Ok(Some(order)) => order,
            Ok(None) | Err(_) => break,
        };
        match order {
            Order::Data(bytes) => {
                let Ok(frame) = shared.queues.lock().map(|q| q.frame_bytes().max(1)) else { return };
                let piece = (PUSH_PIECE / frame).max(1) * frame;
                for chunk in bytes.chunks(piece) {
                    let Ok(mut queues) = shared.queues.lock() else { return };
                    let taken = queues.push(chunk);
                    shared.received.fetch_add((taken / frame) as u64, Ordering::AcqRel);
                }
            }
            Order::Pause(on) => shared.paused.store(on, Ordering::Release),
            Order::Flush => {
                if let Ok(mut queues) = shared.queues.lock() {
                    queues.clear();
                    shared.flushes.fetch_add(1, Ordering::AcqRel);
                }
            }
            Order::Drain => {
                shared.drains.fetch_add(1, Ordering::AcqRel);
                let _ = events.send(Event::Drain);
            }
            Order::Close => break,
            Order::Probe { .. } | Order::Open { .. } => {}
        }
    }
    let _ = events.send(Event::Close);
}

/// Lets the window messages a driver may post through.
fn pump() {
    let mut message: MSG = unsafe { std::mem::zeroed() };
    while unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn play(clsid: &str, rate: u32, channels: u16, word: Word) -> i32 {
    let (driver, engine) = match open(clsid, rate, channels, word) {
        Ok(opened) => opened,
        Err(why) => {
            tell(&Report::Failed(why));
            return 1;
        }
    };
    let word_bytes = word.bytes() as u64;
    if !tell(&Report::Opened { buffer: (engine.half.load(Ordering::Acquire) as u64 / word_bytes) as u32 }) {
        return close(driver, engine);
    }
    let (events_tx, events) = mpsc::channel();
    let shared = engine.shared.clone();
    std::thread::spawn(move || read_orders(shared, events_tx));
    // Drains asked for and not yet answered, and the switch count at which
    // the oldest one is done.
    let mut drains: u32 = 0;
    let mut drain_at: Option<u64> = None;
    let mut reported_unit = false;
    let mut last_switches = (0u64, Instant::now());
    loop {
        pump();
        match events.recv_timeout(TICK) {
            Ok(Event::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Event::Drain) => {
                drains += 1;
                drain_at = None;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if RESET.load(Ordering::Acquire) {
            engine.shared.lose("the driver asked to be reset");
        }
        let switches = engine.shared.switches.load(Ordering::Acquire);
        if switches != last_switches.0 {
            last_switches = (switches, Instant::now());
        } else if last_switches.1.elapsed() > SILENT_DRIVER {
            engine.shared.lose("the driver stopped asking for audio");
        }
        if let Some(why) = engine.shared.lost.lock().ok().and_then(|l| l.clone()) {
            tell(&Report::Lost(why));
            break;
        }
        if !reported_unit {
            if let Some(unit) = engine.unit.lock().ok().and_then(|u| *u) {
                eprintln!("chilpa-asio-host: buffer size {} counts {:?}", engine.size, unit);
                reported_unit = true;
            }
        }
        // One picture, under the queues' lock, which a flush and the music
        // read off the pipe also take: what is held never pairs with the
        // count of another moment.
        let (queued, received, flushes) = match engine.shared.queues.lock() {
            Ok(queues) => (
                queues.queued_frames(),
                engine.shared.received.load(Ordering::Acquire),
                engine.shared.flushes.load(Ordering::Acquire),
            ),
            Err(_) => break,
        };
        // At a switch the driver plays the half given the switch before and
        // then the half just given: all of the latter is ahead, and on
        // average half of the former.
        let last = (switches.wrapping_sub(1) & 1) as usize;
        let in_flight = if switches == 0 {
            0
        } else {
            let just_given = engine.shared.recent[last].load(Ordering::Acquire);
            let playing = engine.shared.recent[last ^ 1].load(Ordering::Acquire);
            (just_given + playing / 2) / word_bytes
        };
        let level = Report::Level {
            played: engine.shared.played.load(Ordering::Acquire) / word_bytes,
            held: queued + in_flight,
            received,
            flushes,
        };
        if !tell(&level) {
            break;
        }
        if drains > 0 {
            if queued > 0 {
                drain_at = None;
            } else if drain_at.is_none() {
                // Empty now: two more switches play out the halves in flight.
                drain_at = Some(switches + 2);
            } else if drain_at.is_some_and(|at| switches >= at) {
                drain_at = None;
                drains = 0;
                if !tell(&Report::Drained { drains: engine.shared.drains.load(Ordering::Acquire) }) {
                    break;
                }
            }
        }
    }
    close(driver, engine)
}

/// Ends the stream on silence, then lets the driver go.
fn close(driver: Arc<Driver>, engine: Arc<Engine>) -> i32 {
    engine.shared.hushed.store(true, Ordering::Release);
    let from = engine.shared.switches.load(Ordering::Acquire);
    let started = Instant::now();
    while !engine.shared.abrupt.load(Ordering::Acquire)
        && engine.shared.switches.load(Ordering::Acquire) < from + CLOSING_SWITCHES
        && started.elapsed() < CLOSING_LIMIT
    {
        pump();
        std::thread::sleep(Duration::from_millis(2));
    }
    driver.stop();
    ENGINE.lock().ok().map(|mut slot| slot.take());
    driver.dispose_buffers();
    if engine.word.is_dsd() {
        driver.set_io_format(asio::PCM_FORMAT);
    }
    drop(engine);
    drop(driver);
    0
}

pub fn run() -> i32 {
    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    let first = Order::read_from(&mut io::stdin().lock());
    let code = match first {
        Ok(Some(Order::Probe { clsid })) => probe(&clsid),
        Ok(Some(Order::Open { clsid, rate, channels, word })) => play(&clsid, rate, channels, word),
        _ => {
            tell(&Report::Failed("the first order was neither a probe nor an open".into()));
            2
        }
    };
    let _ = io::stdout().flush();
    unsafe { CoUninitialize() };
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sample_type_that_carries_the_word_untouched_is_taken() {
        assert_eq!(matches(Word::DsdU32Be, asio::DSD_INT8_MSB1), Some(false));
        assert_eq!(matches(Word::DsdU32Be, asio::DSD_INT8_LSB1), Some(true));
        assert_eq!(matches(Word::DsdU32Be, asio::DSD_INT8_NER8), None, "one sample a byte is not what the queues hold");
        assert_eq!(matches(Word::DsdU32Be, asio::INT32_LSB), None, "one-bit audio is never sent as PCM here");
        assert_eq!(matches(Word::S24In32, asio::INT32_LSB), Some(false));
        assert_eq!(matches(Word::S16, asio::INT32_LSB), None, "widening would be a conversion");
        assert_eq!(matches(Word::F32, asio::INT32_LSB), None);
    }
}
