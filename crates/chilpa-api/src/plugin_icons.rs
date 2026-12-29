//! Plugin images are installation data, never bundled provider assets.

use std::{io::{Cursor, Read}, path::{Path, PathBuf}};

pub(crate) const INCLUDED_FOLDER_ICON: &str = ".host-folder-icon.png";
pub(crate) const INCLUDED_ICON: &str = ".host-icon.png";
pub(crate) struct IconImage { pub bytes: Vec<u8>, pub extension: &'static str }

pub(crate) fn letter(name: &str) -> String {
    let initial = name.chars().find(char::is_ascii_alphabetic).unwrap_or('X').to_ascii_uppercase();
    format!("letter{initial}")
}

pub(crate) fn selected(root: &Path, id: &str) -> Option<PathBuf> {
    let custom = root.join(".icons").join(format!("{id}.png"));
    let included = root.join(id).join(INCLUDED_ICON);
    [custom.clone(), custom.with_extension("svg"), included.clone(), included.with_extension("svg")].into_iter().find(|path| path.is_file())
}

pub(crate) fn image_url(root: &Path, id: &str) -> String {
    let Some(path) = selected(root, id) else { return String::new() };
    image_path_url(&path)
}

pub(crate) fn folder_image_url(root: &Path, id: &str) -> String {
    let path = root.join(id).join(INCLUDED_FOLDER_ICON);
    [path.clone(),path.with_extension("svg")].into_iter().find(|p|p.is_file()).map(|p|image_path_url(&p)).unwrap_or_default()
}

fn image_path_url(path: &Path) -> String {
    let Ok(mut url) = url::Url::from_file_path(path) else { return String::new() };
    if let Some(revision) = path.metadata().ok().and_then(|metadata| metadata.modified().ok())
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()) {
        url.set_query(Some(&format!("revision={}&monochrome={}", revision.as_nanos(), u8::from(monochrome(&path, revision.as_nanos())))));
    }
    url.to_string()
}

/// Cache classification by file revision; rows never parse the same SVG twice.
fn monochrome(path: &Path, revision: u128) -> bool {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<std::collections::HashMap<PathBuf, (u128, bool)>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some((stamp, value)) = cache.get(path) { if *stamp == revision { return *value; } }
    let value = path.extension().is_some_and(|ext| ext == "svg")
        && std::fs::read(path).ok().is_some_and(|bytes| crate::svg_icon::monochrome(&bytes));
    cache.insert(path.into(), (revision, value));
    value
}

pub(crate) fn included(root: &Path, declared: &str) -> Option<IconImage> {
    if declared.is_empty() { return None; }
    let relative = Path::new(declared);
    if relative.components().any(|part| !matches!(part, std::path::Component::Normal(_))) { return None; }
    let root = root.canonicalize().ok()?;
    [root.join(relative), root.join("HTML").join("EN").join(relative)].into_iter()
        .filter_map(|path| path.canonicalize().ok()).filter(|path| path.starts_with(&root))
        .find_map(|path| normalize(&path).ok())
}

fn normalize(path: &Path) -> Result<IconImage, String> {
    let file = std::fs::File::open(path).map_err(|_| "The icon could not be read.")?;
    let mut bytes = Vec::new();
    file.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|_| "The icon could not be read.")?;
    if bytes.len() > 4 * 1024 * 1024 { return Err("The icon is too large.".into()); }
    if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("svg")) {
        crate::svg_icon::validate(&bytes)?;
        return Ok(IconImage { bytes, extension: "svg" });
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| "The icon format is unsupported.")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|_| "Use a supported PNG or JPEG icon.")?;
    let mut output = Cursor::new(Vec::new());
    decoded.thumbnail(256, 256).write_to(&mut output, image::ImageFormat::Png).map_err(|_| "The icon could not be prepared.")?;
    Ok(IconImage { bytes: output.into_inner(), extension: "png" })
}

