//! AVIF pictures, made JPEG as they arrive.
//!
//! Some media servers keep and serve every cover as AVIF, which neither the
//! decoders built into `image` here nor the window read. Such a picture is
//! decoded once, when it comes in, and kept as a JPEG: past this module no
//! part of Chilpa sees the format.
//!
//! The decoder is a Rust port of dav1d, built without its assembly, so it
//! needs no assembler and links no system library on any platform (ADR-010).
//! Its interface is dav1d's C one, hence the `unsafe` calls below, each kept
//! to one call and released by `Drop`.
//!
//! What is read is a still picture of one item, as covers are written: a
//! grid of tiles is not, an animation gives its first frame, and an alpha
//! channel is left out (a cover is opaque). Colors follow the file's `colr`
//! box, else the AV1 sequence header, else BT.601, as AVIF readers do. HDR
//! values are taken as they come, without tone mapping.

use std::ffi::{c_uint, c_void};
use std::marker::PhantomData;
use std::ptr::NonNull;

use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::headers::{DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I422, DAV1D_PIXEL_LAYOUT_I444};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_get_picture, dav1d_open, dav1d_picture_unref,
    dav1d_send_data,
};

/// JPEG quality of a converted cover. The window's derivatives are made
/// from it again, at `super::QUALITY`.
const QUALITY: u8 = 92;

/// The longest side decoded, as for any other cover (`super::with_cover_inner`).
const LONGEST: u32 = 8192;

/// Times the decoder is asked for its picture. A still picture is ready at
/// the first ask, or at the next once the decoder drains.
const ASKS: usize = 4;

// Matrix coefficients as ITU-T H.273 numbers them, which the AV1 sequence
// header and the `colr` box both use.
const MATRIX_IDENTITY: u16 = 0;
const MATRIX_BT709: u16 = 1;
const MATRIX_UNSPECIFIED: u16 = 2;
const MATRIX_FCC: u16 = 4;
const MATRIX_SMPTE240: u16 = 7;
const MATRIX_BT2020_NCL: u16 = 9;
const MATRIX_BT2020_CL: u16 = 10;

/// Whether the bytes are an AVIF picture: an ISO media file whose leading
/// `ftyp` box names the `avif` or `avis` brand, as its major brand or as a
/// compatible one.
pub(crate) fn is_avif(bytes: &[u8]) -> bool {
    brands(bytes).iter().any(|brand| brand == b"avif" || brand == b"avis")
}

/// The bytes of an AVIF picture as a JPEG. `None` when they are not one this
/// module reads, or when decoding it would take more than the covers' raster
/// budget.
pub(crate) fn to_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = decode(bytes)?;
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, QUALITY).encode_image(&picture).ok()?;
    Some(jpeg)
}

/// The picture, as 8-bit RGB.
fn decode(bytes: &[u8]) -> Option<image::RgbImage> {
    // The parser asserts its own state in debug builds and panics on some
    // malformed boxes where a release build returns an error; a server's
    // bytes are not trusted to be well formed either way.
    let avif = std::panic::catch_unwind(|| avif_parse::read_avif(&mut std::io::Cursor::new(bytes))).ok()?.ok()?;
    let about = avif.primary_item_metadata().ok()?;
    let (width, height) = (about.max_frame_width.get(), about.max_frame_height.get());
    if width > LONGEST || height > LONGEST {
        return None;
    }
    let pixels = u64::from(width) * u64::from(height);
    // The decoder's three planes, two bytes a sample past 8 bits, and the
    // RGB made of them.
    let sample = if about.bit_depth > 8 { 2 } else { 1 };
    let colors = nclx(bytes);
    let coded: &[u8] = &avif.primary_item;
    super::with_budget(pixels * (3 * sample + 3), || {
        let decoder = Decoder::open(pixels)?;
        let picture = decoder.picture(coded)?;
        picture.rgb(colors)
    })
    .flatten()
}

/// The ISO media boxes laid one after another in `bytes`, as their type and
/// body. A box that runs past the end, or is shorter than its own header,
/// ends the walk.
fn boxes<'a>(mut bytes: &'a [u8]) -> impl Iterator<Item = ([u8; 4], &'a [u8])> + 'a {
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(bytes.get(0..4)?.try_into().ok()?);
        let kind: [u8; 4] = bytes.get(4..8)?.try_into().ok()?;
        let (header, end) = match size {
            // To the end of the file.
            0 => (8, bytes.len()),
            // A 64-bit size follows the type.
            1 => (16, usize::try_from(u64::from_be_bytes(bytes.get(8..16)?.try_into().ok()?)).ok()?),
            size => (8, usize::try_from(size).ok()?),
        };
        let body = bytes.get(header..end)?;
        bytes = &bytes[end..];
        Some((kind, body))
    })
}

/// The brands the file's leading `ftyp` box names: the major one, then the
/// compatible ones (the minor version between them is skipped).
fn brands(bytes: &[u8]) -> Vec<[u8; 4]> {
    let Some((kind, body)) = boxes(bytes).next() else { return Vec::new() };
    if kind != *b"ftyp" {
        return Vec::new();
    }
    let major = body.get(0..4).into_iter();
    let compatible = body.get(8..).unwrap_or_default().chunks_exact(4);
    major.chain(compatible).filter_map(|brand| <[u8; 4]>::try_from(brand).ok()).collect()
}

