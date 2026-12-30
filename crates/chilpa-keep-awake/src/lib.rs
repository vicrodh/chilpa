//! Keeps the computer from sleeping while one long job runs. Playback has its own inhibitor
//! (chilpa-mpris, chilpa-winshell) that a pause releases, so a job never shares it.
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod native;
#[cfg(windows)]
#[path = "windows.rs"]
mod native;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod native {
    // ADR-010 debt: Android has no inhibitor yet.
    pub(crate) struct Held;
    pub(crate) fn hold(_reason: &str) -> Result<Held, String> { Err("this system has no sleep inhibitor yet".into()) }
}

/// The computer stays awake until this is dropped; the screen may still turn off. It belongs to
/// the thread that asked, since Windows ties the request to it. The system also lets go when the
/// process ends, however it ends.
pub struct Awake { _held: Option<native::Held>, _thread: std::marker::PhantomData<*const ()> }

impl Awake {
    /// A system that refuses is written down and the job goes on: it can still finish in time.
    pub fn hold(reason: &str) -> Self {
        let held = native::hold(reason).map_err(|error| eprintln!("chilpa: keep-awake: the computer may sleep during this job: {error}")).ok();
        Self { _held: held, _thread: std::marker::PhantomData }
    }
}
