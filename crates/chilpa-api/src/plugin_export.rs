//! One explicit download destination per native plugin, outside its private store.
//!
//! A destination is never one of Chilpa's own folders, inside one or above
//! one: not when it is chosen, and not when the plugin starts, when the path
//! recorded is resolved again and a folder above it may have become a link.
//! Nor is it a folder the plugin could not be kept inside: inside a Flatpak,
//! a folder of the Documents portal reaches the plugin only as a descriptor,
//! and without Landlock in the kernel nothing keeps the plugin from walking
//! out of it.
use std::path::{Path, PathBuf};

/// Why a folder of the Documents portal is refused where it is chosen, and
/// why a recorded one is not handed over, with the way that needs no
/// Landlock: a folder Chilpa reaches at its own path is mounted into the
/// plugin's sandbox there, and needs no descriptor.
fn unconfinable_message() -> String {
    chilpa_i18n::t("Chilpa cannot keep a plugin inside a folder chosen this way: this system's kernel has no Landlock. To use the folder without it, give Chilpa direct access to it with flatpak override --user --filesystem=/path/to/folder app.chilpa.Chilpa, then restart Chilpa and choose the folder again.")
}

/// Whether a plugin could not be kept inside `folder` (chilpa-bwrap).
#[cfg(target_os = "linux")]
fn unconfinable(folder: &Path) -> bool { chilpa_bwrap::unconfinable_export(folder) }
#[cfg(not(target_os = "linux"))]
fn unconfinable(_: &Path) -> bool { false }

fn file(root: &Path, id: &str) -> PathBuf { root.join(".exports").join(format!("{id}.json")) }
fn valid_id(id: &str) -> bool {
    !id.is_empty() && !id.contains("..") && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
}

pub(crate) fn read(root: &Path, id: &str) -> Option<PathBuf> {
    read_with(root, id, &private(), &unconfinable)
}

/// Chilpa's own folders, canonical where they exist.
pub(crate) fn private() -> Vec<PathBuf> {
    // The plugins' programs live apart from the data on Windows, and are
    // Chilpa's as much as the rest.
    let mut folders = vec![chilpa_dirs::config(), chilpa_dirs::data(), chilpa_dirs::cache()];
    if chilpa_dirs::local_data() != chilpa_dirs::data() { folders.push(chilpa_dirs::local_data()); }
    folders.into_iter()
        .map(|folder| folder.canonicalize().unwrap_or(folder)).collect()
}

/// Whether `folder` is one of `private`, lies inside one or holds one.
fn is_private(folder: &Path, private: &[PathBuf]) -> bool {
    // On Windows the file system ignores case, and a canonical path may or
    // may not carry its `\\?\` prefix.
    #[cfg(target_os = "windows")]
    let (folder, private): (PathBuf, Vec<PathBuf>) =
        (chilpa_bwrap::comparable(folder), private.iter().map(|own| chilpa_bwrap::comparable(own)).collect());
    #[cfg(target_os = "windows")]
    let (folder, private) = (folder.as_path(), private.as_slice());
    private.iter().any(|own| own.starts_with(folder) || folder.starts_with(own))
}

/// On Windows a plugin reaches its export folder through a grant on the
/// folder itself, which stays when the record goes: it is taken back here.
/// On a thread of its own: writing the folder's list again walks the whole
/// tree below it, a music library, and a caller may hold the plugin host.
#[cfg(target_os = "windows")]
fn take_back(root: &Path, id: &str, keeping: Option<&Path>) {
    // What was recorded, even when the folder is gone or its share is off:
    // that is a grant that stays, and the log says so.
    if !valid_id(id) { return; }
    let Some(old) = std::fs::read(file(root, id)).ok().and_then(|bytes| serde_json::from_slice::<String>(&bytes).ok()).map(PathBuf::from)
        else { return };
    if keeping.is_some_and(|kept| chilpa_bwrap::comparable(kept) == chilpa_bwrap::comparable(&old)) { return; }
    let id = id.to_string();
    let _ = std::thread::Builder::new().name("chilpa-export-revoke".into()).spawn(move || {
        if !chilpa_bwrap::revoke_folder(&id, &old) {
            eprintln!("plugin-export: {id}'s grant on its previous destination could not be taken back");
        }
    });
}
#[cfg(not(target_os = "windows"))]
fn take_back(_: &Path, _: &str, _: Option<&Path>) {}

