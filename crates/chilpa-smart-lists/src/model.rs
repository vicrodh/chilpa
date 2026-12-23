//! Versioned rule model (`Definition` v1) for smart playlists.

use serde::{Deserialize, Serialize};

/// Current JSON schema version for smart playlist definitions.
pub const CURRENT_VERSION: u32 = 1;

/// Closed value set for `Field::Format`.
pub const FORMATS: &[&str] = &[
    "flac", "alac", "aac", "mp3", "ogg", "opus", "wav", "aiff", "wavpack", "ape", "dsd",
];

/// Closed value set for `Field::Quality`.
pub const QUALITIES: &[&str] = &["lossy", "cd", "hires", "dsd"];

/// Closed value set for `Field::ReleaseType`.
pub const RELEASE_TYPES: &[&str] = &[
    "album",
    "single",
    "ep",
    "compilation",
    "live",
    "soundtrack",
];

/// Closed value set for `Field::Explicit`.
pub const EXPLICIT_VALUES: &[&str] = &["explicit", "clean", "unknown"];

fn is_false(value: &bool) -> bool {
    !*value
}

/// A versioned smart playlist definition stored as JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub version: u32,
    pub root: RuleGroup,
    #[serde(default)]
    pub source_scope: SourceScope,
    #[serde(default)]
    pub sort: SortSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<LimitSpec>,
}

impl Definition {
    /// Builds a v1 definition with default source scope, default sort, and no limit.
    pub fn v1(root: RuleGroup) -> Self {
        Self {
            version: CURRENT_VERSION,
            root,
            source_scope: SourceScope::default(),
            sort: SortSpec::default(),
            limit: None,
        }
    }

    /// The same without what it asks about stars, for a listener who turned
    /// them off. A group left with nothing goes; what is kept stays whole.
    pub fn without_stars(mut self) -> Self {
        fn drop(rules: &mut Vec<RuleNode>) {
            rules.retain_mut(|rule| match rule {
                RuleNode::Condition(condition) => !condition.field.is_stars(),
                RuleNode::Group(group) => { drop(&mut group.rules); !group.rules.is_empty() }
            });
        }
        drop(&mut self.root.rules);
        if matches!(self.sort.field, SortField::TrackRating | SortField::AlbumRating) { self.sort = SortSpec::default(); }
        self
    }
}

impl Field {
    pub fn is_stars(self) -> bool { matches!(self, Self::TrackRating | Self::AlbumRating) }
}

/// How the entries of a [`RuleGroup`] combine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    #[default]
    All,
    Any,
    /// None of the rules holds. A track a rule cannot decide (no year, no
    /// tempo) does not hold it, so it stays in.
    None,
}

/// A boolean group of rules (`All` = AND, `Any` = OR, `None` = neither).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleGroup {
    pub match_mode: MatchMode,
    pub rules: Vec<RuleNode>,
}

impl RuleGroup {
    pub fn all(rules: Vec<RuleNode>) -> Self {
        Self { match_mode: MatchMode::All, rules }
    }

    pub fn any(rules: Vec<RuleNode>) -> Self {
        Self { match_mode: MatchMode::Any, rules }
    }

    pub fn none(rules: Vec<RuleNode>) -> Self {
        Self { match_mode: MatchMode::None, rules }
    }
}

/// A node in the rule tree: either a leaf condition or a nested group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuleNode {
    Condition(Condition),
    Group(RuleGroup),
}

/// One leaf predicate over a single track field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub field: Field,
    pub op: Operator,
    #[serde(default)]
    pub value: ConditionValue,
    /// When true on `Field::Genre`, disables genre alias expansion.
    #[serde(default, skip_serializing_if = "is_false")]
    pub exact: bool,
}

impl Condition {
    pub fn new(field: Field, op: Operator, value: ConditionValue) -> Self {
        Self { field, op, value, exact: false }
    }

    pub fn with_exact(mut self, exact: bool) -> Self {
        self.exact = exact;
        self
    }
}

/// Track and record fields allowed in smart playlist rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Genre,
    Artist,
    Album,
    Title,
    Composer,
    Label,
    Tag,
    Year,
    TrackRating,
    AlbumRating,
    PlayCount,
    LastPlayed,
    AddedAt,
    Format,
    Quality,
    BitDepth,
    SampleRate,
    DurationSec,
    Bpm,
    ReleaseType,
    Favorite,
    Explicit,
}

