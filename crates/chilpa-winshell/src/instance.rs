//! One Chilpa at a time, on Windows.
//!
//! Brought from QBZ's `single_instance_win.rs`, with Chilpa's contract: the
//! same three calls as `chilpa-mpris::instance` (`acquire`, `take_present`,
//! `take_opened`), read by the facade on every poll.
//!
//! A mutex arbitrates and a pipe carries the message. `CreateMutexW` either
//! creates the object or says it existed, with no gap for a second launch to
//! slip through; a named pipe cannot answer that question on its own. The
//! mutex is `Local\`, per session. The pipe namespace is machine-wide, so the
//! pipe's name carries the session id: with two users signed in, each one's
//! launches reach their own Chilpa.
//!
//! The first launch takes the mutex before its pipe listens, so a second
//! launch in that gap waits for the pipe instead of dropping what it carries.
//! When nothing can be asked, the launch goes on: two windows are a smaller
//! harm than none.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const MUTEX_NAME: &str = "Local\\app.chilpa.Chilpa.instance";
/// Set to launch beside a Chilpa that is already open, for a test run in a
/// profile of its own.
const ALLOW_SECOND: &str = "CHILPA_SECOND_INSTANCE";
/// The most a launch may hand over. Paths are a few hundred bytes each; a
/// read past this is not a launch, and an unbounded read on a pipe anyone in
/// the session can write would let it grow the process without limit.
const MOST_READ: u64 = 256 * 1024;
const FIRST_LINE_PRESENT: &str = "PRESENT";
const FIRST_LINE_OPEN: &str = "OPEN";

/// Held for the life of the process and never closed: closing it would let a
/// second Chilpa start while this one runs.
static MUTEX: OnceLock<usize> = OnceLock::new();
/// A later launch asked for the window and nobody has shown it yet.
static PRESENT: AtomicBool = AtomicBool::new(false);
/// Paths a launch asked to open, in the order they came, not yet taken.
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn pipe_name() -> String {
    format!("\\\\.\\pipe\\app.chilpa.Chilpa.instance.{}", session_id())
}

/// This process's session. 0 when it cannot be read, which every launch
/// that fails agrees on.
fn session_id() -> u32 {
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    let mut id: u32 = 0;
    // SAFETY: `id` is a valid out slot; the call only writes it.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) } == 0 { 0 } else { id }
}

fn keep_opened(paths: Vec<String>) {
    if let Ok(mut kept) = OPENED.lock() {
        kept.extend(paths);
    }
}

/// The paths launches asked to open since the last time this was read.
pub fn take_opened() -> Vec<String> {
    OPENED.lock().map(|mut kept| std::mem::take(&mut *kept)).unwrap_or_default()
}

/// Whether a later launch asked for the window since the last time this was
/// read. The window reads it once it exists, so a launch that came early is
/// not lost.
pub fn take_present() -> bool {
    PRESENT.swap(false, Ordering::SeqCst)
}

/// Takes the mutex, or hands over to whoever has it. `false` means another
/// Chilpa is open and was asked to show itself, and to open `paths`: this
/// launch should end. When this one stays, `paths` are its own to open.
pub fn acquire(paths: &[String]) -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    if std::env::var_os(ALLOW_SECOND).is_some() {
        keep_opened(paths.to_vec());
        return true;
    }
    let name: Vec<u16> = MUTEX_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: NUL-terminated UTF-16 alive across the call; the default
    // security descriptor is the one a per-session object wants.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if handle.is_null() {
        eprintln!("chilpa: could not ask for another instance; starting anyway");
        keep_opened(paths.to_vec());
        return true;
    }
    // SAFETY: reads this thread's last error, set by the call above.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        hand_over(paths);
        return false;
    }
    let _ = MUTEX.set(handle as usize);
    keep_opened(paths.to_vec());
    serve();
    true
}

/// What a launch says: `PRESENT`, or `OPEN` and one path per line.
fn message(paths: &[String]) -> String {
    if paths.is_empty() {
        return format!("{FIRST_LINE_PRESENT}\n");
    }
    let mut said = format!("{FIRST_LINE_OPEN}\n");
    for path in paths {
        said.push_str(path);
        said.push('\n');
    }
    said
}

