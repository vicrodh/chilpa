//! An animated WebP: a RIFF whose `VP8X` chunk says so, with one `ANMF`
//! chunk per frame.
use crate::{Kind, Motion, MAX_FRAMES};
use std::io::{Read, Seek, SeekFrom};

/// The bit of `VP8X` that says the picture moves.
const MOVES: u8 = 0x02;

pub(crate) fn read<R: Read + Seek>(from: &mut R, length: u64) -> Option<Motion> {
    let mut at = 12u64;
    let mut size = None;
    let (mut frames, mut millis) = (0u32, 0u64);
    while at + 8 <= length {
        from.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 8];
        from.read_exact(&mut head).ok()?;
        let long = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
        match &head[..4] {
            b"VP8X" => {
                let mut body = [0u8; 10];
                from.read_exact(&mut body).ok()?;
                if body[0] & MOVES == 0 {
                    return None;
                }
                size = Some((three(&body[4..7]) + 1, three(&body[7..10]) + 1));
            }
            b"ANMF" => {
                let mut body = [0u8; 16];
                from.read_exact(&mut body).ok()?;
                frames += 1;
                millis += u64::from(three(&body[12..15]));
                if frames > MAX_FRAMES {
                    return None;
                }
            }
            // A still one starts with its only picture.
            b"VP8 " | b"VP8L" => return None,
            _ => {}
        }
        at += 8 + long + (long & 1);
    }
    let (width, height) = size?;
    Some(Motion { kind: Kind::WebP, width, height, frames, millis })
}

fn three(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0])
}
