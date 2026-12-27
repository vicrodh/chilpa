//! What the Tags page offers: moods worth a tag, tracks that sound like a
//! tag, copies of a recording that lack its tag, and records heard lately
//! that have none.
//!
//! No Qt and no facade here. Everything is worked out when it is asked for,
//! and nothing is put on a track until the listener takes it. An idea carries
//! the very tracks it counts, so what is heard, added or turned down is what
//! was shown, whatever the library has come to since.
//!
//! [`page`] reads the library whole and does not write, so a read-only one
//! will do. It is for a thread that may wait, as are [`take`], [`undo`],
//! [`dismiss`] and [`offer_again`], which write.

mod copies;
mod dismiss;
mod heard;
mod idea;
mod page;
mod ready;
mod similar;

pub use chilpa_library::store::tags::{Accepted, HeardAlbum, TagId, TurnedDown};
pub use dismiss::{dismiss, offer_again};
pub use idea::{take, undo, Idea, Reason};
pub use page::{page, state, Given, Page, Section, State};

/// What an answer fails with: the library's own error.
pub type Result<T> = chilpa_sonic::Result<T>;

#[cfg(test)]
mod tests;
