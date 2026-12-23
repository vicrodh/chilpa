//! What the window says about a set of rules, in the listener's language.

use crate::eval::Emptiness;
use crate::from_refine::FromRefineError;
use crate::model::{Condition, ConditionValue, Definition, Field, LimitKind, MatchMode, Operator, RuleGroup, RuleNode, SortDirection, SortField};
use crate::store::{StoreError, MAX_SMART_PLAYLISTS};
use crate::validate::{ValidationError, MAX_CONDITIONS};
use chilpa_i18n as i18n;

pub(crate) const FIELDS: &[(Field, &str)] = &[
    (Field::Genre, i18n::mark("Genre")), (Field::Artist, i18n::mark("Artist")), (Field::Album, i18n::mark("Album")), (Field::Title, i18n::mark("Title")),
    (Field::Composer, i18n::mark("Composer")), (Field::Label, i18n::mark("Label")), (Field::Tag, i18n::mark("Chilpa tags")), (Field::Year, i18n::mark("Year")),
    (Field::ReleaseType, i18n::mark("Release type")), (Field::TrackRating, i18n::mark("Track rating")), (Field::AlbumRating, i18n::mark("Album rating")),
    (Field::Favorite, i18n::mark("Favorite")), (Field::PlayCount, i18n::mark("Plays")), (Field::LastPlayed, i18n::mark("Last played")), (Field::AddedAt, i18n::mark("Added")),
    (Field::DurationSec, i18n::mark("Duration")), (Field::Bpm, i18n::mark("Tempo (BPM)")), (Field::Quality, i18n::mark("Quality")), (Field::Format, i18n::mark("Format")),
    (Field::BitDepth, i18n::mark("Bit depth")), (Field::SampleRate, i18n::mark("Sample rate")), (Field::Explicit, i18n::mark("Explicit")),
];

pub(crate) const OPERATORS: &[(Operator, &str)] = &[
    (Operator::Is, i18n::mark("is")), (Operator::IsNot, i18n::mark("is not")), (Operator::In, i18n::mark("is any of")), (Operator::NotIn, i18n::mark("is none of")),
    (Operator::Contains, i18n::mark("contains")), (Operator::NotContains, i18n::mark("does not contain")), (Operator::HasWords, i18n::mark("has the words")),
    (Operator::Equal, i18n::mark("is")), (Operator::NotEqual, i18n::mark("is not")), (Operator::GreaterThan, i18n::mark("is more than")),
    (Operator::GreaterOrEqual, i18n::mark("is at least")), (Operator::LessThan, i18n::mark("is less than")), (Operator::LessOrEqual, i18n::mark("is at most")),
    (Operator::Between, i18n::mark("is between")), (Operator::WithinDays, i18n::mark("is in the last")), (Operator::NotWithinDays, i18n::mark("is not in the last")),
    (Operator::Before, i18n::mark("is before")), (Operator::After, i18n::mark("is after")), (Operator::Never, i18n::mark("is never")),
    (Operator::IsTrue, i18n::mark("is yes")), (Operator::IsFalse, i18n::mark("is no")), (Operator::IsEmpty, i18n::mark("is empty")), (Operator::IsNotEmpty, i18n::mark("is not empty")),
];

/// Each order with what its two directions are called.
pub(crate) const SORTS: &[(SortField, &str, &str, &str)] = &[
    (SortField::Artist, i18n::mark("Artist"), i18n::mark("A to Z"), i18n::mark("Z to A")),
    (SortField::Album, i18n::mark("Album"), i18n::mark("A to Z"), i18n::mark("Z to A")),
    (SortField::Title, i18n::mark("Title"), i18n::mark("A to Z"), i18n::mark("Z to A")),
    (SortField::Year, i18n::mark("Year"), i18n::mark("Oldest first"), i18n::mark("Newest first")),
    (SortField::AddedAt, i18n::mark("Added"), i18n::mark("Oldest first"), i18n::mark("Newest first")),
    (SortField::PlayCount, i18n::mark("Plays"), i18n::mark("Least first"), i18n::mark("Most first")),
    (SortField::LastPlayed, i18n::mark("Last played"), i18n::mark("Oldest first"), i18n::mark("Newest first")),
    (SortField::Duration, i18n::mark("Duration"), i18n::mark("Shortest first"), i18n::mark("Longest first")),
    (SortField::TrackRating, i18n::mark("Track rating"), i18n::mark("Lowest first"), i18n::mark("Highest first")),
    (SortField::AlbumRating, i18n::mark("Album rating"), i18n::mark("Lowest first"), i18n::mark("Highest first")),
    (SortField::BitDepth, i18n::mark("Bit depth"), i18n::mark("Lowest first"), i18n::mark("Highest first")),
    (SortField::SampleRate, i18n::mark("Sample rate"), i18n::mark("Lowest first"), i18n::mark("Highest first")),
    (SortField::Bpm, i18n::mark("Tempo (BPM)"), i18n::mark("Slowest first"), i18n::mark("Fastest first")),
    (SortField::Random, i18n::mark("Random"), "", ""),
];

