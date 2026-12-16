//! Covers at the size they are drawn (frontend ADR-0014, rule 5).
//!
//! A cover as it comes is anything from a 300 px JPEG to a 5,670 px one of
//! 13 MB, and a grid cell draws it at a few hundred pixels. Decoding the
//! whole thing for every cell that scrolls into view was what made a real
//! library stutter -- 20 frames late in three seconds of scrolling Albums,
//! against one with the covers turned off. So each cover is decoded once
//! per size, made that size and kept on disk as a small JPEG, and that is
//! what the window loads.
//!
//! It is called off the window's thread, as many at once as the caller
//! allows: a big cover takes a fifth of a second to decode and a hundred MB
//! while it does.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use image::ImageDecoder;

pub(crate) mod avif;

/// JPEG quality of a derivative: indistinguishable at the size it is drawn.
const QUALITY: u8 = 88;
// I limit encoded originals separately: the JPEG decoder buffers its input.
const ENCODED_BYTES: u64 = 128 * 1024 * 1024;
const DECODE_BYTES: u64 = 128 * 1024 * 1024;
const DECODE_JOBS: usize = 2;
const DERIVATIVE_STEP: u32 = 128;
static DECODE_BUDGET: DecodeBudget = DecodeBudget::new();

#[cfg(test)]
thread_local! {
    static OPENED_COVERS: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct DecodeBudget { used: Mutex<(usize, u64)>, wake: Condvar }

/// Files being made now, by target. A second asker for the same file waits
/// for the first and takes its result instead of decoding the cover again.
/// Askers are the image threads, never the window's.
static MAKING: Making = Making { targets: Mutex::new(BTreeSet::new()), done: Condvar::new() };

struct Making { targets: Mutex<BTreeSet<PathBuf>>, done: Condvar }

/// One target's claim, given back however its making ends.
struct Claim<'a> { making: &'a Making, target: PathBuf }

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.making.targets.lock().unwrap_or_else(|error| error.into_inner()).remove(&self.target);
        self.making.done.notify_all();
    }
}

impl Making {
    /// `target`, made by `make` (which gives the bytes it wrote) unless it
    /// is already there or another asker makes it meanwhile.
    fn once(&self, target: &Path, make: impl FnOnce() -> Option<u64>) -> Option<PathBuf> {
        let mut targets = self.targets.lock().unwrap_or_else(|error| error.into_inner());
        while targets.contains(target) {
            targets = self.done.wait(targets).unwrap_or_else(|error| error.into_inner());
        }
        if target.is_file() { return Some(target.to_path_buf()); }
        targets.insert(target.to_path_buf());
        drop(targets);
        let _claim = Claim { making: self, target: target.to_path_buf() };
        crate::storage_cache::note_stored(make()?);
        Some(target.to_path_buf())
    }
}

/// Writes `target` through a temporary file of its own beside it, created
/// exclusively under a name no other writer has, and moved over the target
/// whole: a half-written file is never loaded and two writers never share
/// one. The temporary keeps the target's extension, so one a crash leaves
/// behind is still swept with the cache. Gives the bytes written.
fn written(target: &Path, write: impl FnOnce(&mut std::io::BufWriter<&mut std::fs::File>) -> Option<()>) -> Option<u64> {
    let folder = target.parent()?;
    std::fs::create_dir_all(folder).ok()?;
    let suffix = format!(".{}", target.extension()?.to_str()?);
    let mut file = tempfile::Builder::new().prefix(".making-").suffix(&suffix).tempfile_in(folder).ok()?;
    {
        let mut writer = std::io::BufWriter::new(file.as_file_mut());
        write(&mut writer)?;
        std::io::Write::flush(&mut writer).ok()?;
    }
    let bytes = file.as_file().metadata().ok()?.len();
    file.persist(target).ok()?;
    Some(bytes)
}

impl DecodeBudget {
    const fn new() -> Self { Self { used: Mutex::new((0, 0)), wake: Condvar::new() } }

    fn acquire(&self) -> DecodePermit<'_> {
        let mut used = self.used.lock().unwrap_or_else(|error| error.into_inner());
        while used.0 >= DECODE_JOBS {
            used = self.wake.wait(used).unwrap_or_else(|error| error.into_inner());
        }
        used.0 += 1;
        DecodePermit { budget: self, bytes: 0 }
    }
}

struct DecodePermit<'a> { budget: &'a DecodeBudget, bytes: u64 }

impl DecodePermit<'_> {
    fn reserve(&mut self, bytes: u64) -> Option<()> {
        if bytes > DECODE_BYTES { return None; }
        let mut used = self.budget.used.lock().unwrap_or_else(|error| error.into_inner());
        while bytes > DECODE_BYTES - used.1 {
            used = self.budget.wake.wait(used).unwrap_or_else(|error| error.into_inner());
        }
        used.1 += bytes;
        self.bytes = bytes;
        Some(())
    }
}

impl Drop for DecodePermit<'_> {
    fn drop(&mut self) {
        let mut used = self.budget.used.lock().unwrap_or_else(|error| error.into_inner());
        used.0 -= 1;
        used.1 -= self.bytes;
        self.budget.wake.notify_all();
    }
}

/// I keep the raster permit through validation or resizing. Decoder scratch
/// buffers and the small resized output sit outside this raw-pixel budget.
pub(crate) fn with_decoded<R: std::io::BufRead + std::io::Seek, T>(
    reader: image::ImageReader<R>, limits: image::Limits,
    use_picture: impl FnOnce(image::DynamicImage) -> T,
) -> Option<T> {
    let mut permit = DECODE_BUDGET.acquire();
    decode_image(reader, limits, &mut permit, false, use_picture)
}

