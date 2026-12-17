//! The frames of a DSDIFF compressed with DST.
//!
//! The `DST ` chunk holds a `FRTE` chunk (how many frames there are and how
//! many a second) and then one `DSTF` chunk for each frame, each perhaps
//! followed by a `DSTC` with its CRC, which is skipped. A frame decodes to
//! the DSD of 1/75 of a second, one byte of each channel in turn, exactly as
//! a SACD track does (`chilpa-sacd` pins the same decoder).
//!
//! An optional `DSTI` chunk after it lists where each frame is. Without one,
//! or when its entries do not hold up, a frame is found by walking the chunk
//! headers. That walk happens once: what it passes is kept in an index and
//! the next seek to anything already passed is a lookup. It reads forward
//! through a buffer, a header at a time, with a time budget, because over a
//! network each read outside the window in hand is a request of its own.

use crate::dff::{chunk_at, invalid_chunk, next_chunk};
use crate::{DsdError, DsdInfo, Media};
use dst_decoder::decoder::DstDecoder;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::time::{Duration, Instant};

/// The frame rate of DST, and the only one the decoder reads.
const FRAME_RATE: u16 = 75;
/// Bytes read ahead. A DST frame takes some 5 KB, so a buffer this size
/// holds a dozen and a walk over the headers touches the media once for
/// each dozen, not once for each frame.
const BUFFER: usize = 64 * 1024;
/// A frame that does not save space is stored as it is, and an index
/// entry this large or larger is not one.
const MIN_FRAME_LIMIT: u64 = 64 * 1024;
/// The largest `DSTI` taken: 20 hours of frames.
const LARGEST_INDEX: u64 = 64 * 1024 * 1024;
/// Bytes of a `DSTI` entry: the offset and the length.
const ENTRY: u64 = 12;
/// The most frames kept in the index: six hours.
const MOST_INDEXED: usize = 75 * 3600 * 6;
/// How long one seek may spend walking headers it has not been past.
const WALK_BUDGET: Duration = Duration::from_secs(30);
/// Sub-chunks of the `DST ` chunk looked at for its `FRTE`.
const CHUNKS_SEARCHED: usize = 8;
/// Bytes of a chunk header.
const HEADER: u64 = 12;

/// What the container reader found around the frames.
pub(crate) struct Found {
    pub rate: u32,
    pub channels: u16,
    /// The `DST ` chunk: where its content starts and ends.
    pub start: u64,
    pub end: u64,
    /// The `DSTI` chunk's content, when there is one worth reading.
    pub index: Option<(u64, u64)>,
}

pub(crate) struct DstBody {
    file: BufReader<Box<dyn Media>>,
    decoder: DstDecoder,
    channels: usize,
    rate: u32,
    frames: u32,
    /// One-bit samples of each channel in a frame.
    per_frame: u64,
    /// Bytes of a decoded frame, all channels.
    decoded_len: usize,
    max_frame: u64,
    decoded: Vec<u8>,
    payload: Vec<u8>,
    start: u64,
    end: u64,
    /// Where each frame's header is, for the frames walked past in order.
    index: Vec<u64>,
    /// Where the walk goes on: the end of the last frame indexed.
    walked_to: u64,
    /// The `DSTI` chunk, until it is tried.
    listed: Option<(u64, u64)>,
    /// What the `DSTI` said, once it held up: where each frame's header is.
    stored: Option<Vec<u64>>,
    /// The frame to hand out next, and where to read from to get it.
    current: u32,
    cursor: u64,
    budget: Duration,
}

