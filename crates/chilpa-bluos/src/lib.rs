//! BluOS players over their own HTTP interface: who is on the network, what
//! a player is doing, and one track at a time handed over by its address.
//!
//! The commands and answers are those of the BluOS Custom Integration API
//! 1.7. Where this crate leans on behavior that document does not state, the
//! place says so. It knows nothing of queues, files or the rest of Chilpa.
pub mod lsdp;
pub mod search;
pub mod session;
#[cfg(feature = "simulated")]
pub mod simulated;
pub mod track;
pub mod wire;

pub use session::{Handed, Report, Session};
pub use wire::{describe, location, Player, Status, Sync, Word, DEFAULT_PORT};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Nobody answered, or the connection broke.
    Network,
    /// The player answered with this HTTP status.
    Refused(u16),
    /// What answered is not a BluOS player.
    Answer,
    /// The player has no such control, or cannot do it with this track.
    Unsupported,
    /// The player went on to something that was not sent to it.
    Taken,
    /// A player in a fixed pair stopped a WAV track right after it began.
    PairedWav,
    /// The track was accepted and never began.
    Silent,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{self:?}") }
}
impl std::error::Error for Error {}
