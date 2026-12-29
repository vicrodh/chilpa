//! Pictures that come from an address and not from a file: a station's
//! logo, the cover of the song it is playing.
//!
//! The window draws covers from disk, so a picture is fetched once, checked
//! to be one, and kept in the cache under a name made from its address. It
//! is best effort all the way: whatever fails gives no picture and says
//! nothing, because a missing logo is not a problem the listener can fix.

use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::io::Write;
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

/// More than this is somebody serving something else: a logo is small, and a
/// portrait of 3,500 pixels a side comes near 2 MiB.
const LARGEST: usize = 4 * 1024 * 1024;
/// The longest side kept of a photograph too large to be opened as it came.
const REDUCED_SIDE: u32 = 1600;
static TOUCHES: OnceLock<mpsc::SyncSender<PathBuf>> = OnceLock::new();

fn touch_later(path: &PathBuf, accessed: std::time::SystemTime) {
    if accessed.elapsed().is_ok_and(|age| age < Duration::from_secs(24 * 60 * 60)) { return }
    let sender = TOUCHES.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<PathBuf>(1024);
        let _ = std::thread::Builder::new().name("chilpa-cache-touch".into()).spawn(move || {
            for path in receiver {
                if let Ok(file) = std::fs::File::options().write(true).open(path) {
                    let _ = file.set_times(std::fs::FileTimes::new().set_accessed(std::time::SystemTime::now()));
                }
            }
        });
        sender
    });
    let _ = sender.try_send(path.clone());
}

fn folder() -> PathBuf {
    chilpa_core::artwork_cache().join("remote")
}

/// Where the portraits of people are, apart from the covers: those of a
/// whole library would push the covers out (`storage_cache`).
pub(crate) const PORTRAITS: &str = "portraits";
/// The longest side a portrait is kept at: the page of an artist draws it
/// at 200, twice that on a dense screen.
const PORTRAIT_SIDE: u32 = 640;

/// What the bytes are, by looking at them: the extension a file of them
/// takes, or `None` when the window could not draw them.
fn kind(bytes: &[u8]) -> Option<&'static str> {
    match image::guess_format(bytes).ok()? {
        image::ImageFormat::Jpeg => Some("jpg"),
        image::ImageFormat::Png => Some("png"),
        image::ImageFormat::WebP => Some("webp"),
        _ => None,
    }
}

/// The bytes kept for a picture and their extension: an AVIF one as a JPEG
/// (`covers::avif`), any other the window draws as it came, checked to
/// decode.
fn drawable(bytes: Vec<u8>) -> Option<(Vec<u8>, &'static str)> {
    if crate::covers::avif::is_avif(&bytes) {
        return crate::covers::avif::to_jpeg(&bytes).map(|jpeg| (jpeg, "jpg"));
    }
    let extension = kind(&bytes)?;
    if validate(&bytes).is_some() { return Some((bytes, extension)); }
    reduced(&bytes).map(|jpeg| (jpeg, "jpg"))
}

/// A photograph within the dimensions allowed and past the memory one may
/// take open, made smaller once so it never takes that again.
fn reduced(bytes: &[u8]) -> Option<Vec<u8>> {
    let reader = || image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok();
    let (width, height) = reader()?.into_dimensions().ok()?;
    if kind(bytes)? != "jpg" || u64::from(width) * u64::from(height) * 3 <= RASTER { return None; }
    let mut limits = raster_limits();
    // The dimensions allowed, at three bytes a pixel.
    limits.max_alloc = Some(48 * 1024 * 1024);
    let small = crate::covers::with_decoded(reader()?, limits, |picture| picture.thumbnail(REDUCED_SIDE, REDUCED_SIDE).into_rgb8())?;
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88).encode_image(&small).ok()?;
    Some(jpeg)
}

fn validate(bytes: &[u8]) -> Option<()> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    crate::covers::with_decoded(reader, raster_limits(), |_| ())
}

