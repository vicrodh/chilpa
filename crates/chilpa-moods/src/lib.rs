//! What it is to have Moods on: what the listener chose about it, and the way
//! from off to on, which installs the analyzer plugin, approves it with the
//! listener's word and waits for its models.
//!
//! `Will` is what the listener wants, and the window calls it; `Setup` carries
//! it out, on a thread of its own.
//!
//! No Qt and no facade here. The plugin system is reached through `Host` and
//! the preferences through `Store`, so a test needs neither. Everything that
//! waits, on the network or on the plugin, is called off the window's thread.

#[cfg(test)]
mod fixtures;
mod host;
mod prefs;
mod setup;
mod will;

pub use host::{bytes_under, Fault, Host, Installed};
pub use prefs::{Prefs, Speed, Store, Tracks, ON, SPEED, SUGGEST_TAGS, TRACKS};
pub use setup::{Consent, Setup, State, Why};
pub use will::{Click, Will};
