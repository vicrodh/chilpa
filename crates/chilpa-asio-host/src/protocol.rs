//! Messages over the host's standard input (orders) and output (reports).
//!
//! Each message is one tag byte, a little-endian `u32` length and that many
//! bytes of payload. Audio travels in the same stream as the orders, so a
//! flush or a pause can never overtake music written before it, and the
//! pipe's own buffer is the back-pressure: the host stops reading when its
//! ring is full and Chilpa's writer thread waits on the pipe.

use std::io::{self, Read, Write};

/// The most one message may carry. Anything larger is a broken stream, not
/// audio: Chilpa sends music in pieces of a few kilobytes.
pub const MAX_PAYLOAD: usize = 1 << 20;

/// How each sample of the stream is laid out, as the core packs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    S16,
    S24Packed,
    S24In32,
    S32,
    F32,
    /// One-bit audio, 32 samples per channel in four bytes in time order,
    /// the earliest sample in the highest bit of the first byte.
    DsdU32Be,
}

impl Word {
    /// Bytes each channel takes per frame.
    pub fn bytes(self) -> usize {
        match self {
            Word::S16 => 2,
            Word::S24Packed => 3,
            Word::S24In32 | Word::S32 | Word::F32 | Word::DsdU32Be => 4,
        }
    }

    pub fn is_dsd(self) -> bool {
        self == Word::DsdU32Be
    }

    fn code(self) -> u8 {
        match self {
            Word::S16 => 1,
            Word::S24Packed => 2,
            Word::S24In32 => 3,
            Word::S32 => 4,
            Word::F32 => 5,
            Word::DsdU32Be => 6,
        }
    }

    fn from_code(code: u8) -> Option<Word> {
        Some(match code {
            1 => Word::S16,
            2 => Word::S24Packed,
            3 => Word::S24In32,
            4 => Word::S32,
            5 => Word::F32,
            6 => Word::DsdU32Be,
            _ => return None,
        })
    }
}

/// What Chilpa asks of the host.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Load the driver, say what it plays and let it go.
    Probe { clsid: String },
    /// Load the driver and start a stream. `rate` is frames per second of
    /// the stream as the core counts them; for one-bit audio that is the
    /// DSD rate over 32.
    Open { clsid: String, rate: u32, channels: u16, word: Word },
    /// Interleaved frames, whole ones.
    Data(Vec<u8>),
    Pause(bool),
    /// Throw away what has not been played.
    Flush,
    /// Report `Drained` once everything written has been played.
    Drain,
    Close,
}

/// What a driver plays, as the host found it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Caps {
    pub name: String,
    pub outputs: u16,
    /// The ASIO sample type of the first output in PCM mode.
    pub pcm_type: i32,
    pub pcm_rates: Vec<u32>,
    /// The ASIO sample type in DSD mode, 0 when the driver has none.
    pub dsd_type: i32,
    /// DSD rates in bits per second per channel (2 822 400 for DSD64).
    pub dsd_rates: Vec<u32>,
}

/// What the host tells Chilpa.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Caps(Caps),
    /// The stream runs. `buffer` is the driver's half buffer in frames of
    /// the stream.
    Opened { buffer: u32 },
    Failed(String),
    /// Frames played since the stream opened; frames the host holds and
    /// has not played, its queues and the two halves the driver may still
    /// be playing; frames of music read off the pipe since the stream
    /// opened; and how many flushes the host has carried out. Chilpa sends
    /// only as much as these leave room for, so the host never has to stop
    /// reading the pipe and an order never waits behind music.
    Level { played: u64, held: u64, received: u64, flushes: u32 },
    /// Everything written has played. `drains` is how many drain orders the
    /// host had read by then, so an answer to a drain given up on is told
    /// apart from the answer to the next.
    Drained { drains: u32 },
    /// The driver asked to be reset or the device went away.
    Lost(String),
}

const PROBE: u8 = 1;
const OPEN: u8 = 2;
const DATA: u8 = 3;
const PAUSE: u8 = 4;
const FLUSH: u8 = 5;
const DRAIN: u8 = 6;
const CLOSE: u8 = 7;
const CAPS: u8 = 101;
const OPENED: u8 = 102;
const FAILED: u8 = 103;
const LEVEL: u8 = 104;
const DRAINED: u8 = 105;
const LOST: u8 = 106;

fn frame(out: &mut impl Write, tag: u8, payload: &[u8]) -> io::Result<()> {
    let length = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "message too long"))?;
    let mut head = [0u8; 5];
    head[0] = tag;
    head[1..].copy_from_slice(&length.to_le_bytes());
    out.write_all(&head)?;
    out.write_all(payload)?;
    out.flush()
}

