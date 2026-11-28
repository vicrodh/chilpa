//! Holding one driver for one stream.
//!
//! The first order decides what this process is for: a `Probe` asks the
//! driver what it plays and leaves; an `Open` starts a stream that lives
//! until `Close` or until Chilpa closes the pipe. The driver is loaded and
//! called on this process's main thread, which pumps window messages the
//! way a driver written for a desktop host expects. Music arrives on a
//! reader thread and waits in per-channel queues; the driver's own thread
//! takes it in `buffer_switch`.
//!
//! In one-bit mode the interface does not say what its buffer size counts.
//! Until the first switches have been timed the buffers carry silence only,
//! and the size is read as samples, eight to a byte -- the reading that
//! never writes past what the driver allocated. If the timing says the size
//! counts bytes, the whole buffer is filled from then on. If it says
//! neither, the stream stops rather than guess.

use chilpa_asio_host::asio::{self, BufferInfo, Callbacks, Driver, Iasio};
use chilpa_asio_host::protocol::{Caps, Order, Report, Word};
use chilpa_asio_host::stream::{self, Queues, Unit};
use std::ffi::c_void;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
/// Music held ahead of the driver, in seconds.
const QUEUE_SECONDS: f64 = 0.25;
/// Buffer switches timed before one-bit music is let through.
const TIMED_SWITCHES: usize = 9;
/// How often the main thread reports and looks at its orders.
const TICK: Duration = Duration::from_millis(20);

/// What the reader thread and the driver's thread share.
struct Shared {
    queues: Mutex<Queues>,
    paused: AtomicBool,
    /// Bytes per channel given to the driver as music.
    played: AtomicU64,
    switches: AtomicU64,
    /// Why the stream cannot go on, once it cannot.
    lost: Mutex<Option<String>>,
    /// Bytes per channel the queues hold at most.
    capacity: usize,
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
    /// Samples per second per channel in one-bit mode, 0 for PCM.
    dsd_rate: f64,
    /// Bytes per channel written at each switch.
    half: AtomicUsize,
    /// Set once the buffer's unit is known; until then only silence goes.
    settled: AtomicBool,
    timing: Mutex<(Option<Instant>, Vec<f64>)>,
    unit: Mutex<Option<Unit>>,
    ready: bool,
}

static ENGINE: Mutex<Option<Arc<Engine>>> = Mutex::new(None);
/// Set by a driver that asks to be reset; read by the main thread.
static RESET: AtomicBool = AtomicBool::new(false);

fn engine() -> Option<Arc<Engine>> {
    ENGINE.lock().ok().and_then(|e| e.clone())
}

impl Engine {
    fn switch(&self, index: i32) {
        let side = (index & 1) as usize;
        if !self.settled.load(Ordering::Acquire) {
            self.time_switch();
        }
        let half = self.half.load(Ordering::Acquire);
        let mut outputs: Vec<&mut [u8]> = self
            .buffers
            .iter()
            // SAFETY: the driver allocated each half buffer for the size it
            // was asked to create, and `half` never exceeds that size in its
            // unit; the driver does not touch the half it handed over until
            // the next switch.
            .map(|b| unsafe { std::slice::from_raw_parts_mut(b[side] as *mut u8, half) })
            .collect();
        let quiet = !self.settled.load(Ordering::Acquire) || self.shared.paused.load(Ordering::Acquire);
        match self.shared.queues.lock() {
            Ok(mut queues) if !quiet => {
                let given = queues.fill(&mut outputs);
                self.shared.played.fetch_add(given as u64, Ordering::AcqRel);
            }
            Ok(queues) => {
                let silence = queues.silence();
                outputs.iter_mut().for_each(|o| o.fill(silence));
            }
            Err(_) => outputs.iter_mut().for_each(|o| o.fill(stream::silence(self.word, false))),
        }
        if self.ready {
            self.driver.output_ready();
        }
        self.shared.switches.fetch_add(1, Ordering::AcqRel);
    }

    /// Times the switches of a one-bit stream until its unit is known.
    fn time_switch(&self) {
        if self.dsd_rate <= 0.0 {
            self.settled.store(true, Ordering::Release);
            return;
        }
        let Ok(mut timing) = self.timing.lock() else { return };
        let now = Instant::now();
        if let Some(last) = timing.0.replace(now) {
            timing.1.push((now - last).as_secs_f64());
        }
        if timing.1.len() < TIMED_SWITCHES {
            return;
        }
        let measured = stream::median(std::mem::take(&mut timing.1)).unwrap_or(0.0);
        match stream::unit_from_interval(measured, self.dsd_rate, self.size) {
            Some(unit) => {
                self.half.store(stream::half_bytes(self.word, self.size, unit), Ordering::Release);
                if let Ok(mut known) = self.unit.lock() {
                    *known = Some(unit);
                }
                self.settled.store(true, Ordering::Release);
            }
            None => self.shared.lose(&format!(
                "the driver's buffer switches came every {:.3} ms, which matches neither reading of its size ({})",
                measured * 1000.0,
                self.size
            )),
        }
    }
}

extern "C" fn buffer_switch(index: i32, _direct: i32) {
    if let Some(engine) = engine() {
        // A panic must not cross into the driver.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.switch(index)));
    }
}