pub(crate) fn field(field: Field) -> String {
    FIELDS.iter().find(|(known, _)| *known == field).map(|(_, name)| i18n::t(name)).unwrap_or_default()
}

pub(crate) fn operator(op: Operator) -> String {
    OPERATORS.iter().find(|(known, _)| *known == op).map(|(_, name)| i18n::t(name)).unwrap_or_default()
}

/// What a value of a closed set is called.
pub(crate) fn choice(field: Field, value: &str) -> String {
    match (field, value) {
        (Field::Quality, "lossy") => i18n::t(i18n::mark("Lossy")),
        (Field::Quality, "cd") => i18n::t(i18n::mark("CD quality")),
        (Field::Quality, "hires") => i18n::t(i18n::mark("Hi-Res")),
        (Field::Quality, "dsd") => "DSD".into(),
        (Field::ReleaseType, "album") => i18n::t(i18n::mark("Album")),
        (Field::ReleaseType, "single") => i18n::t(i18n::mark("Single")),
        (Field::ReleaseType, "ep") => "EP".into(),
        (Field::ReleaseType, "compilation") => i18n::t(i18n::mark("Compilation")),
        (Field::ReleaseType, "live") => i18n::t(i18n::mark("Live")),
        (Field::ReleaseType, "soundtrack") => i18n::t(i18n::mark("Soundtrack")),
        (Field::Explicit, "explicit") => i18n::t(i18n::mark("Explicit")),
        (Field::Explicit, "clean") => i18n::t(i18n::mark("Clean")),
        (Field::Explicit, _) => i18n::t(i18n::mark("Not stated")),
        (Field::Format, "ogg") => "Ogg".into(),
        (Field::Format, "opus") => "Opus".into(),
        (Field::Format, "wavpack") => "WavPack".into(),
        (Field::Format, other) => other.to_uppercase(),
        _ => value.to_string(),
    }
}

fn length(seconds: i64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

fn decimal(n: f64) -> String {
    if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.1}") }
}

fn number(field: Field, op: Operator, n: i64, day: &dyn Fn(i64) -> String) -> String {
    match field {
        _ if matches!(op, Operator::WithinDays | Operator::NotWithinDays) => i18n::tf("{} day", "{} days", n, &[&n.to_string()]),
        Field::LastPlayed | Field::AddedAt => day(n),
        Field::DurationSec => length(n),
        Field::SampleRate => format!("{} kHz", decimal(n as f64 / 1000.0)),
        Field::BitDepth => i18n::t_args(i18n::mark("{} bit"), &[&n.to_string()]),
        Field::TrackRating | Field::AlbumRating => i18n::tf("{} star", "{} stars", n, &[&n.to_string()]),
        _ => n.to_string(),
    }
}

fn value(condition: &Condition, day: &dyn Fn(i64) -> String) -> String {
    let (field, op) = (condition.field, condition.op);
    match &condition.value {
        ConditionValue::None => String::new(),
        ConditionValue::Text(text) => choice(field, text),
        ConditionValue::TextList(list) => list.iter().map(|text| choice(field, text)).collect::<Vec<_>>().join(", "),
        ConditionValue::Int(n) => number(field, op, *n, day),
        ConditionValue::Float(n) => decimal(*n),
        ConditionValue::IntRange(range) => format!("{} – {}", number(field, op, range.from, day), number(field, op, range.to, day)),
        ConditionValue::FloatRange(range) => format!("{} – {}", decimal(range.from), decimal(range.to)),
    }
}

/// One rule in words; `day` writes a moment as a date here.
pub fn rule(node: &RuleNode, day: &dyn Fn(i64) -> String) -> String {
    match node {
        RuleNode::Condition(condition) => format!("{} {} {}", field(condition.field), operator(condition.op), value(condition, day)).trim_end().to_string(),
        RuleNode::Group(group) => {
            let rules = group.rules.iter().map(|inner| rule(inner, day)).collect::<Vec<_>>().join("; ");
            format!("{} ({rules})", mode(group))
        }
    }
}

