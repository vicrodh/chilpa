//! Themes that come and go as files, and the ones a person likes best.
//!
//! [`file`] is the JSON a theme is exported to and imported from, [`names`]
//! the rule that keeps a file from taking the name of a theme of Chilpa,
//! [`library`] the themes imported, one file each, and [`favorites`] the
//! themes the list shows first. What a theme looks like is `chilpa-theme`'s;
//! which one is on, and which names are Chilpa's, the facade says.

pub mod favorites;
pub mod file;
pub mod library;
pub mod names;

pub use file::ThemeFile;
pub use library::{Kept, Library};