impl Field {
    pub const fn name(self) -> &'static str {
        match self {
            Field::Genre => "genre",
            Field::Artist => "artist",
            Field::Album => "album",
            Field::Title => "title",
            Field::Composer => "composer",
            Field::Label => "label",
            Field::Tag => "tag",
            Field::Year => "year",
            Field::TrackRating => "track_rating",
            Field::AlbumRating => "album_rating",
            Field::PlayCount => "play_count",
            Field::LastPlayed => "last_played",
            Field::AddedAt => "added_at",
            Field::Format => "format",
            Field::Quality => "quality",
            Field::BitDepth => "bit_depth",
            Field::SampleRate => "sample_rate",
            Field::DurationSec => "duration_sec",
            Field::Bpm => "bpm",
            Field::ReleaseType => "release_type",
            Field::Favorite => "favorite",
            Field::Explicit => "explicit",
        }
    }
}

/// Comparison operators allowed in smart playlist conditions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    Is,
    IsNot,
    In,
    NotIn,
    /// The text holds these letters anywhere, accents and case aside.
    Contains,
    NotContains,
    /// Every word given starts a word of the text, as the search box reads it.
    HasWords,
    IsEmpty,
    IsNotEmpty,
    #[serde(rename = "eq")]
    Equal,
    #[serde(rename = "neq")]
    NotEqual,
    #[serde(rename = "gt")]
    GreaterThan,
    #[serde(rename = "gte")]
    GreaterOrEqual,
    #[serde(rename = "lt")]
    LessThan,
    #[serde(rename = "lte")]
    LessOrEqual,
    Between,
    WithinDays,
    NotWithinDays,
    /// Strictly before the Unix timestamp (`< ts`).
    Before,
    /// Strictly after the Unix timestamp (`> ts`).
    After,
    Never,
    IsTrue,
    IsFalse,
}

impl Operator {
    pub const fn name(self) -> &'static str {
        match self {
            Operator::Is => "is",
            Operator::IsNot => "is_not",
            Operator::In => "in",
            Operator::NotIn => "not_in",
            Operator::Contains => "contains",
            Operator::NotContains => "not_contains",
            Operator::HasWords => "has_words",
            Operator::IsEmpty => "is_empty",
            Operator::IsNotEmpty => "is_not_empty",
            Operator::Equal => "eq",
            Operator::NotEqual => "neq",
            Operator::GreaterThan => "gt",
            Operator::GreaterOrEqual => "gte",
            Operator::LessThan => "lt",
            Operator::LessOrEqual => "lte",
            Operator::Between => "between",
            Operator::WithinDays => "within_days",
            Operator::NotWithinDays => "not_within_days",
            Operator::Before => "before",
            Operator::After => "after",
            Operator::Never => "never",
            Operator::IsTrue => "is_true",
            Operator::IsFalse => "is_false",
        }
    }
}

/// Typed value payload for a [`Condition`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum ConditionValue {
    #[default]
    None,
    Text(String),
    TextList(Vec<String>),
    Int(i64),
    IntRange(IntRange),
    Float(f64),
    FloatRange(FloatRange),
}

/// Inclusive integer range (`from <= to`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntRange {
    pub from: i64,
    pub to: i64,
}

/// Inclusive floating-point range (`from <= to`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloatRange {
    pub from: f64,
    pub to: f64,
}

/// Which enabled sources a smart playlist draws tracks from (`"provider:instance"` keys).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceScope {
    #[default]
    AllEnabled,
    Include(Vec<String>),
    Exclude(Vec<String>),
}

/// Sort key for smart playlist evaluation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortField {
    #[default]
    Artist,
    Album,
    Title,
    Year,
    AddedAt,
    PlayCount,
    LastPlayed,
    Duration,
    TrackRating,
    AlbumRating,
    BitDepth,
    SampleRate,
    Bpm,
    Random,
}

/// Sort direction (`Asc` or `Desc`; ignored when `SortField::Random`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

/// Ordering specification for a smart playlist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SortSpec {
    pub field: SortField,
    #[serde(default)]
    pub direction: SortDirection,
}

/// Kind of evaluation cap applied to a smart playlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum LimitKind {
    Tracks(u32),
    Minutes(u32),
}

/// Evaluation limit and optional per-artist cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitSpec {
    pub kind: LimitKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_per_artist: Option<u32>,
}
