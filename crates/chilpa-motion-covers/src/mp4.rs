//! An MP4 with an H.264 picture track. Only its index is read, and only up
//! to a size: the pictures themselves are never touched.
use crate::{Kind, Motion};
use std::io::{Read, Seek, SeekFrom};

/// The largest index read into memory.
const MAX_INDEX: u64 = 4 * 1024 * 1024;
/// Boxes passed at the top of the file while looking for the index.
const MAX_BOXES: usize = 64;
/// Baseline, Main and High: eight bits and 4:2:0.
const PROFILES: [u8; 3] = [66, 77, 100];

pub(crate) fn read<R: Read + Seek>(from: &mut R, length: u64) -> Option<Motion> {
    let mut at = 0u64;
    for _ in 0..MAX_BOXES {
        from.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 8];
        from.read_exact(&mut head).ok()?;
        let (long, header) = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
            0 => (length.checked_sub(at)?, 8),
            1 => {
                let mut wide = [0u8; 8];
                from.read_exact(&mut wide).ok()?;
                (u64::from_be_bytes(wide), 16)
            }
            long => (u64::from(long), 8),
        };
        let body = long.checked_sub(header)?;
        if &head[4..] == b"moov" {
            if body > MAX_INDEX {
                return None;
            }
            let mut index = vec![0u8; usize::try_from(body).ok()?];
            from.read_exact(&mut index).ok()?;
            // Its pictures come in fragments, counted in each of them.
            let parted = inside(&index, b"mvex").is_some();
            return boxes(&index).filter(|(name, _)| name == b"trak").find_map(|(_, track)| picture(track, parted));
        }
        at = at.checked_add(long)?;
    }
    None
}

/// The track `track` is, when it is an H.264 one.
fn picture(track: &[u8], parted: bool) -> Option<Motion> {
    let media = inside(track, b"mdia")?;
    if inside(media, b"hdlr")?.get(8..12)? != b"vide" {
        return None;
    }
    let table = inside(inside(media, b"minf")?, b"stbl")?;
    let described = inside(table, b"stsd")?;
    if !matches!(described.get(12..16)?, b"avc1" | b"avc3") {
        return None;
    }
    // After the 78 bytes every picture track has comes the decoder's setup.
    if !PROFILES.contains(inside(described.get(94..)?, b"avcC")?.get(1)?) {
        return None;
    }
    let shape = inside(track, b"tkhd")?;
    let edges = if *shape.first()? == 1 { 88 } else { 76 };
    let clock = inside(media, b"mdhd")?;
    let (scale, long) = if *clock.first()? == 1 {
        (four(clock, 20)?, (u64::from(four(clock, 24)?) << 32) | u64::from(four(clock, 28)?))
    } else {
        (four(clock, 12)?, u64::from(four(clock, 16)?))
    };
    let frames = four(inside(table, b"stsz")?, 8)?;
    if frames == 0 && !parted {
        return None;
    }
    // All ones is how a length that is not known is written.
    let long = if long == u64::from(u32::MAX) || long == u64::MAX { 0 } else { long };
    Some(Motion {
        kind: Kind::Mp4,
        // Sixteen bits of whole pixels, sixteen of fraction.
        width: four(shape, edges)? >> 16,
        height: four(shape, edges + 4)? >> 16,
        frames,
        millis: long.saturating_mul(1000).checked_div(u64::from(scale))?,
    })
}

fn inside<'a>(of: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(of).find(|(name, _)| name == wanted).map(|(_, body)| body)
}

/// The boxes laid one after the other in `of`; one that does not fit ends them.
fn boxes(mut of: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let name: [u8; 4] = of.get(4..8)?.try_into().ok()?;
        let (long, header) = match four(of, 0)? {
            0 => (of.len(), 8),
            1 => (usize::try_from((u64::from(four(of, 8)?) << 32) | u64::from(four(of, 12)?)).ok()?, 16),
            long => (usize::try_from(long).ok()?, 8),
        };
        let body = of.get(header..long)?;
        of = &of[long..];
        Some((name, body))
    })
}

fn four(of: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(of.get(at..at + 4)?.try_into().ok()?))
}
