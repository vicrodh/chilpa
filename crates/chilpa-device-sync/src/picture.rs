//! A picture per profile for the device drawing, re-encoded at no more than 1024 px: JPEG, or PNG when it has transparency.
use super::{catalog::Store, failure, UiError};
use std::path::{Path, PathBuf};

/// The JPEG picture's path; a picture with transparency lives next to it as `<profile>.png`.
pub(crate) fn path(store: &Store, profile: &str) -> Result<PathBuf, UiError> {
    store.state_path(profile)?;
    Ok(store.directory.join("pictures").join(format!("{profile}.jpg")))
}

/// Both files a profile's picture can live in.
pub(crate) fn paths(store: &Store, profile: &str) -> Result<[PathBuf; 2], UiError> {
    let jpeg = path(store, profile)?;
    let png = jpeg.with_extension("png");
    Ok([jpeg, png])
}

/// The picture after the size rule: opaque ones go to JPEG, ones with transparency keep their alpha as PNG.
enum Fitted {
    Opaque(image::RgbImage),
    Transparent(image::RgbaImage),
}

/// Decodes `source` within the cover decoder's limits, keeps one picture in memory and swaps the
/// stored file only after the new one is complete. The other format's file is removed afterwards,
/// so a profile has one picture on disk.
pub(crate) fn save(store: &Store, profile: &str, source: &Path) -> Result<(), UiError> {
    use std::io::Write;
    let [jpeg, png] = paths(store, profile)?;
    let saving = chilpa_i18n::mark("I could not save the device picture.");
    let fitted = chilpa_pictures::covers::with_upright_cover(source, shrink)
        .ok_or_else(|| failure(chilpa_i18n::mark("Choose a JPEG, PNG, WebP or BMP picture."), ""))?;
    let (target, stale) = match fitted {
        Fitted::Opaque(_) => (&jpeg, &png),
        Fitted::Transparent(_) => (&png, &jpeg),
    };
    let folder = target.parent().expect("a picture lives in a folder");
    std::fs::create_dir_all(folder).map_err(|e| failure(saving, e))?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(|e| failure(saving, e))?;
    {
        let mut writer = std::io::BufWriter::new(file.as_file_mut());
        match &fitted {
            Fitted::Opaque(pixels) => image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 88).encode_image(pixels),
            Fitted::Transparent(pixels) => pixels.write_with_encoder(image::codecs::png::PngEncoder::new(&mut writer)),
        }
        .map_err(|e| failure(saving, e))?;
        writer.flush().map_err(|e| failure(saving, e))?;
    }
    file.as_file().sync_all().map_err(|e| failure(saving, e))?;
    file.persist(target).map_err(|e| failure(saving, e.error))?;
    match std::fs::remove_file(stale) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failure(saving, error)),
        _ => Ok(()),
    }
}

/// Fits the picture inside 1024 px; a smaller one keeps its size.
fn shrink(picture: image::DynamicImage) -> Fitted {
    let picture = if picture.width() <= 1024 && picture.height() <= 1024 { picture } else { picture.thumbnail(1024, 1024) };
    if picture.color().has_alpha() {
        let pixels = picture.into_rgba8();
        if pixels.pixels().any(|pixel| pixel[3] != 255) { return Fitted::Transparent(pixels); }
        return Fitted::Opaque(image::DynamicImage::ImageRgba8(pixels).into_rgb8());
    }
    Fitted::Opaque(picture.into_rgb8())
}

pub(crate) fn clear(store: &Store, profile: &str) -> Result<(), UiError> {
    for file in paths(store, profile)? {
        match std::fs::remove_file(file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(failure(chilpa_i18n::mark("I could not remove the device picture."), error)),
        }
    }
    Ok(())
}

