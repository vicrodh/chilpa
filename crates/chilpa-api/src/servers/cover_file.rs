//! What a server's cover is kept as: decided by its bytes, not by the type
//! the server gives it. Kept by its type, an AVIF cover was written to a
//! `.jpg` the window never drew, and counted as fetched it was never asked
//! for again.

use std::io::Read;
use std::path::Path;
use std::sync::Mutex;

/// The extensions a server's cover is kept with (`drawn`).
pub(crate) const EXTENSIONS: [&str; 4] = ["jpg", "png", "webp", "bmp"];

/// The mark a server's covers folder gets once every record's cover in it
/// was looked at by its bytes (`heal`).
const LOOKED_AT: &str = ".covers-looked-at";

/// Bytes of a kept cover read to tell what it is: more than any of the
/// signatures `drawn` knows.
const HEAD: u64 = 32;

/// Covers one write of the library asks for again, at most.
const PART: usize = 500;

/// The bytes a cover is kept as and their extension, or `None` when they are
/// not a picture the window draws. An AVIF one is kept as a JPEG
/// (`covers::avif`); the rest as they came.
pub(crate) fn kept(body: Vec<u8>) -> Option<(Vec<u8>, &'static str)> {
    if let Some(extension) = drawn(&body) {
        return Some((body, extension));
    }
    if !crate::covers::avif::is_avif(&body) {
        return None;
    }
    crate::covers::avif::to_jpeg(&body).map(|jpeg| (jpeg, "jpg"))
}

/// The extension of a picture the window draws, by its first bytes: the
/// formats the covers' decoder is built with.
pub(crate) fn drawn(head: &[u8]) -> Option<&'static str> {
    match image::guess_format(head).ok()? {
        image::ImageFormat::Jpeg => Some("jpg"),
        image::ImageFormat::Png => Some("png"),
        image::ImageFormat::WebP => Some("webp"),
        image::ImageFormat::Bmp => Some("bmp"),
        _ => None,
    }
}

/// Covers kept in `dir` before their bytes were looked at: one the window
/// cannot draw is deleted, and its record asked for again at this run of
/// covers (`Library::refetch_server_covers`). How many.
///
/// Done once per folder: the first bytes of each record's cover there are
/// read, and the folder is marked when all of them were. A walk asked to
/// stop, or whose library could not be written, leaves no mark, and the
/// next run looks again. `stopped` is asked between files, `gone` with
/// `gate` held before each write.
pub(crate) fn heal(
    lib: &chilpa_library::Library,
    gate: &Mutex<()>,
    dir: &Path,
    stopped: &dyn Fn() -> bool,
    gone: &dyn Fn() -> bool,
) -> usize {
    let mark = dir.join(LOOKED_AT);
    if mark.exists() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut wrong = Vec::new();
    for entry in entries.flatten() {
        if stopped() {
            return 0;
        }
        let path = entry.path();
        // A record's cover is named by its id; covers read from a track's
        // tag (`untagged::keep_cover`) are not a record's.
        let album = path.file_stem().and_then(|stem| stem.to_str()).and_then(|stem| stem.parse::<i64>().ok());
        if let Some(album) = album.filter(|_| !is_drawn(&path)) {
            wrong.push((album, path.display().to_string()));
        }
    }
    for part in wrong.chunks(PART) {
        let _publishing = gate.lock().unwrap_or_else(|error| error.into_inner());
        // The library first: a file deleted that the library still counts
        // as fetched would never be asked for again.
        if gone() || lib.refetch_server_covers(part).is_err() {
            return 0;
        }
        for (_, path) in part {
            let _ = std::fs::remove_file(path);
        }
    }
    let _ = std::fs::write(&mark, b"");
    wrong.len()
}

/// Whether the file starts as a picture the window draws.
fn is_drawn(path: &Path) -> bool {
    let mut head = Vec::new();
    std::fs::File::open(path).and_then(|file| file.take(HEAD).read_to_end(&mut head)).is_ok() && drawn(&head).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVIF: &[u8] = include_bytes!("../../../chilpa-pictures/src/covers/avif/fixtures/quadrants-420-limited.avif");

    #[test]
    fn a_cover_is_kept_by_what_its_bytes_are() {
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10];
        assert_eq!(kept(jpeg.clone()), Some((jpeg, "jpg")));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert_eq!(kept(png.get_ref().clone()).map(|(_, extension)| extension), Some("png"));
        assert_eq!(kept(b"<!doctype html>".to_vec()), None);
        assert_eq!(kept(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec()), None, "a picture the window does not draw");
    }

    #[test]
    fn an_avif_cover_is_kept_as_a_jpeg() {
        let (bytes, extension) = kept(AVIF.to_vec()).expect("converted");
        assert_eq!(extension, "jpg");
        assert_eq!(drawn(&bytes), Some("jpg"));
        assert_eq!(image::load_from_memory(&bytes).unwrap().into_rgb8().dimensions(), (16, 16));
        assert_eq!(drawn(AVIF), None, "as it came, the window does not draw it");
        assert_eq!(kept(AVIF[..40].to_vec()), None, "one that does not decode is not kept");
    }
}
