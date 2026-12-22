//! Windows confines each plugin in an AppContainer of its own, inside a job.
//!
//! The container denies the plugin every file, registry key and object that
//! does not name it, and the network unless its process is given the
//! network capabilities. Its package is granted for reading and running, its
//! data and cache for writing, an approved export folder the same. The job
//! ends the plugin and its helpers when Chilpa ends, caps its memory and its
//! processes, and keeps it off the desktop and the clipboard. Nothing starts
//! when any of it cannot be set up.

mod container;
mod spawn;

use crate::errors::drain;
use crate::process::{LaunchedNative, NativeLauncher, NativeProcess, Notice, CACHE_DIR_VARIABLE, DATA_DIR_VARIABLE};
use crate::{Incompatible, NativePaths, Unavailable};
use chilpa_plugin::{bridge::BridgeError, native::NativeClient};
use std::ffi::OsString;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// The plugin's program in its package.
const PROGRAM: &str = "plugin.exe";

/// The PE machine this build of Chilpa runs.
#[cfg(target_arch = "x86_64")]
const MACHINE: u16 = 0x8664;
#[cfg(target_arch = "aarch64")]
const MACHINE: u16 = 0xAA64;
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const MACHINE: u16 = 0x014C;

/// A path as programs expect it: `C:\...`, without the `\\?\` that
/// `canonicalize` puts in front, which many runtimes cannot open.
fn plain(path: PathBuf) -> PathBuf {
    let text = path.as_os_str().to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// A real folder, never a link or a junction to one, at its canonical path.
fn directory(path: &Path) -> Result<PathBuf, BridgeError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| BridgeError::Disconnected)?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(BridgeError::Denied);
    }
    path.canonicalize().map(plain).map_err(|_| BridgeError::Disconnected)
}

/// Whether Chilpa runs elevated: a plugin started from an administrator's
/// process would hold nothing back worth the container.
fn elevated() -> bool {
    let mut token = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return true;
    }
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut size = 0u32;
    let read = unsafe {
        GetTokenInformation(token, TokenElevation, (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut size)
    };
    unsafe { CloseHandle(token) };
    read == 0 || elevation.TokenIsElevated != 0
}

/// Which processor a PE program is built for, read from its headers.
fn machine(program: &Path) -> Option<u16> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(program).ok()?;
    let mut stub = [0u8; 64];
    file.read_exact(&mut stub).ok()?;
    if &stub[..2] != b"MZ" {
        return None;
    }
    let at = u32::from_le_bytes([stub[60], stub[61], stub[62], stub[63]]);
    file.seek(SeekFrom::Start(u64::from(at))).ok()?;
    let mut header = [0u8; 6];
    file.read_exact(&mut header).ok()?;
    (&header[..4] == b"PE\0\0").then(|| u16::from_le_bytes([header[4], header[5]]))
}

/// The export folder granted, canonical and checked again at each start: a
/// folder above it may have become a link into Chilpa's own since it was
/// approved.
fn granted_export(paths: &NativePaths) -> Result<Option<PathBuf>, BridgeError> {
    let Some(export) = &paths.export else { return Ok(None) };
    let export = directory(export)?;
    // Chilpa's own folders are recorded as `canonicalize` gives them, with
    // the `\\?\` prefix: compared in both spellings.
    let canonical = export.canonicalize().unwrap_or_else(|_| export.clone());
    if paths.is_private(&export) || paths.is_private(&canonical) {
        return Err(BridgeError::Denied);
    }
    Ok(Some(export))
}

/// Takes a plugin's grant back from a folder outside its own, such as an
/// export folder the user replaced. False when the folder kept it, or could
/// not be reached to take it back.
pub fn revoke_folder(id: &str, folder: &Path) -> bool {
    let Ok(folder) = directory(folder) else { return false };
    container::derived(id).is_some_and(|sid| container::revoke(&folder, sid.as_ptr()))
}

/// What is left of a removed plugin with the system: its container profile.
/// Its own folders go with the plugin, and their grants with them.
pub fn forget(id: &str) {
    container::delete_profile(id);
}

/// AppContainer and a job, from the system. It never starts a plugin
/// outside them.
pub struct AppContainer;

impl NativeLauncher for AppContainer {
    fn availability(&self) -> Result<(), Unavailable> {
        if elevated() { return Err(Unavailable::Privileged); }
        Ok(())
    }

    fn preflight(&self, folder: &Path) -> Result<(), Incompatible> {
        match machine(&folder.join(PROGRAM)) {
            Some(found) if found == MACHINE => Ok(()),
            _ => Err(Incompatible::Format),
        }
    }

