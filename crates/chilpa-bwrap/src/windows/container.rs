//! The AppContainer a plugin runs in, and what of the disk it may touch.
//!
//! An AppContainer is denied every object that does not name it, so a plugin
//! reaches its own folders only because they are granted to its container
//! here, and the network only through the capabilities its process is given.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Authorization::{
    GetSecurityInfo, SetEntriesInAclW, SetNamedSecurityInfoW, SetSecurityInfo, EXPLICIT_ACCESS_W, GRANT_ACCESS,
    NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows_sys::Win32::Security::{
    CreateWellKnownSid, FreeSid, ACL, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_MAX_SID_SIZE,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, WinCapabilityInternetClientSid, WinCapabilityPrivateNetworkClientServerSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_EXECUTE,
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    READ_CONTROL, WRITE_DAC,
};

/// `HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)`: the profile was made before.
const PROFILE_EXISTS: i32 = (0x8007_0000u32 | ERROR_ALREADY_EXISTS) as i32;
/// A plugin reads and runs what is in its own folder.
pub(super) const READ_AND_RUN: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
/// A plugin keeps its data and cache: everything short of changing who may.
pub(super) const MODIFY: u32 = FILE_GENERIC_READ | FILE_GENERIC_WRITE | FILE_GENERIC_EXECUTE | DELETE;

/// A null-terminated wide string for the API.
pub(super) fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// The container's name for a plugin: stable for the same plugin, so its
/// grants and its data are its own from one start to the next, and short
/// whatever the plugin's id is.
pub(super) fn name_for(id: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(id.as_bytes());
    let hex: String = digest[..8].iter().map(|byte| format!("{byte:02x}")).collect();
    format!("chilpa.plugin.{hex}")
}

/// A security identifier the system allocated, freed with it.
pub(super) struct Sid(PSID);

// The SID is plain memory nothing else holds a pointer into.
unsafe impl Send for Sid {}
unsafe impl Sync for Sid {}

impl Sid {
    pub(super) fn as_ptr(&self) -> PSID {
        self.0
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { FreeSid(self.0) };
        }
    }
}

/// The plugin's container, made the first time and found after that.
pub(super) fn container(id: &str) -> Option<Sid> {
    let name = wide(name_for(id));
    let display = wide("Chilpa plugin");
    let mut sid: PSID = std::ptr::null_mut();
    let made = unsafe {
        CreateAppContainerProfile(name.as_ptr(), display.as_ptr(), display.as_ptr(), std::ptr::null(), 0, &mut sid)
    };
    if made == PROFILE_EXISTS {
        let found = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
        if found != 0 {
            return None;
        }
    } else if made != 0 {
        return None;
    }
    (!sid.is_null()).then_some(Sid(sid))
}

/// A capability SID: one well-known kind, in a buffer of its own.
pub(super) struct Capability(Box<[u8; SECURITY_MAX_SID_SIZE as usize]>);

impl Capability {
    fn of(kind: i32) -> Option<Self> {
        let mut buffer = Box::new([0u8; SECURITY_MAX_SID_SIZE as usize]);
        let mut size = SECURITY_MAX_SID_SIZE;
        let made = unsafe { CreateWellKnownSid(kind, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size) };
        (made != 0).then_some(Self(buffer))
    }

    pub(super) fn as_ptr(&self) -> PSID {
        self.0.as_ptr() as PSID
    }
}

/// What a plugin with the network is given: the internet, and the servers
/// on the user's own network. Without either the container has no network.
pub(super) fn network_capabilities() -> Option<Vec<Capability>> {
    Some(vec![Capability::of(WinCapabilityInternetClientSid)?, Capability::of(WinCapabilityPrivateNetworkClientServerSid)?])
}

/// A folder opened as itself, never through a link: a junction swapped in
/// for it is refused, not followed.
struct Folder(HANDLE);

impl Drop for Folder {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn open_folder(path: &Path) -> Option<Folder> {
    let name = wide(path);
    let handle = unsafe {
        CreateFileW(name.as_ptr(), READ_CONTROL | WRITE_DAC, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, std::ptr::null_mut())
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let folder = Folder(handle);
    let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(folder.0, &mut information) } == 0 {
        return None;
    }
    let attributes = information.dwFileAttributes;
    let plain_folder = attributes & FILE_ATTRIBUTE_DIRECTORY != 0 && attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0;
    plain_folder.then_some(folder)
}

/// An access-control entry for the container, inherited by what is made
/// below the folder.
fn entry(sid: PSID, access: u32) -> EXPLICIT_ACCESS_W {
    EXPLICIT_ACCESS_W {
        grfAccessPermissions: access,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: std::ptr::null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_UNKNOWN,
            ptstrName: sid as *mut u16,
        },
    }
}

/// Grants the container `access` to a folder the plugin writes: its data,
/// its cache, an approved export folder. Only the folder itself is changed,
/// through a handle on it: what the plugin makes inside inherits the grant,
/// and a link the plugin left inside is never followed to grant more.
/// Granting it again merges with the grant already there.
pub(super) fn grant(path: &Path, sid: PSID, access: u32) -> bool {
    let Some(folder) = open_folder(path) else { return false };
    let mut old: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let read = unsafe {
        GetSecurityInfo(folder.0, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(),
            &mut old, std::ptr::null_mut(), &mut descriptor)
    };
    if read != ERROR_SUCCESS {
        return false;
    }
    let mut new: *mut ACL = std::ptr::null_mut();
    let wanted = entry(sid, access);
    let merged = unsafe { SetEntriesInAclW(1, &wanted, old, &mut new) };
    let written = merged == ERROR_SUCCESS && unsafe {
        SetSecurityInfo(folder.0, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(),
            new, std::ptr::null())
    } == ERROR_SUCCESS;
    unsafe {
        if !new.is_null() { LocalFree(new.cast()); }
        if !descriptor.is_null() { LocalFree(descriptor.cast()); }
    }
    written
}

/// Grants the container reading and running its own package, every file
/// in it. The package is Chilpa's, written when it was installed, and the
/// plugin cannot write there, so the grant is carried down to what is
/// already inside.
pub(super) fn grant_package(path: &Path, sid: PSID) -> bool {
    if open_folder(path).is_none() {
        return false;
    }
    let name = wide(path);
    let mut old: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let read = unsafe {
        windows_sys::Win32::Security::Authorization::GetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(), &mut old, std::ptr::null_mut(), &mut descriptor)
    };
    if read != ERROR_SUCCESS {
        return false;
    }
    let mut new: *mut ACL = std::ptr::null_mut();
    let wanted = entry(sid, READ_AND_RUN);
    let merged = unsafe { SetEntriesInAclW(1, &wanted, old, &mut new) };
    let written = merged == ERROR_SUCCESS && unsafe {
        SetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(),
            std::ptr::null_mut(), new, std::ptr::null())
    } == ERROR_SUCCESS;
    unsafe {
        if !new.is_null() { LocalFree(new.cast()); }
        if !descriptor.is_null() { LocalFree(descriptor.cast()); }
    }
    written
}