/// Runs `work` holding `bytes` of the same raster budget, for a decoder that
/// is not `image`'s (`avif`). `None`, without running it, when that is more
/// than the whole budget.
fn with_budget<T>(bytes: u64, work: impl FnOnce() -> T) -> Option<T> {
    let mut permit = DECODE_BUDGET.acquire();
    permit.reserve(bytes)?;
    Some(work())
}

fn decode_image<R: std::io::BufRead + std::io::Seek, T>(
    mut reader: image::ImageReader<R>, mut limits: image::Limits, permit: &mut DecodePermit<'_>, upright: bool,
    use_picture: impl FnOnce(image::DynamicImage) -> T,
) -> Option<T> {
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    let bytes = decoder.total_bytes();
    limits.reserve(bytes).ok()?;
    permit.reserve(bytes)?;
    decoder.set_limits(limits).ok()?;
    let orientation = if upright { decoder.orientation().ok() } else { None };
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation { picture.apply_orientation(orientation); }
    Some(use_picture(picture))
}

pub(crate) fn with_cover<T>(path: &Path, use_picture: impl FnOnce(image::DynamicImage) -> T) -> Option<T> {
    with_cover_inner(path, None, false, use_picture)
}

/// Like `with_cover`, with the file's EXIF orientation applied to the picture handed over.
pub(crate) fn with_upright_cover<T>(path: &Path, use_picture: impl FnOnce(image::DynamicImage) -> T) -> Option<T> {
    with_cover_inner(path, None, true, use_picture)
}

fn with_cover_size<T>(path: &Path, size: Option<u32>, use_picture: impl FnOnce(image::DynamicImage) -> T) -> Option<T> {
    with_cover_inner(path, size, false, use_picture)
}

fn with_cover_inner<T>(path: &Path, size: Option<u32>, upright: bool, use_picture: impl FnOnce(image::DynamicImage) -> T) -> Option<T> {
    use std::io::{Read, Seek};
    let mut permit = DECODE_BUDGET.acquire();
    #[cfg(test)]
    OPENED_COVERS.with(|opened| opened.borrow_mut().push(path.to_path_buf()));
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > ENCODED_BYTES { return None; }
    let reader = image::ImageReader::new(std::io::BufReader::new(file)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(DECODE_BYTES);
    if reader.format() != Some(image::ImageFormat::Jpeg) || size.is_none() {
        return decode_image(reader, limits, &mut permit, upright, use_picture);
    }
    let mut input = reader.into_inner();
    let mut encoded = Vec::new();
    input.by_ref().take(ENCODED_BYTES + 1).read_to_end(&mut encoded).ok()?;
    if encoded.len() as u64 > ENCODED_BYTES { return None; }
    let mut decoder = turbojpeg::Decompressor::new().ok()?;
    let header = decoder.read_header(&encoded).ok()?;
    limits.check_dimensions(header.width.try_into().ok()?, header.height.try_into().ok()?).ok()?;
    let channels = if header.colorspace == turbojpeg::Colorspace::Gray { 1 } else { 3 };
    let original_bytes = (header.width as u64).checked_mul(header.height as u64)?.checked_mul(channels)?;
    if original_bytes > DECODE_BYTES { return None; }
    let Some(scale) = jpeg_scale(&header, size?) else {
        // Unsupported color/coding modes and small originals use the existing decoder.
        // Only headers have been inspected; no image is decoded twice.
        drop(decoder);
        drop(encoded);
        input.rewind().ok()?;
        return decode_image(image::ImageReader::with_format(input, image::ImageFormat::Jpeg), limits, &mut permit, upright, use_picture);
    };
    // Reserve the original raster, not the scaled output: decoder scratch is not free.
    permit.reserve(original_bytes)?;
    decoder.set_scaling_factor(scale).ok()?;
    // Match the existing JPEG decoder's progressive scan cap.
    decoder.set_scan_limit(100).ok()?;
    let scaled = header.scaled(scale);
    let format = if channels == 1 { turbojpeg::PixelFormat::GRAY } else { turbojpeg::PixelFormat::RGB };
    let mut output = turbojpeg::Image {
        pixels: vec![0; scaled.width * scaled.height * channels as usize],
        width: scaled.width, height: scaled.height, pitch: scaled.width * channels as usize, format,
    };
    // A corrupt fast-path JPEG fails once instead of triggering a second full decode.
    decoder.decompress(&encoded, output.as_deref_mut()).ok()?;
    let picture = if channels == 1 {
        image::DynamicImage::ImageLuma8(image::GrayImage::from_raw(scaled.width as u32, scaled.height as u32, output.pixels)?)
    } else {
        image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(scaled.width as u32, scaled.height as u32, output.pixels)?)
    };
    // IDCT dimensions round up independently. Derive the final aspect ratio from
    // the original header so odd dimensions do not stretch the cover by a pixel.
    let ratio = f64::from(size?) / header.width.max(header.height) as f64;
    let width = (header.width as f64 * ratio).round().max(1.0) as u32;
    let height = (header.height as f64 * ratio).round().max(1.0) as u32;
    Some(use_picture(picture.thumbnail_exact(width, height)))
}