/// The folder recorded for the plugin, canonical, before any check.
fn recorded(root: &Path, id: &str) -> Option<PathBuf> {
    if !valid_id(id) { return None; }
    let path: String = serde_json::from_slice(&std::fs::read(file(root, id)).ok()?).ok()?;
    let path = PathBuf::from(path);
    std::fs::symlink_metadata(&path).ok()?.file_type().is_dir().then(|| path.canonicalize().ok()).flatten()
}

/// Why the recorded folder is not handed over, for the person to read; None
/// when it is, or when nothing they can do would change it.
pub(crate) fn refusal(root: &Path, id: &str) -> Option<String> {
    refusal_with(root, id, &unconfinable)
}

fn refusal_with(root: &Path, id: &str, unconfinable: &dyn Fn(&Path) -> bool) -> Option<String> {
    recorded(root, id).filter(|folder| unconfinable(folder)).map(|_| unconfinable_message())
}

fn read_with(root: &Path, id: &str, private: &[PathBuf], unconfinable: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let folder = recorded(root, id)?;
    if is_private(&folder, private) {
        eprintln!("plugin-export: {id}'s destination now leads into Chilpa's own folders; it is not handed over");
        return None;
    }
    if unconfinable(&folder) {
        eprintln!("plugin-export: {id}'s destination is a Documents portal folder, and this kernel has no Landlock 3 to keep the plugin inside it; it is not handed over");
        return None;
    }
    Some(folder)
}

pub(crate) fn enabled(root: &Path, id: &str) -> bool {
    if !valid_id(id) { return false; }
    let Ok(bytes) = std::fs::read(root.join(id).join("manifest.json")) else { return false };
    let Ok(text) = std::str::from_utf8(&bytes) else { return false };
    chilpa_plugin::Manifest::parse_for_runtime(text, chilpa_plugin::Runtime::Process)
        .is_ok_and(|manifest| manifest.has(&chilpa_plugin::Capability::FolderWrite))
}

pub(crate) fn set(root: &Path, id: &str, selected: &Path) -> Result<(), String> {
    set_with(root, id, selected, &private(), &unconfinable)
}

fn set_with(root: &Path, id: &str, selected: &Path, private: &[PathBuf], unconfinable: &dyn Fn(&Path) -> bool) -> Result<(), String> {
    if !enabled(root, id) { return Err("This plugin cannot write to a selected folder.".into()); }
    let selected = selected.canonicalize().map_err(|_| "Choose an existing folder.")?;
    if !selected.is_dir() { return Err("Choose an existing folder.".into()); }
    if selected.parent().is_none() || is_private(&selected, private) {
        return Err("Choose a music folder instead of a system or application folder.".into());
    }
    if unconfinable(&selected) { return Err(unconfinable_message()); }
    take_back(root, id, Some(&selected));
    let parent = root.join(".exports");
    std::fs::create_dir_all(&parent).map_err(|_| "The destination could not be saved.")?;
    let value = serde_json::to_vec(&selected.to_string_lossy().to_string()).map_err(|_| "Invalid destination.")?;
    std::fs::write(file(root, id), value).map_err(|_| "The destination could not be saved.".into())
}

