//! Conversion from Refine query AST (`chilpa_library::store::query::Node`)
//! into smart playlist rule groups.
//!
//! Refine types live in `crates/chilpa-library/src/store/query/mod.rs:32-113`
//! (`Field`, `Values`, `Node`). Cases that `Definition` v1 cannot express
//! without silent loss return [`FromRefineError`].

use crate::model::{
    Condition, ConditionValue, Definition, Field, IntRange, Operator, RuleGroup, RuleNode,
    QUALITIES,
};
use crate::validate::{validate, ValidationError};
use chilpa_library::release_kind;
use chilpa_library::store::query::{Field as RefineField, Node, Values};
use std::fmt;

const SECONDS_PER_DAY: i64 = 86_400;

/// Why a Refine expression cannot be converted into a v1 smart playlist rule tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromRefineError {
    /// Negated compound group such as `-(a b)` or `-(a | b)`.
    NegatedGroup,
    /// An empty `Any` group (matches nothing in Refine, whereas an empty rule
    /// group matches the whole library in smart playlists).
    EmptyAnyGroup,
    /// A specific field/value or negated condition cannot be represented faithfully.
    UnsupportedCondition { field: &'static str, reason: String },
    /// The resulting rule tree violates smart playlist validation limits.
    InvalidResult(ValidationError),
}

impl fmt::Display for FromRefineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegatedGroup => {
                write!(f, "negated groups like `-(a b)` or `-(a | b)` cannot be expressed in smart playlist rules")
            }
            Self::EmptyAnyGroup => {
                write!(f, "an empty OR group matches nothing and cannot be converted into a smart playlist")
            }
            Self::UnsupportedCondition { field, reason } => {
                write!(f, "Refine condition on `{field}` cannot be expressed: {reason}")
            }
            Self::InvalidResult(error) => write!(f, "converted smart playlist is invalid: {error}"),
        }
    }
}

impl std::error::Error for FromRefineError {}

/// Translates a Refine [`Node`] into a validated smart playlist [`RuleGroup`].
pub fn from_refine_node(node: &Node) -> Result<RuleGroup, FromRefineError> {
    let definition = definition_from_refine_node(node)?;
    Ok(definition.root)
}

/// Translates a Refine [`Node`] into a validated v1 [`Definition`].
pub fn definition_from_refine_node(node: &Node) -> Result<Definition, FromRefineError> {
    let simplified = node.ungrouped();
    let root = match &simplified {
        Node::All(nodes) => RuleGroup::all(convert_children(nodes)?),
        Node::Any(nodes) => {
            if nodes.is_empty() {
                return Err(FromRefineError::EmptyAnyGroup);
            }
            RuleGroup::any(convert_children(nodes)?)
        }
        other => match convert_node(other)? {
            RuleNode::Group(group) => group,
            leaf => RuleGroup::all(vec![leaf]),
        },
    };
    let definition = Definition::v1(root);
    validate(&definition).map_err(FromRefineError::InvalidResult)?;
    Ok(definition)
}

fn convert_children(nodes: &[Node]) -> Result<Vec<RuleNode>, FromRefineError> {
    nodes.iter().map(convert_node).collect()
}

fn convert_node(node: &Node) -> Result<RuleNode, FromRefineError> {
    match node {
        Node::Group(inner) => convert_node(inner),
        Node::All(nodes) => Ok(RuleNode::Group(RuleGroup::all(convert_children(nodes)?))),
        Node::Any(nodes) => {
            if nodes.is_empty() {
                return Err(FromRefineError::EmptyAnyGroup);
            }
            Ok(RuleNode::Group(RuleGroup::any(convert_children(nodes)?)))
        }
        Node::Not(inner) => convert_negated(inner),
        Node::Is(field, values) => convert_leaf(*field, values, false),
    }
}

fn convert_negated(inner: &Node) -> Result<RuleNode, FromRefineError> {
    match inner {
        Node::Group(node) => convert_negated(node),
        Node::Not(node) => convert_node(node),
        Node::All(_) | Node::Any(_) => Err(FromRefineError::NegatedGroup),
        Node::Is(field, values) => convert_leaf(*field, values, true),
    }
}