pub(crate) fn set(root: &Path, id: &str, path: Option<&Path>) -> Result<(), String> {
        if id.is_empty() || id.contains("..") || !id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-'))
            || !root.join(id).join("manifest.json").is_file() { return Err("The plugin is not installed.".into()); }
        let directory = root.join(".icons");
        let target = directory.join(format!("{id}.png"));
        let Some(path) = path else {
            let _ = std::fs::remove_file(target.with_extension("svg"));
            return match std::fs::remove_file(target) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(_) => Err("The icon override could not be removed.".into()),
            };
        };
        let bytes = normalize(path)?;
        std::fs::create_dir_all(&directory).map_err(|_| "The icon directory could not be created.")?;
        let mut temporary = tempfile::NamedTempFile::new_in(&directory).map_err(|_| "The icon could not be saved.")?;
        use std::io::Write;
        temporary.write_all(&bytes.bytes).and_then(|_| temporary.as_file().sync_all()).map_err(|_| "The icon could not be saved.")?;
        temporary.persist(target.with_extension(bytes.extension)).map_err(|_| "The icon could not be saved.")?;
        let _ = std::fs::remove_file(target.with_extension(if bytes.extension == "svg" { "png" } else { "svg" }));
        Ok(())
}

pub(crate) fn tint(root: &Path, id: &str) -> bool {
    // Legacy enabled markers are empty and use the core default. With no
    // preference, a picture with a ground of its own keeps its colors: in
    // one color it would be a plain square.
    let mut value = [b'1'];
    match std::fs::File::open(root.join(".icons").join(format!("{id}.tint"))) {
        Ok(mut file) => { let _ = file.read(&mut value); }
        Err(_) => return !selected(root, id).is_some_and(|path| grounded(&path)),
    }
    value[0] != b'0'
}

/// Whether a picture fills most of its square, by revision of its file.
fn grounded(path: &Path) -> bool {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<std::collections::HashMap<PathBuf, (std::time::SystemTime, bool)>>> = OnceLock::new();
    let Some(stamp) = path.metadata().ok().and_then(|meta| meta.modified().ok()) else { return false };
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some((read, value)) = cache.get(path) { if *read == stamp { return *value; } }
    let value = std::fs::read(path).ok().is_some_and(|bytes| {
        if path.extension().is_some_and(|ext| ext == "svg") { return crate::svg_icon::grounded(&bytes); }
        // Already prepared here, 256 pixels a side at most.
        image::load_from_memory(&bytes).ok().is_some_and(|picture| {
            let pixels = picture.into_rgba8();
            let solid = pixels.pixels().filter(|pixel| pixel[3] > 127).count();
            solid * 10 > pixels.pixels().len() * 9
        })
    });
    cache.insert(path.into(), (stamp, value));
    value
}

pub(crate) fn set_tint(root: &Path, id: &str, enabled: bool) -> Result<(), String> {
    if id.is_empty() || id.contains("..") || !id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-'))
        || !root.join(id).join("manifest.json").is_file() { return Err("The plugin is not installed.".into()); }
    let directory = root.join(".icons");
    std::fs::create_dir_all(&directory).map_err(|_| "The icon preference could not be saved.")?;
    use std::io::Write;
    let mut temporary = tempfile::NamedTempFile::new_in(&directory).map_err(|_| "The icon preference could not be saved.")?;
    temporary.write_all(if enabled { b"1" } else { b"0" }).and_then(|_| temporary.as_file().sync_all())
        .map_err(|_| "The icon preference could not be saved.")?;
    temporary.persist(directory.join(format!("{id}.tint"))).map_err(|_| "The icon preference could not be saved.")?;
    Ok(())
}