/// The memory a picture may take open.
const RASTER: u64 = 32 * 1024 * 1024;

fn raster_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(RASTER);
    limits
}

fn name_of(address: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    address.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The picture at that address if it is already on disk.
pub(crate) fn kept(address: &str) -> Option<String> { kept_in(folder(), address) }

fn kept_in(dir: PathBuf, address: &str) -> Option<String> {
    if address.is_empty() {
        return None;
    }
    let name = name_of(address);
    ["jpg", "png", "webp"].into_iter().find_map(|extension| {
        let path = dir.join(format!("{name}.{extension}"));
        let meta = path.metadata().ok().filter(|meta| meta.is_file())?;
        if let Ok(accessed) = meta.accessed() { touch_later(&path, accessed); }
        Some(path.to_string_lossy().into_owned())
    })
}

fn store(address: &str, extension: &str, bytes: &[u8]) -> Option<String> { store_in(folder(), address, extension, bytes) }

pub(crate) fn store_in(dir: PathBuf, address: &str, extension: &str, bytes: &[u8]) -> Option<String> {
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{}.{}", name_of(address), extension));
    let mut temporary = tempfile::NamedTempFile::new_in(&dir).ok()?;
    temporary.write_all(bytes).ok()?;
    temporary.persist(&path).ok()?;
    crate::storage_cache::note_stored(bytes.len() as u64);
    Some(path.to_string_lossy().into_owned())
}

/// The picture at that address, on disk. Fetched the first time and read
/// from the cache after. `None` when there is none to show.
pub(crate) fn keep(address: &str) -> Option<String> {
    keep_matching(address, Duration::from_secs(8), |_| true)
}

/// The genre image at that address, kept for good if its SHA-256 is
/// `digest`. A card is made no larger than it is drawn; a header, wide as a
/// page, stays as it comes and gets the longer wait its size asks for.
pub(crate) fn keep_genre(address: &str, digest: &str, card: bool) -> Option<String> {
    if let Some(path) = kept_for_good(GENRES, address) { return Some(path); }
    let (bytes, extension) = fetch_matching(address, Duration::from_secs(30), |bytes| matches_digest(bytes, digest))?;
    let small = card.then(|| portrait_sized(&bytes)).flatten();
    let (bytes, extension) = small.map_or((bytes, extension), |small| (small, "jpg"));
    store_in(for_good(GENRES), address, extension, &bytes)
}

fn matches_digest(bytes: &[u8], digest: &str) -> bool {
    use sha2::Digest as _;
    format!("{:x}", sha2::Sha256::digest(bytes)) == digest
}

fn keep_matching(address: &str, timeout: Duration, wanted: impl Fn(&[u8]) -> bool) -> Option<String> {
    if let Some(kept) = kept(address) {
        return Some(kept);
    }
    let (bytes, extension) = fetch_matching(address, timeout, wanted)?;
    store(address, extension, &bytes)
}

fn fetch_matching(address: &str, timeout: Duration, wanted: impl Fn(&[u8]) -> bool) -> Option<(Vec<u8>, &'static str)> {
    let asked = chilpa_core::Fetch {
        url: address,
        user_agent: "Chilpa",
        accept: "image/*",
        timeout,
        max_bytes: LARGEST,
        authorization: None,
    };
    let got = chilpa_core::fetch(&asked).ok().filter(|reply| reply.status == 200 && wanted(&reply.body))?;
    drawable(got.body)
}

/// Guest artwork obeys the installation's domain permissions on every hop.
pub(crate) fn keep_approved(address: &str, domains: &[String]) -> Option<String> {
    if !chilpa_core::worker_url_allowed(address, domains) { return None; }
    if let Some(path) = kept(address) { return Some(path); }
    let (bytes, extension) = fetch_approved(address, domains)?;
    store(address, extension, &bytes)
}

/// The portrait at that address if it is on disk, also where portraits were
/// kept before they had a folder.
pub(crate) fn kept_portrait(address: &str) -> Option<String> {
    kept_in(chilpa_core::artwork_cache().join(PORTRAITS), address).or_else(|| kept(address))
}

/// As `keep_approved`, no larger than a page draws it.
pub(crate) fn keep_portrait(address: &str, domains: &[String]) -> Option<String> {
    if !chilpa_core::worker_url_allowed(address, domains) { return None; }
    if let Some(path) = kept_portrait(address) { return Some(path); }
    keep_portrait_in(chilpa_core::artwork_cache().join(PORTRAITS), address, domains)
}

pub(crate) fn keep_portrait_in(folder: PathBuf, address: &str, domains: &[String]) -> Option<String> {
    let (bytes, extension) = fetch_approved(address, domains)?;
    let (bytes, extension) = portrait_sized(&bytes).map_or((bytes, extension), |small| (small, "jpg"));
    store_in(folder, address, extension, &bytes)
}

pub(crate) const LABELS: &str = "labels";
pub(crate) const COMPOSERS: &str = "composers";
pub(crate) const BACKDROPS: &str = "backdrops";
pub(crate) const GENRES: &str = "genres";

/// Where the pictures found of labels, composers, genres and pages are kept for good: with
/// the listener's data, which no cache is emptied of.
pub(crate) fn for_good(kind: &str) -> PathBuf { chilpa_dirs::data().join("found-pictures").join(kind) }

/// The picture of that address kept for good. One that only the cache has
/// is taken from there.
pub(crate) fn kept_for_good(kind: &str, address: &str) -> Option<String> {
    kept_in(for_good(kind), address).or_else(|| {
        let cached = PathBuf::from(kept_portrait(address)?);
        store_in(for_good(kind), address, cached.extension()?.to_str()?, &std::fs::read(&cached).ok()?)
    })
}

/// The wide picture of a page, as it comes, kept for good.
pub(crate) fn keep_backdrop(address: &str, domains: &[String]) -> Option<String> {
    if !chilpa_core::worker_url_allowed(address, domains) { return None; }
    if let Some(path) = kept_for_good(BACKDROPS, address) { return Some(path); }
    let (bytes, extension) = fetch_approved(address, domains)?;
    store_in(for_good(BACKDROPS), address, extension, &bytes)
}

/// The logo at that address on a ground of its own, kept for good.
pub(crate) fn keep_logo(address: &str, domains: &[String]) -> Option<String> {
    if !chilpa_core::worker_url_allowed(address, domains) { return None; }
    if let Some(path) = kept_for_good(LABELS, address) { return Some(path); }
    keep_as_logo(address, &chilpa_label_logos::grounded(&fetch_approved(address, domains)?.0)?)
}

pub(crate) fn keep_as_logo(address: &str, logo: &[u8]) -> Option<String> {
    store_in(for_good(LABELS), address, "jpg", logo)
}

/// The picture made smaller, as a JPEG; `None` when it is small enough.
fn portrait_sized(bytes: &[u8]) -> Option<Vec<u8>> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let small = crate::covers::with_decoded(reader, raster_limits(), |picture| {
        (picture.width().max(picture.height()) > PORTRAIT_SIDE).then(|| picture.thumbnail(PORTRAIT_SIDE, PORTRAIT_SIDE).into_rgb8())
    })??;
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88).encode_image(&small).ok()?;
    Some(jpeg)
}