fn read_frame(input: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0u8; 5];
    match input.read_exact(&mut head[..1]) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    input.read_exact(&mut head[1..])?;
    let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if length > MAX_PAYLOAD {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too long"));
    }
    let mut payload = vec![0u8; length];
    input.read_exact(&mut payload)?;
    Ok(Some((head[0], payload)))
}

fn put_text(out: &mut Vec<u8>, text: &str) {
    let bytes = text.as_bytes();
    let length = bytes.len().min(usize::from(u16::MAX));
    out.extend_from_slice(&(length as u16).to_le_bytes());
    out.extend_from_slice(&bytes[..length]);
}

fn put_rates(out: &mut Vec<u8>, rates: &[u32]) {
    let count = rates.len().min(usize::from(u16::MAX));
    out.extend_from_slice(&(count as u16).to_le_bytes());
    for rate in &rates[..count] {
        out.extend_from_slice(&rate.to_le_bytes());
    }
}

/// Reads fields off a payload, failing on a short one.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn take(&mut self, n: usize) -> io::Result<&[u8]> {
        if self.0.len() < n {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "short message"));
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> io::Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> io::Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> io::Result<i32> {
        Ok(self.u32()? as i32)
    }
    fn u64(&mut self) -> io::Result<u64> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
    fn text(&mut self) -> io::Result<String> {
        let length = usize::from(self.u16()?);
        Ok(String::from_utf8_lossy(self.take(length)?).into_owned())
    }
    fn rates(&mut self) -> io::Result<Vec<u32>> {
        let count = usize::from(self.u16()?);
        (0..count).map(|_| self.u32()).collect()
    }
}

impl Order {
    pub fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Order::Probe { clsid } => {
                let mut p = Vec::new();
                put_text(&mut p, clsid);
                frame(out, PROBE, &p)
            }
            Order::Open { clsid, rate, channels, word } => {
                let mut p = Vec::new();
                put_text(&mut p, clsid);
                p.extend_from_slice(&rate.to_le_bytes());
                p.extend_from_slice(&channels.to_le_bytes());
                p.push(word.code());
                frame(out, OPEN, &p)
            }
            Order::Data(bytes) => frame(out, DATA, bytes),
            Order::Pause(on) => frame(out, PAUSE, &[u8::from(*on)]),
            Order::Flush => frame(out, FLUSH, &[]),
            Order::Drain => frame(out, DRAIN, &[]),
            Order::Close => frame(out, CLOSE, &[]),
        }
    }

    /// The next order, or `None` once Chilpa has closed the pipe.
    pub fn read_from(input: &mut impl Read) -> io::Result<Option<Order>> {
        let Some((tag, payload)) = read_frame(input)? else { return Ok(None) };
        let mut f = Fields(&payload);
        Ok(Some(match tag {
            PROBE => Order::Probe { clsid: f.text()? },
            OPEN => {
                let clsid = f.text()?;
                let rate = f.u32()?;
                let channels = f.u16()?;
                let word = Word::from_code(f.u8()?)
                    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unknown sample word"))?;
                Order::Open { clsid, rate, channels, word }
            }
            DATA => Order::Data(payload),
            PAUSE => Order::Pause(f.u8()? != 0),
            FLUSH => Order::Flush,
            DRAIN => Order::Drain,
            CLOSE => Order::Close,
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown order")),
        }))
    }
}

