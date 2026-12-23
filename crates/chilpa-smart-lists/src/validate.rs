//! Validation and versioned JSON encoding for smart playlist definitions.

use crate::model::{
    Condition, ConditionValue, Definition, Field, LimitKind, LimitSpec, Operator, RuleGroup,
    RuleNode, SourceScope, CURRENT_VERSION, EXPLICIT_VALUES, FORMATS, QUALITIES, RELEASE_TYPES,
};
use std::fmt;

/// Maximum number of leaf conditions allowed in one definition.
pub const MAX_CONDITIONS: usize = 64;
/// Maximum group nesting depth allowed by the evaluation engine.
pub const MAX_DEPTH: usize = 8;
/// Maximum group nesting depth offered by the visual editor.
pub const MAX_EDITOR_DEPTH: usize = 2;
/// Maximum serialized byte size of a definition JSON document.
pub const MAX_DEFINITION_BYTES: usize = 16 * 1024;
/// Maximum track count cap for a definition limit.
pub const MAX_EVALUATED_TRACKS: u32 = 5_000;
/// Maximum duration cap in minutes (7 days).
pub const MAX_MINUTES: u32 = 10_080;
/// Maximum per-artist cap in a definition limit.
pub const MAX_PER_ARTIST: u32 = 100;

/// Why a smart playlist definition failed parsing or validation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationError {
    DefinitionTooLarge { bytes: usize, max: usize },
    InvalidJson(String),
    MissingVersion,
    UnsupportedVersion { found: u64, supported: u32 },
    TooDeep { depth: usize, max: usize },
    TooManyConditions { count: usize, max: usize },
    InvalidOperator { field: Field, op: Operator },
    InvalidValue { field: Field, op: Operator, reason: String },
    ExactOnlyForGenre(Field),
    InvalidSourceScope(String),
    InvalidLimit(String),
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DefinitionTooLarge { bytes, max } => {
                write!(f, "definition is {bytes} bytes, exceeding the {max}-byte limit")
            }
            Self::InvalidJson(message) => write!(f, "invalid definition JSON: {message}"),
            Self::MissingVersion => write!(f, "definition JSON is missing an integer version field"),
            Self::UnsupportedVersion { found, supported } => {
                write!(f, "unsupported definition version {found}; supported version is {supported}")
            }
            Self::TooDeep { depth, max } => {
                write!(f, "rule tree depth {depth} exceeds the maximum of {max}")
            }
            Self::TooManyConditions { count, max } => {
                write!(f, "rule tree has {count} conditions, exceeding the maximum of {max}")
            }
            Self::InvalidOperator { field, op } => {
                write!(f, "operator `{}` is not valid for field `{}`", op.name(), field.name())
            }
            Self::InvalidValue { field, op, reason } => {
                write!(f, "invalid value for `{}` `{}`: {reason}", field.name(), op.name())
            }
            Self::ExactOnlyForGenre(field) => {
                write!(f, "`exact` is only valid on `genre`, not `{}`", field.name())
            }
            Self::InvalidSourceScope(reason) => write!(f, "invalid source scope: {reason}"),
            Self::InvalidLimit(reason) => write!(f, "invalid limit: {reason}"),
        }
    }
}

impl std::error::Error for ValidationError {}

/// Validates an in-memory definition against all v1 constraints and limits.
pub fn validate(definition: &Definition) -> Result<(), ValidationError> {
    encode_checked(definition).map(|_| ())
}

/// Parses and validates a versioned JSON definition.
pub fn from_json(raw: &str) -> Result<Definition, ValidationError> {
    if raw.len() > MAX_DEFINITION_BYTES {
        return Err(ValidationError::DefinitionTooLarge {
            bytes: raw.len(),
            max: MAX_DEFINITION_BYTES,
        });
    }
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| ValidationError::InvalidJson(error.to_string()))?;
    let object = value
        .as_object()
        .ok_or_else(|| ValidationError::InvalidJson("definition must be a JSON object".into()))?;
    let version_value = object.get("version").ok_or(ValidationError::MissingVersion)?;
    let version = version_value
        .as_u64()
        .ok_or_else(|| ValidationError::InvalidJson("version must be a non-negative integer".into()))?;
    if version != u64::from(CURRENT_VERSION) {
        return Err(ValidationError::UnsupportedVersion {
            found: version,
            supported: CURRENT_VERSION,
        });
    }
    let definition: Definition = serde_json::from_value(value)
        .map_err(|error| ValidationError::InvalidJson(error.to_string()))?;
    validate_structure(&definition)?;
    Ok(definition)
}

