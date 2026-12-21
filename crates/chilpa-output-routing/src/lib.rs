//! Per-device output profiles and pure hotplug routing decisions.
//!
//! The rules have no platform code, no clock, and no audio backend
//! dependencies. Callers supply device snapshots, user selections, runtime
//! playback flags, and monotonic millisecond timestamps. `watch` listens to
//! the operating system's device events and only says when they settle; it
//! never lists or opens a device.

mod profile;
mod router;
mod store;
mod watch;

pub use profile::{
    ALLOWED_OPTION_KEYS, OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_FORCE_RATE, OPTION_RESERVE,
    Profile, SAFE_OPTIONS, device_key_from_output_id, is_allowed_option_key, options_for_route,
    sanitize_options,
};
pub use router::{DEFAULT_DEBOUNCE_MS, Decision, Event, RouteContext, Router};
pub use store::{DEFAULT_MAX_FILE_BYTES, DEFAULT_MAX_PROFILES, FILE_NAME, ProfileStore};
pub use watch::Watcher;
