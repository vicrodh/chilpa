//! An MP4 with an H.264 picture track. Only its index is read, and only up
//! to a size: the pictures themselves are never touched.
use crate::{GoOn, MAX_VIDEO_EDGE};
use std::io::{Read, Seek, SeekFrom};

/// The largest index read into memory.
const MAX_INDEX: u64 = 4 * 1024 * 1024;
/// Boxes passed at the top of the file while looking for the index.
const MAX_BOXES: usize = 64;
/// Baseline, Main and High: eight bits and 4:2:0.
const PROFILES: [u8; 3] = [66, 77, 100];

/// Whether `from`, `length` bytes long, is a video that hardware decodes.
pub(crate) fn plays<R: Read + Seek>(from: &mut R, length: u64, go_on: GoOn) -> bool {
    index(from, length, go_on).is_some_and(|index| boxes(&index).any(|(name, track)| &name == b"trak" && picture(track).is_some()))
}

/// Whether `from` has pictures of any kind and no sound.
pub(crate) fn silent<R: Read + Seek>(from: &mut R, length: u64) -> bool {
    index(from, length, &|| true).is_some_and(|index| {
        // What comes after a box that does not fit may be the sound.
        let mut known = 0;
        let mut kinds = boxes(&index).inspect(|(_, body)| known = body.as_ptr_range().end as usize).filter(|(name, _)| name == b"trak").map(|(_, track)| kind(track)).peekable();
        let silent = kinds.peek().is_some() && kinds.all(|kind| kind == Some(b"vide"));
        silent && known == index.as_ptr_range().end as usize
    })
}

fn kind(track: &[u8]) -> Option<&[u8]> {
    inside(inside(track, b"mdia")?, b"hdlr")?.get(8..12)
}

pub(crate) fn index<R: Read + Seek>(from: &mut R, length: u64, go_on: GoOn) -> Option<Vec<u8>> {
    let mut at = 0u64;
    for _ in 0..MAX_BOXES {
        if !go_on() {
            return None;
        }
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
            return Some(index);
        }
        at = at.checked_add(long)?;
    }
    None
}

/// The size of `track`, when it is an H.264 one that hardware decodes. It is
/// the size of its pictures; the track's own is the one they are shown at.
pub(crate) fn picture(track: &[u8]) -> Option<(u16, u16)> {
    let media = inside(track, b"mdia")?;
    if inside(media, b"hdlr")?.get(8..12)? != b"vide" {
        return None;
    }
    let described = inside(inside(inside(media, b"minf")?, b"stbl")?, b"stsd")?;
    if !matches!(described.get(12..16)?, b"avc1" | b"avc3") {
        return None;
    }
    // After the 78 bytes every picture track has comes the decoder's setup.
    if !PROFILES.contains(inside(described.get(94..)?, b"avcC")?.get(1)?) {
        return None;
    }
    let edge = |at: usize| Some(u16::from_be_bytes(described.get(at..at + 2)?.try_into().ok()?));
    let size = (edge(40)?, edge(42)?);
    let drawn = |edge: u16| (1..=MAX_VIDEO_EDGE).contains(&edge.into());
    (drawn(size.0) && drawn(size.1)).then_some(size)
}

pub(crate) fn inside<'a>(of: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(of).find(|(name, _)| name == wanted).map(|(_, body)| body)
}

/// The boxes laid one after the other in `of`; one that does not fit ends them.
pub(crate) fn boxes(mut of: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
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

pub(crate) fn four(of: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(of.get(at..at + 4)?.try_into().ok()?))
}
