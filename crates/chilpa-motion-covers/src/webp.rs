//! An animated WebP: a RIFF whose `VP8X` chunk says so, with one `ANMF`
//! chunk per frame. One cut short is refused, as the decoder refuses it.
use crate::{Kind, Motion, MAX_FRAMES};
use std::io::{Read, Seek};

/// The bit of `VP8X` that says the picture moves.
const MOVES: u8 = 0x02;
/// Chunks passed that are not frames: color, metadata and the like.
const MAX_OTHERS: u32 = 64;

pub(crate) fn read<R: Read + Seek>(from: &mut R, length: u64) -> Option<Motion> {
    let mut head = [0u8; 12];
    from.read_exact(&mut head).ok()?;
    // What the file says it takes. One cut between two frames looks whole
    // but for this; the byte that pads the last chunk may be missing.
    let end = 8 + u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
    if end > length + 1 {
        return None;
    }
    let end = end.min(length);
    let mut at = 12u64;
    let mut size = None;
    let (mut frames, mut others, mut millis) = (0u32, 0u32, 0u64);
    while at + 8 <= end {
        let mut head = [0u8; 8];
        from.read_exact(&mut head).ok()?;
        let long = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
        let padded = long + (long & 1);
        if at + 8 + long > end {
            return None;
        }
        let mut body = [0u8; 16];
        let known = match &head[..4] {
            b"VP8X" => 10,
            b"ANMF" => 16,
            // A still one starts with its only picture.
            b"VP8 " | b"VP8L" => return None,
            _ => 0,
        };
        if long < known {
            return None;
        }
        from.read_exact(&mut body[..known as usize]).ok()?;
        match known {
            10 if body[0] & MOVES == 0 => return None,
            10 => size = Some((three(&body[4..7]) + 1, three(&body[7..10]) + 1)),
            16 => {
                frames += 1;
                millis += u64::from(three(&body[12..15]));
            }
            _ => others += 1,
        }
        if frames > MAX_FRAMES || others > MAX_OTHERS {
            return None;
        }
        // Relative, so that what is already in memory is not read again.
        from.seek_relative(i64::try_from(padded - known).ok()?).ok()?;
        at += 8 + padded;
    }
    let (width, height) = size?;
    Some(Motion { kind: Kind::WebP, width, height, frames, millis })
}

fn three(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0])
}