fn field_label(field: RefineField) -> &'static str {
    match field {
        RefineField::Text => "text",
        other => other.name(),
    }
}

fn unsupported(field: RefineField, reason: impl Into<String>) -> FromRefineError {
    FromRefineError::UnsupportedCondition {
        field: field_label(field),
        reason: reason.into(),
    }
}

fn convert_leaf(
    field: RefineField,
    values: &Values,
    negated: bool,
) -> Result<RuleNode, FromRefineError> {
    match field {
        RefineField::Genre | RefineField::ExactGenre => {
            let exact = field == RefineField::ExactGenre;
            convert_named_field(field, Field::Genre, values, negated, true, exact)
        }
        RefineField::Label => convert_named_field(field, Field::Label, values, negated, true, false),
        RefineField::Composer => {
            convert_named_field(field, Field::Composer, values, negated, true, false)
        }
        RefineField::Tag => convert_named_field(field, Field::Tag, values, negated, true, false),
        RefineField::Artist => {
            convert_named_field(field, Field::Artist, values, negated, false, false)
        }
        RefineField::Type => convert_release_type(values, negated),
        RefineField::Quality => convert_quality(values, negated),
        RefineField::Album => convert_album(values, negated),
        RefineField::Title => convert_title(values, negated),
        RefineField::Text | RefineField::Words => convert_free_text(field, values, negated),
        RefineField::Year => convert_year(values, negated),
        RefineField::Rating => convert_rating(values, negated),
        RefineField::Plays => convert_plays(values, negated),
        RefineField::Bits => convert_positive_int(field, Field::BitDepth, values, negated),
        RefineField::Rate => convert_positive_int(field, Field::SampleRate, values, negated),
        RefineField::Added => convert_added(values, negated),
    }
}

fn clean_strings(
    field: RefineField,
    items: &[String],
) -> Result<Vec<String>, FromRefineError> {
    let cleaned: Vec<String> = items
        .iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect();
    if cleaned.is_empty() {
        return Err(unsupported(field, "condition has no values"));
    }
    Ok(cleaned)
}

fn convert_named_field(
    refine_field: RefineField,
    target: Field,
    values: &Values,
    negated: bool,
    allow_missing: bool,
    exact: bool,
) -> Result<RuleNode, FromRefineError> {
    match values {
        Values::Any(list) => {
            let list = clean_strings(refine_field, list)?;
            let condition = if list.len() == 1 {
                let op = if negated { Operator::IsNot } else { Operator::Is };
                Condition::new(target, op, ConditionValue::Text(list[0].clone()))
            } else {
                let op = if negated { Operator::NotIn } else { Operator::In };
                Condition::new(target, op, ConditionValue::TextList(list))
            };
            Ok(RuleNode::Condition(condition.with_exact(exact)))
        }
        Values::Missing if allow_missing => {
            let op = if negated { Operator::IsNotEmpty } else { Operator::IsEmpty };
            Ok(RuleNode::Condition(Condition::new(
                target,
                op,
                ConditionValue::None,
            )))
        }
        Values::Missing => Err(unsupported(
            refine_field,
            "missing-value check is not supported for this field",
        )),
        _ => Err(unsupported(refine_field, "value form is not supported for this field")),
    }
}

fn convert_release_type(values: &Values, negated: bool) -> Result<RuleNode, FromRefineError> {
    let Values::Any(list) = values else {
        return Err(unsupported(RefineField::Type, "release type requires named values"));
    };
    let list = clean_strings(RefineField::Type, list)?;
    let mut normalized = Vec::with_capacity(list.len());
    for item in &list {
        let canonical = release_kind::normalize(item).ok_or_else(|| {
            unsupported(RefineField::Type, format!("unknown release type `{item}`"))
        })?;
        normalized.push(canonical.to_string());
    }
    Ok(text_or_list_condition(Field::ReleaseType, normalized, negated))
}

fn convert_quality(values: &Values, negated: bool) -> Result<RuleNode, FromRefineError> {
    let Values::Any(list) = values else {
        return Err(unsupported(RefineField::Quality, "quality requires named values"));
    };
    let list = clean_strings(RefineField::Quality, list)?;
    let mut normalized = Vec::with_capacity(list.len());
    for item in &list {
        let lower = item.to_ascii_lowercase();
        if !QUALITIES.contains(&lower.as_str()) {
            return Err(unsupported(
                RefineField::Quality,
                format!("unknown quality tier `{item}`"),
            ));
        }
        normalized.push(lower);
    }
    Ok(text_or_list_condition(Field::Quality, normalized, negated))
}

