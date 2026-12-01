//! What Chilpa and its ASIO host process say to each other, and what the
//! host does with the music, free of Windows so that it is tested
//! everywhere.
//!
//! The host is a separate program because a driver is a DLL that only loads
//! into a process of its own width, and most ASIO drivers ship for 32 bits.

pub mod asio;
pub mod protocol;
pub mod stream;
