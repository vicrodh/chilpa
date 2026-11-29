//! Keeps Windows from sleeping while a track plays (QBZ
//! `qbz-media-controls/src/platform.rs:22-112`).
//!
//! `SetThreadExecutionState` sets the state of the calling thread, and
//! Windows drops every request a thread made when that thread ends. So one
//! thread that lives as long as Chilpa owns it, and callers only send it
//! whether something plays.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

fn worker() -> &'static Mutex<Sender<bool>> {
    static TX: OnceLock<Mutex<Sender<bool>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<bool>();
        let _ = std::thread::Builder::new().name("chilpa-keep-awake".into()).spawn(move || {
            use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
            let mut held = false;
            while let Ok(playing) = rx.recv() {
                if playing == held {
                    continue;
                }
                // The machine stays awake, not the screen. No away mode: that
                // is for media-centre appliances and it suppresses the sleep
                // the user asked for.
                let flags = if playing { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
                // It returns the previous state, or zero when it failed. A
                // failure leaves `held` as it was, so a failed release is
                // tried again on the next message instead of never.
                if unsafe { SetThreadExecutionState(flags) } == 0 {
                    eprintln!("chilpa: keep-awake: SetThreadExecutionState failed; the state is unchanged");
                    continue;
                }
                held = playing;
            }
        });
        Mutex::new(tx)
    })
}

/// Holds the machine awake while `playing`, and lets it sleep again after.
/// Repeating the same value costs a message and nothing else.
pub fn set_playing(playing: bool) {
    let _ = worker().lock().unwrap_or_else(|error| error.into_inner()).send(playing);
}