fn text_or_list_condition(field: Field, list: Vec<String>, negated: bool) -> RuleNode {
    if list.len() == 1 {
        let op = if negated { Operator::IsNot } else { Operator::Is };
        RuleNode::Condition(Condition::new(
            field,
            op,
            ConditionValue::Text(list.into_iter().next().expect("one")),
        ))
    } else {
        let op = if negated { Operator::NotIn } else { Operator::In };
        RuleNode::Condition(Condition::new(field, op, ConditionValue::TextList(list)))
    }
}

fn convert_album(values: &Values, negated: bool) -> Result<RuleNode, FromRefineError> {
    let Values::Any(list) = values else {
        return Err(unsupported(RefineField::Album, "album requires text values"));
    };
    let list = clean_strings(RefineField::Album, list)?;
    let op = if negated { Operator::NotContains } else { Operator::Contains };
    let nodes: Vec<RuleNode> = list
        .into_iter()
        .map(|text| RuleNode::Condition(Condition::new(Field::Album, op, ConditionValue::Text(text))))
        .collect();
    if nodes.len() == 1 {
        Ok(nodes.into_iter().next().expect("one"))
    } else if negated {
        Ok(RuleNode::Group(RuleGroup::all(nodes)))
    } else {
        Ok(RuleNode::Group(RuleGroup::any(nodes)))
    }
}

fn convert_title(values: &Values, negated: bool) -> Result<RuleNode, FromRefineError> {
    let Values::Any(words) = values else {
        return Err(unsupported(RefineField::Title, "title requires text values"));
    };
    let words = clean_strings(RefineField::Title, words)?;
    let op = if negated { Operator::NotContains } else { Operator::Contains };
    let nodes: Vec<RuleNode> = words
        .into_iter()
        .map(|word| RuleNode::Condition(Condition::new(Field::Title, op, ConditionValue::Text(word))))
        .collect();
    if nodes.len() == 1 {
        Ok(nodes.into_iter().next().expect("one"))
    } else if negated {
        Ok(RuleNode::Group(RuleGroup::any(nodes)))
    } else {
        Ok(RuleNode::Group(RuleGroup::all(nodes)))
    }
}

fn convert_free_text(
    refine_field: RefineField,
    values: &Values,
    negated: bool,
) -> Result<RuleNode, FromRefineError> {
    let Values::Any(words) = values else {
        return Err(unsupported(refine_field, "free-text search requires words"));
    };
    let words = clean_strings(refine_field, words)?;
    let op = if negated { Operator::NotContains } else { Operator::Contains };
    let mut expanded = Vec::with_capacity(words.len());
    for word in words {
        let fields = vec![
            RuleNode::Condition(Condition::new(Field::Title, op, ConditionValue::Text(word.clone()))),
            RuleNode::Condition(Condition::new(Field::Artist, op, ConditionValue::Text(word.clone()))),
            RuleNode::Condition(Condition::new(Field::Album, op, ConditionValue::Text(word))),
        ];
        let group = if negated {
            RuleGroup::all(fields)
        } else {
            RuleGroup::any(fields)
        };
        expanded.push(RuleNode::Group(group));
    }
    if expanded.len() == 1 {
        Ok(expanded.into_iter().next().expect("one"))
    } else if negated {
        Ok(RuleNode::Group(RuleGroup::any(expanded)))
    } else {
        Ok(RuleNode::Group(RuleGroup::all(expanded)))
    }
}

fn parse_ints(field: RefineField, list: &[String]) -> Result<Vec<i64>, FromRefineError> {
    if list.is_empty() {
        return Err(unsupported(field, "condition has no numbers"));
    }
    list.iter()
        .map(|raw| {
            raw.trim()
                .parse::<i64>()
                .map_err(|_| unsupported(field, format!("`{raw}` is not a valid integer")))
        })
        .collect()
}

