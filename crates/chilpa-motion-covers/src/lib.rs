//! A record's moving cover: which file is one, and what showing it costs.
//!
//! It never stands in for the cover. That one stays where it is, and this
//! says only whether there is something that moves beside it. Nothing here
//! decodes a frame: the headers are read, within limits, and that is all.
mod folder;
mod gif;
mod meter;
mod mp4;
mod webp;
#[cfg(test)]
mod tests;

pub use folder::{beside, Beside};

use meter::{Allowance, Meter};
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

/// The largest file looked at.
pub const MAX_FILE: u64 = 64 * 1024 * 1024;
/// Frames past which a picture is not a cover but a film.
pub const MAX_FRAMES: u32 = 2_400;
/// What the decoded frames of one picture may take in memory.
pub const MAX_HELD: u64 = 40 * 1024 * 1024;
/// The longest edge of a picture kept as frames: each is put together at its
/// full size before it is made smaller.
pub const MAX_EDGE: u32 = 2_048;
/// The longest edge of a video, the most that hardware decodes everywhere.
pub const MAX_VIDEO_EDGE: u32 = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    WebP,
    Gif,
    /// H.264 in an MP4, of the profiles that hardware decodes everywhere.
    Mp4,
}

/// What the headers of a moving cover say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motion {
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
    /// Zero in a video that keeps no count, which is one cut in fragments.
    pub frames: u32,
    /// Zero when the file does not say.
    pub millis: u64,
}

impl Motion {
    /// Bytes its frames take decoded to fill a square of `side` pixels.
    /// They are never made larger than they come.
    pub fn held(&self, side: u32) -> u64 {
        let short = u64::from(self.width.min(self.height)).max(1);
        let wanted = u64::from(side).min(short);
        let scaled = |edge: u32| (u64::from(edge) * wanted).div_ceil(short);
        scaled(self.width).saturating_mul(scaled(self.height)).saturating_mul(4).saturating_mul(u64::from(self.frames))
    }

    /// Whether it can be drawn from frames kept in memory at `side` pixels.
    /// A video keeps none: it is decoded as it plays, by the hardware.
    pub fn fits(&self, side: u32) -> bool {
        self.kind != Kind::Mp4 && self.held(side) <= MAX_HELD
    }
}

/// What `path` is, or `None` when it does not move or cannot be told.
pub fn probe(path: &Path) -> Option<Motion> {
    probe_within(path, &mut Allowance::new())
}

fn probe_within(path: &Path, allowance: &mut Allowance) -> Option<Motion> {
    // Asked before opening: opening a pipe waits for somebody to write.
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    if length > MAX_FILE {
        return None;
    }
    read(&mut BufReader::new(Meter { from: file, allowance }), length)
}

/// `probe` over anything that reads and seeks, `length` bytes long.
pub fn read<R: Read + Seek>(from: &mut R, length: u64) -> Option<Motion> {
    let mut head = [0u8; 12];
    from.read_exact(&mut head).ok()?;
    from.seek_relative(-12).ok()?;
    let motion = match &head {
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => webp::read(from, length),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => gif::read(from),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => mp4::read(from, length),
        _ => None,
    }?;
    let edge = if motion.kind == Kind::Mp4 { MAX_VIDEO_EDGE } else { MAX_EDGE };
    let drawn = |side: u32| (1..=edge).contains(&side);
    let counted = (2..=MAX_FRAMES).contains(&motion.frames) || (motion.kind == Kind::Mp4 && motion.frames == 0);
    (counted && drawn(motion.width) && drawn(motion.height)).then_some(motion)
}