impl Report {
    pub fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Report::Caps(caps) => {
                let mut p = Vec::new();
                put_text(&mut p, &caps.name);
                p.extend_from_slice(&caps.outputs.to_le_bytes());
                p.extend_from_slice(&caps.pcm_type.to_le_bytes());
                put_rates(&mut p, &caps.pcm_rates);
                p.extend_from_slice(&caps.dsd_type.to_le_bytes());
                put_rates(&mut p, &caps.dsd_rates);
                frame(out, CAPS, &p)
            }
            Report::Opened { buffer } => frame(out, OPENED, &buffer.to_le_bytes()),
            Report::Failed(text) => {
                let mut p = Vec::new();
                put_text(&mut p, text);
                frame(out, FAILED, &p)
            }
            Report::Level { played, held, received, flushes } => {
                let mut p = Vec::with_capacity(28);
                p.extend_from_slice(&played.to_le_bytes());
                p.extend_from_slice(&held.to_le_bytes());
                p.extend_from_slice(&received.to_le_bytes());
                p.extend_from_slice(&flushes.to_le_bytes());
                frame(out, LEVEL, &p)
            }
            Report::Drained { drains } => frame(out, DRAINED, &drains.to_le_bytes()),
            Report::Lost(text) => {
                let mut p = Vec::new();
                put_text(&mut p, text);
                frame(out, LOST, &p)
            }
        }
    }

    /// The next report, or `None` once the host has gone.
    pub fn read_from(input: &mut impl Read) -> io::Result<Option<Report>> {
        let Some((tag, payload)) = read_frame(input)? else { return Ok(None) };
        let mut f = Fields(&payload);
        Ok(Some(match tag {
            CAPS => Report::Caps(Caps {
                name: f.text()?,
                outputs: f.u16()?,
                pcm_type: f.i32()?,
                pcm_rates: f.rates()?,
                dsd_type: f.i32()?,
                dsd_rates: f.rates()?,
            }),
            OPENED => Report::Opened { buffer: f.u32()? },
            FAILED => Report::Failed(f.text()?),
            LEVEL => Report::Level { played: f.u64()?, held: f.u64()?, received: f.u64()?, flushes: f.u32()? },
            DRAINED => Report::Drained { drains: f.u32()? },
            LOST => Report::Lost(f.text()?),
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown report")),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order_round_trip(order: Order) {
        let mut wire = Vec::new();
        order.write_to(&mut wire).unwrap();
        let mut input = wire.as_slice();
        assert_eq!(Order::read_from(&mut input).unwrap(), Some(order));
        assert!(input.is_empty(), "the message is read whole and no further");
    }

    fn report_round_trip(report: Report) {
        let mut wire = Vec::new();
        report.write_to(&mut wire).unwrap();
        let mut input = wire.as_slice();
        assert_eq!(Report::read_from(&mut input).unwrap(), Some(report));
        assert!(input.is_empty());
    }

    #[test]
    fn every_order_reads_back_as_it_was_written() {
        order_round_trip(Order::Probe { clsid: "{4F16ACAA-22B1-4624-9D15-E232CDC6990C}".into() });
        for word in [Word::S16, Word::S24Packed, Word::S24In32, Word::S32, Word::F32, Word::DsdU32Be] {
            order_round_trip(Order::Open { clsid: "{X}".into(), rate: 88_200, channels: 2, word });
        }
        order_round_trip(Order::Data(vec![0x69; 4096]));
        order_round_trip(Order::Pause(true));
        order_round_trip(Order::Pause(false));
        order_round_trip(Order::Flush);
        order_round_trip(Order::Drain);
        order_round_trip(Order::Close);
    }

    #[test]
    fn every_report_reads_back_as_it_was_written() {
        report_round_trip(Report::Caps(Caps {
            name: "BRAVO-HD".into(),
            outputs: 2,
            pcm_type: 18,
            pcm_rates: vec![44_100, 48_000, 352_800, 384_000],
            dsd_type: 33,
            dsd_rates: vec![2_822_400, 5_644_800],
        }));
        report_round_trip(Report::Opened { buffer: 512 });
        report_round_trip(Report::Failed("the driver would not start".into()));
        report_round_trip(Report::Level { played: u64::MAX - 1, held: 4096, received: 1 << 40, flushes: 7 });
        report_round_trip(Report::Drained { drains: 3 });
        report_round_trip(Report::Lost("reset requested".into()));
    }

    #[test]
    fn a_closed_pipe_is_the_end_and_a_cut_message_is_an_error() {
        assert_eq!(Order::read_from(&mut [].as_slice()).unwrap(), None);
        let mut wire = Vec::new();
        Order::Data(vec![1, 2, 3, 4]).write_to(&mut wire).unwrap();
        wire.truncate(wire.len() - 1);
        assert!(Order::read_from(&mut wire.as_slice()).is_err(), "half a message is not a message");
    }

    #[test]
    fn a_length_past_the_limit_is_refused_before_anything_is_allocated() {
        let mut wire = vec![DATA];
        wire.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(Order::read_from(&mut wire.as_slice()).is_err());
    }

    #[test]
    fn several_messages_in_a_row_come_out_in_order() {
        let mut wire = Vec::new();
        Order::Data(vec![1; 8]).write_to(&mut wire).unwrap();
        Order::Flush.write_to(&mut wire).unwrap();
        Order::Data(vec![2; 8]).write_to(&mut wire).unwrap();
        let mut input = wire.as_slice();
        assert_eq!(Order::read_from(&mut input).unwrap(), Some(Order::Data(vec![1; 8])));
        assert_eq!(Order::read_from(&mut input).unwrap(), Some(Order::Flush), "a flush never overtakes the music before it");
        assert_eq!(Order::read_from(&mut input).unwrap(), Some(Order::Data(vec![2; 8])));
        assert_eq!(Order::read_from(&mut input).unwrap(), None);
    }
}
