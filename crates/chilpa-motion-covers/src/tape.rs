//! The pictures of an MP4 as a decoder takes them: which they are, when each
//! is shown, and their bytes. The index is read once; a picture, when asked.
use crate::mp4::{boxes, four, index, inside, picture};
use std::io::{Read, Seek, SeekFrom};

/// Pictures past which it is not a cover: half an hour at sixty a second.
const MAX_PICTURES: usize = 108_000;
/// How long it may take, in microseconds: an hour.
const MAX_LASTS: u64 = 3_600_000_000;
/// The most bytes of one picture.
const MAX_PICTURE: u32 = 16 * 1024 * 1024;
/// The least that each lasts on average, in microseconds: 250 a second.
const MIN_EACH: u64 = 4_000;
const START: [u8; 4] = [0, 0, 0, 1];

/// Puts a unit where the decoder finds it. Zeros at its end are filling and
/// no part of it, and the decoder would stop at them.
fn put(unit: &[u8], into: &mut Vec<u8>) {
    if let Some(last) = unit.iter().rposition(|byte| *byte != 0) {
        into.extend(START);
        into.extend(&unit[..=last]);
    }
}

struct Kept {
    at: u64,
    long: u32,
    shown: u64,
}

pub struct Tape<R> {
    from: R,
    /// What the decoder is told before the first picture.
    setup: Vec<u8>,
    /// How many bytes say how long a unit is.
    prefix: usize,
    pictures: Vec<Kept>,
    lasts: u64,
    raw: Vec<u8>,
}

impl<R: Read + Seek> Tape<R> {
    pub fn open(mut from: R, length: u64) -> Option<Self> {
        let index = index(&mut from, length, &|| true)?;
        let track = boxes(&index).find(|(name, track)| name == b"trak" && picture(track).is_some())?.1;
        let media = inside(track, b"mdia")?;
        let tables = inside(inside(media, b"minf")?, b"stbl")?;
        let (setup, prefix) = setup(inside(inside(tables, b"stsd")?.get(94..)?, b"avcC")?)?;
        let sizes = sizes(inside(tables, b"stsz")?)?;
        let starts = starts(tables, sizes.len())?;
        let (shown, lasts) = times(media, tables, sizes.len())?;
        let mut pictures = Vec::with_capacity(sizes.len());
        let mut chunks = rows::<3>(inside(tables, b"stsc")?)?.peekable();
        let mut in_chunk = 0;
        let mut left = sizes.iter().zip(shown);
        for (chunk, mut at) in (1u32..).zip(starts) {
            if let Some([_, many, _]) = chunks.next_if(|[first, ..]| *first == chunk) {
                in_chunk = many;
            }
            for (&long, shown) in left.by_ref().take(in_chunk as usize) {
                pictures.push(Kept { at, long, shown });
                at = at.checked_add(long.into())?;
            }
        }
        (!pictures.is_empty() && pictures.len() == sizes.len()).then_some(Self { from, setup, prefix, pictures, lasts, raw: Vec::new() })
    }

    #[allow(clippy::len_without_is_empty)] // One with none is not opened.
    pub fn len(&self) -> usize {
        self.pictures.len()
    }

    /// What the decoder is told before the first one.
    pub fn setup(&self) -> &[u8] {
        &self.setup
    }

    /// When a picture is shown, in microseconds from the first.
    pub fn shown(&self, one: usize) -> u64 {
        self.pictures.get(one).map_or(0, |kept| kept.shown)
    }

    /// How long all of them take, in microseconds.
    pub fn lasts(&self) -> u64 {
        self.lasts
    }

