//! An animated picture into the frames that will be drawn.
use crate::{count::sound, GoOn, MAX_EDGE, MAX_FRAMES, MAX_PIXELS};
use image::codecs::{gif::GifDecoder, webp::WebPDecoder};
use image::{imageops, AnimationDecoder, Frames, ImageDecoder, Limits, RgbaImage};
use std::io::{Cursor, Error, ErrorKind, Result, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// The most a decoder may hold: the picture as it stands, the one before it
/// and the piece that changes, at the longest edge.
const MAX_HELD: u64 = 3 * MAX_EDGE as u64 * MAX_EDGE as u64 * 4;
/// The longest one frame stays.
const MAX_DELAY: u32 = 60_000;

pub(crate) struct Moves {
    pub side: u32,
    /// Milliseconds each frame stays.
    pub delays: Vec<u32>,
}

/// Writes to `out` every frame of `bytes` as a square of at most `side`
/// pixels, three bytes each, and fewer when so many frames would not fit in
/// `room`. `None` when it does not move or is past a limit,
/// and then what was written is of no use; an error when it was left halfway.
pub(crate) fn convert(bytes: Vec<u8>, side: u32, room: u64, out: &mut dyn Write, go_on: GoOn) -> Result<Option<Moves>> {
    let Some((bytes, count)) = sound(bytes).filter(|(_, count)| (2..=MAX_FRAMES).contains(count)) else { return Ok(None) };
    let side = side.min((room / 3 / count as u64).isqrt().min(MAX_EDGE.into()) as u32);
    if side == 0 {
        return Ok(None);
    }
    let Some(mut frames) = guarded(|| frames(&bytes)).flatten() else { return Ok(None) };
    let mut made = Moves { side: 0, delays: Vec::new() };
    let (mut pixels, mut written) = (0u64, 0u64);
    loop {
        if !go_on() {
            return Err(Error::from(ErrorKind::Interrupted));
        }
        // A file cut short or damaged is what comes before the damage.
        let Some(Some(Ok(frame))) = guarded(|| frames.next()) else { break };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let picture = frame.into_buffer();
        let (width, height) = picture.dimensions();
        // Known from the first one: it is not worth half a minute to find out.
        if count as u64 * u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Ok(None);
        }
        if made.side == 0 {
            made.side = side.min(width).min(height);
        }
        let small = square(&picture, made.side);
        pixels += u64::from(width) * u64::from(height);
        written += small.len() as u64;
        if small.is_empty() || pixels > MAX_PIXELS || written > room || made.delays.len() == MAX_FRAMES {
            return Ok(None);
        }
        out.write_all(&small)?;
        // One this short means it was never set: browsers show it for 100 ms.
        let millis = numerator / denominator.max(1);
        made.delays.push(if millis <= 10 { 100 } else { millis.min(MAX_DELAY) });
    }
    Ok((made.delays.len() > 1).then_some(made))
}

/// The decoders index by sizes that a damaged file may contradict.
fn guarded<T>(what: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(what)).ok()
}

fn frames(bytes: &[u8]) -> Option<Frames<'_>> {
    let drawn = |(width, height): (u32, u32)| (1..=MAX_EDGE).contains(&width) && (1..=MAX_EDGE).contains(&height);
    if bytes.starts_with(b"RIFF") {
        let decoder = WebPDecoder::new(Cursor::new(bytes)).ok()?;
        (decoder.has_animation() && drawn(decoder.dimensions())).then(|| decoder.into_frames())
    } else if bytes.starts_with(b"GIF8") {
        let mut decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
        let mut limits = Limits::no_limits();
        limits.max_alloc = Some(MAX_HELD);
        decoder.set_limits(limits).ok()?;
        drawn(decoder.dimensions()).then(|| decoder.into_frames())
    } else {
        None
    }
}

/// The middle of `picture`, as the cover's place crops it, `side` pixels
/// wide and over black where it lets something through.
fn square(picture: &RgbaImage, side: u32) -> Vec<u8> {
    let (width, height) = picture.dimensions();
    let edge = width.min(height);
    let small = if width == height {
        imageops::thumbnail(picture, side, side)
    } else {
        let middle = imageops::crop_imm(picture, (width - edge) / 2, (height - edge) / 2, edge, edge).to_image();
        imageops::thumbnail(&middle, side, side)
    };
    small.pixels().flat_map(|pixel| {
        let [red, green, blue, alpha] = pixel.0;
        [red, green, blue].map(|part| (u16::from(part) * u16::from(alpha) / 255) as u8)
    }).collect()
}
