//! The session log, what is taken out of it before anyone reads it, and the
//! report a listener shares.
//!
//! A line is cleaned twice: as it enters memory, by the rules of whoever
//! wrote it (`redaction` for Chilpa, `foreign` for a plugin), and as it
//! leaves. Every text that leaves passes `gate` last, whole. No redactor
//! recognizes everything: this is why the text is shown before it is shared.
#[cfg(test)]
#[path = "../tests/battery/mod.rs"]
mod battery;
mod bundle;
pub mod failures;
mod foreign;
mod gate;
mod helper_logs;
pub mod logs;
pub mod plugins;
pub mod redaction;
mod repeat;
mod report;
pub mod rows;
pub mod secrets;
mod shapes;
mod vocabulary;

pub use bundle::bundle;
pub use foreign::{kept_error, text as foreign};
pub use gate::{gate, still_clean};
pub use report::report;