/// What a message asks: whether to show the window, and the paths to open.
/// Anything that is not one of the two verbs asks for nothing.
fn read_message(said: &str) -> (bool, Vec<String>) {
    let mut lines = said.split('\n').map(|l| l.trim_end_matches('\r'));
    match lines.next() {
        Some(FIRST_LINE_PRESENT) => (true, Vec::new()),
        Some(FIRST_LINE_OPEN) => (true, lines.filter(|l| !l.is_empty() && !l.contains('\0')).map(str::to_owned).collect()),
        _ => (false, Vec::new()),
    }
}

/// Hands this launch to the Chilpa that owns the mutex. Ten tries 100 ms
/// apart cover the gap before it listens without making a Chilpa that died
/// in between cost more than a second.
fn hand_over(paths: &[String]) {
    // Windows lets the window that was in front give the front away, and
    // this launch is what the person just started: without this the open
    // Chilpa can only flash its taskbar button.
    // SAFETY: no arguments to check; ASFW_ANY grants it to whoever asks next.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY) };
    let said = message(paths);
    for attempt in 0..10 {
        match std::fs::OpenOptions::new().write(true).open(pipe_name()) {
            Ok(mut pipe) => {
                if let Err(e) = pipe.write_all(said.as_bytes()) {
                    eprintln!("chilpa: could not hand this launch to the open Chilpa: {e}");
                }
                let _ = pipe.flush();
                return;
            }
            Err(_) if attempt < 9 => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => eprintln!("chilpa: the open Chilpa is not listening ({e}); this launch ends"),
        }
    }
}

/// Listens for later launches for the life of the process, one at a time: a
/// second launch is a person's action.
fn serve() {
    let spawned = std::thread::Builder::new().name("chilpa-instance".into()).spawn(|| loop {
        let Some(handle) = listen() else {
            eprintln!("chilpa: the instance pipe could not be opened; later launches open their own window");
            return;
        };
        if let Some(said) = accept(handle) {
            let (present, paths) = read_message(&said);
            keep_opened(paths);
            if present {
                PRESENT.store(true, Ordering::SeqCst);
            }
        }
    });
    if let Err(e) = spawned {
        eprintln!("chilpa: could not listen for later launches: {e}");
    }
}

fn listen() -> Option<isize> {
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_INBOUND;
    use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
    let name: Vec<u16> = pipe_name().encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: NUL-terminated UTF-16 alive across the call. Inbound only: the
    // protocol never answers. The default descriptor gives write to this
    // user, SYSTEM and administrators; remote clients are refused because a
    // launch is never remote.
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_INBOUND,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            std::ptr::null(),
        )
    };
    (handle != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE).then_some(handle as isize)
}

/// Waits for one launch, reads what it says and lets it go.
fn accept(handle: isize) -> Option<String> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_PIPE_CONNECTED};
    use windows_sys::Win32::System::Pipes::ConnectNamedPipe;
    // SAFETY: a live pipe handle from `listen`; this thread exists to block
    // here.
    let connected = unsafe { ConnectNamedPipe(handle as _, std::ptr::null_mut()) };
    // A launch that connected before the wait started is a success too.
    // SAFETY: reads this thread's last error.
    if connected == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
        // SAFETY: the handle is owned here; the file closes it.
        drop(unsafe { std::fs::File::from_raw_handle(handle as _) });
        return None;
    }
    // SAFETY: ownership moves to the file, which closes the handle and
    // disconnects the launch when dropped.
    let file = unsafe { std::fs::File::from_raw_handle(handle as _) };
    let mut said = String::new();
    file.take(MOST_READ).read_to_string(&mut said).ok().map(|_| said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_without_paths_asks_only_for_the_window() {
        assert_eq!(read_message(&message(&[])), (true, Vec::new()));
    }

    #[test]
    fn paths_cross_in_order_and_whole() {
        let paths = vec![r"C:\Music\a b.flac".to_owned(), r"\\server\share\c.flac".to_owned()];
        assert_eq!(read_message(&message(&paths)), (true, paths));
    }

    #[test]
    fn anything_else_asks_for_nothing() {
        assert_eq!(read_message("DELETE\nC:\\x"), (false, Vec::new()));
        assert_eq!(read_message(""), (false, Vec::new()));
    }
}