impl DstBody {
    pub(crate) fn open(file: BufReader<Box<dyn Media>>, found: Found) -> Result<(Self, DsdInfo), DsdError> {
        let mut file = BufReader::with_capacity(BUFFER, file.into_inner());
        let (frames, frame_rate) = frame_count(&mut file, found.start, found.end)?;
        if frame_rate == 0 {
            return Err(DsdError::Corrupt(chilpa_i18n::mark("the DST frame rate is zero").into()));
        }
        if frame_rate != FRAME_RATE {
            return Err(DsdError::Unsupported(chilpa_i18n::t_args(
                "DST at {} frames a second",
                &[&frame_rate.to_string()],
            )));
        }
        let bytes = found.rate / 8;
        if found.rate % 8 != 0 || bytes % u32::from(frame_rate) != 0 {
            return Err(DsdError::Unsupported(format!("{} Hz", found.rate)));
        }
        let per_frame = u64::from(found.rate / u32::from(frame_rate));
        let samples = u64::from(frames).checked_mul(per_frame).ok_or_else(invalid_chunk)?;
        let channels = usize::from(found.channels);
        let decoder = DstDecoder::new(channels, found.rate as usize).map_err(|e| DsdError::Unsupported(e.to_string()))?;
        let decoded_len = decoder.dsd_frame_bytes();
        if decoded_len != (bytes / u32::from(frame_rate)) as usize * channels {
            return Err(invalid_chunk());
        }
        let body = Self {
            file,
            decoder,
            channels,
            rate: found.rate,
            frames,
            per_frame,
            decoded_len,
            max_frame: (decoded_len as u64 * 2).max(MIN_FRAME_LIMIT),
            decoded: vec![0; decoded_len],
            payload: Vec::new(),
            start: found.start,
            end: found.end,
            index: Vec::new(),
            walked_to: found.start,
            listed: found.index,
            stored: None,
            current: 0,
            cursor: found.start,
            budget: WALK_BUDGET,
        };
        let info = DsdInfo { dsd_rate_hz: found.rate, channels: found.channels, samples };
        let mut body = body;
        body.file.seek(SeekFrom::Start(found.start))?;
        Ok((body, info))
    }

    pub(crate) fn next_block(&mut self) -> Result<Option<Vec<Vec<u8>>>, DsdError> {
        if self.current >= self.frames {
            return Ok(None);
        }
        self.read_frame()?;
        self.current += 1;
        // Nothing of a frame that did not decode whole is kept: on an error
        // the decoder fills it with 0x55, which is silence that would reach
        // the DAC as if it were the file's.
        match self.decoder.decode_frame(&self.payload, &mut self.decoded) {
            Ok(n) if n == self.decoded_len => {}
            Ok(n) => {
                return Err(DsdError::Corrupt(chilpa_i18n::t_args(
                    "a DST frame decoded to {} bytes and not {}",
                    &[&n.to_string(), &self.decoded_len.to_string()],
                )))
            }
            Err(e) => {
                return Err(DsdError::Corrupt(chilpa_i18n::t_args("a DST frame does not decode: {}", &[&e.to_string()])))
            }
        }
        let mut out = vec![Vec::with_capacity(self.decoded_len / self.channels); self.channels];
        for round in self.decoded.chunks_exact(self.channels) {
            for (channel, byte) in out.iter_mut().zip(round) {
                channel.push(*byte);
            }
        }
        Ok(Some(out))
    }

    /// Reads the next frame's payload from the cursor, and keeps where its
    /// header was when the index is in order up to it. What is not a frame
    /// is passed over.
    fn read_frame(&mut self) -> Result<(), DsdError> {
        loop {
            let Some(chunk) = chunk_at(&mut self.file, self.cursor, self.end)? else {
                return Err(too_few());
            };
            if &chunk.id != b"DSTF" {
                skip(&mut self.file, chunk.next - chunk.start)?;
                self.cursor = chunk.next;
                continue;
            }
            // Before anything is allocated for it.
            if chunk.len == 0 || chunk.len > self.max_frame {
                return Err(DsdError::Corrupt(chilpa_i18n::mark("a DST frame has a size no frame has").into()));
            }
            self.payload.clear();
            self.payload.resize(chunk.len as usize, 0);
            self.file.read_exact(&mut self.payload)?;
            skip(&mut self.file, chunk.next - chunk.end)?;
            self.cursor = chunk.next;
            let header = chunk.start - HEADER;
            match self.index.get(self.current as usize) {
                Some(known) if *known != header => return Err(not_there()),
                Some(_) => {}
                None if self.index.len() == self.current as usize && self.index.len() < MOST_INDEXED => {
                    self.index.push(header);
                    self.walked_to = chunk.next;
                }
                None => {}
            }
            return Ok(());
        }
    }

