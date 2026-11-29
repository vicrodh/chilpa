//! The Windows desktop around the window: the process identity the taskbar
//! groups it under, the font engine, the language and one Chilpa at a time.
//!
//! The sibling of `chilpa-appkit` (macOS) and `chilpa-mpris` (Linux). It
//! knows Win32 and nothing of Qt or the player: the facade hands it on.
//! Elsewhere only the media controls' plain words (`media`) are built.

#[cfg(windows)]
pub mod instance;
pub mod media;
#[cfg(windows)]
pub mod nowplaying;
#[cfg(windows)]
pub mod power;
#[cfg(windows)]
pub mod tray;

/// The identity Windows groups the taskbar button under, and the one a
/// shortcut or a notification is matched against.
#[cfg(windows)]
pub const APP_USER_MODEL_ID: &str = "app.chilpa.Chilpa";

/// What a Windows process sets before Qt creates anything.
///
/// The taskbar identity has to be set before the first window: Windows
/// caches it with that window and a later call is documented to fail.
///
/// The font engine: Qt's own Windows rasterizer draws the interface text thin
/// and jagged, the same text is clean under FreeType (measured in QBZ on the
/// same box). Only when `QT_QPA_PLATFORM` carries no value of its own, so an
/// `offscreen` run stays offscreen; an empty value counts as unset.
///
/// The language: Windows has no `LC_ALL`, `LC_MESSAGES` or `LANG`, which is
/// where Chilpa reads the one the person uses, so without this every first
/// start was in English (QBZ had the same bug). The first language of the
/// interface goes to `LANG` when none of the three is set.
///
/// The render loop: with Qt's threaded loop on Direct3D 11 the first start
/// of a new profile held the window thread for 18 to 40 s behind the
/// startup cover (2026-11-28, this box; the stall log stayed empty, so no
/// call into the facade was the one waiting). The basic loop renders on the
/// window thread and starts at once. Only when `QSG_RENDER_LOOP` is unset.
///
/// Last, every `QT_*` and `QSG_*` variable is copied to the C runtime's own
/// environment: Qt reads it there on Windows, and what Rust sets reaches
/// only the process block, so without the copy none of these choices, nor
/// the interface size or the renderer the facade sets earlier, got to Qt.
#[cfg(windows)]
pub fn prepare_process() {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let id: Vec<u16> = APP_USER_MODEL_ID.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `id` is NUL-terminated UTF-16 that outlives the call, which
    // copies it; no window exists yet.
    let hr = unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
    if hr < 0 {
        eprintln!("chilpa: the taskbar identity was not set (0x{hr:08X}); the window groups on its own");
    }
    let explicit = std::env::var_os("QT_QPA_PLATFORM").is_some_and(|v| !v.to_string_lossy().trim().is_empty());
    if !explicit {
        // SAFETY: called before Qt starts and before any thread of this
        // process reads the environment.
        unsafe { std::env::set_var("QT_QPA_PLATFORM", "windows:fontengine=freetype") };
    }
    // A window without a console sends Qt's own messages (a QML error among
    // them) to the debugger instead of stderr, and the log reads stderr.
    if std::env::var_os("QT_FORCE_STDERR_LOGGING").is_none() {
        // SAFETY: as above, before any thread reads the environment.
        unsafe { std::env::set_var("QT_FORCE_STDERR_LOGGING", "1") };
    }
    let posix_set =["LC_ALL", "LC_MESSAGES", "LANG"].iter().any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()));
    if !posix_set {
        if let Some(language) = interface_language() {
            // SAFETY: as above, before any thread reads the environment.
            unsafe { std::env::set_var("LANG", language) };
        }
    }
    if std::env::var_os("QSG_RENDER_LOOP").is_none() {
        // SAFETY: as above, before any thread reads the environment.
        unsafe { std::env::set_var("QSG_RENDER_LOOP", "basic") };
    }
    hand_to_c_runtime();
}

/// Copies the toolkit's variables from the process block to the C runtime.
#[cfg(windows)]
fn hand_to_c_runtime() {
    unsafe extern "C" {
        /// The C runtime's setter, which also updates the process block.
        fn _wputenv_s(name: *const u16, value: *const u16) -> i32;
    }
    for (name, value) in std::env::vars_os() {
        let text = name.to_string_lossy();
        if !(text.starts_with("QT_") || text.starts_with("QSG_")) {
            continue;
        }
        let wide = |v: &std::ffi::OsStr| -> Vec<u16> {
            use std::os::windows::ffi::OsStrExt;
            v.encode_wide().chain(std::iter::once(0)).collect()
        };
        let (name, value) = (wide(&name), wide(&value));
        // SAFETY: both are NUL-terminated UTF-16 alive across the call, which
        // copies them.
        if unsafe { _wputenv_s(name.as_ptr(), value.as_ptr()) } != 0 {
            eprintln!("chilpa: {text} did not reach the toolkit");
        }
    }
}

/// The first of the person's interface languages, as a tag ("es-MX").
#[cfg(windows)]
fn interface_language() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let mut count = 0u32;
    let mut len = 0u32;
    // SAFETY: a null buffer asks for the length; both out slots are valid.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut len) } == 0 || len == 0 {
        return None;
    }
    let mut buffer = vec![0u16; len as usize];
    // SAFETY: the buffer holds the `len` characters the call asked for.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buffer.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    first_of(&buffer)
}

/// The first name of a list of NUL-separated names.
#[cfg(windows)]
fn first_of(list: &[u16]) -> Option<String> {
    let end = list.iter().position(|&c| c == 0).unwrap_or(list.len());
    (end > 0).then(|| String::from_utf16_lossy(&list[..end]))
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_first_language_of_the_list_is_taken() {
        let list: Vec<u16> = "es-MX\0en-US\0\0".encode_utf16().collect();
        assert_eq!(super::first_of(&list).as_deref(), Some("es-MX"));
        assert_eq!(super::first_of(&[0, 0]), None);
    }
}
