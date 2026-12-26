//! What the library sounds like: a pass that has an analyzer listen to the
//! tracks it has not heard yet, and the lists that come of it.
//!
//! No Qt and no facade here. The analyzer is a plugin reached through
//! `Analyzer`, and the audio comes from whoever starts the pass, so a test
//! needs neither a plugin nor a sound file.

mod analyzer;
mod job;
mod moods;

pub use analyzer::{Analyzer, Fault};
pub use job::{Job, Progress};
pub use moods::{rebuild, Rebuilt};