fn jpeg_scale(header: &turbojpeg::DecompressHeader, size: u32) -> Option<turbojpeg::ScalingFactor> {
    use turbojpeg::{Colorspace, ScalingFactor};
    if header.is_lossless || header.is_arithmetic
        || !matches!(header.colorspace, Colorspace::RGB | Colorspace::YCbCr | Colorspace::Gray) {
        return None;
    }
    // At least halve both axes (four times fewer output pixels). The final thumbnail
    // retains the requested longest side, including non-square and odd-sized covers.
    [ScalingFactor::ONE_EIGHTH, ScalingFactor::ONE_QUARTER, ScalingFactor::ONE_HALF]
        .into_iter().find(|scale| scale.scale(header.width.max(header.height)) >= size as usize
            && header.width.max(header.height) >= size as usize * 2)
}

/// The cover at `path`, `size` pixels on its longer side, from the cache;
/// made the first time it is asked for. `None` if it cannot be read.
pub fn cover_derivative(path: &Path, size: u32) -> Option<PathBuf> {
    derivative_in(&chilpa_dirs::cache().join("covers"), path, size)
}

/// A small, deliberately color-heavy field for an album header. The 8 px
/// intermediate is the look: no recognizable cover detail survives it.
pub fn header_atmosphere(path: &Path) -> Option<PathBuf> {
    atmosphere_in(&chilpa_dirs::cache().join("atmosphere"), path)
}

/// A complete cover on a square field blended from its two dominant colors.
pub fn contained_cover(path: &Path, size: u32) -> Option<PathBuf> {
    let size = size.clamp(32, 2048);
    let small = cover_derivative(path, size)?;
    let directory = chilpa_dirs::cache().join("contained-covers");
    let output = directory.join(small.file_name()?);
    if output.is_file() { return Some(output); }
    MAKING.once(&output, || {
        let field = with_cover(&small, |art| contain_image(&art.into_rgb8(), size))?;
        written(&output, |writer| image::codecs::jpeg::JpegEncoder::new_with_quality(writer, QUALITY).encode_image(&field).ok())
    })
}

fn contain_image(art: &image::RgbImage, size: u32) -> image::RgbImage {
    let sample = image::imageops::thumbnail(art, 64, 64);
    let mut bins = std::collections::BTreeMap::<[u8;3], (u32,[u32;3])>::new();
    for pixel in sample.pixels() {
        let bin = bins.entry([pixel[0]/32,pixel[1]/32,pixel[2]/32]).or_default();
        bin.0 += 1;
        for channel in 0..3 { bin.1[channel] += u32::from(pixel[channel]); }
    }
    let mut colors: Vec<_> = bins.into_values().collect();
    colors.sort_by_key(|(count,_)| std::cmp::Reverse(*count));
    let average = |index: usize| {
        let (count,sum) = colors.get(index).or_else(|| colors.first()).copied().unwrap_or((1,[0;3]));
        sum.map(|value| (value / count) as u8)
    };
    let (top,bottom) = (average(0),average(1));
    let mut field = image::RgbImage::from_fn(size,size,|_,y| image::Rgb(std::array::from_fn(|c| {
        ((u32::from(top[c]) * (size-1-y) + u32::from(bottom[c]) * y) / (size-1)) as u8
    })));
    let ratio = size as f64 / f64::from(art.width().max(art.height()).max(1));
    let fitted = image::imageops::resize(art, (f64::from(art.width())*ratio).round().max(1.0) as u32, (f64::from(art.height())*ratio).round().max(1.0) as u32, image::imageops::FilterType::Lanczos3);
    image::imageops::overlay(&mut field, &fitted, i64::from((size-fitted.width())/2), i64::from((size-fitted.height())/2));
    field
}

pub(crate) fn derivative_in(dir: &Path, path: &Path, size: u32) -> Option<PathBuf> {
    let size = size.clamp(32, 2048);
    // The file's own date is in the name, so a cover replaced on disk gets
    // a new derivative instead of the old one forever.
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let modified = changed
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let out = dir.join(format!("{:016x}-{size}.jpg", key(path, modified)));
    if out.exists() {
        return Some(out);
    }
    MAKING.once(&out, || {
        // A cover smaller than asked is kept at its size: making it bigger
        // only makes it blurrier and heavier.
        let reused = changed.and_then(|changed| cached_derivative(dir, key(path, modified), size, changed));
        let pixels = reused.or_else(|| with_cover_size(path, Some(size), |cover| {
            let small = if cover.width().max(cover.height()) > size { cover.thumbnail(size, size) } else { cover };
            small.into_rgb8()
        }))?;
        written(&out, |writer| image::codecs::jpeg::JpegEncoder::new_with_quality(writer, QUALITY).encode_image(&pixels).ok())
    })
}

fn cached_derivative(dir: &Path, fingerprint: u64, target: u32, original: std::time::SystemTime) -> Option<image::RgbImage> {
    cached_derivative_candidates(dir, fingerprint, target, original).into_iter().find_map(|path| with_cover(&path, |cover| {
        (cover.width().max(cover.height()) >= target).then(|| {
            cover.resize(target, target, image::imageops::FilterType::Lanczos3).into_rgb8()
        })
    }).flatten())
}

/// The name keeps the original's time in whole seconds, so an original
/// replaced within the same second keeps the name of its old derivatives.
/// One is a source only if it was written strictly after the original's
/// full-resolution time; on equal times the original is read instead.
fn cached_derivative_candidates(dir: &Path, fingerprint: u64, target: u32, original: std::time::SystemTime) -> Vec<PathBuf> {
    cached_derivative_candidates_with(dir, fingerprint, target, |path| {
        std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.modified().is_ok_and(|made| made > original))
    })
}

