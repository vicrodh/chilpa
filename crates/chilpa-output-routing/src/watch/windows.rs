//! Windows: the endpoint notifications of the multimedia device API, the
//! ones the sound settings follow. An endpoint added, removed, enabled or
//! disabled, or a new default, is a device event. Windows calls the client
//! on threads of its own; the client only sets an event, and the watcher's
//! thread waits on it and on the stop.

use super::{Settle, Told};
use std::io;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Instant;
use ::windows::core::{implement, PCWSTR};
use ::windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY, WAIT_OBJECT_0};
use ::windows::Win32::Media::Audio::{
    EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    DEVICE_STATE,
};
use ::windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
use ::windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};

/// An event handle, closed when it goes. Kept as its number so it can
/// cross threads: Windows lets any thread set or wait on an event, and only
/// the owner's drop closes it.
struct Event(usize);

impl Event {
    fn new() -> io::Result<Self> {
        // SAFETY: an unnamed auto-reset event with default security.
        let handle = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.map_err(io::Error::other)?;
        Ok(Self(handle.0 as usize))
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as *mut core::ffi::c_void)
    }

    fn set(&self) {
        // SAFETY: the handle is live while `self` is.
        let _ = unsafe { SetEvent(self.handle()) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle is owned here and closed once.
        let _ = unsafe { CloseHandle(self.handle()) };
    }
}

/// What Windows calls when an endpoint changes: it only wakes the thread.
#[implement(IMMNotificationClient)]
struct Client {
    changed: std::sync::Arc<Event>,
}

impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(&self, _device: &PCWSTR, _state: DEVICE_STATE) -> ::windows::core::Result<()> {
        self.changed.set();
        Ok(())
    }
    fn OnDeviceAdded(&self, _device: &PCWSTR) -> ::windows::core::Result<()> {
        self.changed.set();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _device: &PCWSTR) -> ::windows::core::Result<()> {
        self.changed.set();
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _flow: EDataFlow, _role: ERole, _device: &PCWSTR) -> ::windows::core::Result<()> {
        self.changed.set();
        Ok(())
    }
    // A property changes often (a level, a name) and says nothing about an
    // endpoint coming or going.
    fn OnPropertyValueChanged(&self, _device: &PCWSTR, _key: &PROPERTYKEY) -> ::windows::core::Result<()> {
        Ok(())
    }
}

/// The watcher's thread and what stops it.
pub(super) struct Running {
    stop: std::sync::Arc<Event>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.set();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// COM for this thread, undone when it ends.
struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: paired with the `CoInitializeEx` that made this.
        unsafe { CoUninitialize() };
    }
}

pub(super) fn start(told: Told) -> io::Result<Running> {
    let stop = std::sync::Arc::new(Event::new()?);
    let changed = std::sync::Arc::new(Event::new()?);
    let (said, heard) = mpsc::channel();
    let stopping = std::sync::Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("chilpa-hotplug".into())
        .spawn(move || watch(&stopping, changed, &told, &said))?;
    match heard.recv() {
        Ok(Ok(())) => Ok(Running { stop, thread: Some(thread) }),
        Ok(Err(error)) => {
            let _ = thread.join();
            Err(error)
        }
        Err(_) => {
            let _ = thread.join();
            Err(io::Error::other("the device watcher ended before it started"))
        }
    }
}

/// Registers the client, says whether it could, and waits until stopped.
fn watch(stop: &Event, changed: std::sync::Arc<Event>, told: &Told, said: &mpsc::Sender<io::Result<()>>) {
    // SAFETY: a multithreaded apartment for this thread alone.
    let opened = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if opened.is_err() {
        let _ = said.send(Err(io::Error::other(::windows::core::Error::from(opened))));
        return;
    }
    let _com = Apartment;
    // SAFETY: the enumerator's class, created in this thread's apartment.
    let devices: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
        Ok(devices) => devices,
        Err(error) => {
            let _ = said.send(Err(io::Error::other(error)));
            return;
        }
    };
    let waiting = [stop.handle(), changed.handle()];
    let client: IMMNotificationClient = Client { changed }.into();
    // SAFETY: the client lives until it is unregistered below.
    if let Err(error) = unsafe { devices.RegisterEndpointNotificationCallback(&client) } {
        let _ = said.send(Err(io::Error::other(error)));
        return;
    }
    let _ = said.send(Ok(()));
    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64;
    let mut settle = Settle::default();
    loop {
        let timeout = settle.wait_ms(now()).map_or(INFINITE, |ms| ms.min(u64::from(INFINITE - 1)) as u32);
        // SAFETY: both handles are live: `stop` is borrowed and `changed` is held by the client.
        let woke = unsafe { WaitForMultipleObjects(&waiting, false, timeout) };
        if woke == WAIT_OBJECT_0 {
            break;
        }
        if woke.0 == WAIT_OBJECT_0.0 + 1 {
            settle.event(now());
        } else if woke.0 != ::windows::Win32::Foundation::WAIT_TIMEOUT.0 {
            // Ended any other way than stopped, it says so: devices are
            // then only listed when somebody asks.
            eprintln!("output devices are no longer watched: waiting for device events failed: {}", io::Error::last_os_error());
            told.fetch_or(super::ENDED, Ordering::AcqRel);
            break;
        }
        while settle.due(now()) {
            told.fetch_add(1, Ordering::AcqRel);
        }
    }
    // SAFETY: the client registered above.
    let _ = unsafe { devices.UnregisterEndpointNotificationCallback(&client) };
    // Nothing documents that unregistering waits for a callback already
    // running, so the client is never released: a late `OnDeviceAdded` then
    // runs on a live object. One client for the one watcher Chilpa starts.
    std::mem::forget(client);
}
