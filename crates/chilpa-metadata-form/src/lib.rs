//! The form of the metadata editor: its fields, what each accepts, what it
//! holds of the open record or of the discs being joined into one, and what
//! the library is told once a save landed.
//!
//! It reads no file and asks nobody: whoever opens it hands in what the
//! files say, and whoever saves it writes what it holds.

pub mod draft;
pub mod fields;
pub mod joined;
pub mod told;
