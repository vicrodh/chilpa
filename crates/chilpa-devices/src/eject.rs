//! I hand a mounted card or player back to its owner: written out, unmounted and safe to pull.
//! An MTP player has nothing to eject once its session closed.
use crate::{conflict, volumes::Volume, Result};
use std::time::Duration;

/// Everything Chilpa copied is already on the card; this waits for what other programs left.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const LIMIT: Duration = Duration::from_secs(60);

/// Whether this system lets Chilpa eject: a Flatpak reaches neither udisks nor the host's tools.
pub fn supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows")) || (cfg!(target_os = "linux") && chilpa_dirs::sandbox() != chilpa_dirs::Sandbox::Flatpak)
}

/// The sync session on this volume must be closed first: it holds a folder of the card open.
pub fn eject(volume: &Volume) -> Result<()> {
    if Volume::resolve(&volume.id)?.path != volume.path { return Err(conflict("the memory card mount changed")); }
    native(volume)
}

/// Only this volume, on Linux and on a Mac: a reader or player with two memories, or a card with
/// two partitions, keeps the other one mounted, so I never power the USB device off.
#[cfg(target_os = "linux")]
fn native(volume: &Volume) -> Result<()> {
    let path = volume.path.as_os_str();
    let node = crate::volumes::block_node(volume);
    let mut attempts: Vec<Vec<&std::ffi::OsStr>> = Vec::new();
    if let Some(node) = &node { attempts.push(vec!["udisksctl".as_ref(), "unmount".as_ref(), "--no-user-interaction".as_ref(), "-b".as_ref(), node.as_os_str()]); }
    attempts.push(vec!["gio".as_ref(), "mount".as_ref(), "--unmount".as_ref(), path]);
    attempts.push(vec!["umount".as_ref(), path]);
    for args in attempts {
        // A tool that says yes and leaves the mount there did not unmount it.
        if crate::holder::run_for(&args, LIMIT) && Volume::resolve(&volume.id).is_err() { return Ok(()); }
    }
    Err(conflict("the storage is still in use or this system does not let Chilpa unmount it"))
}
#[cfg(target_os = "macos")]
fn native(volume: &Volume) -> Result<()> {
    if crate::holder::run_for(&["diskutil".as_ref(), "unmount".as_ref(), volume.path.as_os_str()], LIMIT) { Ok(()) }
    else { Err(conflict("macOS did not eject the storage: a program may still use it")) }
}
#[cfg(target_os = "windows")]
fn native(volume: &Volume) -> Result<()> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::System::IO::DeviceIoControl;
    const LOCK_VOLUME: u32 = 0x0009_0018;
    const DISMOUNT_VOLUME: u32 = 0x0009_0020;
    const MEDIA_REMOVAL: u32 = 0x002D_4804;
    const EJECT_MEDIA: u32 = 0x002D_4808;
    let letter = volume.path.to_string_lossy().chars().next().filter(char::is_ascii_alphabetic).ok_or_else(|| conflict("the storage has no drive letter"))?;
    let device = std::fs::OpenOptions::new().read(true).write(true).share_mode(3).open(format!(r"\\.\{letter}:"))?;
    let control = |code: u32, input: &[u8]| {
        let mut returned = 0;
        let bytes = if input.is_empty() { std::ptr::null() } else { input.as_ptr().cast() };
        // SAFETY: the handle outlives the call, `input` is `input.len()` bytes long and no output is asked for.
        unsafe { DeviceIoControl(device.as_raw_handle(), code, bytes, input.len() as u32, std::ptr::null_mut(), 0, &mut returned, std::ptr::null_mut()) != 0 }
    };
    // The lock fails while any program has a file open there; Explorer lets go within moments.
    let locked = (0..10).any(|attempt| { if attempt > 0 { std::thread::sleep(Duration::from_millis(500)); } control(LOCK_VOLUME, &[]) });
    if !locked || !control(DISMOUNT_VOLUME, &[]) { return Err(conflict("a program still uses the storage")); }
    // Dismounted under the lock, the card is safe to pull; the drive letter leaving is a courtesy
    // some readers do not offer.
    control(MEDIA_REMOVAL, &[0]);
    control(EJECT_MEDIA, &[]);
    Ok(())
}
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn native(_volume: &Volume) -> Result<()> { let _ = Duration::ZERO; Err(conflict("this system has no eject yet")) }

#[cfg(test)]
mod tests {
    #[test]
    fn a_volume_that_is_gone_is_not_ejected() {
        let volume = crate::volumes::Volume { id: "volume:disconnected-fixture".into(), name: "Card".into(), path: std::env::temp_dir(), available: 0, capacity: 0, writable: true };
        assert!(super::eject(&volume).is_err());
    }
}
