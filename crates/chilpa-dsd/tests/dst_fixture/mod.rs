//! A DSDIFF compressed with DST, built from frames the decoder passes
//! through: a DST frame whose first byte is zero is not coded, and the DSD
//! bytes after it are the frame as it plays (`dst-decoder`'s own
//! `read_dsd_frame`). What comes out of the reader can then be compared byte
//! for byte with what went in, per channel.

#![allow(dead_code)]

use std::path::PathBuf;

pub const RATE: u32 = 2_822_400; // DSD64
/// Bytes of one channel in a frame at DSD64.
pub const FRAME_BYTES: usize = 4704;

pub fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// How the `DSTI` is written, if at all.
#[derive(Clone, Copy, PartialEq)]
pub enum Index {
    None,
    /// DSDIFF 1.5: the offset is the frame's data.
    Payload,
    /// The offset is the `DSTF` chunk's header.
    Header,
    /// Offsets that point at nothing.
    Garbage,
    /// One entry too few.
    Short,
    /// A byte more than whole entries.
    Odd,
}

pub struct Build {
    pub channels: usize,
    pub rate: u32,
    pub frames: u32,
    /// What `FRTE` says, when it is not `frames`.
    pub counted_frames: Option<u32>,
    pub frame_rate: u16,
    /// A `DSTC` after every frame.
    pub crc: bool,
    pub index: Index,
    /// What `CMPR` says, and the id of the chunk with the audio.
    pub compression: [u8; 4],
    pub audio: [u8; 4],
    /// The payloads of the `DSTF` chunks, when they are not the frames.
    pub payloads: Option<Vec<Vec<u8>>>,
    /// The last frame's pad byte left out of the `DST ` chunk, as a program
    /// that counted the chunk without it writes it.
    pub bare_last_pad: bool,
}

impl Build {
    pub fn stereo(frames: u32) -> Self {
        Self {
            channels: 2,
            rate: RATE,
            frames,
            counted_frames: None,
            frame_rate: 75,
            crc: false,
            index: Index::None,
            compression: *b"DST ",
            audio: *b"DST ",
            payloads: None,
            bare_last_pad: false,
        }
    }
}

/// The byte `index` of `channel` in frame `frame`: different for every
/// channel and every frame, so a mix-up shows.
pub fn byte(frame: u32, index: usize, channel: usize) -> u8 {
    ((frame as usize * 31 + index * 7 + channel * 101 + 5) % 251) as u8
}

/// The DSD bytes of frame `frame`, channels interleaved byte by byte.
pub fn decoded(build: &Build, frame: u32) -> Vec<u8> {
    let bytes = (build.rate / 8 / 75) as usize;
    let mut out = Vec::with_capacity(bytes * build.channels);
    for i in 0..bytes {
        for c in 0..build.channels {
            out.push(byte(frame, i, c));
        }
    }
    out
}

/// The whole channel `channel`, every frame after the other.
pub fn channel_bytes(build: &Build, channel: usize) -> Vec<u8> {
    let bytes = (build.rate / 8 / 75) as usize;
    (0..build.frames).flat_map(|f| (0..bytes).map(move |i| byte(f, i, channel))).collect()
}

/// The bytes of the file, and where each frame's `DSTF` header is.
pub fn bytes(build: &Build) -> (Vec<u8>, Vec<usize>) {
    let ids: [&[u8; 4]; 6] = [b"SLFT", b"SRGT", b"C   ", b"LFE ", b"LS  ", b"RS  "];
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"FS  ", &build.rate.to_be_bytes()));
    let mut channel_ids = (build.channels as u16).to_be_bytes().to_vec();
    for id in ids.iter().take(build.channels) {
        channel_ids.extend_from_slice(*id);
    }
    prop.extend(chunk(b"CHNL", &channel_ids));
    let mut compression = build.compression.to_vec();
    compression.push(3);
    compression.extend_from_slice(b"raw");
    prop.extend(chunk(b"CMPR", &compression));
    let mut head = b"DSD ".to_vec();
    head.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
    head.extend(chunk(b"PROP", &prop));

    let mut count_chunk = build.counted_frames.unwrap_or(build.frames).to_be_bytes().to_vec();
    count_chunk.extend_from_slice(&build.frame_rate.to_be_bytes());
    let mut audio = chunk(b"FRTE", &count_chunk);
    // Offsets are absolute: FRM8's header, the form's head, the `DST ` header.
    let audio_at = 12 + head.len() + 12;
    let mut headers = Vec::new();
    let mut lengths = Vec::new();
    for f in 0..build.frames {
        let mut frame = vec![0u8];
        frame.extend(decoded(build, f));
        if let Some(payloads) = &build.payloads {
            frame = payloads[f as usize].clone();
        }
        headers.push(audio_at + audio.len());
        lengths.push(frame.len());
        audio.extend(chunk(b"DSTF", &frame));
        if build.crc {
            audio.extend(chunk(b"DSTC", &[1, 2, 3, 4]));
        }
    }
    if build.bare_last_pad {
        audio.pop();
    }
    let mut form = head;
    form.extend(chunk(&build.audio, &audio));
    let mut entries = Vec::new();
    for (i, (header, length)) in headers.iter().zip(&lengths).enumerate() {
        let offset = match build.index {
            Index::Payload => *header as u64 + 12,
            Index::Header => *header as u64,
            Index::Garbage => 7 + i as u64,
            _ => 0,
        };
        entries.extend_from_slice(&offset.to_be_bytes());
        entries.extend_from_slice(&(*length as u32).to_be_bytes());
    }
    if build.index == Index::Short {
        entries.truncate(entries.len().saturating_sub(12));
    }
    if build.index == Index::Odd {
        entries.push(0);
    }
    if build.index != Index::None {
        form.extend(chunk(b"DSTI", &entries));
    }
    form.extend(chunk(b"DIIN", b"x"));
    (chunk(b"FRM8", &form), headers)
}

pub struct Fixture(pub PathBuf);

impl Fixture {
    pub fn new(name: &str, bytes: &[u8]) -> Self {
        let path = std::env::temp_dir().join(format!("chilpa-dsd-dst-{}-{name}.dff", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
