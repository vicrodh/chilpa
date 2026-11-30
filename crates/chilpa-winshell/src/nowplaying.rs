//! The system's media controls: the media keys, the media overlay and the
//! lock screen (SMTC). `souvlaki` wraps them, as in QBZ
//! (`qbz-media-controls/src/platform.rs:186-386`) and as on the Mac.
//!
//! The controls belong to a window: souvlaki's Windows arm panics without
//! one (`souvlaki-0.8.3/src/platform/windows/mod.rs:57-59`), so nothing starts
//! until Chilpa's window is there. The controls live on a thread of their
//! own: souvlaki reads a cover file before it returns, and one on a share
//! would hold the window that long. The commands arrive on a system thread
//! and go out through `on_command`.

use crate::media::{Command, Status, Track};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use std::sync::mpsc::{channel, sync_channel, Sender};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowThreadProcessId, IsWindowVisible, GW_OWNER,
};

/// A seek key with no distance moves this far, as QBZ's does.
const SEEK_STEP_MICROS: i64 = 5_000_000;

/// What the controls' thread is told.
enum Said {
    Track(Track),
    Clear,
    Playback(Status, Option<Duration>),
}

/// The controls, on their own thread; they end with this.
pub struct NowPlaying {
    tell: Sender<Said>,
}

fn signed(direction: SeekDirection, by: Duration) -> i64 {
    let micros = i64::try_from(by.as_micros()).unwrap_or(i64::MAX);
    match direction {
        SeekDirection::Forward => micros,
        SeekDirection::Backward => -micros,
    }
}

fn command_of(event: MediaControlEvent) -> Option<Command> {
    Some(match event {
        MediaControlEvent::Play => Command::Play,
        MediaControlEvent::Pause => Command::Pause,
        MediaControlEvent::Toggle => Command::Toggle,
        MediaControlEvent::Next => Command::Next,
        MediaControlEvent::Previous => Command::Previous,
        MediaControlEvent::Stop => Command::Stop,
        MediaControlEvent::Seek(direction) => Command::SeekBy(signed(direction, Duration::from_micros(SEEK_STEP_MICROS as u64))),
        MediaControlEvent::SeekBy(direction, by) => Command::SeekBy(signed(direction, by)),
        MediaControlEvent::SetPosition(MediaPosition(at)) => Command::SetPosition(i64::try_from(at.as_micros()).unwrap_or(i64::MAX)),
        _ => return None,
    })
}

/// Whether a window class is one Qt makes for a top-level window.
fn qt_window_class(class: &str) -> bool {
    class.starts_with("Qt") && class.ends_with("QWindowIcon")
}

/// Chilpa's window: shown, owned by nobody, made by Qt in this process. The
/// tray's window is hidden and a dialog has an owner, so neither is taken.
pub fn main_window() -> Option<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> i32 {
        let mut process = 0u32;
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        let ours = process == unsafe { GetCurrentProcessId() };
        if !ours || unsafe { IsWindowVisible(window) } == 0 || !unsafe { GetWindow(window, GW_OWNER) }.is_null() {
            return 1;
        }
        let mut class = [0u16; 64];
        let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
        if !qt_window_class(&String::from_utf16_lossy(&class[..length.max(0) as usize])) {
            return 1;
        }
        unsafe { *(found as *mut HWND) = window };
        0
    }
    let mut found: HWND = std::ptr::null_mut();
    unsafe { EnumWindows(Some(each), &mut found as *mut HWND as LPARAM) };
    (!found.is_null()).then_some(found)
}