/// The picture's file URL and its modification time in milliseconds, which changes when the picture does.
pub(crate) fn url(store: &Store, profile: &str) -> (String, u64) {
    let Ok(candidates) = paths(store, profile) else { return (String::new(), 0) };
    let newest = candidates.into_iter().filter_map(|target| {
        let version = std::fs::metadata(&target).and_then(|m| m.modified()).ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |elapsed| elapsed.as_millis() as u64);
        (version != 0).then_some((target, version))
    }).max_by_key(|(_, version)| *version);
    let Some((target, version)) = newest else { return (String::new(), 0) };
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

    #[test]
    fn a_small_picture_is_not_enlarged_and_a_phone_photo_comes_out_upright() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store { directory: directory.path().join("profiles") };
        let profile = "b".repeat(32);
        let small = directory.path().join("small.png");
        image::RgbImage::new(300, 200).save(&small).unwrap();
        save(&store, &profile, &small).unwrap();
        assert_eq!(image::image_dimensions(path(&store, &profile).unwrap()).unwrap(), (300, 200));
        // A 40 x 20 JPEG tagged "rotate 90 degrees clockwise" is stored 20 x 40.
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&image::RgbImage::new(40, 20)).unwrap();
        let tags: &[u8] = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let mut tagged = jpeg[..2].to_vec();
        tagged.extend([0xFF, 0xE1]);
        tagged.extend(((tags.len() + 2) as u16).to_be_bytes());
        tagged.extend(tags);
        tagged.extend(&jpeg[2..]);
        let photo = directory.path().join("phone.jpg");
        std::fs::write(&photo, tagged).unwrap();
        save(&store, &profile, &photo).unwrap();
        assert_eq!(image::image_dimensions(path(&store, &profile).unwrap()).unwrap(), (20, 40));
    }

    fn stored(store: &Store, profile: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(store.directory.join("pictures")).into_iter().flatten()
            .filter_map(|entry| entry.ok()).map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(profile)).collect();
        names.sort();
        names
    }

    fn write_png(path: &Path, width: u32, height: u32, alpha: u8) {
        let mut picture = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
        for y in 0..height / 2 {
            for x in 0..width / 2 { picture.put_pixel(x, y, image::Rgba([0, 0, 0, alpha])); }
        }
        picture.save(path).unwrap();
    }

    #[test]
    fn a_transparent_picture_is_stored_as_png_and_keeps_its_alpha() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store { directory: directory.path().join("profiles") };
        let profile = "c".repeat(32);
        let source = directory.path().join("product.png");
        write_png(&source, 3000, 1000, 0);
        save(&store, &profile, &source).unwrap();
        assert_eq!(stored(&store, &profile), vec![format!("{profile}.png")]);
        let file = store.directory.join("pictures").join(format!("{profile}.png"));
        let stored_picture = image::open(&file).unwrap();
        assert_eq!(image::ImageFormat::from_path(&file).unwrap(), image::ImageFormat::Png);
        assert_eq!((stored_picture.width(), stored_picture.height()), (1024, 341));
        assert_eq!(stored_picture.to_rgba8().get_pixel(0, 0)[3], 0);
        assert!(url(&store, &profile).0.ends_with(".png"));
    }

    #[test]
    fn opaque_pictures_stay_jpeg_and_switching_format_leaves_one_file() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store { directory: directory.path().join("profiles") };
        let profile = "d".repeat(32);
        let transparent = directory.path().join("transparent.png");
        write_png(&transparent, 200, 100, 0);
        let opaque_alpha = directory.path().join("opaque-alpha.png");
        write_png(&opaque_alpha, 200, 100, 255);
        let jpeg = directory.path().join("photo.jpg");
        image::RgbImage::new(64, 64).save(&jpeg).unwrap();
        save(&store, &profile, &opaque_alpha).unwrap();
        assert_eq!(stored(&store, &profile), vec![format!("{profile}.jpg")]);
        save(&store, &profile, &jpeg).unwrap();
        assert_eq!(stored(&store, &profile), vec![format!("{profile}.jpg")]);
        save(&store, &profile, &transparent).unwrap();
        assert_eq!(stored(&store, &profile), vec![format!("{profile}.png")]);
        std::fs::write(&transparent, b"not a picture").unwrap();
        assert!(save(&store, &profile, &transparent).is_err());
        assert_eq!(stored(&store, &profile), vec![format!("{profile}.png")], "a failed choice keeps the previous picture");
        save(&store, &profile, &jpeg).unwrap();
        assert_eq!(stored(&store, &profile), vec![format!("{profile}.jpg")]);
        assert!(url(&store, &profile).0.ends_with(".jpg"));
    }

    #[test]
    fn clearing_removes_a_png_picture() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store { directory: directory.path().join("profiles") };
        let profile = "e".repeat(32);
        let source = directory.path().join("product.png");
        write_png(&source, 50, 50, 0);
        save(&store, &profile, &source).unwrap();
        assert_eq!(stored(&store, &profile), vec![format!("{profile}.png")]);
        clear(&store, &profile).unwrap();
        assert!(stored(&store, &profile).is_empty());
        assert_eq!(url(&store, &profile), (String::new(), 0));
    }
}
