//! macOS: CoreAudio's listener on the system object's device list. The
//! system object's run loop (`kAudioHardwarePropertyRunLoop`) is set to
//! none before the listener is added, so the HAL calls it on a thread of
//! its own rather than on the window's main run loop (`AudioHardware.h`).
//! It writes one byte to a pipe, and the watcher's thread waits on that pipe
//! and on the stop like the Linux one. Nothing else in Chilpa listens to
//! CoreAudio properties, so no other callback moves thread.
//!
//! The default output is not listened to: taking a device alone (hog mode)
//! moves the system's default to another device, and that is no device
//! coming or going.

use super::fd_loop::{run, Drained};
use super::Told;
use std::ffi::c_void;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd, RawFd};
use std::thread::JoinHandle;

type OSStatus = i32;
type AudioObjectID = u32;

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioObjectPropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

type Listener = extern "C" fn(AudioObjectID, u32, *const AudioObjectPropertyAddress, *mut c_void) -> OSStatus;

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectAddPropertyListener(
        object: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        listener: Listener,
        client: *mut c_void,
    ) -> OSStatus;
    fn AudioObjectSetPropertyData(
        object: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        data_size: u32,
        data: *const c_void,
    ) -> OSStatus;
    fn AudioObjectRemovePropertyListener(
        object: AudioObjectID,
        address: *const AudioObjectPropertyAddress,
        listener: Listener,
        client: *mut c_void,
    ) -> OSStatus;
}

/// Apple writes these as four characters; this is the same number.
const fn fourcc(s: &[u8; 4]) -> u32 {
    ((s[0] as u32) << 24) | ((s[1] as u32) << 16) | ((s[2] as u32) << 8) | (s[3] as u32)
}

/// `kAudioObjectSystemObject`.
const SYSTEM_OBJECT: AudioObjectID = 1;

/// `kAudioHardwarePropertyDevices` in the global scope, main element.
const DEVICES: AudioObjectPropertyAddress =
    AudioObjectPropertyAddress { selector: fourcc(b"dev#"), scope: fourcc(b"glob"), element: 0 };

/// `kAudioHardwarePropertyRunLoop` in the global scope, main element.
const RUN_LOOP: AudioObjectPropertyAddress =
    AudioObjectPropertyAddress { selector: fourcc(b"rnlp"), scope: fourcc(b"glob"), element: 0 };

/// What CoreAudio calls: one byte to the pipe whose write end `client` is.
extern "C" fn changed(_: AudioObjectID, _: u32, _: *const AudioObjectPropertyAddress, client: *mut c_void) -> OSStatus {
    let byte = 1u8;
    // SAFETY: `client` is the pipe's write end, which is never closed
    // (`Running::drop`); a full pipe already has a wake-up waiting.
    unsafe { libc::write(client as usize as RawFd, (&byte as *const u8).cast(), 1) };
    0
}

/// The watcher's thread, its pipes, and the listener, removed when dropped.
pub(super) struct Running {
    /// The wake pipe, both ends: CoreAudio writes to it, the thread reads it.
    wake: Option<(OwnedFd, OwnedFd)>,
    stop: OwnedFd,
    listening: bool,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    fn client(&self) -> *mut c_void {
        self.wake.as_ref().map_or(-1, |(_, write)| write.as_raw_fd()) as usize as *mut c_void
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.listening {
            // SAFETY: the same object, address, function and client that were added.
            unsafe { AudioObjectRemovePropertyListener(SYSTEM_OBJECT, &DEVICES, changed, self.client()) };
        }
        let byte = 1u8;
        // SAFETY: one byte to the stop pipe this owns.
        unsafe { libc::write(self.stop.as_raw_fd(), (&byte as *const u8).cast(), 1) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // CoreAudio may still be inside `changed` when the listener is
        // removed. The wake pipe stays open, so that late call writes to it
        // and never to a descriptor reused for something else: two
        // descriptors for each watcher, one watcher for the life of Chilpa.
        if let Some((read, write)) = self.wake.take().filter(|_| self.listening) {
            let _ = (read.into_raw_fd(), write.into_raw_fd());
        }
    }
}

/// A pipe whose ends do not block and do not leak into children.
fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut ends = [0; 2];
    // SAFETY: `ends` is a live array of two descriptors.
    if unsafe { libc::pipe(ends.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both ends were just made and are owned once each.
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
    for fd in [read.as_raw_fd(), write.as_raw_fd()] {
        // SAFETY: plain flag changes on descriptors this owns.
        unsafe {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(fd, libc::F_SETFL, libc::fcntl(fd, libc::F_GETFL) | libc::O_NONBLOCK);
        }
    }
    Ok((read, write))
}

pub(super) fn start(told: Told) -> io::Result<Running> {
    let (woken, wake) = pipe()?;
    let (stopped, stop) = pipe()?;
    let (source, halt) = (woken.as_raw_fd(), stopped.as_raw_fd());
    let thread = std::thread::Builder::new().name("chilpa-hotplug".into()).spawn(move || {
        run(source, halt, || drain(source), &told);
        drop(stopped);
    })?;
    // The thread reads `woken` until it is stopped; `Running` keeps it open.
    let mut running = Running { wake: Some((woken, wake)), stop, listening: false, thread: Some(thread) };
    let no_run_loop: *const c_void = std::ptr::null();
    // SAFETY: the address and the pointer-sized value are live for the call.
    let status = unsafe {
        AudioObjectSetPropertyData(
            SYSTEM_OBJECT,
            &RUN_LOOP,
            0,
            std::ptr::null(),
            std::mem::size_of::<*const c_void>() as u32,
            (&no_run_loop as *const *const c_void).cast(),
        )
    };
    if status != 0 {
        eprintln!("CoreAudio keeps its device notifications on the main run loop ({status})");
    }
    // SAFETY: the address is live for the call; `changed` and its client
    // stay valid until `Running::drop` removes them, and after.
    let status = unsafe { AudioObjectAddPropertyListener(SYSTEM_OBJECT, &DEVICES, changed, running.client()) };
    if status != 0 {
        return Err(io::Error::other(format!("CoreAudio refused the device listener ({status})")));
    }
    running.listening = true;
    Ok(running)
}

/// Empties the pipe; any byte is a device change.
fn drain(fd: RawFd) -> Drained {
    let mut buffer = [0u8; 64];
    let mut found = Drained::Nothing;
    loop {
        // SAFETY: `buffer` is live and its length is passed.
        let read = unsafe { libc::read(fd, buffer.as_mut_ptr().cast(), buffer.len()) };
        if read > 0 {
            found = Drained::Device;
            continue;
        }
        if read == 0 {
            return Drained::Broken;
        }
        return match io::Error::last_os_error().raw_os_error() {
            Some(libc::EAGAIN) => found,
            Some(libc::EINTR) => continue,
            _ => Drained::Broken,
        };
    }
}
