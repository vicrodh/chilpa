//! Per-device output profiles and pure hotplug routing decisions.
//!
//! This crate has no platform code, no OS watchers, no clock, and no audio
//! backend dependencies. Callers supply device snapshots, user selections,
//! runtime playback flags, and monotonic millisecond timestamps.

mod profile;
mod router;
mod store;

pub use profile::{
    ALLOWED_OPTION_KEYS, OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_FORCE_RATE, OPTION_RESERVE,
    Profile, device_key_from_output_id, is_allowed_option_key, sanitize_options,
};
pub use router::{DEFAULT_DEBOUNCE_MS, Decision, Event, RouteContext, Router};
pub use store::{DEFAULT_MAX_FILE_BYTES, DEFAULT_MAX_PROFILES, FILE_NAME, ProfileStore};