pub(crate) fn mode(group: &RuleGroup) -> String {
    i18n::t(match group.match_mode {
        MatchMode::All => i18n::mark("All of these"),
        MatchMode::Any => i18n::mark("Any of these"),
        MatchMode::None => i18n::mark("None of these"),
    })
}

/// How the tracks are ordered and where the list stops.
pub fn order_and_limit(definition: &Definition) -> Vec<String> {
    let mut out = Vec::new();
    if let Some((field, name, up, down)) = SORTS.iter().find(|(field, ..)| *field == definition.sort.field) {
        out.push(match (field, definition.sort.direction) {
            (SortField::Random, _) => i18n::t(name),
            (_, SortDirection::Asc) => format!("{}: {}", i18n::t(name), i18n::t(up)),
            (_, SortDirection::Desc) => format!("{}: {}", i18n::t(name), i18n::t(down)),
        });
    }
    if let Some(limit) = definition.limit {
        out.push(match limit.kind {
            LimitKind::Tracks(n) => i18n::tf("Up to {} track", "Up to {} tracks", i64::from(n), &[&n.to_string()]),
            LimitKind::Minutes(n) => i18n::tf("Up to {} minute", "Up to {} minutes", i64::from(n), &[&n.to_string()]),
        });
        if let Some(n) = limit.max_per_artist {
            out.push(i18n::tf("{} per artist", "{} per artist", i64::from(n), &[&n.to_string()]));
        }
    }
    out
}

/// Why nothing came out, for the empty page.
pub fn emptiness(why: &Emptiness, definition: &Definition, day: &dyn Fn(i64) -> String) -> String {
    match why {
        Emptiness::NoTracks => i18n::t(i18n::mark("There are no tracks to choose from: no source with music is on, or none of those chosen here.")),
        Emptiness::NoTempo => i18n::t(i18n::mark("A rule asks for a tempo and no track has been analyzed yet.")),
        Emptiness::Rules(at) => {
            let said = at.iter().filter_map(|i| definition.root.rules.get(*i)).map(|node| rule(node, day)).collect::<Vec<_>>().join("; ");
            i18n::t_args(i18n::mark("No track meets this rule by itself: {}"), &[&said])
        }
        Emptiness::Together => i18n::t(i18n::mark("Each rule finds tracks, but none meets them all together.")),
    }
}

/// Why rules cannot be used, for the editor. What a listener cannot cause
/// from it is said as the rules not being readable.
pub fn invalid(error: &ValidationError) -> String {
    match error {
        ValidationError::InvalidValue { field: about, .. } => i18n::t_args(i18n::mark("Check the value of {}."), &[&field(*about)]),
        ValidationError::TooManyConditions { .. } => i18n::t_args(i18n::mark("A smart playlist takes up to {} rules."), &[&MAX_CONDITIONS.to_string()]),
        ValidationError::TooDeep { .. } => i18n::t(i18n::mark("The groups are nested too deep.")),
        ValidationError::DefinitionTooLarge { .. } => i18n::t(i18n::mark("The rules are too long to keep.")),
        ValidationError::InvalidLimit(_) => i18n::t(i18n::mark("Check the limit.")),
        ValidationError::InvalidSourceScope(_) => i18n::t(i18n::mark("Choose at least one source.")),
        ValidationError::UnsupportedVersion { .. } => i18n::t(i18n::mark("A newer Chilpa wrote these rules, and this one cannot read them.")),
        _ => i18n::t(i18n::mark("The rules cannot be read.")),
    }
}

pub fn store_error(error: &StoreError) -> String {
    match error {
        StoreError::NoName => i18n::t(i18n::mark("a list needs a name")),
        StoreError::Full => i18n::t_args(i18n::mark("There is room for {} smart playlists, and all are taken."), &[&MAX_SMART_PLAYLISTS.to_string()]),
        StoreError::Gone => i18n::t(i18n::mark("that list is gone")),
        StoreError::Invalid(error) => invalid(error),
        StoreError::Library(error) => i18n::t_args(i18n::mark("the list could not be saved: {}"), &[&error.to_string()]),
    }
}

/// Why a Refine query cannot be kept as a smart playlist.
pub fn from_refine(error: &FromRefineError) -> String {
    match error {
        FromRefineError::MatchesNothing => i18n::t(i18n::mark("This query matches nothing, so there is no list to keep.")),
        FromRefineError::Unsupported { field, .. } => i18n::t_args(i18n::mark("A smart playlist has no rule for “{}”."), &[field]),
        FromRefineError::InvalidResult(error) => invalid(error),
    }
}