fn cached_derivative_candidates_with(
    dir: &Path, fingerprint: u64, target: u32, mut is_file: impl FnMut(&Path) -> bool,
) -> Vec<PathBuf> {
    // Non-step derivatives remain exact hits in `derivative_in`. Reuse probes only
    // the bounded step names, so a request never enumerates a library-sized cache.
    let mut sizes = Vec::new();
    let twice = target.saturating_mul(2);
    let mut size = twice.div_ceil(DERIVATIVE_STEP) * DERIVATIVE_STEP;
    while size <= 2048 {
        sizes.push(size);
        size = size.saturating_add(DERIVATIVE_STEP);
    }
    size = target.div_ceil(DERIVATIVE_STEP) * DERIVATIVE_STEP;
    while size < twice && size <= 2048 {
        sizes.push(size);
        size = size.saturating_add(DERIVATIVE_STEP);
    }
    sizes.into_iter().filter_map(|size| {
        let path = dir.join(format!("{fingerprint:016x}-{size}.jpg"));
        is_file(&path).then_some(path)
    }).collect()
}

fn atmosphere_in(dir: &Path, path: &Path) -> Option<PathBuf> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let out = dir.join(format!("{:016x}.png", key(path, modified)));
    if out.exists() { return Some(out) }
    MAKING.once(&out, || {
        let tiny = with_cover(path, |source| source.resize_exact(8, 8, image::imageops::FilterType::Triangle).into_rgba8())?;
        let large = image::imageops::resize(&tiny, 128, 128, image::imageops::FilterType::CatmullRom);
        let mut field = image::imageops::blur(&large, 16.0);
        color_field(&mut field);
        vignette(&mut field);
        written(&out, |writer| field.write_to(writer, image::ImageFormat::Png).ok())
    })
}

fn color_field(image: &mut image::RgbaImage) {
    let (mut low, mut high, mut light) = ([255.0f32; 3], [0.0f32; 3], 0.0f32);
    for pixel in image.pixels_mut() {
        let gray = (f32::from(pixel[0]) + f32::from(pixel[1]) + f32::from(pixel[2])) / 3.0;
        for channel in 0..3 {
            let saturated = gray + (f32::from(pixel[channel]) - gray) * 2.45;
            pixel[channel] = ((saturated * 0.92 - 128.0) * 1.18 + 128.0).clamp(0.0, 255.0) as u8;
            low[channel] = low[channel].min(f32::from(pixel[channel]));
            high[channel] = high[channel].max(f32::from(pixel[channel]));
            light += f32::from(pixel[channel]) / 3.0;
        }
    }
    let strength = (light / (image.width() * image.height()).max(1) as f32 / 80.0).min(1.0);
    for pixel in image.pixels_mut() {
        for channel in 0..3 {
            let value = f32::from(pixel[channel]);
            let normalized = 18.0 + (value - low[channel]) / (high[channel] - low[channel]).max(1.0) * 232.0;
            let lifted = (value * 1.5).min(255.0);
            let adjusted = lifted + (normalized - lifted) * strength;
            pixel[channel] = (if channel == 0 { adjusted * 1.08 } else { adjusted }).min(255.0) as u8;
        }
    }
}

fn vignette(image: &mut image::RgbaImage) {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let inner = width.min(height) * 0.20;
    let outer = width.min(height) * 0.70;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let distance = ((x as f32 - width / 2.0).powi(2) + (y as f32 - height / 2.0).powi(2)).sqrt();
        let factor = 1.0 - 0.20 * ((distance - inner) / (outer - inner)).clamp(0.0, 1.0);
        for channel in 0..3 { pixel[channel] = (f32::from(pixel[channel]) * factor) as u8; }
    }
}

