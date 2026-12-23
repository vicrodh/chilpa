//! I serialize settings mutations and replace complete files beside their destination.
use super::{behind, Settings};
use std::{io::{self, Read, Write}, path::Path, sync::Mutex};

/// I reserve this value for checked catalog transactions, never stale settings snapshots.
pub const SAVED_QUERIES_KEY: &str = "ui.refine.saved_queries";
static WRITER: Mutex<()> = Mutex::new(());
const MAX_SETTINGS_BYTES: u64 = 16 * 1024 * 1024;

fn read(file: &Path) -> io::Result<String> {
    if let Some(text) = behind::held(file) { return Ok(text); }
    let input = match std::fs::File::open(file) {
        Ok(input) => input,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    input.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES { return Err(io::Error::other("settings file is too large")); }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn value(text: &str, key: &str) -> io::Result<Option<String>> {
    let mut found = None;
    for line in text.lines().filter(|line| !line.trim_start().starts_with('#')) {
        if let Some((name, held)) = line.split_once('=') {
            if name.trim() == key {
                if found.is_some() { return Err(io::Error::other("duplicate settings key")); }
                found = Some(held.trim().to_owned());
            }
        }
    }
    Ok(found)
}

fn replace(text: &str, key: &str, replacement: &str) -> io::Result<String> {
    if key.contains(['\n', '\r', '=']) || replacement.contains(['\n', '\r']) {
        return Err(io::Error::other("settings values must fit on one line"));
    }
    value(text, key)?;
    let mut out = String::with_capacity(text.len() + replacement.len());
    let mut replaced = false;
    for line in text.split_inclusive('\n') {
        if !line.trim_start().starts_with('#') && line.split_once('=').is_some_and(|(name, _)| name.trim() == key) {
            out.push_str(&format!("{key} = {replacement}\n"));
            replaced = true;
        } else { out.push_str(line); }
    }
    if !replaced {
        if !out.is_empty() && !out.ends_with('\n') { out.push('\n'); }
        out.push_str(&format!("{key} = {replacement}\n"));
    }
    Ok(out)
}

pub(super) fn write(file: &Path, text: &str) -> io::Result<()> {
    write_before_replace(file, text, || Ok(()))
}

fn write_before_replace(file: &Path, text: &str, before: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let parent = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(text.as_bytes())?;
    temporary.as_file().sync_all()?;
    before()?;
    // tempfile uses atomic replacement on Unix and Windows; dropping a failed persist removes the temporary.
    temporary.persist(file).map_err(|error| error.error)?;
    Ok(())
}

/// I report damaged or unreadable settings instead of treating them as an empty catalog.
pub fn read_value(key: &str) -> io::Result<Option<String>> { read_value_from(&super::path(), key) }

pub fn read_value_from(file: &Path, key: &str) -> io::Result<Option<String>> {
    let _guard = WRITER.lock().map_err(|_| io::Error::other("settings writer unavailable"))?;
    value(&read(file)?, key)
}

/// I publish the result only after writing; the closure runs under the settings mutation lock.
pub fn update_value<T>(key: &str, change: impl FnOnce(Option<&str>) -> Result<(String, T), String>) -> Result<T, String> {
    update_value_at(&super::path(), key, change)
}

pub fn update_value_at<T>(file: &Path, key: &str, change: impl FnOnce(Option<&str>) -> Result<(String, T), String>) -> Result<T, String> {
    update_with(file, key, change, write)
}

fn update_with<T>(file: &Path, key: &str, change: impl FnOnce(Option<&str>) -> Result<(String, T), String>,
    write: impl FnOnce(&Path, &str) -> io::Result<()>) -> Result<T, String> {
    // Holds back every other write; what is only kept does not wait for it.
    let _disk = behind::disk();
    let (before, after, turn, result) = {
        let _guard = WRITER.lock().map_err(|_| "settings writer unavailable".to_string())?;
        let turn = behind::turn(file);
        let text = read(file).map_err(|e| e.to_string())?;
        let old = value(&text, key).map_err(|e| e.to_string())?;
        let (new, result) = change(old.as_deref())?;
        // The same value kept a moment ago may not be on the disk yet.
        if old.as_deref() == Some(new.as_str()) && turn.is_none() { return Ok(result); }
        let after = replace(&text, key, &new).map_err(|e| e.to_string())?;
        (text, after, turn, result)
    };
    write(file, &after).map_err(|e| e.to_string())?;
    settle(file, turn, &before, &after).map_err(|e| e.to_string())?;
    Ok(result)
}

/// `after` is on the disk, under `behind::disk()`. What was kept while it was
/// written came from the text before it: it gets the values this write
/// changed, unless it changed them itself.
fn settle(file: &Path, turn: Option<u64>, before: &str, after: &str) -> io::Result<()> {
    let _guard = WRITER.lock().map_err(|_| io::Error::other("settings writer unavailable"))?;
    if behind::turn(file) == turn { behind::written(file); return Ok(()); }
    let mut text = read(file)?;
    let old = super::parse(before);
    for (key, new) in super::parse(after) {
        if old.get(&key) != Some(&new) && value(&text, &key)?.as_ref() == old.get(&key) { text = replace(&text, &key, &new)?; }
    }
    behind::keep(file, text);
    Ok(())
}

/// Puts one value in force without waiting for the disk (see `behind`).
pub fn keep_value(key: &str, new: &str) -> Result<(), String> { keep_value_at(&super::path(), key, new) }

pub fn keep_value_at(file: &Path, key: &str, new: &str) -> Result<(), String> {
    let _guard = WRITER.lock().map_err(|_| "settings writer unavailable".to_string())?;
    let text = read(file).map_err(|e| e.to_string())?;
    if value(&text, key).map_err(|e| e.to_string())?.as_deref() != Some(new) {
        behind::keep(file, replace(&text, key, new).map_err(|e| e.to_string())?);
    }
    Ok(())
}

pub(super) fn save(file: &Path, settings: &Settings) -> io::Result<()> {
    let _disk = behind::disk();
    let (before, after, turn) = {
        let _guard = WRITER.lock().map_err(|_| io::Error::other("settings writer unavailable"))?;
        let text = read(file)?;
        let after = merged(&text, settings)?;
        (text, after, behind::turn(file))
    };
    write(file, &after)?;
    settle(file, turn, &before, &after)
}

pub(super) fn keep(file: &Path, settings: &Settings) -> io::Result<()> {
    let _guard = WRITER.lock().map_err(|_| io::Error::other("settings writer unavailable"))?;
    behind::keep(file, merged(&read(file)?, settings)?);
    Ok(())
}

/// The text with these preferences in it.
fn merged(text: &str, settings: &Settings) -> io::Result<String> {
    let mut text = text.to_owned();
    for (key, held) in [
        ("output", &settings.output), ("last_folder", &settings.last_folder), ("layout", &settings.layout),
        ("album_sort", &settings.album_sort), ("visualizer", &settings.visualizer), ("language", &settings.language),
    ].into_iter().chain(settings.window.iter().map(|(k, v)| (k.as_str(), v))) {
        // A legacy read/save pair may predate a catalog mutation. I preserve its exact current bytes.
        if ![SAVED_QUERIES_KEY, "library.scanPolicies", "library.scanIntent"].contains(&key) {
            text = replace(&text, key, held)?;
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_replacement_keeps_the_original_and_cleans_the_temporary() {
        let dir = tempfile::tempdir().unwrap(); let file = dir.path().join("settings.conf");
        std::fs::write(&file, "appearance.theme = dark\n").unwrap();
        assert!(write_before_replace(&file, "replacement", || Err(io::Error::other("injected failure"))).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "appearance.theme = dark\n");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    #[test]
    fn stale_preferences_do_not_replace_a_catalog_or_its_damaged_bytes() {
        let dir = tempfile::tempdir().unwrap(); let file = dir.path().join("settings.conf");
        let stale = Settings::default();
        let original = format!("{SAVED_QUERIES_KEY} =  {{broken bytes  \n");
        std::fs::write(&file, &original).unwrap();
        save(&file, &stale).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().starts_with(&original));
        update_value_at(&file, "appearance.theme", |_| Ok(("light".into(), ()))).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().starts_with(&original));
    }
    #[test]
    fn stale_preferences_preserve_checked_scan_policy_and_intent() {
        let dir = tempfile::tempdir().unwrap(); let file = dir.path().join("settings.conf");
        let mut stale = Settings::default();
        for key in ["library.scanPolicies", "library.scanIntent"] {
            stale.window.insert(key.into(), "outdated".into());
            update_value_at(&file, key, |_| Ok(("current".into(), ()))).unwrap();
        }
        save(&file, &stale).unwrap();
        for key in ["library.scanPolicies", "library.scanIntent"] {
            assert_eq!(read_value_from(&file, key).unwrap().as_deref(), Some("current"));
        }
    }
    #[test]
    fn unreadable_and_duplicate_values_are_not_replaced() {
        let dir = tempfile::tempdir().unwrap(); let file = dir.path().join("settings.conf");
        for bytes in [b"\xff".as_slice(), b"a.b = x\na.b = y\n".as_slice()] {
            std::fs::write(&file, bytes).unwrap();
            assert!(update_value_at(&file, "a.b", |_| Ok(("z".into(), ()))).is_err());
            assert_eq!(std::fs::read(&file).unwrap(), bytes);
        }
    }
    #[test]
    fn what_is_kept_during_a_checked_write_neither_waits_nor_is_lost() {
        let _alone = behind::alone();
        let dir = tempfile::tempdir().unwrap(); let file = dir.path().join("settings.conf");
        std::fs::write(&file, "ui.both = old\n").unwrap();
        let (slow, during) = (file.clone(), file.clone());
        let (done, answered) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // The disk takes its time, and the window keeps two more meanwhile.
            let wrote = update_with(&slow, "ui.checked", |_| Ok(("yes".into(), ())), |file, text| {
                keep_value_at(&during, "ui.kept", "yes").unwrap();
                keep_value_at(&during, "ui.both", "newer").unwrap();
                write(file, text)
            });
            done.send(wrote).unwrap();
        });
        answered.recv_timeout(std::time::Duration::from_secs(5)).expect("keeping a preference waited for the write").unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().contains("ui.checked = yes\n"), "on the disk when it returns");
        assert!(behind::flush(std::time::Duration::from_secs(20)));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ui.both = newer\nui.kept = yes\nui.checked = yes\n");
    }
    #[test]
    fn a_checked_write_reaches_the_disk_though_the_value_was_kept_before() {
        let _alone = behind::alone();
        let dir = tempfile::tempdir().unwrap();
        // Nothing can be written: the folder's name is taken by a file.
        let folder = dir.path().join("config"); std::fs::write(&folder, "").unwrap();
        let file = folder.join("settings.conf");
        behind::keep(&file, "ui.x = v\n".into());
        assert!(!behind::flush(std::time::Duration::from_secs(20)));
        assert!(update_value_at(&file, "ui.x", |_| Ok(("v".into(), ()))).is_err(), "it says it is not on the disk");
        std::fs::remove_file(&folder).unwrap();
        update_value_at(&file, "ui.x", |_| Ok(("v".into(), ()))).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ui.x = v\n");
        assert!(behind::held(&file).is_none());
    }
}