/// Validates and serializes a definition as compact JSON.
pub fn to_json(definition: &Definition) -> Result<String, ValidationError> {
    encode_checked(definition)
}

fn encode_checked(definition: &Definition) -> Result<String, ValidationError> {
    validate_structure(definition)?;
    let encoded = serde_json::to_string(definition)
        .map_err(|error| ValidationError::InvalidJson(error.to_string()))?;
    if encoded.len() > MAX_DEFINITION_BYTES {
        return Err(ValidationError::DefinitionTooLarge {
            bytes: encoded.len(),
            max: MAX_DEFINITION_BYTES,
        });
    }
    Ok(encoded)
}

fn validate_structure(definition: &Definition) -> Result<(), ValidationError> {
    if definition.version != CURRENT_VERSION {
        return Err(ValidationError::UnsupportedVersion {
            found: u64::from(definition.version),
            supported: CURRENT_VERSION,
        });
    }
    let mut condition_count = 0usize;
    validate_group(&definition.root, 1, &mut condition_count)?;
    validate_source_scope(&definition.source_scope)?;
    if let Some(limit) = definition.limit {
        validate_limit(limit)?;
    }
    Ok(())
}

fn validate_group(
    group: &RuleGroup,
    depth: usize,
    condition_count: &mut usize,
) -> Result<(), ValidationError> {
    if depth > MAX_DEPTH {
        return Err(ValidationError::TooDeep { depth, max: MAX_DEPTH });
    }
    for node in &group.rules {
        match node {
            RuleNode::Condition(condition) => {
                *condition_count += 1;
                if *condition_count > MAX_CONDITIONS {
                    return Err(ValidationError::TooManyConditions {
                        count: *condition_count,
                        max: MAX_CONDITIONS,
                    });
                }
                validate_condition(condition)?;
            }
            RuleNode::Group(child) => validate_group(child, depth + 1, condition_count)?,
        }
    }
    Ok(())
}

fn validate_source_scope(scope: &SourceScope) -> Result<(), ValidationError> {
    let keys = match scope {
        SourceScope::AllEnabled => return Ok(()),
        SourceScope::Include(keys) | SourceScope::Exclude(keys) => keys,
    };
    if keys.is_empty() {
        return Err(ValidationError::InvalidSourceScope(
            "source list must not be empty".into(),
        ));
    }
    for key in keys {
        if key.chars().any(char::is_control) || key.trim() != key {
            return Err(ValidationError::InvalidSourceScope(format!(
                "source key `{key}` contains invalid whitespace or control characters"
            )));
        }
        let Some((provider, instance)) = key.split_once(':') else {
            return Err(ValidationError::InvalidSourceScope(format!(
                "source key `{key}` must use `provider:instance` format"
            )));
        };
        if provider.is_empty()
            || instance.is_empty()
            || provider.chars().any(char::is_whitespace)
        {
            return Err(ValidationError::InvalidSourceScope(format!(
                "source key `{key}` must have non-empty provider and instance"
            )));
        }
    }
    Ok(())
}

fn validate_limit(limit: LimitSpec) -> Result<(), ValidationError> {
    match limit.kind {
        LimitKind::Tracks(count) if count == 0 || count > MAX_EVALUATED_TRACKS => {
            return Err(ValidationError::InvalidLimit(format!(
                "track limit must be between 1 and {MAX_EVALUATED_TRACKS}"
            )));
        }
        LimitKind::Minutes(minutes) if minutes == 0 || minutes > MAX_MINUTES => {
            return Err(ValidationError::InvalidLimit(format!(
                "minute limit must be between 1 and {MAX_MINUTES}"
            )));
        }
        LimitKind::Tracks(_) | LimitKind::Minutes(_) => {}
    }
    if let Some(max_per_artist) = limit.max_per_artist {
        if max_per_artist == 0 || max_per_artist > MAX_PER_ARTIST {
            return Err(ValidationError::InvalidLimit(format!(
                "max_per_artist must be between 1 and {MAX_PER_ARTIST}"
            )));
        }
    }
    Ok(())
}