fn int_set_node(target: Field, numbers: Vec<i64>, negated: bool) -> RuleNode {
    let op = if negated { Operator::NotEqual } else { Operator::Equal };
    let nodes: Vec<RuleNode> = numbers
        .into_iter()
        .map(|n| RuleNode::Condition(Condition::new(target, op, ConditionValue::Int(n))))
        .collect();
    if nodes.len() == 1 {
        nodes.into_iter().next().expect("one")
    } else if negated {
        RuleNode::Group(RuleGroup::all(nodes))
    } else {
        RuleNode::Group(RuleGroup::any(nodes))
    }
}

fn check_range(
    field: RefineField,
    from: Option<i64>,
    to: Option<i64>,
) -> Result<(), FromRefineError> {
    if from.is_none() && to.is_none() {
        return Err(unsupported(field, "unbounded range has no smart playlist operator"));
    }
    if from.zip(to).is_some_and(|(a, b)| a > b) {
        return Err(unsupported(field, "range lower bound exceeds upper bound"));
    }
    Ok(())
}

fn convert_year(values: &Values, negated: bool) -> Result<RuleNode, FromRefineError> {
    match values {
        Values::Missing => {
            let op = if negated { Operator::IsNotEmpty } else { Operator::IsEmpty };
            Ok(RuleNode::Condition(Condition::new(
                Field::Year,
                op,
                ConditionValue::None,
            )))
        }
        Values::Any(list) => {
            let years = parse_ints(RefineField::Year, list)?;
            Ok(int_set_node(Field::Year, years, negated))
        }
        Values::Range(from, to) => {
            check_range(RefineField::Year, *from, *to)?;
            if !negated {
                Ok(positive_int_range(Field::Year, *from, *to))
            } else {
                let mut branches = Vec::new();
                if let Some(a) = from {
                    branches.push(RuleNode::Condition(Condition::new(
                        Field::Year,
                        Operator::LessThan,
                        ConditionValue::Int(*a),
                    )));
                }
                if let Some(b) = to {
                    branches.push(RuleNode::Condition(Condition::new(
                        Field::Year,
                        Operator::GreaterThan,
                        ConditionValue::Int(*b),
                    )));
                }
                Ok(collapse_any(branches))
            }
        }
        _ => Err(unsupported(RefineField::Year, "unsupported year value form")),
    }
}

fn convert_rating(values: &Values, negated: bool) -> Result<RuleNode, FromRefineError> {
    match values {
        Values::Any(list) => {
            let stars = parse_ints(RefineField::Rating, list)?;
            if stars.iter().any(|s| !(0..=5).contains(s)) {
                return Err(unsupported(RefineField::Rating, "rating must be between 0 and 5"));
            }
            Ok(int_set_node(Field::AlbumRating, stars, negated))
        }
        Values::Range(from, to) => {
            check_range(RefineField::Rating, *from, *to)?;
            if from.iter().chain(to.iter()).any(|s| !(0..=5).contains(s)) {
                return Err(unsupported(RefineField::Rating, "rating bounds must be between 0 and 5"));
            }
            if !negated {
                Ok(positive_int_range(Field::AlbumRating, *from, *to))
            } else {
                let low = from.unwrap_or(0);
                let high = to.unwrap_or(5);
                let mut branches = Vec::new();
                if low > 0 {
                    branches.push(RuleNode::Condition(Condition::new(
                        Field::AlbumRating,
                        Operator::LessOrEqual,
                        ConditionValue::Int(low - 1),
                    )));
                }
                if high < 5 {
                    branches.push(RuleNode::Condition(Condition::new(
                        Field::AlbumRating,
                        Operator::GreaterOrEqual,
                        ConditionValue::Int(high + 1),
                    )));
                }
                if branches.is_empty() {
                    return Err(unsupported(
                        RefineField::Rating,
                        "negating the full rating range 0..=5 matches nothing",
                    ));
                }
                Ok(collapse_any(branches))
            }
        }
        _ => Err(unsupported(RefineField::Rating, "unsupported rating value form")),
    }
}

