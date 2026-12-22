//! Discord Rich Presence: what plays, as the listener's Discord status,
//! the way Fooyin's Discord plugin shows it (`src/plugins/discord`).
//!
//! This is the thread that keeps Discord told (`presence`): it reads the
//! file's tags, fills in the three track formats, looks for the cover and
//! speaks Discord's local RPC. It knows nothing of the player. The facade
//! decides when it runs, hands it what plays and the settings, and lends it
//! the network and the covers on disk through [`Host`].
//!
//! Chilpa keeps its own Discord application, its icon, its "cover" asset
//! and its button; the behaviour is Fooyin's.

mod artwork;
mod format;
mod ipc;
mod presence;
mod upload;

pub use artwork::Outcome;
pub use format::{Format, Unreadable};
pub use presence::{serve, Message, Options, Playing, Source};
pub use upload::HOURS;

use std::path::Path;

/// What the presence borrows from the application that runs it.
pub trait Host: Send + Sync {
    /// GET requests, with the application's User-Agent and network switches.
    fn http(&self) -> &dyn chilpa_meta::Http;
    /// `Err` when the listener's network switches keep a request from `url`.
    fn allows(&self, url: &str) -> Result<(), String>;
    /// The cover at `path`, decoded within the application's limits and
    /// handed to `use_picture`; `None` when it cannot be read.
    fn with_cover(&self, path: &Path, use_picture: &mut dyn FnMut(image::DynamicImage) -> Option<Vec<u8>>) -> Option<Option<Vec<u8>>>;
}