fn validate_condition(condition: &Condition) -> Result<(), ValidationError> {
    let field = condition.field;
    let op = condition.op;
    if condition.exact {
        if field != Field::Genre {
            return Err(ValidationError::ExactOnlyForGenre(field));
        }
        if matches!(op, Operator::IsEmpty | Operator::IsNotEmpty) {
            return Err(ValidationError::InvalidValue {
                field,
                op,
                reason: "`exact` does not apply to emptiness operators".into(),
            });
        }
    }
    if !operator_allowed(field, op) {
        return Err(ValidationError::InvalidOperator { field, op });
    }
    validate_value(field, op, &condition.value)
}

pub(crate) fn operator_allowed(field: Field, op: Operator) -> bool {
    use Field as F;
    use Operator as O;
    match field {
        F::Genre | F::Composer | F::Label => matches!(
            op,
            O::Is
                | O::IsNot
                | O::In
                | O::NotIn
                | O::Contains
                | O::NotContains
                | O::IsEmpty
                | O::IsNotEmpty
        ),
        F::Artist => matches!(
            op,
            O::Is | O::IsNot | O::In | O::NotIn | O::Contains | O::NotContains | O::HasWords
        ),
        F::Album => matches!(
            op,
            O::Is | O::IsNot | O::Contains | O::NotContains | O::HasWords | O::IsEmpty | O::IsNotEmpty
        ),
        F::Title => matches!(op, O::Is | O::IsNot | O::Contains | O::NotContains | O::HasWords),
        F::Tag => matches!(
            op,
            O::Is | O::IsNot | O::In | O::NotIn | O::IsEmpty | O::IsNotEmpty
        ),
        F::Year => matches!(
            op,
            O::Equal
                | O::NotEqual
                | O::GreaterThan
                | O::GreaterOrEqual
                | O::LessThan
                | O::LessOrEqual
                | O::Between
                | O::IsEmpty
                | O::IsNotEmpty
        ),
        F::TrackRating | F::AlbumRating => matches!(
            op,
            O::Equal | O::NotEqual | O::GreaterOrEqual | O::LessOrEqual | O::Between
        ),
        F::PlayCount => matches!(
            op,
            O::Equal
                | O::NotEqual
                | O::GreaterThan
                | O::GreaterOrEqual
                | O::LessThan
                | O::LessOrEqual
                | O::Between
        ),
        F::LastPlayed => matches!(
            op,
            O::WithinDays | O::NotWithinDays | O::Before | O::After | O::Between | O::Never
        ),
        F::AddedAt => matches!(
            op,
            O::WithinDays | O::NotWithinDays | O::Before | O::After | O::Between
        ),
        F::Format | F::Quality | F::ReleaseType => {
            matches!(op, O::Is | O::IsNot | O::In | O::NotIn)
        }
        F::BitDepth | F::SampleRate => matches!(
            op,
            O::Equal
                | O::NotEqual
                | O::GreaterThan
                | O::GreaterOrEqual
                | O::LessThan
                | O::LessOrEqual
                | O::Between
                | O::IsEmpty
                | O::IsNotEmpty
        ),
        F::DurationSec => matches!(
            op,
            O::GreaterThan | O::GreaterOrEqual | O::LessThan | O::LessOrEqual | O::Between
        ),
        F::Bpm => matches!(
            op,
            O::GreaterThan
                | O::GreaterOrEqual
                | O::LessThan
                | O::LessOrEqual
                | O::Between
                | O::IsEmpty
                | O::IsNotEmpty
        ),
        F::Favorite => matches!(op, O::IsTrue | O::IsFalse),
        F::Explicit => matches!(op, O::Is),
    }
}

