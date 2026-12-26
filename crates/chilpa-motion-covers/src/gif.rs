//! A GIF, walked block by block: more than one picture in it and it moves.
use crate::{Kind, Motion, MAX_FRAMES};
use std::io::{Read, Seek};

pub(crate) fn read<R: Read + Seek>(from: &mut R) -> Option<Motion> {
    let mut head = [0u8; 13];
    from.read_exact(&mut head).ok()?;
    let width = u32::from(u16::from_le_bytes([head[6], head[7]]));
    let height = u32::from(u16::from_le_bytes([head[8], head[9]]));
    skip(from, colors(head[10]))?;
    let (mut frames, mut millis) = (0u32, 0u64);
    loop {
        match byte(from)? {
            // A picture.
            0x2C => {
                let mut about = [0u8; 9];
                from.read_exact(&mut about).ok()?;
                skip(from, colors(about[8]) + 1)?;
                blocks(from)?;
                frames += 1;
                if frames > MAX_FRAMES {
                    return None;
                }
            }
            // An extension; the graphic control one times the next picture.
            0x21 => {
                if byte(from)? == 0xF9 {
                    let mut control = [0u8; 5];
                    from.read_exact(&mut control).ok()?;
                    millis += u64::from(u16::from_le_bytes([control[2], control[3]])) * 10;
                }
                blocks(from)?;
            }
            0x3B => return Some(Motion { kind: Kind::Gif, width, height, frames, millis }),
            _ => return None,
        }
    }
}

/// Bytes of the color table a packed field announces.
fn colors(packed: u8) -> i64 {
    if packed & 0x80 == 0 { 0 } else { 3 << ((packed & 0x07) + 1) }
}

/// Passes the blocks up to the empty one that ends them.
fn blocks<R: Read + Seek>(from: &mut R) -> Option<()> {
    loop {
        match byte(from)? {
            0 => return Some(()),
            long => skip(from, i64::from(long))?,
        }
    }
}

fn byte<R: Read>(from: &mut R) -> Option<u8> {
    let mut one = [0u8; 1];
    from.read_exact(&mut one).ok()?;
    Some(one[0])
}

fn skip<R: Read + Seek>(from: &mut R, bytes: i64) -> Option<()> {
    from.seek_relative(bytes).ok()
}