fn convert_plays(values: &Values, negated: bool) -> Result<RuleNode, FromRefineError> {
    match values {
        Values::Any(list) => {
            let counts = parse_ints(RefineField::Plays, list)?;
            if counts.iter().any(|n| *n < 0) {
                return Err(unsupported(RefineField::Plays, "play counts must be non-negative"));
            }
            Ok(int_set_node(Field::PlayCount, counts, negated))
        }
        Values::Range(from, to) => {
            check_range(RefineField::Plays, *from, *to)?;
            if from.iter().chain(to.iter()).any(|n| *n < 0) {
                return Err(unsupported(RefineField::Plays, "play count bounds must be non-negative"));
            }
            if !negated {
                Ok(positive_int_range(Field::PlayCount, *from, *to))
            } else {
                let mut branches = Vec::new();
                if let Some(a) = from.filter(|a| *a > 0) {
                    branches.push(RuleNode::Condition(Condition::new(
                        Field::PlayCount,
                        Operator::LessThan,
                        ConditionValue::Int(a),
                    )));
                }
                if let Some(b) = to {
                    branches.push(RuleNode::Condition(Condition::new(
                        Field::PlayCount,
                        Operator::GreaterThan,
                        ConditionValue::Int(*b),
                    )));
                }
                if branches.is_empty() {
                    return Err(unsupported(
                        RefineField::Plays,
                        "negating all non-negative play counts matches nothing",
                    ));
                }
                Ok(collapse_any(branches))
            }
        }
        _ => Err(unsupported(RefineField::Plays, "unsupported play count value form")),
    }
}

fn convert_positive_int(
    refine_field: RefineField,
    target: Field,
    values: &Values,
    negated: bool,
) -> Result<RuleNode, FromRefineError> {
    match values {
        Values::Missing => {
            if negated {
                Err(unsupported(
                    refine_field,
                    "negated missing-value check is not supported for this field",
                ))
            } else {
                Ok(RuleNode::Condition(Condition::new(
                    target,
                    Operator::IsEmpty,
                    ConditionValue::None,
                )))
            }
        }
        Values::Any(list) => {
            let numbers = parse_ints(refine_field, list)?;
            if numbers.iter().any(|n| *n <= 0) {
                return Err(unsupported(refine_field, "values must be positive integers"));
            }
            Ok(int_set_node(target, numbers, negated))
        }
        Values::Range(from, to) => {
            check_range(refine_field, *from, *to)?;
            if from.iter().chain(to.iter()).any(|n| *n <= 0) {
                return Err(unsupported(refine_field, "bounds must be positive integers"));
            }
            if !negated {
                Ok(positive_int_range(target, *from, *to))
            } else {
                let mut branches = Vec::new();
                if let Some(a) = from.filter(|a| *a > 1) {
                    branches.push(RuleNode::Condition(Condition::new(
                        target,
                        Operator::LessThan,
                        ConditionValue::Int(a),
                    )));
                }
                if let Some(b) = to {
                    branches.push(RuleNode::Condition(Condition::new(
                        target,
                        Operator::GreaterThan,
                        ConditionValue::Int(*b),
                    )));
                }
                if branches.is_empty() {
                    return Err(unsupported(
                        refine_field,
                        "negating all positive values matches nothing",
                    ));
                }
                Ok(collapse_any(branches))
            }
        }
        _ => Err(unsupported(refine_field, "unsupported numeric value form")),
    }
}