fn validate_value(
    field: Field,
    op: Operator,
    value: &ConditionValue,
) -> Result<(), ValidationError> {
    use Field as F;
    use Operator as O;
    let err = |reason: &str| ValidationError::InvalidValue {
        field,
        op,
        reason: reason.to_string(),
    };

    if matches!(
        op,
        O::IsEmpty | O::IsNotEmpty | O::Never | O::IsTrue | O::IsFalse
    ) {
        return match value {
            ConditionValue::None => Ok(()),
            _ => Err(err("operator does not accept a value")),
        };
    }

    match field {
        F::Genre | F::Artist | F::Album | F::Title | F::Composer | F::Label | F::Tag => {
            match (op, value) {
                (O::Is | O::IsNot | O::Contains | O::NotContains | O::HasWords, ConditionValue::Text(text)) => {
                    validate_text(field, op, text)
                }
                (O::In | O::NotIn, ConditionValue::TextList(list)) => {
                    validate_text_list(field, op, list)
                }
                (O::In | O::NotIn, _) => Err(err("expected a non-empty text list")),
                _ => Err(err("expected a non-empty text value")),
            }
        }
        F::Format => validate_closed_set(field, op, value, FORMATS),
        F::Quality => validate_closed_set(field, op, value, QUALITIES),
        F::ReleaseType => validate_closed_set(field, op, value, RELEASE_TYPES),
        F::Explicit => validate_closed_set(field, op, value, EXPLICIT_VALUES),
        F::Year => match (op, value) {
            (O::Between, ConditionValue::IntRange(range)) => {
                if range.from > range.to {
                    Err(err("range lower bound must not exceed upper bound"))
                } else {
                    Ok(())
                }
            }
            (O::Between, _) => Err(err("expected an integer range")),
            (_, ConditionValue::Int(_)) => Ok(()),
            _ => Err(err("expected an integer year")),
        },
        F::TrackRating | F::AlbumRating => match (op, value) {
            (O::Between, ConditionValue::IntRange(range)) => {
                if !(0..=5).contains(&range.from) || !(0..=5).contains(&range.to) {
                    Err(err("rating bounds must be between 0 and 5"))
                } else if range.from > range.to {
                    Err(err("range lower bound must not exceed upper bound"))
                } else {
                    Ok(())
                }
            }
            (O::Between, _) => Err(err("expected an integer range between 0 and 5")),
            (_, ConditionValue::Int(stars)) if (0..=5).contains(stars) => Ok(()),
            (_, ConditionValue::Int(_)) => Err(err("rating must be between 0 and 5")),
            _ => Err(err("expected an integer rating between 0 and 5")),
        },
        F::PlayCount | F::DurationSec => match (op, value) {
            (O::Between, ConditionValue::IntRange(range)) => {
                if range.from < 0 || range.to < 0 {
                    Err(err("range bounds must be non-negative"))
                } else if range.from > range.to {
                    Err(err("range lower bound must not exceed upper bound"))
                } else {
                    Ok(())
                }
            }
            (O::Between, _) => Err(err("expected a non-negative integer range")),
            (_, ConditionValue::Int(n)) if *n >= 0 => Ok(()),
            (_, ConditionValue::Int(_)) => Err(err("value must be non-negative")),
            _ => Err(err("expected a non-negative integer")),
        },
        F::BitDepth | F::SampleRate => match (op, value) {
            (O::Between, ConditionValue::IntRange(range)) => {
                if range.from <= 0 || range.to <= 0 {
                    Err(err("range bounds must be positive"))
                } else if range.from > range.to {
                    Err(err("range lower bound must not exceed upper bound"))
                } else {
                    Ok(())
                }
            }
            (O::Between, _) => Err(err("expected a positive integer range")),
            (_, ConditionValue::Int(n)) if *n > 0 => Ok(()),
            (_, ConditionValue::Int(_)) => Err(err("value must be positive")),
            _ => Err(err("expected a positive integer")),
        },
        F::LastPlayed | F::AddedAt => match (op, value) {
            (O::WithinDays | O::NotWithinDays, ConditionValue::Int(days)) => {
                if *days < 1 || *days > i64::from(u32::MAX) {
                    Err(err("day window must be at least 1 and fit in u32"))
                } else {
                    Ok(())
                }
            }
            (O::WithinDays | O::NotWithinDays, _) => {
                Err(err("expected a positive integer number of days"))
            }
            (O::Before | O::After, ConditionValue::Int(_)) => Ok(()),
            (O::Before | O::After, _) => Err(err("expected an integer Unix timestamp")),
            (O::Between, ConditionValue::IntRange(range)) => {
                if range.from > range.to {
                    Err(err("range lower bound must not exceed upper bound"))
                } else {
                    Ok(())
                }
            }
            (O::Between, _) => Err(err("expected a Unix timestamp range")),
            _ => Err(err("invalid operator for timestamp field")),
        },
        F::Bpm => match (op, value) {
            (O::Between, ConditionValue::FloatRange(range)) => {
                if !range.from.is_finite() || !range.to.is_finite() {
                    Err(err("BPM bounds must be finite numbers"))
                } else if range.from <= 0.0 || range.to <= 0.0 {
                    Err(err("BPM bounds must be positive"))
                } else if range.from > range.to {
                    Err(err("range lower bound must not exceed upper bound"))
                } else {
                    Ok(())
                }
            }
            (O::Between, _) => Err(err("expected a positive floating-point range")),
            (_, ConditionValue::Float(bpm)) => {
                if !bpm.is_finite() || *bpm <= 0.0 {
                    Err(err("BPM must be a positive finite number"))
                } else {
                    Ok(())
                }
            }
            _ => Err(err("expected a positive floating-point BPM")),
        },
        F::Favorite => Err(err("favorite takes no value")),
    }
}