/// What the file's `colr` box of type `nclx` says of its colors: the matrix
/// coefficients, and whether the range is full. `None` when it has none.
/// The box is the first `nclx` among the item properties: a cover has one
/// item.
fn nclx(bytes: &[u8]) -> Option<(u16, bool)> {
    let meta = boxes(bytes).find(|(kind, _)| kind == b"meta")?.1;
    // `meta` is a full box: its version and flags come first.
    let iprp = boxes(meta.get(4..)?).find(|(kind, _)| kind == b"iprp")?.1;
    let ipco = boxes(iprp).find(|(kind, _)| kind == b"ipco")?.1;
    boxes(ipco).filter(|(kind, _)| kind == b"colr").find_map(|(_, colr)| {
        // Colour type, primaries, transfer, matrix, then the range's bit.
        if colr.get(0..4)? != b"nclx" {
            return None;
        }
        let matrix = u16::from_be_bytes(colr.get(8..10)?.try_into().ok()?);
        Some((matrix, (colr.get(10)? & 0x80) != 0))
    })
}

/// A decoder, closed when dropped.
struct Decoder(Dav1dContext);

impl Decoder {
    /// One that decodes on the caller's thread, a frame at a time, and
    /// refuses a frame of more than `pixels`.
    fn open(pixels: u64) -> Option<Self> {
        let mut blank = std::mem::MaybeUninit::<Dav1dSettings>::uninit();
        // SAFETY: the decoder writes every field of the settings it is given.
        let mut settings = unsafe {
            dav1d_default_settings(NonNull::new(blank.as_mut_ptr())?);
            blank.assume_init()
        };
        settings.n_threads = 1;
        settings.max_frame_delay = 1;
        settings.all_layers = 0;
        settings.frame_size_limit = c_uint::try_from(pixels).ok()?;
        let mut context: Option<Dav1dContext> = None;
        // SAFETY: both point to locals that outlive the call; the settings
        // are only read.
        let opened = unsafe { dav1d_open(Some(NonNull::from(&mut context)), Some(NonNull::from(&mut settings))) };
        if opened.0 != 0 {
            return None;
        }
        context.map(Self)
    }

    /// The picture of `coded`, the AV1 data of a still picture. It holds the
    /// decoder borrowed: a picture is released before its decoder closes.
    fn picture(&self, coded: &[u8]) -> Option<Picture<'_>> {
        if coded.is_empty() {
            return None;
        }
        let mut data = Dav1dData::default();
        // SAFETY: `data` is a local the decoder gives a buffer of
        // `coded.len()` bytes; every one of them is written before it is sent.
        unsafe {
            let buffer = dav1d_data_create(Some(NonNull::from(&mut data)), coded.len());
            if buffer.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(coded.as_ptr(), buffer, coded.len());
        }
        // SAFETY: the context is open, and `data` holds the buffer just
        // made. Taken, it is emptied; refused, it stays `data`'s own.
        let sent = unsafe { dav1d_send_data(Some(self.0), Some(NonNull::from(&mut data))) };
        if sent.0 != 0 {
            // SAFETY: refused, the buffer is still `data`'s, released once.
            unsafe { dav1d_data_unref(Some(NonNull::from(&mut data))) };
            return None;
        }
        for _ in 0..ASKS {
            let mut picture = Dav1dPicture::default();
            // SAFETY: the context is open, and `picture` is an empty local
            // the decoder fills when it has one.
            let asked = unsafe { dav1d_get_picture(Some(self.0), Some(NonNull::from(&mut picture))) };
            if asked.0 == 0 {
                return Some(Picture { picture, decoder: PhantomData });
            }
        }
        None
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let mut context = Some(self.0);
        // SAFETY: the context was opened, and its pictures were released
        // before it (`Picture` borrows the decoder).
        unsafe { dav1d_close(Some(NonNull::from(&mut context))) };
    }
}

/// A picture the decoder gave, released when dropped.
struct Picture<'a> {
    picture: Dav1dPicture,
    decoder: PhantomData<&'a Decoder>,
}

impl Drop for Picture<'_> {
    fn drop(&mut self) {
        // SAFETY: the picture is one the decoder gave, released once.
        unsafe { dav1d_picture_unref(Some(NonNull::from(&mut self.picture))) };
    }
}

