//! What the play log says, as the screens show it: a period's report, a
//! year's mosaic, the recap, the rankings, the history a page at a time and
//! the same history as a spreadsheet.
//!
//! Everything is read from the library. What a source knows of a listen of
//! its own is asked through `Sources`.

pub mod export;
pub mod mosaic;
pub mod period;
pub mod ranking;
pub mod recap;
pub mod report;
mod tops;

use chilpa_i18n as i18n;

/// A record as the source it was heard from has it now.
#[derive(Clone, Debug, Default)]
pub struct SourceRecord {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub art: String,
}

/// A track as the source it was heard from has it now.
#[derive(Clone, Debug, Default)]
pub struct SourceTrack {
    pub artist: String,
    pub art: String,
}

/// What the sources outside the library know of what was heard in them.
/// `provider` and `plugin` are the two names the log keeps of a source.
pub trait Sources {
    /// The record `reference` names; nothing when it is not at hand.
    fn record(&self, provider: &str, plugin: &str, reference: &str) -> Option<SourceRecord>;
    /// The track `reference` names, with its cover asked for when there is
    /// none yet.
    fn track(&self, provider: &str, plugin: &str, reference: &str) -> Option<SourceTrack>;
}

/// How a month is named in a date of birth; the day and the year are
/// numbers.
pub const MONTHS: [&str; 12] = [
    i18n::mark("Jan"), i18n::mark("Feb"), i18n::mark("Mar"), i18n::mark("Apr"), i18n::mark("May"), i18n::mark("Jun"),
    i18n::mark("Jul"), i18n::mark("Aug"), i18n::mark("Sep"), i18n::mark("Oct"), i18n::mark("Nov"), i18n::mark("Dec"),
];

/// How a month is named in a record's release date.
pub const MONTH_NAMES: [&str; 12] = [
    i18n::mark("January"), i18n::mark("February"), i18n::mark("March"), i18n::mark("April"),
    i18n::mark("May"), i18n::mark("June"), i18n::mark("July"), i18n::mark("August"),
    i18n::mark("September"), i18n::mark("October"), i18n::mark("November"), i18n::mark("December"),
];

#[cfg(test)]
pub(crate) struct NoSources;

#[cfg(test)]
impl Sources for NoSources {
    fn record(&self, _: &str, _: &str, _: &str) -> Option<SourceRecord> { None }
    fn track(&self, _: &str, _: &str, _: &str) -> Option<SourceTrack> { None }
}
