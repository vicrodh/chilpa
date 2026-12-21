//! Linux: the kernel's device events (uevents) on a netlink socket, the
//! same ones udev reads, kept to the sound subsystem. A card coming or
//! going, USB or not, is one of them. Nothing is linked: `libc` is enough.

use super::fd_loop::{run, Drained};
use super::Told;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::thread::JoinHandle;

/// The kernel's own multicast group of uevents; udev's is 2.
const KERNEL_GROUP: u32 = 1;

/// The kernel builds a uevent in 2 KiB (`UEVENT_BUFFER_SIZE`); four times
/// that holds any. A longer one is cut, and only its fields are read.
const MESSAGE_BYTES: usize = 8 * 1024;

/// The watcher's thread and what stops it.
pub(super) struct Running {
    stop: OwnedFd,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let one: u64 = 1;
        // SAFETY: eight bytes from a live u64, to an eventfd this owns.
        unsafe { libc::write(self.stop.as_raw_fd(), (&one as *const u64).cast(), 8) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

/// The socket the kernel's uevents arrive on.
fn uevent_socket() -> io::Result<OwnedFd> {
    let flags = libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK;
    // SAFETY: a plain socket call; the descriptor is owned as soon as it exists.
    let socket = unsafe { OwnedFd::from_raw_fd(check(libc::socket(libc::AF_NETLINK, flags, libc::NETLINK_KOBJECT_UEVENT))?) };
    // SAFETY: `sockaddr_nl` is plain data; all zeros is its empty value.
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    address.nl_groups = KERNEL_GROUP;
    let size = std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t;
    // SAFETY: the address is live and `size` is its length.
    check(unsafe { libc::bind(socket.as_raw_fd(), (&address as *const libc::sockaddr_nl).cast(), size) })?;
    Ok(socket)
}

pub(super) fn start(told: Told) -> io::Result<Running> {
    let socket = uevent_socket()?;
    // SAFETY: a plain eventfd call; the descriptor is owned as soon as it exists.
    let stop = unsafe { OwnedFd::from_raw_fd(check(libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK))?) };
    // The thread is joined before `stop` closes (`Running::drop`).
    let stop_fd = stop.as_raw_fd();
    let thread = std::thread::Builder::new().name("chilpa-hotplug".into()).spawn(move || {
        let fd = socket.as_raw_fd();
        let mut buffer = vec![0u8; MESSAGE_BYTES];
        run(fd, stop_fd, || drain(fd, &mut buffer), &told);
    })?;
    Ok(Running { stop, thread: Some(thread) })
}

/// Reads every waiting uevent and says whether one was about sound.
fn drain(fd: RawFd, buffer: &mut [u8]) -> Drained {
    let mut found = Drained::Nothing;
    loop {
        // SAFETY: `buffer` is live and its length is passed.
        let read = unsafe { libc::recv(fd, buffer.as_mut_ptr().cast(), buffer.len(), libc::MSG_DONTWAIT) };
        if read < 0 {
            match io::Error::last_os_error().raw_os_error() {
                Some(libc::EAGAIN) => return found,
                Some(libc::EINTR) => continue,
                // The kernel dropped events for a full buffer: what they
                // said is unknown, so they count as a device event.
                Some(libc::ENOBUFS) => found = Drained::Device,
                _ => return Drained::Broken,
            }
            continue;
        }
        let length = (read as usize).min(buffer.len());
        if is_sound_event(&buffer[..length]) {
            found = Drained::Device;
        }
    }
}

/// Whether a kernel uevent is about a sound device. It is `ACTION@DEVPATH`
/// and then `KEY=VALUE` fields, each ended by a NUL.
pub(crate) fn is_sound_event(message: &[u8]) -> bool {
    message.split(|byte| *byte == 0).skip(1).any(|field| field == b"SUBSYSTEM=sound")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    #[test]
    fn only_sound_uevents_count() {
        let card = b"add@/devices/pci0000:00/usb3/3-2/3-2:1.0/sound/card2\0ACTION=add\0DEVPATH=/devices/pci0000:00/usb3/3-2/3-2:1.0/sound/card2\0SUBSYSTEM=sound\0SEQNUM=5120\0";
        assert!(is_sound_event(card));
        let usb = b"add@/devices/pci0000:00/usb3/3-2\0ACTION=add\0SUBSYSTEM=usb\0SEQNUM=5118\0";
        assert!(!is_sound_event(usb));
        // The header is a path, not a field, whatever it spells.
        assert!(!is_sound_event(b"SUBSYSTEM=sound\0ACTION=add\0SUBSYSTEM=input\0"));
        assert!(!is_sound_event(b""));
    }

    #[test]
    fn the_thread_tells_a_settled_burst_and_stops_when_asked() {
        let mut ends = [0; 2];
        // SAFETY: `ends` is a live array of two descriptors.
        check(unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) }).unwrap();
        // SAFETY: both ends were just made and are owned once each.
        let (source, writer) = unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
        let stop = unsafe { OwnedFd::from_raw_fd(check(libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK)).unwrap()) };
        let told = Told::default();
        let (source_fd, stop_fd, counted) = (source.as_raw_fd(), stop.as_raw_fd(), told.clone());
        let thread = std::thread::spawn(move || {
            let mut byte = [0u8; 64];
            let drain = || {
                // SAFETY: `byte` is live and its length is passed.
                let read = unsafe { libc::read(source_fd, byte.as_mut_ptr().cast(), byte.len()) };
                if read > 0 { Drained::Device } else { Drained::Nothing }
            };
            run(source_fd, stop_fd, drain, &counted);
        });
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(told.load(Ordering::Acquire), 0, "told with nothing happening");
        // SAFETY: one live byte to the pipe this test owns.
        unsafe { libc::write(writer.as_raw_fd(), b"x".as_ptr().cast(), 1) };
        let until = Instant::now() + Duration::from_secs(3);
        while told.load(Ordering::Acquire) == 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(told.load(Ordering::Acquire), 1, "the burst was not told once it settled");
        let asked = Instant::now();
        let one: u64 = 1;
        // SAFETY: eight bytes from a live u64, to the eventfd this test owns.
        unsafe { libc::write(stop_fd, (&one as *const u64).cast(), 8) };
        thread.join().unwrap();
        assert!(asked.elapsed() < Duration::from_secs(1), "the thread did not stop when asked");
        drop((source, writer, stop));
    }

    #[test]
    fn the_watcher_listens_to_the_kernel_and_stops_at_once() {
        let watcher = super::super::Watcher::start().expect("the kernel's uevents could not be listened to");
        assert_eq!(watcher.settled(), 0);
        let asked = Instant::now();
        drop(watcher);
        assert!(asked.elapsed() < Duration::from_secs(1), "the watcher did not stop when dropped");
    }
}
