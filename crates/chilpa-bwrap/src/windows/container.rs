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
    GetNamedSecurityInfoW, GetSecurityInfo, SetEntriesInAclW, SetNamedSecurityInfoW, SetSecurityInfo, ACCESS_MODE,
    EXPLICIT_ACCESS_W, GRANT_ACCESS, NO_MULTIPLE_TRUSTEE, REVOKE_ACCESS, SET_ACCESS, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN,
    TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows_sys::Win32::Security::{
    CreateWellKnownSid, EqualSid, FreeSid, GetAce, ACCESS_ALLOWED_ACE, ACL, INHERIT_ONLY_ACE, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_MAX_SID_SIZE,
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
/// A plugin keeps its data and cache: reading, writing and making things in
/// a granted folder, short of changing who may.
const WRITE: u32 = FILE_GENERIC_READ | FILE_GENERIC_WRITE | FILE_GENERIC_EXECUTE;
/// Deleting is for what is inside a granted folder, never the folder itself:
/// with it the plugin could move the user's export folder into its own cache.
const DELETE_INSIDE: u32 = DELETE;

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

/// The plugin's container SID, derived from its name without making the
/// profile: the same SID whether the profile is there or not.
pub(super) fn derived(id: &str) -> Option<Sid> {
    let name = wide(name_for(id));
    let mut sid: PSID = std::ptr::null_mut();
    let found = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
    (found == 0 && !sid.is_null()).then_some(Sid(sid))
}

/// Removes the plugin's container profile: its registry hive and its folder
/// under the user's packages. Gone already is fine.
pub(super) fn delete_profile(id: &str) {
    let name = wide(name_for(id));
    unsafe { DeleteAppContainerProfile(name.as_ptr()) };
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

/// An access-control entry for the container.
fn entry(sid: PSID, access: u32, inheritance: u32, mode: ACCESS_MODE) -> EXPLICIT_ACCESS_W {
    EXPLICIT_ACCESS_W {
        grfAccessPermissions: access,
        grfAccessMode: mode,
        grfInheritance: inheritance,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: std::ptr::null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_UNKNOWN,
            ptstrName: sid as *mut u16,
        },
    }
}

/// Whether `acl` already allows `sid` at least `access`, inherited by what
/// is below, on the folder itself (`inherit_only` false) or only on what is
/// inside it (true).
fn allows(acl: *const ACL, sid: PSID, access: u32, inherit_only: bool) -> bool {
    if acl.is_null() {
        return false;
    }
    let count = u32::from(unsafe { (*acl).AceCount });
    (0..count).any(|index| {
        let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
        if unsafe { GetAce(acl, index, &mut ace) } == 0 || ace.is_null() {
            return false;
        }
        let allowed = ace as *const ACCESS_ALLOWED_ACE;
        let header = unsafe { &(*allowed).Header };
        let flags = u32::from(header.AceFlags);
        u32::from(header.AceType) == windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE
            && (flags & INHERIT_ONLY_ACE != 0) == inherit_only
            && flags & SUB_CONTAINERS_AND_OBJECTS_INHERIT == SUB_CONTAINERS_AND_OBJECTS_INHERIT
            && unsafe { (*allowed).Mask } & access == access
            && unsafe { EqualSid(std::ptr::addr_of!((*allowed).SidStart) as PSID, sid) } != 0
    })
}

/// Whether `acl` holds any entry of `sid`'s, allowing anything.
fn names(acl: *const ACL, sid: PSID) -> bool {
    if acl.is_null() {
        return false;
    }
    let count = u32::from(unsafe { (*acl).AceCount });
    (0..count).any(|index| {
        let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
        if unsafe { GetAce(acl, index, &mut ace) } == 0 || ace.is_null() {
            return false;
        }
        let allowed = ace as *const ACCESS_ALLOWED_ACE;
        u32::from(unsafe { (*allowed).Header.AceType }) == windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE
            && unsafe { EqualSid(std::ptr::addr_of!((*allowed).SidStart) as PSID, sid) } != 0
    })
}

/// Whether `acl` lets `sid` delete the folder itself.
fn deletes_folder(acl: *const ACL, sid: PSID) -> bool {
    allows(acl, sid, DELETE_INSIDE, false)
}

/// Frees what the security calls handed back.
fn free(acl: *mut ACL, descriptor: PSECURITY_DESCRIPTOR) {
    unsafe {
        if !acl.is_null() { LocalFree(acl.cast()); }
        if !descriptor.is_null() { LocalFree(descriptor.cast()); }
    }
}

/// Grants the container a folder the plugin writes: its data, its cache, an
/// approved export folder. Reading, writing and making things there, and
/// deleting only what is inside. The folder is reached through a handle on
/// it, never through a link; its access list is written only when the grant
/// is not there yet, because writing it carries the inheritable entries down
/// through everything below, which for a music folder is the whole library.
pub(super) fn grant(path: &Path, sid: PSID) -> bool {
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
    if allows(old, sid, WRITE, false) && allows(old, sid, DELETE_INSIDE, true) && !deletes_folder(old, sid) {
        free(std::ptr::null_mut(), descriptor);
        return true;
    }
    // SET replaces whatever the container held here before, an older grant
    // that let it delete the folder itself included.
    let wanted = [
        entry(sid, WRITE, SUB_CONTAINERS_AND_OBJECTS_INHERIT, SET_ACCESS),
        entry(sid, DELETE_INSIDE, SUB_CONTAINERS_AND_OBJECTS_INHERIT | INHERIT_ONLY_ACE, GRANT_ACCESS),
    ];
    let mut new: *mut ACL = std::ptr::null_mut();
    let merged = unsafe { SetEntriesInAclW(wanted.len() as u32, wanted.as_ptr(), old, &mut new) };
    let written = merged == ERROR_SUCCESS && unsafe {
        SetSecurityInfo(folder.0, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(),
            new, std::ptr::null())
    } == ERROR_SUCCESS;
    free(new, descriptor);
    written
}

/// Grants the container reading and running its own package, every file
/// in it. The package is Chilpa's, written when it was installed, and the
/// plugin cannot write there, so the grant is carried down to what is
/// already inside; once there it is not written again.
pub(super) fn grant_package(path: &Path, sid: PSID) -> bool {
    if open_folder(path).is_none() {
        return false;
    }
    let name = wide(path);
    let mut old: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let read = unsafe {
        GetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(),
            std::ptr::null_mut(), &mut old, std::ptr::null_mut(), &mut descriptor)
    };
    if read != ERROR_SUCCESS {
        return false;
    }
    if allows(old, sid, READ_AND_RUN, false) {
        free(std::ptr::null_mut(), descriptor);
        return true;
    }
    let mut new: *mut ACL = std::ptr::null_mut();
    let wanted = entry(sid, READ_AND_RUN, SUB_CONTAINERS_AND_OBJECTS_INHERIT, GRANT_ACCESS);
    let merged = unsafe { SetEntriesInAclW(1, &wanted, old, &mut new) };
    let written = merged == ERROR_SUCCESS && unsafe {
        SetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(),
            std::ptr::null_mut(), new, std::ptr::null())
    } == ERROR_SUCCESS;
    free(new, descriptor);
    written
}

/// Takes back what [`grant`] gave the container on a folder that is not its
/// own: an export folder the user replaced, or one of a plugin removed.
/// Writing the list again carries the change down through what is below.
pub(super) fn revoke(path: &Path, sid: PSID) -> bool {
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
    if !names(old, sid) {
        free(std::ptr::null_mut(), descriptor);
        return true;
    }
    let wanted = entry(sid, 0, 0, REVOKE_ACCESS);
    let mut new: *mut ACL = std::ptr::null_mut();
    let merged = unsafe { SetEntriesInAclW(1, &wanted, old, &mut new) };
    let written = merged == ERROR_SUCCESS && unsafe {
        SetSecurityInfo(folder.0, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(),
            new, std::ptr::null())
    } == ERROR_SUCCESS;
    free(new, descriptor);
    written
}
