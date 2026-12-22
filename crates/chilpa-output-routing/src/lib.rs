//! Per-device output profiles, the physical devices outputs reach, and the
//! hotplug routing rules.
//!
//! The rules have no platform code and no clock: callers hand in each
//! listing as an inventory of devices and the time. `identity` tells which
//! physical device an output reaches; `watch` listens to the operating
//! system's device events and only says when they settle, never listing or
//! opening a device. `session` keeps what the facade composes them with.

mod identity;
mod profile;
mod router;
mod session;
mod store;
mod watch;

pub use identity::{pure_key, routable, stack_of, Identifier, Inventory};
pub use profile::{
    ALLOWED_OPTION_KEYS, OPTION_CHANNEL_MODE, OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_FORCE_RATE, OPTION_HW_VOLUME,
    OPTION_RESERVE, Profile, Route, SAFE_OPTIONS, is_allowed_option_key, options_for_route, sanitize_options,
};
pub use router::{DEFAULT_DEBOUNCE_MS, Decision, RouteContext, Router};
pub use session::{now_ms, Awaiting, Legacy, Mirror, Session, LOCK_KEY, OUTPUT_KEY, REFRESH_DELAY_MS};
pub use store::{DEFAULT_MAX_FILE_BYTES, DEFAULT_MAX_PROFILES, FILE_NAME, ProfileStore};
pub use watch::{StandIn, Watcher};
