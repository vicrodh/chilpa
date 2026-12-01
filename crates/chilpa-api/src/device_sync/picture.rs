//! A picture per profile for the device drawing, re-encoded at no more than 1024 px.
use super::{catalog::Store, failure, UiError};
use std::path::{Path, PathBuf};

pub(crate) fn path(store: &Store, profile: &str) -> Result<PathBuf, UiError> {
    store.state_path(profile)?;
    Ok(store.directory.join("pictures").join(format!("{profile}.jpg")))
}

/// Decodes `source` within the cover decoder's limits, keeps one picture in memory and swaps the
/// stored file only after the new one is complete.
pub(crate) fn save(store: &Store, profile: &str, source: &Path) -> Result<(), UiError> {
    use std::io::Write;
    let target = path(store, profile)?;
    let saving = chilpa_i18n::mark("I could not save the device picture.");
    let pixels = crate::covers::with_cover(source, |picture| picture.thumbnail(1024, 1024).into_rgb8())
        .ok_or_else(|| failure(chilpa_i18n::mark("Choose a JPEG, PNG, WebP or BMP picture."), ""))?;
    let folder = target.parent().expect("a picture lives in a folder");
    std::fs::create_dir_all(folder).map_err(|e| failure(saving, e))?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(|e| failure(saving, e))?;
    {
        let mut writer = std::io::BufWriter::new(file.as_file_mut());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 88).encode_image(&pixels)
            .map_err(|e| failure(saving, e))?;
        writer.flush().map_err(|e| failure(saving, e))?;
    }
    file.as_file().sync_all().map_err(|e| failure(saving, e))?;
    file.persist(&target).map_err(|e| failure(saving, e.error))?;
    Ok(())
}

pub(crate) fn clear(store: &Store, profile: &str) -> Result<(), UiError> {
    match std::fs::remove_file(path(store, profile)?) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(failure(chilpa_i18n::mark("I could not remove the device picture."), error)),
    }
}

/// The picture's file URL and its modification time, which changes when the picture does.
pub(crate) fn url(store: &Store, profile: &str) -> (String, u64) {
    let Ok(target) = path(store, profile) else { return (String::new(), 0) };
    let version = std::fs::metadata(&target).and_then(|m| m.modified()).ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |elapsed| elapsed.as_secs());
    if version == 0 { return (String::new(), 0); }
    (url::Url::from_file_path(&target).map(String::from).unwrap_or_default(), version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_picture_is_stored_small_and_a_failed_choice_keeps_the_previous_one() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store { directory: directory.path().join("profiles") };
        let profile = "a".repeat(32);
        let source = directory.path().join("photo.png");
        image::RgbImage::new(3000, 1500).save(&source).unwrap();
        save(&store, &profile, &source).unwrap();
        let target = path(&store, &profile).unwrap();
        assert_eq!(image::image_dimensions(&target).unwrap(), (1024, 512));
        assert!(url(&store, &profile).0.starts_with("file://"));
        std::fs::write(&source, b"not a picture").unwrap();
        assert!(save(&store, &profile, &source).is_err());
        assert_eq!(image::image_dimensions(&target).unwrap(), (1024, 512));
        clear(&store, &profile).unwrap();
        assert!(!target.exists());
        assert!(clear(&store, &profile).is_ok());
        assert!(path(&store, "../x").is_err());
    }
}
