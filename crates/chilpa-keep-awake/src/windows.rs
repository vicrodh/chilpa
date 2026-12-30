//! The execution state belongs to the calling thread, which is the job's own: the request of the
//! thread that keeps playback awake is another one, and Windows adds the two.
use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};

pub(crate) struct Held;
impl Drop for Held {
    // SAFETY: the call takes flags and no pointers.
    fn drop(&mut self) { unsafe { SetThreadExecutionState(ES_CONTINUOUS); } }
}
pub(crate) fn hold(_reason: &str) -> Result<Held, String> {
    // SAFETY: the call takes flags and no pointers.
    if unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) } == 0 { return Err("SetThreadExecutionState failed".into()); }
    Ok(Held)
}