    pub(crate) fn seek(&mut self, sample: u64) -> Result<Option<u64>, DsdError> {
        let target = (sample / self.per_frame).min(u64::from(self.frames)) as u32;
        if target >= self.frames {
            // Past the end is the end.
            self.current = self.frames;
            self.cursor = self.end;
            self.file.seek(SeekFrom::Start(self.end))?;
            return Ok(Some(u64::from(self.frames) * self.per_frame));
        }
        // The walk moves the file; the cursor is where playing goes on.
        let at = match self.locate(target) {
            Ok(Some(at)) => at,
            Ok(None) => {
                self.file.seek(SeekFrom::Start(self.cursor))?;
                return Ok(None);
            }
            Err(e) => {
                let _ = self.file.seek(SeekFrom::Start(self.cursor));
                return Err(e);
            }
        };
        // Nothing of the frames before carries over.
        self.decoder = DstDecoder::new(self.channels, self.rate as usize).map_err(|e| DsdError::Unsupported(e.to_string()))?;
        self.file.seek(SeekFrom::Start(at))?;
        self.current = target;
        self.cursor = at;
        Ok(Some(u64::from(target) * self.per_frame))
    }

    /// Where the header of frame `target` is. `None` when the walk to it ran
    /// out of its time: the source stays where it was.
    fn locate(&mut self, target: u32) -> Result<Option<u64>, DsdError> {
        if let Some(at) = self.index.get(target as usize) {
            return Ok(Some(*at));
        }
        if let Some(listed) = self.listed.take() {
            // A read that fails here is no reason to lose the seek: the
            // headers say the same.
            self.stored = self.read_listing(listed).unwrap_or(None);
        }
        if let Some(stored) = &self.stored {
            if let Some(at) = stored.get(target as usize).copied() {
                if self.is_frame_at(at)? {
                    return Ok(Some(at));
                }
            }
            // An index that sends a seek to something that is not a frame is
            // not trusted again.
            self.stored = None;
        }
        self.walk_to(target)
    }

    /// Whether a `DSTF` chunk of a size a frame can be starts at `at`.
    fn is_frame_at(&mut self, at: u64) -> Result<bool, DsdError> {
        if at < self.start || at >= self.end {
            return Ok(false);
        }
        self.file.seek(SeekFrom::Start(at))?;
        Ok(match next_chunk(&mut self.file, self.end) {
            Ok(Some(chunk)) => &chunk.id == b"DSTF" && chunk.len > 0 && chunk.len <= self.max_frame,
            _ => false,
        })
    }

    /// Walks the headers from where the walk stopped last time until frame
    /// `target` is indexed, reading forward through the buffer.
    fn walk_to(&mut self, target: u32) -> Result<Option<u64>, DsdError> {
        let began = Instant::now();
        self.file.seek(SeekFrom::Start(self.walked_to))?;
        let mut steps = 0u32;
        while self.index.len() <= target as usize {
            if self.index.len() >= MOST_INDEXED {
                return Ok(None);
            }
            steps += 1;
            if steps % 64 == 0 && began.elapsed() >= self.budget {
                return Ok(None);
            }
            let Some(chunk) = chunk_at(&mut self.file, self.walked_to, self.end)? else {
                return Err(too_few());
            };
            if &chunk.id == b"DSTF" {
                self.index.push(chunk.start - HEADER);
            }
            skip(&mut self.file, chunk.next - chunk.start)?;
            self.walked_to = chunk.next;
        }
        Ok(self.index.get(target as usize).copied())
    }