    /// Windows keeps an AppContainer off the loopback: a connection to a
    /// port the plugin listens on is dropped without an answer.
    fn reaches_loopback(&self) -> bool {
        false
    }

    fn launch(&self, paths: &NativePaths, name: &str, memory_bytes: usize, network: bool, notice: Notice)
        -> Result<LaunchedNative, BridgeError> {
        if memory_bytes < 64 * 1024 * 1024 || elevated() { return Err(BridgeError::Denied); }
        let folder = directory(&paths.folder)?;
        let program = plain(folder.join(PROGRAM).canonicalize().map_err(|_| BridgeError::Disconnected)?);
        if !program.is_file() || !program.starts_with(&folder) { return Err(BridgeError::Denied); }
        for path in [&paths.data, &paths.cache] { std::fs::create_dir_all(path).map_err(|_| BridgeError::Disconnected)?; }
        let data = directory(&paths.data)?;
        let cache = directory(&paths.cache)?;
        let temporary = cache.join("tmp");
        std::fs::create_dir_all(&temporary).map_err(|_| BridgeError::Disconnected)?;
        let export = granted_export(paths)?;

        let sid = container::container(name).ok_or(BridgeError::Disconnected)?;
        let mut granted = container::grant_package(&folder, sid.as_ptr())
            && container::grant(&data, sid.as_ptr())
            && container::grant(&cache, sid.as_ptr());
        if let Some(export) = &export { granted = granted && container::grant(export, sid.as_ptr()); }
        if !granted { return Err(BridgeError::Denied); }
        let capabilities = if network { container::network_capabilities().ok_or(BridgeError::Disconnected)? } else { Vec::new() };

        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows"));
        let mut path = system.clone();
        path.push(r"\System32;");
        path.push(&system);
        let variables: Vec<(&str, OsString)> = vec![
            ("SystemRoot", system.clone()),
            ("windir", system.clone()),
            ("SystemDrive", std::env::var_os("SystemDrive").unwrap_or_else(|| OsString::from("C:"))),
            ("PATH", path),
            ("TEMP", temporary.clone().into()),
            ("TMP", temporary.clone().into()),
            ("USERPROFILE", data.clone().into()),
            ("HOME", data.clone().into()),
            ("APPDATA", data.clone().into()),
            ("LOCALAPPDATA", cache.clone().into()),
            (DATA_DIR_VARIABLE, data.clone().into()),
            (CACHE_DIR_VARIABLE, cache.clone().into()),
        ];
        let (process, streams) = spawn::start(&program, &data, &variables, &sid, &capabilities, memory_bytes)
            .ok_or(BridgeError::Disconnected)?;
        drain(name, "", streams.errors);
        let process: Arc<dyn NativeProcess> = Arc::new(process);
        let ended = process.clone();
        let client = NativeClient::start(streams.input, streams.output, move || { ended.terminate(); ended.wait(); }, notice);
        Ok(LaunchedNative { client, guest_directories: (data, cache), export, process })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_canonical_drive_path_loses_its_verbatim_prefix() {
        assert_eq!(plain(PathBuf::from(r"\\?\C:\Users\x")), PathBuf::from(r"C:\Users\x"));
        assert_eq!(plain(PathBuf::from(r"\\?\UNC\server\share")), PathBuf::from(r"\\?\UNC\server\share"), "a share keeps its own spelling");
        assert_eq!(plain(PathBuf::from(r"C:\plain")), PathBuf::from(r"C:\plain"));
    }

    #[test]
    fn a_plugins_container_name_is_stable_and_short() {
        let name = container::name_for("app.chilpa.example");
        assert_eq!(name, container::name_for("app.chilpa.example"));
        assert_ne!(name, container::name_for("app.chilpa.other"));
        assert!(name.starts_with("chilpa.plugin.") && name.len() == "chilpa.plugin.".len() + 16, "{name}");
    }

    #[test]
    fn this_hosts_own_program_is_read_as_this_machine() {
        let me = std::env::current_exe().unwrap();
        assert_eq!(machine(&me), Some(MACHINE));
        let text = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(text.path(), b"not a program").unwrap();
        assert_eq!(machine(text.path()), None);
    }

    /// The probe built from `examples/` (`cargo build --examples`), in the
    /// profile's folder above this test, however deep cargo put the test.
    fn probe() -> PathBuf {
        let me = std::env::current_exe().unwrap();
        me.ancestors().map(|folder| folder.join("examples").join("confinement_probe.exe"))
            .find(|probe| probe.is_file())
            .expect("the probe is built: cargo build -p chilpa-bwrap --examples")
    }

    /// Starts the probe confined and asks what it could do.
    fn confined(network: bool) -> serde_json::Value {
        let root = tempfile::tempdir().unwrap();
        let package = root.path().join("package");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::copy(probe(), package.join(PROGRAM)).unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let outside = elsewhere.path().join("private.txt");
        std::fs::write(&outside, b"the user's").unwrap();
        assert!(std::fs::read(&outside).is_ok(), "the host itself reads it");
        let paths = NativePaths { folder: package, data: root.path().join("data"), cache: root.path().join("cache"),
            export: None, private: Vec::new() };
        let launched = AppContainer.launch(&paths, "app.chilpa.test.confinement", 256 << 20, network, Box::new(|_, _| {}))
            .unwrap_or_else(|error| panic!("the probe starts in its container: {error:?}"));
        let (data, cache) = &launched.guest_directories;
        let answer = launched.client.call("initialize", serde_json::json!({"protocol": 1, "outside": outside,
            "data_dir": data, "cache_dir": cache, "address": "1.1.1.1:443"}), std::time::Duration::from_secs(20)).expect("the probe answers");
        launched.client.stop();
        launched.process.terminate();
        launched.process.wait();
        assert!(!launched.process.alive());
        answer
    }

    #[test]
    #[ignore = "makes an AppContainer profile for this user and needs the network"]
    fn a_plugin_reads_nothing_outside_its_folders_and_reaches_the_network_only_when_given_it() {
        let offline = confined(false);
        assert_eq!(offline["outside"], false, "a file of the user's outside its folders is denied: {offline}");
        assert_eq!(offline["data"], true, "its own data folder is writable: {offline}");
        assert_eq!(offline["deleted"], true, "what it made inside it can delete: {offline}");
        assert_eq!(offline["moved"], false, "a granted folder itself it cannot move away: {offline}");
        assert_eq!(offline["reached"], false, "without the capability there is no network: {offline}");
        let online = confined(true);
        assert_eq!(online["outside"], false, "the network grants no files: {online}");
        assert_eq!(online["reached"], true, "with it, the internet answers: {online}");
        let name = container::wide(container::name_for("app.chilpa.test.confinement"));
        unsafe { windows_sys::Win32::Security::Isolation::DeleteAppContainerProfile(name.as_ptr()) };
    }

    #[test]
    fn the_private_folders_are_found_in_any_case_and_either_spelling() {
        let paths = NativePaths { folder: PathBuf::new(), data: PathBuf::new(), cache: PathBuf::new(), export: None,
            private: vec![PathBuf::from(r"\\?\C:\Users\Someone\AppData\Roaming\chilpa")] };
        assert!(paths.is_private(Path::new(r"c:\users\someone\appdata\roaming\CHILPA\plugins")));
        assert!(paths.is_private(Path::new(r"C:\Users\Someone")), "a folder that holds one of them");
        assert!(!paths.is_private(Path::new(r"C:\Users\Someone\Music")));
    }

    #[test]
    fn a_revoked_folder_no_longer_names_the_plugin() {
        let id = "app.chilpa.test.revoke";
        let folder = tempfile::tempdir().unwrap();
        let sid = container::derived(id).expect("the SID is derived without a profile");
        assert!(container::grant(folder.path(), sid.as_ptr()));
        let inside = folder.path().join("made-before");
        std::fs::create_dir(&inside).unwrap();
        assert!(names(folder.path(), &sid) && names(&inside, &sid), "granted, down to what is inside");
        assert!(revoke_folder(id, folder.path()));
        assert!(!names(folder.path(), &sid) && !names(&inside, &sid), "taken back, down to what is inside");
        assert!(revoke_folder(id, folder.path()), "a second time finds nothing to take");
    }

    /// Whether the folder's list holds an entry of the SID, read as icacls does.
    fn names(path: &Path, sid: &container::Sid) -> bool {
        let mut text: *mut u16 = std::ptr::null_mut();
        unsafe { windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW(sid.as_ptr(), &mut text) };
        let length = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
        let sid_text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
        unsafe { windows_sys::Win32::Foundation::LocalFree(text.cast()) };
        let listed = std::process::Command::new("icacls").arg(path).output().unwrap();
        String::from_utf8_lossy(&listed.stdout).contains(&sid_text)
    }

    #[test]
    fn a_folder_without_its_program_is_not_for_this_system() {
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(AppContainer.preflight(empty.path()), Err(Incompatible::Format));
    }
}
