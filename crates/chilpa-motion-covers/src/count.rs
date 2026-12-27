//! How many frames an animated picture has, read from how its file is laid
//! out and without drawing any. It decides how large each may be kept.
use crate::MAX_EDGE;

/// `None` when it is not one of these, or when a frame of it says that it is
/// larger than a cover may be: the decoder would take the memory for it
/// before finding out that it is not true. In a file cut short, the frames
/// that begin before the cut.
pub(crate) fn count(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', chunks @ ..] => webp(chunks),
        [b'G', b'I', b'F', b'8', ..] => Some(gif(bytes)),
        _ => None,
    }
}

/// The name and the body of each part of a WebP, or of a frame of one.
fn chunks(mut bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (name, rest) = bytes.split_at_checked(4)?;
        let (length, rest) = rest.split_first_chunk::<4>()?;
        let length = u32::from_le_bytes(*length) as usize;
        let body = &rest[..length.min(rest.len())];
        // One of an odd length has a byte more, which is not counted.
        bytes = rest.get(length.saturating_add(length % 2)..).unwrap_or_default();
        Some((name, body))
    })
}

fn webp(bytes: &[u8]) -> Option<usize> {
    let mut count = 0;
    for (_, frame) in chunks(bytes).filter(|(name, _)| *name == b"ANMF") {
        // After where it goes, its size and how long it stays.
        let fits = chunks(frame.get(16..).unwrap_or_default()).all(|(name, body)| match (name, body) {
            (b"VP8 ", [_, _, _, 0x9D, 0x01, 0x2A, w0, w1, h0, h1, ..]) => {
                let edge = |low: u8, high: u8| u32::from(u16::from_le_bytes([low, high]) & 0x3FFF);
                edge(*w0, *w1) <= MAX_EDGE && edge(*h0, *h1) <= MAX_EDGE
            }
            (b"VP8L", [0x2F, a, b, c, d, ..]) => {
                let sizes = u32::from_le_bytes([*a, *b, *c, *d]);
                (sizes & 0x3FFF) < MAX_EDGE && ((sizes >> 14) & 0x3FFF) < MAX_EDGE
            }
            _ => true,
        });
        if !fits {
            return None;
        }
        count += 1;
    }
    Some(count)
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
