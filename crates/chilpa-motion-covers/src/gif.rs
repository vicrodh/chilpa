//! A GIF, walked block by block: more than one picture in it and it moves.
//! One that ends early or has something odd after its pictures still moves
//! up to there, as the decoder draws it.
use crate::{Kind, Motion, MAX_FRAMES};
use std::io::{ErrorKind, Read, Result, Seek};

pub(crate) fn read<R: Read + Seek>(from: &mut R) -> Option<Motion> {
    let mut head = [0u8; 13];
    from.read_exact(&mut head).ok()?;
    let width = u32::from(u16::from_le_bytes([head[6], head[7]]));
    let height = u32::from(u16::from_le_bytes([head[8], head[9]]));
    from.seek_relative(colors(head[10])).ok()?;
    let mut motion = Motion { kind: Kind::Gif, width, height, frames: 0, millis: 0 };
    loop {
        match block(from, &mut motion) {
            Ok(true) if motion.frames <= MAX_FRAMES => {}
            Ok(true) => return None,
            Ok(false) => return Some(motion),
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Some(motion),
            // Not read to its end, so what it costs is not known.
            Err(_) => return None,
        }
    }
}

/// Passes one block; `false` when there are no more.
fn block<R: Read + Seek>(from: &mut R, motion: &mut Motion) -> Result<bool> {
    match byte(from)? {
        // A picture, counted once all of it is there.
        0x2C => {
            let mut about = [0u8; 9];
            from.read_exact(&mut about)?;
            from.seek_relative(colors(about[8]) + 1)?;
            blocks(from)?;
            motion.frames += 1;
        }
        // An extension; the graphic control one times the next picture.
        0x21 => {
            if byte(from)? == 0xF9 {
                let mut control = [0u8; 5];
                from.read_exact(&mut control)?;
                motion.millis += u64::from(u16::from_le_bytes([control[2], control[3]])) * 10;
            }
            blocks(from)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Bytes of the color table a packed field announces.
fn colors(packed: u8) -> i64 {
    if packed & 0x80 == 0 { 0 } else { 3 << ((packed & 0x07) + 1) }
}

/// Passes the blocks up to the empty one that ends them.
fn blocks<R: Read + Seek>(from: &mut R) -> Result<()> {
    loop {
        match byte(from)? {
            0 => return Ok(()),
            long => from.seek_relative(i64::from(long))?,
        }
    }
}

fn byte<R: Read>(from: &mut R) -> Result<u8> {
    let mut one = [0u8; 1];
    from.read_exact(&mut one)?;
    Ok(one[0])
}
