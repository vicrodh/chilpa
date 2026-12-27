//! The frames of one cover on disk: one after the other, then how long each
//! stays, then what they are. That end is written last, so a file without it
//! was never finished.
use crate::convert::Moves;
use crate::{MAX_FRAMES, MAX_SIDE};
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

const MARK: [u8; 4] = *b"CMC1";
const END: u64 = 12;

/// A cover ready to be shown. It holds one frame in memory, not all.
#[derive(Debug)]
pub struct Strip {
    file: File,
    side: u32,
    delays: Vec<u32>,
    packed: Vec<u8>,
}

/// What a kept file says of the picture it was made of.
pub(crate) enum Said {
    Moves(Strip),
    /// It was looked at, and there is nothing to show.
    Still,
}

/// Ends what `convert` wrote.
pub(crate) fn finish(out: &mut dyn Write, made: Option<&Moves>) -> Result<()> {
    let (side, delays) = made.map_or((0, &[][..]), |made| (made.side, &made.delays[..]));
    for delay in delays {
        out.write_all(&delay.to_le_bytes())?;
    }
    out.write_all(&side.to_le_bytes())?;
    out.write_all(&(delays.len() as u32).to_le_bytes())?;
    out.write_all(&MARK)
}

/// `None` when there is no such file, or not a whole one.
pub(crate) fn open(path: &Path) -> Option<Said> {
    whole(File::open(path).ok()?)
}

/// The same of a file that is already open.
pub(crate) fn whole(mut file: File) -> Option<Said> {
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.checked_sub(END)?)).ok()?;
    let mut end = [0u8; END as usize];
    file.read_exact(&mut end).ok()?;
    let four = |at: usize| u32::from_le_bytes([end[at], end[at + 1], end[at + 2], end[at + 3]]);
    let (side, count) = (four(0), four(4));
    if end[8..] != MARK {
        return None;
    }
    if count == 0 {
        return Some(Said::Still);
    }
    if !(1..=MAX_SIDE).contains(&side) || count as usize > MAX_FRAMES {
        return None;
    }
    let frames = u64::from(count) * u64::from(side) * u64::from(side) * 3;
    if length != frames + u64::from(count) * 4 + END {
        return None;
    }
    let mut delays = vec![0u8; count as usize * 4];
    file.seek(SeekFrom::Start(frames)).ok()?;
    file.read_exact(&mut delays).ok()?;
    let delays = delays.as_chunks::<4>().0.iter().map(|four| u32::from_le_bytes(*four)).collect();
    let packed = vec![0; side as usize * side as usize * 3];
    Some(Said::Moves(Strip { file, side, delays, packed }))
}

impl Strip {
    /// Pixels along each edge. Fewer than asked when the picture had fewer.
    pub fn side(&self) -> u32 {
        self.side
    }

    pub fn frames(&self) -> usize {
        self.delays.len()
    }

    /// How long frame `at` stays.
    pub fn delay(&self, at: usize) -> Duration {
        Duration::from_millis(self.delays.get(at).copied().unwrap_or(100).into())
    }

    /// Frame `at` as red, green, blue and an opaque alpha, a byte each.
    /// It waits for the disk: never call it from the window's thread.
    pub fn read(&mut self, at: usize, into: &mut [u8]) -> Result<()> {
        if at >= self.delays.len() || into.len() / 4 * 3 != self.packed.len() || !into.len().is_multiple_of(4) {
            return Err(Error::from(ErrorKind::InvalidInput));
        }
        self.file.seek(SeekFrom::Start(at as u64 * self.packed.len() as u64))?;
        self.file.read_exact(&mut self.packed)?;
        for (pixel, packed) in into.as_chunks_mut::<4>().0.iter_mut().zip(self.packed.as_chunks::<3>().0) {
            pixel[..3].copy_from_slice(packed);
            pixel[3] = 255;
        }
        Ok(())
    }
}