    /// Reads a picture, in the order they are decoded; `false` when it
    /// cannot be.
    pub fn read(&mut self, one: usize, into: &mut Vec<u8>) -> bool {
        into.clear();
        let Some(kept) = self.pictures.get(one) else { return false };
        self.raw.clear();
        let whole = self.from.seek(SeekFrom::Start(kept.at)).is_ok()
            && (&mut self.from).take(kept.long.into()).read_to_end(&mut self.raw).is_ok_and(|read| read == kept.long as usize);
        if !whole {
            return false;
        }
        if one == 0 {
            into.extend(&self.setup);
        }
        let mut left = self.raw.as_slice();
        let filling = self.raw.iter().rev().take_while(|byte| **byte == 0).count();
        while left.len() > filling {
            let Some((prefix, rest)) = left.split_at_checked(self.prefix) else { return false };
            let long = prefix.iter().fold(0usize, |long, byte| long << 8 | usize::from(*byte));
            let Some((unit, rest)) = rest.split_at_checked(long) else { return false };
            put(unit, into);
            left = rest;
        }
        true
    }
}

/// The units that describe the video, and how long the others' lengths are.
fn setup(from: &[u8]) -> Option<(Vec<u8>, usize)> {
    let prefix = usize::from(from.get(4)? & 3) + 1;
    let mut out = Vec::new();
    let mut at = 5;
    for mask in [0x1f, 0xff] {
        let many = from.get(at)? & mask;
        at += 1;
        for _ in 0..many {
            let long = usize::from(u16::from_be_bytes(from.get(at..at + 2)?.try_into().ok()?));
            put(from.get(at + 2..at + 2 + long)?, &mut out);
            at += 2 + long;
        }
    }
    Some((out, prefix))
}

/// The rows of a table, whole: after its version and how many they are.
fn rows<const N: usize>(table: &[u8]) -> Option<impl Iterator<Item = [u32; N]> + '_> {
    let many = usize::try_from(four(table, 4)?).ok()?;
    let body = table.get(8..8usize.checked_add(many.checked_mul(N * 4)?)?)?;
    Some(body.chunks_exact(N * 4).map(|row| std::array::from_fn(|at| four(row, at * 4).unwrap_or(0))))
}

fn sizes(table: &[u8]) -> Option<Vec<u32>> {
    let (all, many) = (four(table, 4)?, usize::try_from(four(table, 8)?).ok()?);
    if many > MAX_PICTURES {
        return None;
    }
    let sizes: Vec<u32> = match all {
        0 => rows::<1>(table.get(4..)?)?.map(|[long]| long).collect(),
        all => vec![all; many],
    };
    sizes.iter().all(|long| *long <= MAX_PICTURE).then_some(sizes)
}

fn starts(tables: &[u8], most: usize) -> Option<Vec<u64>> {
    let starts: Vec<u64> = match inside(tables, b"stco") {
        Some(table) => rows::<1>(table)?.map(|[at]| at.into()).collect(),
        None => rows::<2>(inside(tables, b"co64")?)?.map(|[high, low]| u64::from(high) << 32 | u64::from(low)).collect(),
    };
    (starts.len() <= most).then_some(starts)
}

/// When each is shown and how long all take, in microseconds.
fn times(media: &[u8], tables: &[u8], many: usize) -> Option<(Vec<u64>, u64)> {
    let timed = inside(media, b"mdhd")?;
    let scale = u64::from(four(timed, if timed.first()? == &1 { 20 } else { 12 })?);
    let mut at = 0u64;
    let mut each = Vec::with_capacity(many);
    for [count, lasts] in rows::<2>(inside(tables, b"stts")?)? {
        for _ in 0..(count as usize).min(many - each.len()) {
            each.push(i64::try_from(at).ok()?);
            at += u64::from(lasts);
        }
    }
    if each.len() != many || scale == 0 || at == 0 {
        return None;
    }
    if let Some(later) = inside(tables, b"ctts") {
        let mut left = each.iter_mut();
        for [count, more] in rows::<2>(later)? {
            // One that is shown earlier says so with a sign.
            left.by_ref().take(count as usize).for_each(|time| *time += i64::from(more as i32));
        }
    }
    let first = each.iter().copied().min()?;
    let small = |time: u64| u64::try_from(u128::from(time) * 1_000_000 / u128::from(scale)).ok();
    let shown = each.iter().map(|time| small((time - first) as u64)).collect::<Option<Vec<_>>>()?;
    let lasts = small(at)?;
    (lasts >= MIN_EACH * many as u64 && lasts <= MAX_LASTS && shown.iter().all(|time| *time <= MAX_LASTS)).then_some((shown, lasts))
}
