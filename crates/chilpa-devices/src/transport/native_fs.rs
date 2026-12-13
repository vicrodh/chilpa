use crate::Result;
use std::path::Path;

#[cfg(unix)]
fn c_string_path(path: &Path) -> Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| crate::invalid("path contains NUL"))
}

#[cfg(unix)]
pub fn available(path: &Path) -> Result<u64> {
    let path = c_string_path(path)?;
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // I give statvfs an initialized C string and enough writable space for its output.
    if unsafe { libc::statvfs(path.as_ptr(), info.as_mut_ptr()) } != 0 { return Err(std::io::Error::last_os_error().into()); }
    let info = unsafe { info.assume_init() };
    Ok((info.f_bavail as u64).saturating_mul(info.f_frsize as u64))
}

#[cfg(unix)]
pub fn capacity(path: &Path) -> Result<u64> {
    let path = c_string_path(path)?;
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // statvfs gets an initialized C string and enough writable space for its output.
    if unsafe { libc::statvfs(path.as_ptr(), info.as_mut_ptr()) } != 0 { return Err(std::io::Error::last_os_error().into()); }
    let info = unsafe { info.assume_init() };
    Ok((info.f_blocks as u64).saturating_mul(info.f_frsize as u64))
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn rename_new(from: &Path, to: &Path) -> Result<()> {
    let (from_c, to_c) = (c_string_path(from)?, c_string_path(to)?);
    // RENAME_NOREPLACE protects a file created by another application after my check. A FUSE mount
    // without flagged renames (exFAT or NTFS through FUSE) answers EINVAL.
    let code = unsafe { libc::renameat2(libc::AT_FDCWD, from_c.as_ptr(), libc::AT_FDCWD, to_c.as_ptr(), libc::RENAME_NOREPLACE) };
    exclusive_or_checked(if code == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }, libc::EINVAL, from, to)
}

#[cfg(target_os = "macos")]
pub fn rename_new(from: &Path, to: &Path) -> Result<()> {
    let (from_c, to_c) = (c_string_path(from)?, c_string_path(to)?);
    // exFAT answers RENAME_EXCL with ENOTSUP (measured on macOS 26.6 with a disk image; FAT32, APFS
    // and HFS+ take it).
    let code = unsafe { libc::renamex_np(from_c.as_ptr(), to_c.as_ptr(), libc::RENAME_EXCL) };
    exclusive_or_checked(if code == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }, libc::ENOTSUP, from, to)
}

/// The outcome of an exclusive rename, or, when the filesystem answered `unsupported` because it
/// has none, a rename after checking that nothing holds the destination. The check also finds a
/// name taken in another case on a case-blind card. Another program that creates the same name
/// between the check and the rename loses that file; inside a player's sync folder no other
/// program writes these names.
#[cfg(unix)]
fn exclusive_or_checked(exclusive: std::io::Result<()>, unsupported: i32, from: &Path, to: &Path) -> Result<()> {
    match exclusive {
        Ok(()) => return Ok(()),
        Err(error) if error.raw_os_error() != Some(unsupported) => return Err(error.into()),
        Err(_) => (),
    }
    match std::fs::symlink_metadata(to) {
        Ok(_) => return Err(std::io::Error::from_raw_os_error(libc::EEXIST).into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => return Err(error.into()),
    }
    std::fs::rename(from, to)?;
    Ok(())
}

#[cfg(windows)]
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}
#[cfg(windows)]
pub fn available(path: &Path) -> Result<u64> {
    let path = wide(path);
    let mut free = 0;
    let code = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(path.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    if code == 0 { return Err(std::io::Error::last_os_error().into()); }
    Ok(free)
}
#[cfg(windows)]
pub fn capacity(path: &Path) -> Result<u64> {
    let path = wide(path);
    let mut total = 0;
    let code = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(path.as_ptr(), std::ptr::null_mut(), &mut total, std::ptr::null_mut()) };
    if code == 0 { return Err(std::io::Error::last_os_error().into()); }
    Ok(total)
}
#[cfg(windows)]
pub fn rename_new(from: &Path, to: &Path) -> Result<()> {
    let (from, to) = (wide(from), wide(to));
    // Zero flags preserve the destination if it already exists.
    let code = unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0) };
    if code == 0 { return Err(std::io::Error::last_os_error().into()); }
    Ok(())
}

/// macOS keeps the extended attributes of a file or folder on a card without native ones, such as
/// exFAT, in an AppleDouble companion beside it (`._name`). Everything this process creates there
/// carries com.apple.provenance, which cannot be removed from the file itself, and players list the
/// companions as broken tracks. Deleting the companion of what I just created leaves no trace and it
/// does not come back on read, rename or remount (measured on macOS 26.6 with an exFAT disk image).
/// A companion that cannot be deleted is left: the walk never takes it for music.
#[cfg(target_os = "macos")]
pub fn drop_companion(path: &Path) {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return };
    let mut companion = std::ffi::OsString::from("._");
    companion.push(name);
    let _ = std::fs::remove_file(parent.join(companion));
}
#[cfg(not(target_os = "macos"))]
pub fn drop_companion(_path: &Path) {}

#[cfg(unix)]
pub fn sync_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() { std::fs::File::open(parent)?.sync_all()?; }
    Ok(())
}
#[cfg(windows)]
pub fn sync_parent(_path: &Path) -> Result<()> { Ok(()) }

#[cfg(all(test, unix))]
mod tests {
    use super::exclusive_or_checked;

    fn unsupported() -> std::io::Result<()> { Err(std::io::Error::from_raw_os_error(libc::ENOTSUP)) }

    #[test]
    fn an_unsupported_exclusive_rename_moves_the_file_when_nothing_holds_the_name() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("identity.tmp"), folder.path().join("identity"));
        std::fs::write(&from, b"new").unwrap();
        exclusive_or_checked(unsupported(), libc::ENOTSUP, &from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
    }

    #[test]
    fn an_unsupported_exclusive_rename_never_replaces_what_holds_the_name() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("a.flac.tmp"), folder.path().join("a.flac"));
        std::fs::write(&from, b"new").unwrap();
        std::fs::write(&to, b"old").unwrap();
        let error = exclusive_or_checked(unsupported(), libc::ENOTSUP, &from, &to).unwrap_err();
        assert!(matches!(&error, crate::Error::Io(e) if e.kind() == std::io::ErrorKind::AlreadyExists && e.raw_os_error() == Some(libc::EEXIST)), "{error}");
        assert_eq!(std::fs::read(&from).unwrap(), b"new");
        assert_eq!(std::fs::read(&to).unwrap(), b"old");
    }

    #[test]
    fn other_rename_failures_and_successes_pass_through_untouched() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("a"), folder.path().join("b"));
        std::fs::write(&from, b"a").unwrap();
        let refused = exclusive_or_checked(Err(std::io::Error::from_raw_os_error(libc::EACCES)), libc::ENOTSUP, &from, &to).unwrap_err();
        assert!(matches!(&refused, crate::Error::Io(e) if e.raw_os_error() == Some(libc::EACCES)), "{refused}");
        exclusive_or_checked(Ok(()), libc::ENOTSUP, &from, &to).unwrap();
        assert!(from.exists() && !to.exists(), "a rename that already happened is not done again");
    }
}
