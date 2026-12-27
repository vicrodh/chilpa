//! Which frames of an animated picture are drawn: the ones before the first
//! that is not of the exact shape its format gives it. The decoder is handed
//! those and nothing else, so it never finds one that was not looked at.
//! How many there are decides how large each may be kept.
use crate::MAX_EDGE;

/// The bytes to draw and how many frames they have. `None` when it is not
/// one of these. A file cut short is what comes before the cut.
pub(crate) fn sound(bytes: Vec<u8>) -> Option<(Vec<u8>, usize)> {
    if bytes.starts_with(b"GIF8") {
        let count = gif(&bytes);
        return Some((bytes, count));
    }
    webp(bytes)
}

/// The name of the part of a WebP that begins at `at`, what it holds, and
/// where the next begins. `None` when it is not whole.
fn part(bytes: &[u8], at: usize) -> Option<(&[u8], &[u8], usize)> {
    let (name, rest) = bytes.get(at..)?.split_at_checked(4)?;
    let (length, rest) = rest.split_first_chunk::<4>()?;
    let length = u32::from_le_bytes(*length) as usize;
    // One of an odd length has a byte more, which is not counted.
    let next = at.checked_add(8)?.checked_add(length)?.checked_add(length % 2)?;
    if next > bytes.len() {
        return None;
    }
    Some((name, rest.get(..length)?, next))
}

fn three(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], 0])
}

/// Its frames come one right after the other.
fn webp(mut bytes: Vec<u8>) -> Option<(Vec<u8>, usize)> {
    if !(bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")) {
        return None;
    }
    let (b"VP8X", about, mut next) = part(&bytes, 12)? else { return None };
    let canvas = (about.len() >= 10).then(|| (three(about, 4) + 1, three(about, 7) + 1))?;
    if canvas.0 > MAX_EDGE || canvas.1 > MAX_EDGE {
        return None;
    }
    let (mut count, mut end) = (0, 0);
    while let Some((name, body, after)) = part(&bytes, next) {
        if name == b"ANMF" {
            if !shaped(body, canvas) {
                break;
            }
            count += 1;
            end = after;
        } else if count > 0 {
            break;
        }
        next = after;
    }
    // What it says comes after its frames is not there any more.
    bytes.truncate(end);
    if count > 0 {
        bytes[20] &= !0x0C;
        let length = (end - 8) as u32;
        bytes[4..8].copy_from_slice(&length.to_le_bytes());
    }
    Some((bytes, count))
}

/// Whether a frame lies within the canvas and holds one picture of the size
/// it says, with its alpha before it or not.
fn shaped(frame: &[u8], canvas: (u32, u32)) -> bool {
    if frame.len() < 16 || !frame.len().is_multiple_of(2) {
        return false;
    }
    let (x, y) = (three(frame, 0) * 2, three(frame, 3) * 2);
    let size = (three(frame, 6) + 1, three(frame, 9) + 1);
    if x + size.0 > canvas.0 || y + size.1 > canvas.1 {
        return false;
    }
    let Some((name, body, next)) = part(frame, 16) else { return false };
    if name == b"ALPH" {
        return part(frame, next).is_some_and(|(name, body, _)| name == b"VP8 " && lossy(body) == Some(size));
    }
    name == b"VP8 " && lossy(body) == Some(size) || name == b"VP8L" && lossless(body) == Some(size)
}

fn lossy(picture: &[u8]) -> Option<(u32, u32)> {
    let [_, _, _, 0x9D, 0x01, 0x2A, w0, w1, h0, h1, ..] = picture else { return None };
    let edge = |low: u8, high: u8| u32::from(u16::from_le_bytes([low, high]) & 0x3FFF);
    Some((edge(*w0, *w1), edge(*h0, *h1)))
}

fn lossless(picture: &[u8]) -> Option<(u32, u32)> {
    let [0x2F, a, b, c, d, ..] = picture else { return None };
    let sizes = u32::from_le_bytes([*a, *b, *c, *d]);
    Some(((sizes & 0x3FFF) + 1, ((sizes >> 14) & 0x3FFF) + 1))
}

fn gif(bytes: &[u8]) -> usize {
    /// The table of colors that a byte of flags says comes next.
    fn colors(flags: u8) -> usize {
        if flags & 0x80 == 0 { 0 } else { 3 << ((flags & 7) + 1) }
    }
    /// Past the pieces that follow, each after its length, up to an empty one.
    fn pieces(bytes: &[u8], mut at: usize) -> Option<usize> {
        loop {
            let length = usize::from(*bytes.get(at)?);
            at += 1 + length;
            if length == 0 {
                return Some(at);
            }
        }
    }
    let mut count = 0;
    let mut next = bytes.get(10).map(|flags| 13 + colors(*flags));
    while let Some(at) = next {
        next = match bytes.get(at) {
            Some(0x21) => pieces(bytes, at + 2),
            Some(0x2C) => {
                count += 1;
                bytes.get(at + 9).and_then(|flags| pieces(bytes, at + 11 + colors(*flags)))
            }
            _ => None,
        };
    }
    count
}