impl Picture<'_> {
    /// The picture as 8-bit RGB. Its colors are read as `colors` says (the
    /// file's `colr` box), else as its sequence header says.
    fn rgb(&self, colors: Option<(u16, bool)>) -> Option<image::RgbImage> {
        let frame = &self.picture;
        let (width, height) = (u32::try_from(frame.p.w).ok()?, u32::try_from(frame.p.h).ok()?);
        let depth = u32::try_from(frame.p.bpc).ok().filter(|depth| (8..=16).contains(depth))?;
        let layout = frame.p.layout;
        // How many times smaller the chroma planes are, as a shift: across
        // and down.
        let (across, down) = if layout == DAV1D_PIXEL_LAYOUT_I420 {
            (1, 1)
        } else if layout == DAV1D_PIXEL_LAYOUT_I422 {
            (1, 0)
        } else if layout == DAV1D_PIXEL_LAYOUT_I444 || layout == DAV1D_PIXEL_LAYOUT_I400 {
            (0, 0)
        } else {
            return None;
        };
        // SAFETY: a picture the decoder gives carries its sequence header,
        // which lives as long as the picture.
        let header = unsafe { frame.seq_hdr?.as_ref() };
        let matrix = colors
            .map(|(matrix, _)| matrix)
            .filter(|matrix| *matrix != MATRIX_UNSPECIFIED)
            .or_else(|| u16::try_from(header.mtrx).ok())
            .unwrap_or(MATRIX_UNSPECIFIED);
        let full = colors.map_or(header.color_range != 0, |(_, full)| full);
        let wide = depth > 8;
        let luma = Plane::of(frame.data[0]?, frame.stride[0], wide)?;
        let chroma = if layout == DAV1D_PIXEL_LAYOUT_I400 {
            None
        } else {
            Some((Plane::of(frame.data[1]?, frame.stride[1], wide)?, Plane::of(frame.data[2]?, frame.stride[1], wide)?))
        };
        let scale = Scale::new(depth, full);
        let (kr, kb) = weights(matrix);
        Some(image::RgbImage::from_fn(width, height, |column, row| {
            let (column, row) = (column as usize, row as usize);
            // SAFETY: (column, row) is inside the picture, and so inside its
            // luma plane; shifted, inside its chroma planes.
            let y = scale.luma(unsafe { luma.at(column, row) });
            let Some((u, v)) = &chroma else {
                let gray = to8(y);
                return image::Rgb([gray, gray, gray]);
            };
            let (u, v) = unsafe { (u.at(column >> across, row >> down), v.at(column >> across, row >> down)) };
            if matrix == MATRIX_IDENTITY {
                // The planes are green, blue and red, each read as luma.
                return image::Rgb([to8(scale.luma(v)), to8(y), to8(scale.luma(u))]);
            }
            let (cb, cr) = (scale.chroma(u), scale.chroma(v));
            let r = y + 2.0 * (1.0 - kr) * cr;
            let b = y + 2.0 * (1.0 - kb) * cb;
            let g = (y - kr * r - kb * b) / (1.0 - kr - kb);
            image::Rgb([to8(r), to8(g), to8(b)])
        }))
    }
}

/// One plane of a picture the decoder holds, read in place.
struct Plane {
    start: NonNull<c_void>,
    /// Bytes from one row to the next.
    stride: usize,
    /// Samples of two bytes, past 8 bits.
    wide: bool,
}

impl Plane {
    fn of(start: NonNull<c_void>, stride: isize, wide: bool) -> Option<Self> {
        Some(Self { start, stride: usize::try_from(stride).ok()?, wide })
    }

    /// The sample at (`column`, `row`).
    ///
    /// # Safety
    ///
    /// (`column`, `row`) is inside the plane, and the picture that holds it
    /// is not released.
    unsafe fn at(&self, column: usize, row: usize) -> u16 {
        let line = unsafe { self.start.as_ptr().cast::<u8>().add(row * self.stride) };
        if self.wide {
            unsafe { line.cast::<u16>().add(column).read_unaligned() }
        } else {
            u16::from(unsafe { line.add(column).read() })
        }
    }
}

/// How a sample of a bit depth and range maps to 0..1 for luma, and to
/// -0.5..0.5 for chroma (ITU-T H.273).
struct Scale {
    luma_floor: f32,
    luma_span: f32,
    chroma_middle: f32,
    chroma_span: f32,
}

impl Scale {
    fn new(depth: u32, full: bool) -> Self {
        let most = ((1u32 << depth) - 1) as f32;
        let middle = (1u32 << (depth - 1)) as f32;
        let unit = (1u32 << (depth - 8)) as f32;
        if full {
            Self { luma_floor: 0.0, luma_span: most, chroma_middle: middle, chroma_span: most }
        } else {
            Self { luma_floor: 16.0 * unit, luma_span: 219.0 * unit, chroma_middle: middle, chroma_span: 224.0 * unit }
        }
    }

    fn luma(&self, sample: u16) -> f32 {
        (f32::from(sample) - self.luma_floor) / self.luma_span
    }

    fn chroma(&self, sample: u16) -> f32 {
        (f32::from(sample) - self.chroma_middle) / self.chroma_span
    }
}

/// Kr and Kb of the matrix coefficients: BT.601's when they are unspecified
/// or none of these, as AVIF readers assume.
fn weights(matrix: u16) -> (f32, f32) {
    match matrix {
        MATRIX_BT709 => (0.2126, 0.0722),
        MATRIX_FCC => (0.30, 0.11),
        MATRIX_SMPTE240 => (0.212, 0.087),
        MATRIX_BT2020_NCL | MATRIX_BT2020_CL => (0.2627, 0.0593),
        _ => (0.299, 0.114),
    }
}

fn to8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests;