fn convert_added(values: &Values, negated: bool) -> Result<RuleNode, FromRefineError> {
    match values {
        Values::Within(seconds) => {
            if *seconds <= 0 || *seconds % SECONDS_PER_DAY != 0 {
                return Err(unsupported(
                    RefineField::Added,
                    "rolling window must be a positive whole number of days",
                ));
            }
            let days = *seconds / SECONDS_PER_DAY;
            if days > i64::from(u32::MAX) {
                return Err(unsupported(
                    RefineField::Added,
                    "rolling window exceeds maximum day count",
                ));
            }
            let op = if negated {
                Operator::NotWithinDays
            } else {
                Operator::WithinDays
            };
            Ok(RuleNode::Condition(Condition::new(
                Field::AddedAt,
                op,
                ConditionValue::Int(days),
            )))
        }
        Values::Range(from, to) => {
            check_range(RefineField::Added, *from, *to)?;
            if !negated {
                match (*from, *to) {
                    (Some(a), Some(b)) => Ok(RuleNode::Condition(Condition::new(
                        Field::AddedAt,
                        Operator::Between,
                        ConditionValue::IntRange(IntRange { from: a, to: b }),
                    ))),
                    (Some(a), None) => {
                        let threshold = a.checked_sub(1).ok_or_else(|| {
                            unsupported(RefineField::Added, "lower timestamp bound underflows")
                        })?;
                        Ok(RuleNode::Condition(Condition::new(
                            Field::AddedAt,
                            Operator::After,
                            ConditionValue::Int(threshold),
                        )))
                    }
                    (None, Some(b)) => {
                        let threshold = b.checked_add(1).ok_or_else(|| {
                            unsupported(RefineField::Added, "upper timestamp bound overflows")
                        })?;
                        Ok(RuleNode::Condition(Condition::new(
                            Field::AddedAt,
                            Operator::Before,
                            ConditionValue::Int(threshold),
                        )))
                    }
                    (None, None) => unreachable!("checked by check_range"),
                }
            } else {
                let mut branches = Vec::new();
                if let Some(a) = from {
                    branches.push(RuleNode::Condition(Condition::new(
                        Field::AddedAt,
                        Operator::Before,
                        ConditionValue::Int(*a),
                    )));
                }
                if let Some(b) = to {
                    branches.push(RuleNode::Condition(Condition::new(
                        Field::AddedAt,
                        Operator::After,
                        ConditionValue::Int(*b),
                    )));
                }
                Ok(collapse_any(branches))
            }
        }
        _ => Err(unsupported(RefineField::Added, "unsupported date value form")),
    }
}

fn positive_int_range(target: Field, from: Option<i64>, to: Option<i64>) -> RuleNode {
    match (from, to) {
        (Some(a), Some(b)) => RuleNode::Condition(Condition::new(
            target,
            Operator::Between,
            ConditionValue::IntRange(IntRange { from: a, to: b }),
        )),
        (Some(a), None) => RuleNode::Condition(Condition::new(
            target,
            Operator::GreaterOrEqual,
            ConditionValue::Int(a),
        )),
        (None, Some(b)) => RuleNode::Condition(Condition::new(
            target,
            Operator::LessOrEqual,
            ConditionValue::Int(b),
        )),
        (None, None) => unreachable!("checked by check_range"),
    }
}

