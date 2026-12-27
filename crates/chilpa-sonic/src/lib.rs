//! What the library sounds like: a pass that has an analyzer listen to the
//! tracks it has not heard yet, the moods worked out of what it heard, and
//! what sounds alike.
//!
//! No Qt and no facade here. The analyzer is a plugin reached through
//! `Analyzer`, and the audio comes from whoever starts the pass, so a test
//! needs neither a plugin nor a sound file.
//!
//! Nothing here writes a playlist, or anything else of the listener's. A mood
//! is worked out and kept beside the analysis; whoever shows it asks for it
//! again when `Progress::Moods` says it is not what it was.
//!
//! Every answer is over a `Library` the caller opens, on a thread that may
//! wait: the largest take a good part of a second on a hundred thousand
//! tracks.

mod alike;
mod analyzer;
mod desk;
#[cfg(test)]
mod fixtures;
mod job;
mod moods;
mod order;
mod standing;
mod turn;

pub use alike::{like, like_seeds, nearest, Alike, Near, Nearest};
pub use analyzer::{readiness, Analyzer, Download, Fault, Readiness};
pub use chilpa_library::store::sonic::pending::Scope;
pub use desk::{Desk, Doing};
pub use job::{Ask, Job, Pace, Progress};
pub use moods::{mood, moods, moods_of, reject, shelves, shuffled, suggestions, undo, Entry, Learned, Mood, MoodCard, Shelf, FEWEST, MOODS};
pub use standing::{forget, progress, space, Standing, State};

/// What an answer fails with: the library's own error.
pub type Result<T> = rusqlite::Result<T>;
