//! The ASIO drivers this machine has, from where their installers write
//! them: one key per driver under `HKLM\SOFTWARE\ASIO`, holding its CLSID.
//! A 32-bit driver is written in the 32-bit view of the registry and a
//! 64-bit one in the 64-bit view, and the view says which host can load it.

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY,
    KEY_WOW64_64KEY,
};

/// The width of the DLL a driver is, and so of the host that loads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Bits32,
    Bits64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Driver {
    /// The registry key's name, which is what the driver calls itself.
    pub name: String,
    pub clsid: String,
    pub width: Width,
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open(parent: HKEY, path: &str, view: u32) -> Option<Key> {
    let path = wide(path);
    let mut key: HKEY = std::ptr::null_mut();
    (unsafe { RegOpenKeyExW(parent, path.as_ptr(), 0, KEY_READ | view, &mut key) } == ERROR_SUCCESS).then_some(Key(key))
}

fn string_value(key: &Key, name: &str) -> Option<String> {
    let name = wide(name);
    let mut buffer = [0u16; 260];
    let mut size = (buffer.len() * 2) as u32;
    let mut kind = 0u32;
    let answer = unsafe {
        RegQueryValueExW(key.0, name.as_ptr(), std::ptr::null(), &mut kind, buffer.as_mut_ptr().cast(), &mut size)
    };
    if answer != ERROR_SUCCESS {
        return None;
    }
    let units = (size as usize / 2).min(buffer.len());
    let end = buffer[..units].iter().position(|&c| c == 0).unwrap_or(units);
    Some(String::from_utf16_lossy(&buffer[..end]).trim().to_string()).filter(|s| !s.is_empty())
}

fn in_view(view: u32, width: Width) -> Vec<Driver> {
    let Some(root) = open(HKEY_LOCAL_MACHINE, "SOFTWARE\\ASIO", view) else { return Vec::new() };
    let mut drivers = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let answer = unsafe {
            RegEnumKeyExW(root.0, index, name.as_mut_ptr(), &mut length, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
        };
        if answer != ERROR_SUCCESS {
            break;
        }
        let name = String::from_utf16_lossy(&name[..length as usize]);
        let Some(key) = open(root.0, &name, view) else { continue };
        if let Some(clsid) = string_value(&key, "CLSID") {
            drivers.push(Driver { name, clsid, width });
        }
    }
    drivers
}

/// Every driver registered, 64-bit ones first. One registered in both views
/// is listed once, for the 64-bit host: it needs no second process width.
pub fn all() -> Vec<Driver> {
    let mut drivers = in_view(KEY_WOW64_64KEY, Width::Bits64);
    for driver in in_view(KEY_WOW64_32KEY, Width::Bits32) {
        if !drivers.iter().any(|d| d.clsid.eq_ignore_ascii_case(&driver.clsid)) {
            drivers.push(driver);
        }
    }
    drivers
}

pub fn find(clsid: &str) -> Option<Driver> {
    all().into_iter().find(|d| d.clsid.eq_ignore_ascii_case(clsid))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads this machine's registry; opens no driver.
    #[test]
    #[ignore = "reads this machine's registry"]
    fn the_drivers_here_are_listed_with_their_width() {
        for driver in all() {
            println!("{} {} {:?}", driver.name, driver.clsid, driver.width);
            assert!(driver.clsid.starts_with('{'), "{driver:?}");
        }
    }
}