extern "C" fn sample_rate_did_change(_rate: f64) {
    RESET.store(true, Ordering::Release);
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

fn open(clsid: &str, rate: u32, channels: u16, word: Word) -> Result<(Arc<Driver>, Arc<Engine>), String> {
    let driver = Arc::new(load(clsid)?);
    let dsd = word.is_dsd();
    if dsd {
        if !driver.can_do_io_format(asio::DSD_FORMAT) || !driver.set_io_format(asio::DSD_FORMAT) {
            return Err("this driver plays no native DSD".into());
        }
    } else {
        driver.set_io_format(asio::PCM_FORMAT);
    }
    let driver_rate = if dsd { f64::from(rate) * 32.0 } else { f64::from(rate) };
    if !driver.can_sample_rate(driver_rate) || driver.set_sample_rate(driver_rate) != asio::ASE_OK {
        return Err(format!("the driver does not play {driver_rate} Hz"));
    }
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
    if driver.create_buffers(&mut infos, size, &CALLBACKS) != asio::ASE_OK {
        return Err(format!("the driver would not make its buffers: {}", driver.error_message()));
    }
    let buffers: Vec<[usize; 2]> = infos.iter().map(|i| [i.buffers[0] as usize, i.buffers[1] as usize]).collect();
    let half = stream::half_bytes(word, size, Unit::Samples);
    let queues = Queues::new(usize::from(channels), word, low_bit_first);
    for pair in &buffers {
        for &buffer in pair {
            // SAFETY: as in `switch`: `half` is within what was allocated.
            unsafe { std::slice::from_raw_parts_mut(buffer as *mut u8, half) }.fill(queues.silence());
        }
    }
    let per_second = f64::from(rate) * word.bytes() as f64;
    let shared = Arc::new(Shared {
        queues: Mutex::new(queues),
        paused: AtomicBool::new(false),
        played: AtomicU64::new(0),
        switches: AtomicU64::new(0),
        lost: Mutex::new(None),
        capacity: ((per_second * QUEUE_SECONDS) as usize).max(half * 2),
    });
    let engine = Arc::new(Engine {
        driver: driver.clone(),
        shared,
        buffers,
        size,
        word,
        dsd_rate: if dsd { driver_rate } else { 0.0 },
        half: AtomicUsize::new(half),
        settled: AtomicBool::new(!dsd),
        timing: Mutex::new((None, Vec::new())),
        unit: Mutex::new(None),
        ready: driver.output_ready(),
    });
    if let Ok(mut slot) = ENGINE.lock() {
        *slot = Some(engine.clone());
    }
    if driver.start() != asio::ASE_OK {
        ENGINE.lock().ok().map(|mut slot| slot.take());
        driver.dispose_buffers();
        return Err(format!("the driver would not start the stream: {}", driver.error_message()));
    }
    Ok((driver, engine))
}

/// What the reader thread hands the main thread.
enum Event {
    Drain,
    Close,
}

/// Reads orders until the pipe closes. Music goes straight into the queues,
/// waiting while they are full, so that the pipe holds Chilpa back.
fn read_orders(shared: Arc<Shared>, events: mpsc::Sender<Event>) {
    let mut input = io::stdin().lock();
    loop {
        let order = match Order::read_from(&mut input) {
            Ok(Some(order)) => order,
            Ok(None) | Err(_) => break,
        };
        match order {
            Order::Data(bytes) => {
                let mut rest: &[u8] = &bytes;
                loop {
                    if shared.lost.lock().map(|l| l.is_some()).unwrap_or(true) {
                        break;
                    }
                    let Ok(mut queues) = shared.queues.lock() else { return };
                    let frame = queues.frame_bytes().max(1);
                    if rest.len() < frame {
                        break;
                    }
                    let room = shared.capacity.saturating_sub(queues.queued()) / queues.word_bytes().max(1);
                    let frames = (rest.len() / frame).min(room);
                    if frames == 0 {
                        drop(queues);
                        std::thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    let taken = queues.push(&rest[..frames * frame]);
                    rest = &rest[taken..];
                }
            }
            Order::Pause(on) => shared.paused.store(on, Ordering::Release),
            Order::Flush => {
                if let Ok(mut queues) = shared.queues.lock() {
                    queues.clear();
                }
            }
            Order::Drain => {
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
        return close(driver, engine, word);
    }
    let (events_tx, events) = mpsc::channel();
    let shared = engine.shared.clone();
    std::thread::spawn(move || read_orders(shared, events_tx));
    let mut drain_at: Option<u64> = None;
    let mut reported_unit = false;
    loop {
        pump();
        match events.recv_timeout(TICK) {
            Ok(Event::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Event::Drain) => drain_at = Some(u64::MAX),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if RESET.load(Ordering::Acquire) {
            engine.shared.lose("the driver asked to be reset");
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
        let queued = engine.shared.queues.lock().map(|q| q.queued_frames()).unwrap_or(0);
        let half_frames = engine.half.load(Ordering::Acquire) as u64 / word_bytes;
        let played = engine.shared.played.load(Ordering::Acquire) / word_bytes;
        if !tell(&Report::Level { played, held: queued + if queued > 0 { half_frames } else { 0 } }) {
            break;
        }
        if let Some(at) = drain_at {
            let switches = engine.shared.switches.load(Ordering::Acquire);
            if queued > 0 {
                drain_at = Some(u64::MAX);
            } else if at == u64::MAX {
                // Empty now: two more switches play out the halves in flight.
                drain_at = Some(switches + 2);
            } else if switches >= at {
                drain_at = None;
                if !tell(&Report::Drained) {
                    break;
                }
            }
        }
    }
    close(driver, engine, word)
}

fn close(driver: Arc<Driver>, engine: Arc<Engine>, word: Word) -> i32 {
    driver.stop();
    ENGINE.lock().ok().map(|mut slot| slot.take());
    driver.dispose_buffers();
    if word.is_dsd() {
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