fn key(path: &Path, modified: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    modified.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(dir: &Path, name: &str, side: u32) -> PathBuf {
        let path = dir.join(name);
        image::RgbImage::from_fn(side, side, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]))
            .save(&path)
            .unwrap();
        // An original predates its derivatives, as in a real library; a file
        // written in the same clock tick would not count as older.
        set_modified(&path, std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000));
        path
    }

    fn set_modified(path: &Path, at: std::time::SystemTime) {
        std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    }

    #[test]
    fn a_new_size_is_not_made_from_a_derivative_older_than_its_replaced_original() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("cover.png");
        let cache = dir.path().join("cache");
        let second = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        image::RgbImage::from_pixel(600, 600, image::Rgb([220, 20, 20])).save(&original).unwrap();
        set_modified(&original, second + std::time::Duration::from_millis(100));
        let red = derivative_in(&cache, &original, 256).unwrap();
        set_modified(&red, second + std::time::Duration::from_millis(200));
        // Replaced within the same second: the whole-second name still matches.
        image::RgbImage::from_pixel(600, 600, image::Rgb([20, 20, 220])).save(&original).unwrap();
        set_modified(&original, second + std::time::Duration::from_millis(500));
        let small = derivative_in(&cache, &original, 128).unwrap();
        assert_eq!(small.file_name().unwrap().to_str().unwrap().split('-').next(),
                   red.file_name().unwrap().to_str().unwrap().split('-').next(), "both sizes share the fingerprint");
        let [red_channel, _, blue_channel] = image::open(&small).unwrap().into_rgb8().get_pixel(64, 64).0;
        assert!(blue_channel > 200 && red_channel < 50, "the new size shows the replacement, not the older derivative");
    }

    #[test]
    fn a_big_cover_is_kept_at_the_size_it_is_drawn_and_made_once() {
        let dir = std::env::temp_dir().join("chilpa-covers-big");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = cover(&dir, "cover.png", 1500);
        let cache = dir.join("cache");
        let small = derivative_in(&cache, &original, 256).unwrap();
        let made = image::open(&small).unwrap();
        assert_eq!((made.width(), made.height()), (256, 256));
        let first = std::fs::metadata(&small).unwrap().modified().unwrap();
        // Asked again, the same file comes back without being made again.
        assert_eq!(derivative_in(&cache, &original, 256).unwrap(), small);
        assert_eq!(std::fs::metadata(&small).unwrap().modified().unwrap(), first);
        // Another size is another file.
        assert_ne!(derivative_in(&cache, &original, 512).unwrap(), small);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn many_askers_for_one_cover_get_one_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let original = cover(dir.path(), "cover.png", 1200);
        let cache = dir.path().join("cache");
        let start = std::sync::Barrier::new(8);
        let made: Vec<_> = std::thread::scope(|scope| {
            let mut askers = Vec::new();
            for _ in 0..8 { askers.push(scope.spawn(|| { start.wait(); derivative_in(&cache, &original, 256) })); }
            askers.into_iter().map(|asker| asker.join().unwrap()).collect()
        });
        let first = made[0].clone().expect("a derivative");
        assert!(made.iter().all(|path| path.as_ref() == Some(&first)), "{made:?}");
        assert_eq!(image::open(&first).unwrap().width(), 256);
        let left: Vec<_> = std::fs::read_dir(&cache).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(left.len(), 1, "no temporary file is left behind: {left:?}");
    }

    #[test]
    fn a_second_asker_waits_for_the_first_instead_of_making_it_again() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("made.jpg");
        let makes = std::sync::atomic::AtomicUsize::new(0);
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    start.wait();
                    let made = MAKING.once(&target, || {
                        makes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        written(&target, |writer| std::io::Write::write_all(writer, b"cover").ok())
                    });
                    assert_eq!(made.as_deref(), Some(target.as_path()));
                });
            }
        });
        assert_eq!(makes.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(&target).unwrap(), b"cover");
    }

    #[test]
    fn a_failed_making_leaves_nothing_and_lets_the_next_asker_try() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("failed.png");
        assert!(MAKING.once(&target, || written(&target, |_| None)).is_none());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "the temporary is gone");
        assert!(MAKING.once(&target, || written(&target, |writer| std::io::Write::write_all(writer, b"x").ok())).is_some());
    }

    #[test]
    fn a_cover_smaller_than_asked_is_not_blown_up() {
        let dir = std::env::temp_dir().join("chilpa-covers-small");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = cover(&dir, "cover.jpg", 200);
        let made = image::open(derivative_in(&dir.join("cache"), &original, 512).unwrap()).unwrap();
        assert_eq!(made.width(), 200);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_small_derivative_uses_the_smallest_cached_one_at_least_twice_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let original = cover(dir.path(), "cover.png", 600);
        let cache = dir.path().join("cache");
        let medium = derivative_in(&cache, &original, 256).unwrap();
        let large = derivative_in(&cache, &original, 512).unwrap();
        OPENED_COVERS.with(|opened| opened.borrow_mut().clear());
        let small = derivative_in(&cache, &original, 128).unwrap();
        let made = image::open(&small).unwrap();
        assert_eq!((made.width(), made.height()), (128, 128));
        OPENED_COVERS.with(|opened| assert_eq!(&*opened.borrow(), &[medium]));
        assert!(large.exists());
    }

    #[test]
    fn candidate_lookup_probes_only_bounded_step_names() {
        let dir = tempfile::tempdir().unwrap();
        let fingerprint = 0x1234_u64;
        for index in 0..9_700 {
            std::fs::File::create(dir.path().join(format!("unrelated-{index}.jpg"))).unwrap();
        }
        std::fs::File::create(dir.path().join(format!("{fingerprint:016x}-512.jpg"))).unwrap();
        let mut probes = Vec::new();
        let candidates = cached_derivative_candidates_with(dir.path(), fingerprint, 128, |path| {
            probes.push(path.to_path_buf());
            path.is_file()
        });
        assert_eq!(candidates, [dir.path().join(format!("{fingerprint:016x}-512.jpg"))]);
        assert_eq!(probes.len(), 16, "lookup cost is independent of unrelated directory entries");
        assert!(probes.iter().all(|path| path.parent() == Some(dir.path())));
    }

    #[test]
    fn non_step_derivatives_are_exact_hits_but_not_reuse_candidates() {
        let dir = tempfile::tempdir().unwrap();
        let fingerprint = 0x4321_u64;
        let non_step = dir.path().join(format!("{fingerprint:016x}-192.jpg"));
        let stepped = dir.path().join(format!("{fingerprint:016x}-256.jpg"));
        std::fs::File::create(&non_step).unwrap();
        std::fs::File::create(&stepped).unwrap();
        assert_eq!(cached_derivative_candidates(dir.path(), fingerprint, 128, std::time::UNIX_EPOCH), [stepped]);
        assert!(non_step.is_file(), "the non-step derivative remains available to an exact request");
    }

    #[test]
    #[ignore = "release-mode derivative source measurement"]
    fn measure_128_derivative_sources() {
        fn encode(image: &image::RgbImage, path: &Path) {
            let file = std::fs::File::create(path).unwrap();
            image::codecs::jpeg::JpegEncoder::new_with_quality(file, QUALITY).encode_image(image).unwrap();
        }
        fn make_128(path: &Path, original: bool) -> image::RgbImage {
            let pixels = if original {
                with_cover_size(path, Some(128), |cover| {
                    let small = if cover.width().max(cover.height()) > 128 { cover.thumbnail(128, 128) } else { cover };
                    small.into_rgb8()
                }).unwrap()
            } else {
                with_cover(path, |cover| cover.resize(128, 128, image::imageops::FilterType::Lanczos3).into_rgb8()).unwrap()
            };
            let mut encoded = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, QUALITY).encode_image(&pixels).unwrap();
            image::load_from_memory(&encoded).unwrap().into_rgb8()
        }
        fn median_time(path: &Path, original: bool) -> (image::RgbImage, std::time::Duration) {
            let mut times = Vec::new();
            let mut result = image::RgbImage::new(1, 1);
            for _ in 0..7 {
                let started = std::time::Instant::now();
                result = std::hint::black_box(make_128(path, original));
                times.push(started.elapsed());
            }
            times.sort_unstable();
            (result, times[times.len() / 2])
        }
        fn difference(actual: &image::RgbImage, reference: &image::RgbImage) -> (f64, f64) {
            let squared: f64 = actual.as_raw().iter().zip(reference.as_raw()).map(|(left, right)| {
                let delta = f64::from(*left) - f64::from(*right);
                delta * delta
            }).sum();
            let absolute: u64 = actual.as_raw().iter().zip(reference.as_raw())
                .map(|(left, right)| u64::from(left.abs_diff(*right))).sum();
            let samples = actual.as_raw().len() as f64;
            let mean_squared_error = squared / samples;
            (absolute as f64 / samples, 10.0 * (255.0 * 255.0 / mean_squared_error).log10())
        }

        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("detailed-original.jpg");
        let detailed = image::RgbImage::from_fn(2048, 2048, |x, y| image::Rgb([
            ((x * 17 + y * 31 + (x ^ y)) % 256) as u8,
            ((x * 7 + y * 13 + x * y) % 251) as u8,
            (((x / 3) ^ (y * 19)) % 256) as u8,
        ]));
        encode(&detailed, &original);
        let source = image::open(&original).unwrap().into_rgb8();
        let source_256 = image::imageops::resize(&source, 256, 256, image::imageops::FilterType::Lanczos3);
        let source_2048 = image::imageops::resize(&source, 2048, 2048, image::imageops::FilterType::Lanczos3);
        let path_256 = dir.path().join("detailed-256.jpg");
        let path_2048 = dir.path().join("detailed-2048.jpg");
        encode(&source_256, &path_256);
        encode(&source_2048, &path_2048);

        let (direct, direct_time) = median_time(&original, true);
        let (from_256, time_256) = median_time(&path_256, false);
        let (from_2048, time_2048) = median_time(&path_2048, false);
        let (mean_absolute_256, peak_signal_to_noise_256) = difference(&from_256, &direct);
        let (mean_absolute_2048, peak_signal_to_noise_2048) = difference(&from_2048, &direct);
        eprintln!("128 derivative source measurement: 256={time_256:?} mad={mean_absolute_256:.4} psnr={peak_signal_to_noise_256:.2}dB; 2048={time_2048:?} mad={mean_absolute_2048:.4} psnr={peak_signal_to_noise_2048:.2}dB; original={direct_time:?}");
        assert_eq!(direct.dimensions(), (128, 128));
        assert_eq!(from_256.dimensions(), direct.dimensions());
        assert_eq!(from_2048.dimensions(), direct.dimensions());
    }

    #[test]
    fn a_cached_derivative_is_never_upscaled() {
        let dir = tempfile::tempdir().unwrap();
        let original = cover(dir.path(), "cover.png", 96);
        let cache = dir.path().join("cache");
        let nominally_large = derivative_in(&cache, &original, 256).unwrap();
        OPENED_COVERS.with(|opened| opened.borrow_mut().clear());
        let requested = derivative_in(&cache, &original, 128).unwrap();
        let made = image::open(&requested).unwrap();
        assert_eq!((made.width(), made.height()), (96, 96));
        OPENED_COVERS.with(|opened| assert_eq!(&*opened.borrow(), &[nominally_large, original]));
    }

    #[test]
    fn a_missing_derivative_falls_back_to_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let original = cover(dir.path(), "cover.png", 300);
        let cache = dir.path().join("cache");
        OPENED_COVERS.with(|opened| opened.borrow_mut().clear());
        let requested = derivative_in(&cache, &original, 128).unwrap();
        let made = image::open(&requested).unwrap();
        assert_eq!((made.width(), made.height()), (128, 128));
        OPENED_COVERS.with(|opened| assert_eq!(&*opened.borrow(), &[original]));
    }

    #[test]
    fn lanczos_and_the_existing_original_resize_have_a_measurable_pixel_difference() {
        let source = image::RgbImage::from_fn(1024, 1024, |x, y| {
            image::Rgb([((x * 17 + y * 3) % 256) as u8, ((x ^ y) % 256) as u8, ((x * y) % 251) as u8])
        });
        let measure = |filter| {
            let started = std::time::Instant::now();
            let mut last = image::RgbImage::new(1, 1);
            for _ in 0..20 {
                last = std::hint::black_box(image::imageops::resize(&source, 128, 128, filter));
            }
            (last, started.elapsed())
        };
        let (triangle, triangle_time) = measure(image::imageops::FilterType::Triangle);
        let (lanczos, lanczos_time) = measure(image::imageops::FilterType::Lanczos3);
        let difference: u64 = triangle.as_raw().iter().zip(lanczos.as_raw())
            .map(|(left, right)| u64::from(left.abs_diff(*right))).sum();
        let mean = difference as f64 / triangle.as_raw().len() as f64;
        eprintln!("resample comparison: triangle={triangle_time:?} lanczos3={lanczos_time:?} mean_abs={mean:.3}");
        assert!(mean > 0.1, "changing the original path would change existing derivative pixels");
    }

    #[test]
    fn what_is_not_an_image_gives_nothing() {
        let dir = std::env::temp_dir().join("chilpa-covers-junk");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cover.jpg"), b"not a picture").unwrap();
        assert!(derivative_in(&dir.join("cache"), &dir.join("cover.jpg"), 256).is_none());
        assert!(derivative_in(&dir.join("cache"), &dir.join("missing.jpg"), 256).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_large_legitimate_cover_keeps_its_color_at_display_size() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("large.png");
        image::RgbaImage::from_pixel(5670, 5670, image::Rgba([180, 60, 90, 255]))
            .save(&original).unwrap();
        let result = derivative_in(&dir.path().join("cache"), &original, 64).unwrap();
        let small = image::open(result).unwrap().into_rgb8();
        assert_eq!(small.dimensions(), (64, 64));
        for (actual, expected) in small.get_pixel(32, 32).0.into_iter().zip([180u8, 60, 90]) {
            assert!(actual.abs_diff(expected) <= 3, "a derivative keeps the cover's color");
        }
    }

    #[test]
    fn excessive_dimensions_and_raster_bytes_do_not_make_derivatives() {
        let dir = tempfile::tempdir().unwrap();
        let mut original = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1, 1).write_to(&mut original, image::ImageFormat::Bmp).unwrap();
        for (width, height) in [(8193u32, 1u32), (8192, 8192)] {
            let mut bytes = original.get_ref().clone();
            bytes[18..22].copy_from_slice(&width.to_le_bytes());
            bytes[22..26].copy_from_slice(&height.to_le_bytes());
            let dimensions = image::ImageReader::new(std::io::Cursor::new(&bytes))
                .with_guessed_format().unwrap().into_dimensions().unwrap();
            assert_eq!(dimensions, (width, height));
            let path = dir.path().join(format!("{width}-{height}.bmp"));
            std::fs::write(&path, bytes).unwrap();
            assert!(derivative_in(&dir.path().join("cache"), &path, 64).is_none());
            assert!(atmosphere_in(&dir.path().join("atmosphere"), &path).is_none());
        }
        assert!(!dir.path().join("cache").exists());
    }

    #[test]
    fn an_oversized_encoded_original_is_rejected_before_decode() {
        let dir = tempfile::tempdir().unwrap();
        let original = cover(dir.path(), "padded.png", 1);
        std::fs::OpenOptions::new().write(true).open(&original).unwrap()
            .set_len(ENCODED_BYTES + 1).unwrap();
        assert_eq!(image::ImageReader::open(&original).unwrap().with_guessed_format().unwrap()
            .into_dimensions().unwrap(), (1, 1));
        assert!(derivative_in(&dir.path().join("cache"), &original, 64).is_none());
        assert!(atmosphere_in(&dir.path().join("atmosphere"), &original).is_none());
    }

    #[test]
    fn a_large_raster_waits_for_the_shared_byte_budget() {
        let budget = DecodeBudget::new();
        let mut large = budget.acquire();
        large.reserve(96 * 1024 * 1024).unwrap();
        std::thread::scope(|scope| {
            let (sender, receiver) = std::sync::mpsc::channel();
            let shared = &budget;
            let waiting = scope.spawn(move || {
                let mut next = shared.acquire();
                sender.send(false).unwrap();
                next.reserve(64 * 1024 * 1024).unwrap();
                sender.send(true).unwrap();
            });
            assert!(!receiver.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
            assert!(receiver.recv_timeout(std::time::Duration::from_millis(50)).is_err());
            drop(large);
            assert!(receiver.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
            waiting.join().unwrap();
        });
        assert_eq!(*budget.used.lock().unwrap(), (0, 0));
    }

    #[test]
    fn an_atmosphere_is_small_cached_and_has_no_cover_detail() {
        let dir = std::env::temp_dir().join("chilpa-atmosphere");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = cover(&dir, "cover.png", 300);
        let made = atmosphere_in(&dir.join("cache"), &original).unwrap();
        let image = image::open(&made).unwrap();
        assert_eq!((image.width(), image.height()), (128, 128));
        assert_eq!(atmosphere_in(&dir.join("cache"), &original).unwrap(), made);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod contained_tests {
    #[test]
    fn a_wide_picture_preserves_both_edges_and_fills_the_gutter() {
        let art = image::RgbImage::from_fn(80,40,|x,_| if x<40 {image::Rgb([200,20,20])} else {image::Rgb([20,20,200])});
        let result = super::contain_image(&art,80);
        assert_eq!(result.dimensions(),(80,80));
        assert_eq!(result.get_pixel(0,40),art.get_pixel(0,20));
        assert_eq!(result.get_pixel(79,40),art.get_pixel(79,20));
        assert_ne!(result.get_pixel(0,0),result.get_pixel(0,79));
    }
}

#[cfg(test)]
mod scaled_jpeg_tests {
    use super::*;

    fn jpeg(width: usize, height: usize, format: turbojpeg::PixelFormat, progressive: bool) -> Vec<u8> {
        let pixel = match format {
            turbojpeg::PixelFormat::GRAY => vec![123],
            turbojpeg::PixelFormat::CMYK => vec![20, 90, 150, 10],
            _ => vec![180, 60, 90],
        };
        let pixels = pixel.repeat(width * height);
        let input = turbojpeg::Image { pixels: pixels.as_slice(), width, height, pitch: width * pixel.len(), format };
        let mut compressor = turbojpeg::Compressor::new().unwrap();
        compressor.set_quality(95).unwrap();
        if format == turbojpeg::PixelFormat::GRAY { compressor.set_subsamp(turbojpeg::Subsamp::Gray).unwrap(); }
        compressor.set_progressive(progressive).unwrap();
        compressor.compress_to_vec(input).unwrap()
    }

    #[test]
    fn scaled_jpeg_keeps_rgb_gray_and_odd_cover_shapes_at_the_requested_size() {
        let dir = tempfile::tempdir().unwrap();
        for (width, height, format, progressive) in [
            (1024, 1024, turbojpeg::PixelFormat::RGB, false),
            (1025, 513, turbojpeg::PixelFormat::RGB, true),
            (513, 1025, turbojpeg::PixelFormat::GRAY, false),
            (1, 1024, turbojpeg::PixelFormat::GRAY, false),
        ] {
            let data = jpeg(width, height, format, progressive);
            let header = turbojpeg::read_header(&data).unwrap();
            assert!(jpeg_scale(&header, 128).is_some());
            let path = dir.path().join(format!("{width}-{height}.jpg"));
            std::fs::write(&path, &data).unwrap();
            let expected = image::load_from_memory(&data).unwrap().thumbnail(128, 128).into_rgb8();
            let reduced = with_cover_size(&path, Some(128), |picture| {
                let reserved = DECODE_BUDGET.used.lock().unwrap().1;
                let original_bytes = width as u64 * height as u64 * format.size() as u64;
                assert!(reserved >= original_bytes, "scaled decoding still reserves the original raster");
                picture.into_rgb8()
            }).unwrap();
            assert_eq!(reduced.dimensions(), expected.dimensions());
            for (actual, expected) in reduced.as_raw().iter().zip(expected.as_raw()) {
                assert!(actual.abs_diff(*expected) <= 4, "the displayed color survives scaled decoding");
            }
        }
    }

    #[test]
    fn small_and_cmyk_jpegs_keep_the_existing_decode_path() {
        let dir = tempfile::tempdir().unwrap();
        for (width, height, format, progressive) in [
            (96, 64, turbojpeg::PixelFormat::RGB, false),
            (512, 384, turbojpeg::PixelFormat::CMYK, false),
        ] {
            let data = jpeg(width, height, format, progressive);
            let header = turbojpeg::read_header(&data).unwrap();
            assert!(jpeg_scale(&header, 128).is_none());
            let path = dir.path().join("fallback.jpg");
            std::fs::write(&path, &data).unwrap();
            let original = with_cover(&path, |picture| picture.into_rgb8()).unwrap();
            let fallback = with_cover_size(&path, Some(128), |picture| picture.into_rgb8()).unwrap();
            assert_eq!(fallback, original, "fallback does not alter color conversion or dimensions");
        }
    }

    #[test]
    fn lossless_jpeg_is_never_given_a_scaled_destination_buffer() {
        let dir = tempfile::tempdir().unwrap();
        let pixels = vec![123u8; 512 * 384 * 3];
        let input = turbojpeg::Image { pixels: pixels.as_slice(), width: 512, height: 384,
            pitch: 512 * 3, format: turbojpeg::PixelFormat::RGB };
        let mut compressor = turbojpeg::Compressor::new().unwrap();
        compressor.set_lossless(true).unwrap();
        let data = compressor.compress_to_vec(input).unwrap();
        let header = turbojpeg::read_header(&data).unwrap();
        assert!(header.is_lossless);
        assert!(jpeg_scale(&header, 64).is_none());
        let decoded = turbojpeg::decompress(&data, turbojpeg::PixelFormat::RGB).unwrap();
        assert_eq!(decoded.pixels, pixels, "the fixture is a valid lossless JPEG");
        let path = dir.path().join("lossless.jpg");
        std::fs::write(&path, data).unwrap();
        let original = with_cover(&path, |picture| picture.into_rgb8());
        let fallback = with_cover_size(&path, Some(64), |picture| picture.into_rgb8());
        assert_eq!(fallback, original, "the existing decoder decides whether this coding mode is supported");
    }

    #[test]
    fn corrupt_and_oversized_jpegs_do_not_bypass_original_limits() {
        let dir = tempfile::tempdir().unwrap();
        let original = jpeg(512, 512, turbojpeg::PixelFormat::RGB, false);
        let frame = original.windows(2).position(|bytes| bytes == [0xff, 0xc0]).unwrap();
        for (width, height) in [(8193u16, 1u16), (8192, 8192)] {
            let mut data = original.clone();
            data[frame + 5..frame + 7].copy_from_slice(&height.to_be_bytes());
            data[frame + 7..frame + 9].copy_from_slice(&width.to_be_bytes());
            let path = dir.path().join("oversized.jpg");
            std::fs::write(&path, data).unwrap();
            assert!(with_cover_size(&path, Some(64), |_| ()).is_none());
        }
        let path = dir.path().join("corrupt.jpg");
        std::fs::write(&path, &original[..frame + 19]).unwrap();
        assert!(with_cover_size(&path, Some(64), |_| ()).is_none());
        std::fs::write(&path, original).unwrap();
        std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(ENCODED_BYTES + 1).unwrap();
        assert!(with_cover_size(&path, Some(64), |_| ()).is_none());
    }
}