fn validate_text(field: Field, op: Operator, text: &str) -> Result<(), ValidationError> {
    if text.trim().is_empty() || text.chars().any(char::is_control) {
        return Err(ValidationError::InvalidValue {
            field,
            op,
            reason: "text must be non-empty and contain no control characters".into(),
        });
    }
    Ok(())
}

fn validate_text_list(field: Field, op: Operator, list: &[String]) -> Result<(), ValidationError> {
    if list.is_empty() {
        return Err(ValidationError::InvalidValue {
            field,
            op,
            reason: "list must not be empty".into(),
        });
    }
    for item in list {
        validate_text(field, op, item)?;
    }
    Ok(())
}

fn validate_closed_set(
    field: Field,
    op: Operator,
    value: &ConditionValue,
    allowed: &[&str],
) -> Result<(), ValidationError> {
    let check = |item: &str| {
        if allowed.contains(&item) {
            Ok(())
        } else {
            Err(ValidationError::InvalidValue {
                field,
                op,
                reason: format!("`{item}` is not one of: {}", allowed.join(", ")),
            })
        }
    };
    match (op, value) {
        (Operator::Is | Operator::IsNot, ConditionValue::Text(item)) => check(item),
        (Operator::In | Operator::NotIn, ConditionValue::TextList(list)) => {
            if list.is_empty() {
                return Err(ValidationError::InvalidValue {
                    field,
                    op,
                    reason: "list must not be empty".into(),
                });
            }
            for item in list {
                check(item)?;
            }
            Ok(())
        }
        (Operator::In | Operator::NotIn, _) => Err(ValidationError::InvalidValue {
            field,
            op,
            reason: "expected a non-empty list of allowed values".into(),
        }),
        _ => Err(ValidationError::InvalidValue {
            field,
            op,
            reason: "expected a single allowed value".into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Condition, ConditionValue, FloatRange, IntRange, LimitKind, LimitSpec, MatchMode,
        RuleGroup, RuleNode, SortDirection, SortField, SortSpec, SourceScope, CURRENT_VERSION,
    };

    fn sample_condition() -> RuleNode {
        RuleNode::Condition(Condition::new(
            Field::Genre,
            Operator::Is,
            ConditionValue::Text("Jazz".into()),
        ))
    }

    fn nested_groups(depth: usize) -> RuleGroup {
        let mut group = RuleGroup::all(vec![sample_condition()]);
        for _ in 1..depth {
            group = RuleGroup::all(vec![RuleNode::Group(group)]);
        }
        group
    }

    #[test]
    fn json_roundtrip_preserves_full_definition() {
        let definition = Definition {
            version: CURRENT_VERSION,
            root: RuleGroup {
                match_mode: MatchMode::All,
                rules: vec![
                    RuleNode::Condition(
                        Condition::new(Field::Genre, Operator::Is, ConditionValue::Text("Jazz".into()))
                            .with_exact(true),
                    ),
                    RuleNode::Condition(Condition::new(
                        Field::Year,
                        Operator::Between,
                        ConditionValue::IntRange(IntRange { from: 1955, to: 1965 }),
                    )),
                    RuleNode::Condition(Condition::new(
                        Field::Bpm,
                        Operator::Between,
                        ConditionValue::FloatRange(FloatRange { from: 60.5, to: 110.25 }),
                    )),
                    RuleNode::Condition(Condition::new(
                        Field::Favorite,
                        Operator::IsTrue,
                        ConditionValue::None,
                    )),
                    RuleNode::Group(RuleGroup::any(vec![
                        RuleNode::Condition(Condition::new(
                            Field::Quality,
                            Operator::In,
                            ConditionValue::TextList(vec!["hires".into(), "dsd".into()]),
                        )),
                        RuleNode::Condition(Condition::new(
                            Field::Explicit,
                            Operator::Is,
                            ConditionValue::Text("clean".into()),
                        )),
                    ])),
                ],
            },
            source_scope: SourceScope::Include(vec!["local:default".into()]),
            sort: SortSpec { field: SortField::AddedAt, direction: SortDirection::Desc },
            limit: Some(LimitSpec { kind: LimitKind::Minutes(90), max_per_artist: Some(3) }),
        };

        let encoded = to_json(&definition).expect("valid definition encodes");
        let decoded = from_json(&encoded).expect("encoded definition decodes");
        assert_eq!(decoded, definition);
    }

    #[test]
    fn unknown_version_is_rejected_even_with_future_fields() {
        let future_json = r#"{"version":2,"root":{"match_mode":"all","rules":[]},"future_field":true}"#;
        assert_eq!(
            from_json(future_json),
            Err(ValidationError::UnsupportedVersion { found: 2, supported: CURRENT_VERSION })
        );

        let zero_json = r#"{"version":0,"root":{"match_mode":"all","rules":[]}}"#;
        assert_eq!(
            from_json(zero_json),
            Err(ValidationError::UnsupportedVersion { found: 0, supported: CURRENT_VERSION })
        );

        let mut bad = Definition::v1(RuleGroup::all(vec![]));
        bad.version = 99;
        assert_eq!(
            validate(&bad),
            Err(ValidationError::UnsupportedVersion { found: 99, supported: CURRENT_VERSION })
        );
    }

    #[test]
    fn unknown_fields_in_v1_json_are_rejected() {
        let json = r#"{"version":1,"root":{"match_mode":"all","rules":[]},"extra":1}"#;
        assert!(matches!(from_json(json), Err(ValidationError::InvalidJson(_))));
    }

    #[test]
    fn size_limit_rejects_oversized_json_and_definitions() {
        let oversized_raw = " ".repeat(MAX_DEFINITION_BYTES + 1);
        assert_eq!(
            from_json(&oversized_raw),
            Err(ValidationError::DefinitionTooLarge {
                bytes: MAX_DEFINITION_BYTES + 1,
                max: MAX_DEFINITION_BYTES,
            })
        );

        let huge_text = "a".repeat(MAX_DEFINITION_BYTES);
        let huge_def = Definition::v1(RuleGroup::all(vec![RuleNode::Condition(Condition::new(
            Field::Title,
            Operator::Contains,
            ConditionValue::Text(huge_text),
        ))]));
        assert!(matches!(
            validate(&huge_def),
            Err(ValidationError::DefinitionTooLarge { max, .. }) if max == MAX_DEFINITION_BYTES
        ));
    }

    #[test]
    fn depth_limit_allows_max_and_rejects_deeper_trees() {
        let at_limit = Definition::v1(nested_groups(MAX_DEPTH));
        assert_eq!(validate(&at_limit), Ok(()));

        let too_deep = Definition::v1(nested_groups(MAX_DEPTH + 1));
        assert_eq!(
            validate(&too_deep),
            Err(ValidationError::TooDeep { depth: MAX_DEPTH + 1, max: MAX_DEPTH })
        );
    }

    #[test]
    fn condition_count_limit_allows_max_and_rejects_more() {
        let at_limit = Definition::v1(RuleGroup::all(vec![sample_condition(); MAX_CONDITIONS]));
        assert_eq!(validate(&at_limit), Ok(()));

        let too_many = Definition::v1(RuleGroup::all(vec![sample_condition(); MAX_CONDITIONS + 1]));
        assert_eq!(
            validate(&too_many),
            Err(ValidationError::TooManyConditions {
                count: MAX_CONDITIONS + 1,
                max: MAX_CONDITIONS,
            })
        );
    }

    #[test]
    fn limit_caps_are_enforced() {
        let mut def = Definition::v1(RuleGroup::all(vec![]));

        def.limit = Some(LimitSpec { kind: LimitKind::Tracks(0), max_per_artist: None });
        assert!(matches!(validate(&def), Err(ValidationError::InvalidLimit(_))));

        def.limit = Some(LimitSpec { kind: LimitKind::Tracks(MAX_EVALUATED_TRACKS), max_per_artist: None });
        assert_eq!(validate(&def), Ok(()));

        def.limit = Some(LimitSpec { kind: LimitKind::Tracks(MAX_EVALUATED_TRACKS + 1), max_per_artist: None });
        assert!(matches!(validate(&def), Err(ValidationError::InvalidLimit(_))));

        def.limit = Some(LimitSpec { kind: LimitKind::Minutes(0), max_per_artist: None });
        assert!(matches!(validate(&def), Err(ValidationError::InvalidLimit(_))));

        def.limit = Some(LimitSpec { kind: LimitKind::Minutes(MAX_MINUTES), max_per_artist: None });
        assert_eq!(validate(&def), Ok(()));

        def.limit = Some(LimitSpec { kind: LimitKind::Minutes(MAX_MINUTES + 1), max_per_artist: None });
        assert!(matches!(validate(&def), Err(ValidationError::InvalidLimit(_))));

        def.limit = Some(LimitSpec { kind: LimitKind::Tracks(50), max_per_artist: Some(0) });
        assert!(matches!(validate(&def), Err(ValidationError::InvalidLimit(_))));

        def.limit = Some(LimitSpec { kind: LimitKind::Tracks(50), max_per_artist: Some(MAX_PER_ARTIST) });
        assert_eq!(validate(&def), Ok(()));

        def.limit = Some(LimitSpec { kind: LimitKind::Tracks(50), max_per_artist: Some(MAX_PER_ARTIST + 1) });
        assert!(matches!(validate(&def), Err(ValidationError::InvalidLimit(_))));
    }

    #[test]
    fn field_operator_and_value_constraints_are_enforced() {
        let bad_op = Definition::v1(RuleGroup::all(vec![RuleNode::Condition(Condition::new(
            Field::Artist,
            Operator::IsEmpty,
            ConditionValue::None,
        ))]));
        assert_eq!(
            validate(&bad_op),
            Err(ValidationError::InvalidOperator { field: Field::Artist, op: Operator::IsEmpty })
        );

        let bad_rating = Definition::v1(RuleGroup::all(vec![RuleNode::Condition(Condition::new(
            Field::TrackRating,
            Operator::GreaterOrEqual,
            ConditionValue::Int(6),
        ))]));
        assert!(matches!(validate(&bad_rating), Err(ValidationError::InvalidValue { .. })));

        let bad_range = Definition::v1(RuleGroup::all(vec![RuleNode::Condition(Condition::new(
            Field::Year,
            Operator::Between,
            ConditionValue::IntRange(IntRange { from: 2000, to: 1990 }),
        ))]));
        assert!(matches!(validate(&bad_range), Err(ValidationError::InvalidValue { .. })));

        let bad_format = Definition::v1(RuleGroup::all(vec![RuleNode::Condition(Condition::new(
            Field::Format,
            Operator::Is,
            ConditionValue::Text("wma".into()),
        ))]));
        assert!(matches!(validate(&bad_format), Err(ValidationError::InvalidValue { .. })));

        let bad_exact = Definition::v1(RuleGroup::all(vec![RuleNode::Condition(
            Condition::new(Field::Artist, Operator::Is, ConditionValue::Text("Miles".into()))
                .with_exact(true),
        )]));
        assert_eq!(validate(&bad_exact), Err(ValidationError::ExactOnlyForGenre(Field::Artist)));

        let mut bad_scope = Definition::v1(RuleGroup::all(vec![]));
        bad_scope.source_scope = SourceScope::Include(vec!["missing_colon".into()]);
        assert!(matches!(validate(&bad_scope), Err(ValidationError::InvalidSourceScope(_))));
    }
}