impl crate::Chilpa {
    pub fn set_source_icon(&self, id: &str, path: Option<&Path>) -> Result<(), String> {
        set(&Self::plugins_dir(), id, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_preferences_are_explicit_persistent_and_bound_to_an_installation() {
        let root = tempfile::tempdir().unwrap();
        let id = "org.example.guest";
        let guest = root.path().join(id);
        std::fs::create_dir(&guest).unwrap();
        std::fs::write(guest.join("manifest.json"), b"{}").unwrap();
        let input = root.path().join("picked.png");
        image::RgbaImage::new(8, 8).save(&input).unwrap();
        assert!(tint(root.path(), id), "sidebar icon tint is enabled by default");
        set(root.path(), id, Some(&input)).unwrap();
        assert!(selected(root.path(), id).unwrap().starts_with(root.path().join(".icons")));
        set_tint(root.path(), id, true).unwrap();
        assert!(tint(root.path(), id));
        set_tint(root.path(), id, false).unwrap();
        assert!(!tint(root.path(), id));
        assert_eq!(std::fs::read(root.path().join(".icons").join(format!("{id}.tint"))).unwrap(), b"0");
        set_tint(root.path(), id, true).unwrap();
        assert!(tint(root.path(), id));
        set(root.path(), id, None).unwrap();
        assert!(selected(root.path(), id).is_none());
        assert!(set(root.path(), "../outside", Some(&input)).is_err());
        assert!(set_tint(root.path(), "not-installed", true).is_err());
    }

    #[test]
    fn a_picture_with_a_ground_of_its_own_is_not_made_one_color_unasked() {
        let root = tempfile::tempdir().unwrap();
        let id = "org.example.guest";
        std::fs::create_dir(root.path().join(id)).unwrap();
        std::fs::write(root.path().join(id).join("manifest.json"), b"{}").unwrap();
        let input = root.path().join("cover.png");
        image::RgbImage::from_pixel(300, 300, image::Rgb([200, 30, 30])).save(&input).unwrap();
        set(root.path(), id, Some(&input)).unwrap();
        assert!(!tint(root.path(), id));
        set_tint(root.path(), id, true).unwrap();
        assert!(tint(root.path(), id), "asked for, it is done");

        std::fs::remove_file(root.path().join(".icons").join(format!("{id}.tint"))).unwrap();
        let glyph = root.path().join("glyph.png");
        image::RgbaImage::from_fn(64, 64, |x, _| image::Rgba([0, 0, 0, if x < 32 { 255 } else { 0 }])).save(&glyph).unwrap();
        set(root.path(), id, Some(&glyph)).unwrap();
        assert!(tint(root.path(), id));
    }

    #[test]
    fn legacy_enabled_icon_markers_keep_their_meaning() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join(".icons")).unwrap();
        let path = root.path().join(".icons/org.example.guest.tint");
        for marker in [b"".as_slice(), b"1"] {
            std::fs::write(&path, marker).unwrap();
            assert!(tint(root.path(), "org.example.guest"));
        }
    }

    #[test]
    fn the_package_is_default_and_only_an_explicit_override_takes_precedence() {
        let root = tempfile::tempdir().unwrap();
        let guest = root.path().join("org.example.guest");
        std::fs::create_dir_all(&guest).unwrap();
        assert!(selected(root.path(), "org.example.guest").is_none());
        assert_eq!(letter("Guest"), "letterG");
        assert_eq!(letter("123"), "letterX");
        let image = image::RgbaImage::new(2, 2);
        image.save(guest.join(INCLUDED_ICON)).unwrap();
        assert_eq!(selected(root.path(), "org.example.guest").unwrap(), guest.join(INCLUDED_ICON));
        let custom = root.path().join(".icons");
        std::fs::create_dir(&custom).unwrap();
        image.save(custom.join("org.example.guest.png")).unwrap();
        assert_eq!(selected(root.path(), "org.example.guest").unwrap(), custom.join("org.example.guest.png"));
        assert!(included(&guest, "../.icons/org.example.guest.png").is_none());
        assert!(included(&guest, INCLUDED_ICON).is_some());
    }
}