pub(crate) fn clear(root: &Path, id: &str) {
    if !valid_id(id) { return; }
    take_back(root, id, None);
    let _ = std::fs::remove_file(file(root, id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_replaced_export_directory_loses_its_grant() {
        let root = tempfile::tempdir().unwrap();
        let selected = root.path().join("selected");
        let outside = root.path().join("outside");
        std::fs::create_dir(&selected).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::create_dir(root.path().join(".exports")).unwrap();
        std::fs::write(file(root.path(), "test.export"), serde_json::to_vec(&selected.to_string_lossy()).unwrap()).unwrap();
        assert_eq!(read(root.path(), "test.export"), Some(selected.canonicalize().unwrap()));
        std::fs::remove_dir(&selected).unwrap();
        std::os::unix::fs::symlink(&outside, &selected).unwrap();
        assert_eq!(read(root.path(), "test.export"), None);
    }

    #[test]
    fn a_plugin_needs_the_folder_permission_and_a_selected_directory() {
        let root = tempfile::tempdir().unwrap();
        let plugin = root.path().join("app.example.download");
        std::fs::create_dir(&plugin).unwrap();
        let destination = root.path().join("music");
        std::fs::create_dir(&destination).unwrap();
        let manifest = |capability| format!(r#"{{"id":"app.example.download","name":"Download","version":"1","api_version":1,"kind":"source","runtime":"process","capabilities":[{{"type":"{capability}"}}]}}"#);
        std::fs::write(plugin.join("manifest.json"), manifest("storage")).unwrap();
        assert!(set(root.path(), "app.example.download", &destination).is_err());
        std::fs::write(plugin.join("manifest.json"), manifest("folder_write")).unwrap();
        assert!(set(root.path(), "app.example.download", root.path().join("missing").as_path()).is_err());
        set(root.path(), "app.example.download", &destination).unwrap();
        assert_eq!(read(root.path(), "app.example.download"), Some(destination.canonicalize().unwrap()));
    }
    const FOLDER_WRITE: &str = r#"{"id":"app.example.download","name":"Download","version":"1","api_version":1,"kind":"source","runtime":"process","capabilities":[{"type":"folder_write"}]}"#;

    #[test]
    fn a_folder_of_chilpa_s_own_is_never_an_export() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let plugins = base.join("plugins");
        std::fs::create_dir_all(plugins.join("app.example.download")).unwrap();
        std::fs::write(plugins.join("app.example.download/manifest.json"), FOLDER_WRITE).unwrap();
        let private = base.join("data");
        for folder in [private.join("plugin-data/other"), base.join("music")] { std::fs::create_dir_all(folder).unwrap(); }
        let own = [private.clone()];
        for refused in [private.join("plugin-data/other"), private.clone(), base.clone()] {
            assert!(set_with(&plugins, "app.example.download", &refused, &own, &|_| false).is_err(), "{} is in, is, or holds Chilpa's own", refused.display());
        }
        set_with(&plugins, "app.example.download", &base.join("music"), &own, &|_| false).unwrap();
        assert_eq!(read_with(&plugins, "app.example.download", &own, &|_| false), Some(base.join("music")));
    }

    #[test]
    fn a_folder_the_plugin_could_not_be_kept_inside_is_refused_and_never_handed_over() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let plugins = base.join("plugins");
        std::fs::create_dir_all(plugins.join("app.example.download")).unwrap();
        std::fs::write(plugins.join("app.example.download/manifest.json"), FOLDER_WRITE).unwrap();
        let (portal, music) = (base.join("doc/a1b2/Music"), base.join("music"));
        for folder in [&portal, &music] { std::fs::create_dir_all(folder).unwrap(); }
        let documents = base.join("doc");
        let unconfinable = move |folder: &Path| folder.starts_with(&documents);
        assert_eq!(set_with(&plugins, "app.example.download", &portal, &[], &unconfinable), Err(unconfinable_message()),
            "the person choosing it is told why, and the way that needs no Landlock");
        assert!(unconfinable_message().contains("flatpak override --user --filesystem="));
        set_with(&plugins, "app.example.download", &music, &[], &unconfinable).unwrap();
        // Recorded while the kernel could confine it, read on one that cannot.
        std::fs::write(file(&plugins, "app.example.download"), serde_json::to_vec(&portal.to_string_lossy()).unwrap()).unwrap();
        assert_eq!(read_with(&plugins, "app.example.download", &[], &|_| false), Some(portal.clone()));
        assert_eq!(read_with(&plugins, "app.example.download", &[], &unconfinable), None, "the plugin starts without it");
        assert_eq!(refusal_with(&plugins, "app.example.download", &unconfinable), Some(unconfinable_message()),
            "and the plugin's page says why");
        assert_eq!(refusal_with(&plugins, "app.example.download", &|_| false), None);
        set_with(&plugins, "app.example.download", &music, &[], &unconfinable).unwrap();
        assert_eq!(refusal_with(&plugins, "app.example.download", &unconfinable), None, "a folder Chilpa reaches at its path needs nothing");
    }

    #[cfg(unix)]
    #[test]
    fn an_export_that_leads_into_chilpa_s_own_folders_by_launch_is_dropped() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let plugins = base.join("plugins");
        std::fs::create_dir_all(plugins.join(".exports")).unwrap();
        let private = base.join("data");
        for folder in [base.join("music/staging"), private.join("staging")] { std::fs::create_dir_all(folder).unwrap(); }
        std::fs::write(file(&plugins, "app.example.download"), serde_json::to_vec(&base.join("music/staging").to_string_lossy()).unwrap()).unwrap();
        let own = [private.clone()];
        assert_eq!(read_with(&plugins, "app.example.download", &own, &|_| false), Some(base.join("music/staging")));
        // Whoever can write the music folder swaps the folder above for a link.
        std::fs::remove_dir_all(base.join("music")).unwrap();
        std::os::unix::fs::symlink(&private, base.join("music")).unwrap();
        assert_eq!(read_with(&plugins, "app.example.download", &own, &|_| false), None, "it now leads into Chilpa's data");
    }
}