    /// Reads the `DSTI` and keeps what holds up: one entry for each frame,
    /// in order, inside the frames, of sizes a frame can be, and the first
    /// one where the first frame is. DSDIFF 1.5 has the entry point at the
    /// frame's data, and some programs at its `DSTF` header: both are
    /// taken. `None` for anything else, which leaves the walk to do it.
    fn read_listing(&mut self, (at, len): (u64, u64)) -> Result<Option<Vec<u64>>, DsdError> {
        if len % ENTRY != 0 || len > LARGEST_INDEX || len / ENTRY != u64::from(self.frames) || len == 0 {
            return Ok(None);
        }
        // The first frame, which the entries are checked against.
        if self.walk_to(0)?.is_none() {
            return Ok(None);
        }
        let Some(first) = self.index.first().copied() else { return Ok(None) };
        self.file.seek(SeekFrom::Start(first))?;
        let Some(head) = next_chunk(&mut self.file, self.end)? else { return Ok(None) };
        let first_len = head.len;
        self.file.seek(SeekFrom::Start(at))?;
        let mut raw = vec![0u8; len as usize];
        self.file.read_exact(&mut raw)?;
        let mut entries = Vec::with_capacity(raw.len() / ENTRY as usize);
        for entry in raw.chunks_exact(ENTRY as usize) {
            let mut offset = [0u8; 8];
            let mut length = [0u8; 4];
            offset.copy_from_slice(&entry[..8]);
            length.copy_from_slice(&entry[8..]);
            entries.push((u64::from_be_bytes(offset), u64::from(u32::from_be_bytes(length))));
        }
        let Some(&(first_offset, first_length)) = entries.first() else { return Ok(None) };
        let shift = if first_offset == first + HEADER && first_length == first_len {
            HEADER
        } else if first_offset == first {
            0
        } else {
            return Ok(None);
        };
        let mut headers = Vec::with_capacity(entries.len());
        let mut after = self.start;
        for (offset, length) in entries {
            let Some(header) = offset.checked_sub(shift) else { return Ok(None) };
            if header < after || header >= self.end || length > self.max_frame {
                return Ok(None);
            }
            after = header + 1;
            headers.push(header);
        }
        Ok(Some(headers))
    }
}

/// The frame count and rate of the `FRTE` chunk, first in the `DST ` chunk.
fn frame_count(file: &mut BufReader<Box<dyn Media>>, start: u64, end: u64) -> Result<(u32, u16), DsdError> {
    file.seek(SeekFrom::Start(start))?;
    for _ in 0..CHUNKS_SEARCHED {
        let Some(sub) = next_chunk(file, end)? else { break };
        if &sub.id == b"FRTE" {
            if sub.len < 6 {
                return Err(invalid_chunk());
            }
            let mut bytes = [0u8; 6];
            file.read_exact(&mut bytes)?;
            return Ok((u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]), u16::from_be_bytes([bytes[4], bytes[5]])));
        }
        skip(file, sub.next - sub.start)?;
    }
    Err(DsdError::Corrupt(chilpa_i18n::mark("the FRTE chunk is missing").into()))
}

/// Moves forward by `bytes`, which stays in the buffer when it can.
fn skip(file: &mut BufReader<Box<dyn Media>>, bytes: u64) -> Result<(), DsdError> {
    let bytes = i64::try_from(bytes).map_err(|_| invalid_chunk())?;
    file.seek_relative(bytes)?;
    Ok(())
}

/// The frames ran out before the count in the file says. An error and not
/// the end of the track: the queue would go on as if all of it had played.
fn too_few() -> DsdError {
    DsdError::Corrupt(chilpa_i18n::mark("the DST frames end before the count the file gives").into())
}

fn not_there() -> DsdError {
    DsdError::Corrupt(chilpa_i18n::mark("a DST frame is not where the index says").into())
}