fn collapse_any(branches: Vec<RuleNode>) -> RuleNode {
    if branches.len() == 1 {
        branches.into_iter().next().expect("one")
    } else {
        RuleNode::Group(RuleGroup::any(branches))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Condition, ConditionValue, Field, IntRange, MatchMode, Operator, RuleNode};
    use crate::validate::validate;
    use chilpa_library::store::query::{parse, Field as RefineField, Node as RefineNode, Values};

    #[test]
    fn converts_common_refine_expression_with_exact_mappings() {
        let node = parse(
            r#"genre:jazz,soul -label:"Blue Note" year:1955..1965 rating:4.. added:30d genre=:dnb (composer:monk | artist:"Bill Evans")"#,
        )
        .expect("valid Refine expression");

        let definition = definition_from_refine_node(&node).expect("converts cleanly");
        assert_eq!(validate(&definition), Ok(()));
        assert_eq!(definition.root.match_mode, MatchMode::All);
        assert_eq!(
            definition.root.rules,
            vec![
                RuleNode::Condition(Condition::new(
                    Field::Genre,
                    Operator::In,
                    ConditionValue::TextList(vec!["jazz".into(), "soul".into()]),
                )),
                RuleNode::Condition(Condition::new(
                    Field::Label,
                    Operator::IsNot,
                    ConditionValue::Text("Blue Note".into()),
                )),
                RuleNode::Condition(Condition::new(
                    Field::Year,
                    Operator::Between,
                    ConditionValue::IntRange(IntRange { from: 1955, to: 1965 }),
                )),
                RuleNode::Condition(Condition::new(
                    Field::AlbumRating,
                    Operator::GreaterOrEqual,
                    ConditionValue::Int(4),
                )),
                RuleNode::Condition(Condition::new(
                    Field::AddedAt,
                    Operator::WithinDays,
                    ConditionValue::Int(30),
                )),
                RuleNode::Condition(
                    Condition::new(Field::Genre, Operator::Is, ConditionValue::Text("dnb".into()))
                        .with_exact(true),
                ),
                RuleNode::Group(RuleGroup::any(vec![
                    RuleNode::Condition(Condition::new(
                        Field::Composer,
                        Operator::Is,
                        ConditionValue::Text("monk".into()),
                    )),
                    RuleNode::Condition(Condition::new(
                        Field::Artist,
                        Operator::Is,
                        ConditionValue::Text("Bill Evans".into()),
                    )),
                ])),
            ]
        );
    }

    #[test]
    fn converts_negated_leaves_and_free_text_without_silent_loss() {
        let node = parse("miles -added:7d -genre:none -rating:4.. plays:0 quality:hires,dsd type:live")
            .expect("valid Refine expression");
        let definition = definition_from_refine_node(&node).expect("converts cleanly");
        assert_eq!(validate(&definition), Ok(()));
        assert_eq!(
            definition.root.rules,
            vec![
                RuleNode::Group(RuleGroup::any(vec![
                    RuleNode::Condition(Condition::new(
                        Field::Title,
                        Operator::Contains,
                        ConditionValue::Text("miles".into()),
                    )),
                    RuleNode::Condition(Condition::new(
                        Field::Artist,
                        Operator::Contains,
                        ConditionValue::Text("miles".into()),
                    )),
                    RuleNode::Condition(Condition::new(
                        Field::Album,
                        Operator::Contains,
                        ConditionValue::Text("miles".into()),
                    )),
                ])),
                RuleNode::Condition(Condition::new(
                    Field::AddedAt,
                    Operator::NotWithinDays,
                    ConditionValue::Int(7),
                )),
                RuleNode::Condition(Condition::new(
                    Field::Genre,
                    Operator::IsNotEmpty,
                    ConditionValue::None,
                )),
                RuleNode::Condition(Condition::new(
                    Field::AlbumRating,
                    Operator::LessOrEqual,
                    ConditionValue::Int(3),
                )),
                RuleNode::Condition(Condition::new(
                    Field::PlayCount,
                    Operator::Equal,
                    ConditionValue::Int(0),
                )),
                RuleNode::Condition(Condition::new(
                    Field::Quality,
                    Operator::In,
                    ConditionValue::TextList(vec!["hires".into(), "dsd".into()]),
                )),
                RuleNode::Condition(Condition::new(
                    Field::ReleaseType,
                    Operator::Is,
                    ConditionValue::Text("live".into()),
                )),
            ]
        );
    }

    #[test]
    fn rejects_unsupported_refine_cases_with_explicit_error() {
        // Negated compound group cannot be represented without rewriting group polarity.
        let negated_group = parse("-(genre:jazz year:1970..1979)").expect("valid Refine");
        assert_eq!(from_refine_node(&negated_group), Err(FromRefineError::NegatedGroup));

        // Sub-day duration cannot be represented in `within_days` without silent truncation.
        let sub_day = RefineNode::Is(RefineField::Added, Values::Within(3_600));
        assert!(matches!(
            from_refine_node(&sub_day),
            Err(FromRefineError::UnsupportedCondition { field: "added", .. })
        ));

        // Negated missing bit depth has no `is_not_empty` operator on `bit_depth`.
        let not_missing_bits =
            RefineNode::Not(Box::new(RefineNode::Is(RefineField::Bits, Values::Missing)));
        assert!(matches!(
            from_refine_node(&not_missing_bits),
            Err(FromRefineError::UnsupportedCondition { field: "bits", .. })
        ));

        // Empty OR group matches nothing in Refine; converting to empty RuleGroup would match everything.
        assert_eq!(from_refine_node(&RefineNode::Any(vec![])), Err(FromRefineError::EmptyAnyGroup));

        // Unsatisfiable negated rating (`-rating:0..5`) cannot be silently dropped.
        let impossible_rating = parse("-rating:0..5").expect("valid Refine");
        assert!(matches!(
            from_refine_node(&impossible_rating),
            Err(FromRefineError::UnsupportedCondition { field: "rating", .. })
        ));
    }
}