/// Registers `window` with the system. `on_command` is called from a system
/// thread; None when the system would not take it, and Chilpa goes on
/// without.
pub fn start(window: HWND, on_command: impl Fn(Command) + Send + 'static) -> Option<NowPlaying> {
    if window.is_null() {
        return None;
    }
    // A window handle names a window and holds nothing: it crosses as a number.
    let window = window as usize;
    let (tell, told) = channel::<Said>();
    let (started, answer) = sync_channel::<bool>(1);
    std::thread::Builder::new().name("chilpa-media-controls".into()).spawn(move || {
        let config = PlatformConfig { dbus_name: "app.chilpa.Chilpa", display_name: "Chilpa", hwnd: Some(window as HWND) };
        let mut controls = match MediaControls::new(config) {
            Ok(controls) => controls,
            Err(error) => {
                eprintln!("now playing: the system would not take it: {error:?}");
                let _ = started.send(false);
                return;
            }
        };
        let attached = controls.attach(move |event| {
            if let Some(command) = command_of(event) {
                on_command(command);
            }
        });
        if let Err(error) = attached {
            eprintln!("now playing: the commands could not be attached: {error:?}");
            let _ = started.send(false);
            return;
        }
        let _ = started.send(true);
        while let Ok(said) = told.recv() {
            match said {
                Said::Track(track) => {
                    // A cover that cannot be opened stops souvlaki before the
                    // overlay is updated: the track is shown without it then.
                    if controls.set_metadata(shown(&track, track.art_url.as_deref())).is_err() && track.art_url.is_some() {
                        let _ = controls.set_metadata(shown(&track, None));
                    }
                }
                // souvlaki leaves a field it is not given as it was: emptied,
                // the last track's words leave the overlay.
                Said::Clear => {
                    let _ = controls.set_metadata(MediaMetadata { title: Some(""), artist: Some(""), album: Some(""), ..MediaMetadata::default() });
                }
                Said::Playback(status, position) => {
                    let progress = position.map(MediaPosition);
                    let _ = controls.set_playback(match status {
                        Status::Playing => MediaPlayback::Playing { progress },
                        Status::Paused => MediaPlayback::Paused { progress },
                        Status::Stopped => MediaPlayback::Stopped,
                    });
                }
            }
        }
    }).ok()?;
    answer.recv_timeout(Duration::from_secs(5)).unwrap_or(false).then_some(NowPlaying { tell })
}

/// What the overlay shows of `track`, with `cover` or without one.
fn shown<'a>(track: &'a Track, cover: Option<&'a str>) -> MediaMetadata<'a> {
    MediaMetadata { title: Some(&track.title), artist: Some(&track.artist), album: Some(&track.album), cover_url: cover, duration: track.duration }
}

impl NowPlaying {
    /// What plays now.
    pub fn set_track(&mut self, track: &Track) {
        let _ = self.tell.send(Said::Track(track.clone()));
    }

    /// Nothing plays.
    pub fn clear_track(&mut self) {
        let _ = self.tell.send(Said::Clear);
    }

    /// The state and where in the track it is; the system carries on from there.
    pub fn set_playback(&mut self, status: Status, position: Option<Duration>) {
        let _ = self.tell.send(Said::Playback(status, position));
    }
}

/// A cover as souvlaki's Windows arm opens it: `file://` kept, a native path
/// after it (`souvlaki-0.8.3/src/platform/windows/mod.rs:192-203` trims the
/// prefix and opens the rest as a path; QBZ `cover_for_souvlaki`). An address
/// that is not a file is handed on as it is.
pub fn cover(path: &str) -> Option<String> {
    if path.is_empty() {
        None
    } else if path.contains("://") {
        Some(path.to_owned())
    } else {
        Some(format!("file://{}", path.replace('/', "\\")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_on_disk_or_a_share_keeps_the_prefix_and_its_native_path() {
        assert_eq!(cover(r"C:\Users\x\cover.jpg").as_deref(), Some(r"file://C:\Users\x\cover.jpg"));
        assert_eq!(cover("C:/Users/x/cover.jpg").as_deref(), Some(r"file://C:\Users\x\cover.jpg"));
        assert_eq!(cover(r"\\nas\music\a.jpg").as_deref(), Some(r"file://\\nas\music\a.jpg"));
        assert_eq!(cover("https://example.invalid/a.jpg").as_deref(), Some("https://example.invalid/a.jpg"));
        assert_eq!(cover(""), None);
    }

    #[test]
    fn a_seek_key_without_a_distance_moves_five_seconds() {
        assert_eq!(command_of(MediaControlEvent::Seek(SeekDirection::Backward)), Some(Command::SeekBy(-5_000_000)));
        assert_eq!(command_of(MediaControlEvent::Toggle), Some(Command::Toggle));
    }

    #[test]
    fn only_the_qt_top_level_class_is_taken() {
        assert!(qt_window_class("Qt6112QWindowIcon"));
        assert!(!qt_window_class("Qt6112QWindowToolSaveBits"));
        assert!(!qt_window_class("ChilpaTray"));
    }
}
