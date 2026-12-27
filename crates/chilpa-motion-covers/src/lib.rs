//! A record's moving cover, made cheap to show.
//!
//! It never stands in for the cover: that one stays where it is, and this
//! finds what moves beside it. An animated picture is decoded once, away from
//! the window, into small frames kept on disk; showing it is reading them one
//! at a time. A video is only told apart, for the hardware to decode.
mod convert;
mod count;
mod cover;
#[cfg_attr(not(target_os = "linux"), path = "no_film.rs")]
mod film;
#[cfg(all(test, target_os = "linux"))]
mod film_tests;
mod find;
mod kept;
mod mp4;
mod places;
mod reel;
mod strip;
pub mod tape;
#[cfg(test)]
mod tape_tests;
#[cfg(test)]
mod tests;
#[cfg(target_os = "linux")]
pub mod wire;

pub use cover::{FilmCover, MovingCover};
pub use film::{Film, Picture};
pub use find::{is_silent_video, pictures, video};
pub use kept::Kept;
pub use places::places;
pub use reel::{Frame, Reel};
pub use strip::Strip;

/// The largest animated picture read.
pub const MAX_FILE: u64 = 64 * 1024 * 1024;
/// Frames past which a picture is not a cover but a film.
pub const MAX_FRAMES: usize = 2_400;
/// The longest edge of an animated picture.
pub const MAX_EDGE: u32 = 2_048;
/// Pixels decoded for one cover: some forty seconds of one core at most.
pub const MAX_PIXELS: u64 = 1_000_000_000;
/// The side of the largest frame kept.
pub const MAX_SIDE: u32 = 1_024;
/// What the frames of one cover may take on disk: a long one is kept
/// smaller, so that it fits.
pub const MAX_STRIP: u64 = 256 * 1024 * 1024;
/// The longest edge of a video, the most that hardware decodes everywhere.
pub const MAX_VIDEO_EDGE: u32 = 4_096;

/// Asked between two steps of anything long; `false` leaves it there.
pub type GoOn<'a> = &'a dyn Fn() -> bool;
