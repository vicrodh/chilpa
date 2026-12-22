//! What the metadata editor reads from a file and writes into it.
//!
//! The scan reads through `read`, which keeps what the library stores. This
//! reads one field per thing the editor shows, and writes only what it is
//! told changed: a field nobody touched is not rewritten, because rewriting
//! it is how a date lost its day and three genres became one.

pub mod inspect;
pub(crate) mod advisory;
mod covr;
pub(crate) mod native;
pub mod read;
pub mod write;
mod lease;
pub use lease::WriteLease;

pub use inspect::{inspect, Layer, Layers, Refusal};
pub use read::{identity_snapshot, snapshot, Snapshot};
pub use write::{placed, stage, Change, Cover, FileChanges, Id3Version, Options, Staged, WriteError};
