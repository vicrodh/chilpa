//! The copy of a picture picked, named by its bytes.
use std::hash::{Hash, Hasher};
use std::path::Path;

/// A cover is a picture; past this it is something else.
const LARGEST: u64 = 64 * 1024 * 1024;

/// The extension a file of these bytes takes, or `None` when the window
/// could not draw them.
fn kind(bytes: &[u8]) -> Option<&'static str> {
    match image::guess_format(bytes).ok()? {
        image::ImageFormat::Jpeg => Some("jpg"),
        image::ImageFormat::Png => Some("png"),
        image::ImageFormat::WebP => Some("webp"),
        _ => None,
    }
}

/// Copies the image into the folder, named by its bytes. The error is what
/// the listener reads.
pub fn keep(picked: &Path, into: &Path) -> Result<String, String> {
    let unreadable = || chilpa_i18n::t("The image could not be read");
    let size = std::fs::metadata(picked).map_err(|_| unreadable())?.len();
    if size > LARGEST {
        return Err(chilpa_i18n::t("The image is too large"));
    }
    let bytes = std::fs::read(picked).map_err(|_| unreadable())?;
    let Some(extension) = kind(&bytes) else {
        return Err(chilpa_i18n::t("That file is not a JPEG, PNG or WebP image"));
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let path = into.join(format!("{:016x}.{extension}", hasher.finish()));
    if !path.is_file() {
        let unwritable = |_| chilpa_i18n::t("The image could not be kept");
        std::fs::create_dir_all(into).map_err(unwritable)?;
        let part = path.with_extension("part");
        if let Err(error) = std::fs::write(&part, &bytes).and_then(|_| std::fs::rename(&part, &path)) {
            let _ = std::fs::remove_file(&part);
            return Err(unwritable(error));
        }
    }
    Ok(path.display().to_string())
}

/// The name "Save as…" suggests: `{title} - Cover` for a record, the name
/// for an artist, with the extension the bytes really have.
pub fn suggested_name(stem: &str, file: &Path) -> String {
    let extension = std::fs::read(file).ok().and_then(|bytes| kind(&bytes)).unwrap_or("jpg");
    let stem: String = stem.chars().map(|c| if matches!(c, '/' | '\\' | '\0') { '-' } else { c }).collect();
    format!("{}.{extension}", stem.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::new(2, 2).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        bytes
    }

    #[test]
    fn a_picked_image_is_copied_under_a_name_made_of_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let picked = dir.path().join("my cover.PNG");
        std::fs::write(&picked, png()).unwrap();
        let kept = keep(&picked, &dir.path().join("kept")).unwrap();
        assert!(kept.ends_with(".png"), "{kept}");
        assert_eq!(std::fs::read(&kept).unwrap(), png());
        assert_eq!(keep(&picked, &dir.path().join("kept")).unwrap(), kept, "the same bytes, the same file");
        std::fs::remove_file(&picked).unwrap();
        assert!(Path::new(&kept).is_file(), "the copy does not depend on the one picked");
    }

    #[test]
    fn what_is_not_an_image_is_refused_with_a_reason() {
        let dir = tempfile::tempdir().unwrap();
        let picked = dir.path().join("notes.jpg");
        std::fs::write(&picked, b"not a picture").unwrap();
        assert!(keep(&picked, dir.path()).is_err());
        assert!(keep(&dir.path().join("missing.jpg"), dir.path()).is_err());
    }

    #[test]
    fn save_as_suggests_the_real_extension_and_a_name_a_file_can_have() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cover.jpg");
        std::fs::write(&file, png()).unwrap();
        assert_eq!(suggested_name("AC/DC - Cover", &file), "AC-DC - Cover.png");
    }
}