/// What a picture on an approved address holds, asked hop by hop.
fn fetch_approved(address: &str, domains: &[String]) -> Option<(Vec<u8>, &'static str)> {
    let started = std::time::Instant::now();
    let mut url = url::Url::parse(address).ok()?;
    for _ in 0..5 {
        if !chilpa_core::worker_url_allowed(url.as_str(), domains) { return None; }
        let timeout = Duration::from_secs(8).checked_sub(started.elapsed())?;
        let reply = chilpa_core::call_server(&chilpa_core::Call { method: "GET", url: url.as_str(),
            headers: &[], body: None, timeout, max_bytes: LARGEST }).ok()?;
        if (300..400).contains(&reply.status) {
            url = url.join(reply.headers.get("location")?).ok()?;
            continue;
        }
        if reply.status != 200 { return None; }
        return drawable(reply.body);
    }
    None
}

/// The same, off the caller's thread: `then` gets the path if there is one.
pub(crate) fn keep_later(address: String, then: impl FnOnce(String) + Send + 'static) {
    let _ = std::thread::Builder::new().name("chilpa-pictures".into()).spawn(move || {
        if let Some(path) = keep(&address) {
            then(path);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_window_can_draw_is_a_picture() {
        assert_eq!(kind(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0]), Some("png"));
        assert_eq!(kind(&[0xff, 0xd8, 0xff, 0xe0, 0, 0]), Some("jpg"));
        assert_eq!(kind(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), None);
        assert_eq!(kind(b"<!doctype html>"), None);
    }

    #[test]
    fn a_modern_portrait_is_recognized_and_decoded() {
        let picture = image::DynamicImage::new_rgb8(2, 2);
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut bytes, image::ImageFormat::WebP).unwrap();
        assert_eq!(kind(bytes.get_ref()), Some("webp"));
        assert!(validate(bytes.get_ref()).is_some());
    }

    #[test]
    fn a_portrait_is_kept_no_larger_than_a_page_draws_it() {
        let png = |width, height| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(width, height).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            bytes.into_inner()
        };
        let small = portrait_sized(&png(1000, 500)).unwrap();
        let small = image::load_from_memory(&small).unwrap();
        assert_eq!((small.width(), small.height()), (640, 320));
        assert!(portrait_sized(&png(640, 640)).is_none());
    }

    #[test]
    fn an_avif_picture_is_kept_as_a_jpeg() {
        let avif = include_bytes!("covers/avif/fixtures/quadrants-420-limited.avif");
        assert_eq!(kind(avif), None, "as it comes, the window does not draw it");
        let (bytes, extension) = drawable(avif.to_vec()).expect("converted");
        assert_eq!((extension, kind(&bytes)), ("jpg", Some("jpg")));
        assert_eq!(drawable(avif[..40].to_vec()), None, "one that does not decode is not kept");
    }

    #[test]
    fn remote_pictures_keep_dimension_and_raster_limits() {
        for (width, height) in [(4097u32, 1u32), (3072, 3072)] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgba8(width, height).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            assert_eq!(kind(bytes.get_ref()), Some("png"));
            assert_eq!(image::ImageReader::new(std::io::Cursor::new(bytes.get_ref()))
                .with_guessed_format().unwrap().into_dimensions().unwrap(), (width, height));
            assert!(validate(bytes.get_ref()).is_none());
        }
    }

    #[test]
    fn a_photograph_too_large_to_open_is_kept_smaller() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(3462, 3400).write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
        let (kept, extension) = drawable(bytes.into_inner()).expect("an artist's portrait of 3,462 pixels");
        let kept = image::load_from_memory(&kept).unwrap();
        assert_eq!((extension, kept.width(), kept.height()), ("jpg", 1600, 1571));
    }

    #[test]
    fn a_recognized_but_truncated_picture_is_not_validated() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(32, 32).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.get_mut().truncate(40);
        assert_eq!(kind(bytes.get_ref()), Some("png"));
        assert!(validate(bytes.get_ref()).is_none());
    }

    #[test]
    fn only_the_published_bytes_match_their_digest() {
        let digest = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert!(matches_digest(b"hello", digest));
        assert!(!matches_digest(b"hello!", digest));
        assert!(!matches_digest(b"hello", &digest.to_uppercase()));
    }

    #[test]
    fn an_address_that_is_not_https_gives_no_picture_and_no_error() {
        assert_eq!(keep("http://example.invalid/logo.png"), None);
        assert_eq!(keep("file:///etc/passwd"), None);
    }
}
