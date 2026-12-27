//! A video cover, decoded on the graphics card by a process of its own. What
//! decoding loads stays loaded until its process ends, so this one ends with
//! the cover. The application runs it with the video as its input, a socket
//! as its output and the card's node as its argument.
#[cfg(all(target_os = "linux", feature = "video"))]
mod decode;
mod pace;

pub use pace::{Pace, Step};

/// Plays the video until the application stops listening.
#[cfg(all(target_os = "linux", feature = "video"))]
pub use decode::play;

/// This build has no decoder: the cover stays still.
#[cfg(not(all(target_os = "linux", feature = "video")))]
pub fn play() -> Option<()> {
    None
}
