//! What it is to have Moods on: what the listener chose about it, and the way
//! from off to on, which installs the analyzer plugin, approves it with the
//! listener's word and waits for its models.
//!
//! `Moods` is what Chilpa holds: the window tells it what the listener does and
//! reads from it what to show, and nothing it does there waits. Behind it,
//! `Will` is what the listener wants and `Setup` carries it out, on a thread of
//! its own; `chilpa-sonic` has the passes that listen to the library.
//!
//! No Qt and no facade here. The plugin system is reached through `Host` and
//! the preferences through `Store`, so a test needs neither. Everything that
//! waits, on the network or on the plugin, is called off the window's thread.

mod board;
mod editor;
mod face;
#[cfg(test)]
mod fixtures;
mod host;
mod pace;
mod prefs;
mod run;
mod settings;
mod setup;
pub mod shelf;
mod will;
mod words;
mod work;

pub use editor::Editor;
pub use face::Face;
pub use host::{bytes_under, Fault, Host, Installed, Word};
pub use pace::Meter;
pub use prefs::{Prefs, Speed, Store, Tracks, OFFERS_TAGS, ON, SPEED, SUGGEST_TAGS, TRACKS};
pub use run::{Moods, Said};
pub use setup::{Consent, Setup, State, Why};
pub use settings::{Item, Kind, FORGET, GROUPS, INFINITE, PROGRESS};
pub use will::{Click, Will};
pub use words::{size, Line, Row};
