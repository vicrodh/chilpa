//! Turns a Refine query (`chilpa_library::store::query::Node`) into rules.
//!
//! What the rules cannot say is an error. Two fields read differently, and
//! may choose other tracks than Refine shows: they are asked of the track here and of its whole record in Refine:
//! `quality` (Refine takes the record's best track) and `artist` (Refine
//! brings a compilation whole for the one song they play on).
//!
//! Names are taken as they come. The caller resolves "monk" to the names
//! the library has before converting, as Refine does before it runs.

use crate::model::{Condition, ConditionValue, Definition, Field, IntRange, MatchMode, Operator, RuleGroup, RuleNode, QUALITIES};
use crate::validate::{operator_allowed, validate, ValidationError};
use chilpa_library::release_kind;
use chilpa_library::store::query::{Field as RefineField, Node, Values};
use std::fmt;

const SECONDS_PER_DAY: i64 = 86_400;

/// Why a Refine query cannot be a smart playlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromRefineError {
    /// It matches nothing at all, and a group without rules matches everything.
    MatchesNothing,
    Unsupported { field: &'static str, reason: String },
    /// The rules it makes break a limit.
    InvalidResult(ValidationError),
}

impl fmt::Display for FromRefineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MatchesNothing => write!(f, "the query matches nothing"),
            Self::Unsupported { field, reason } => write!(f, "`{field}` cannot be a rule: {reason}"),
            Self::InvalidResult(error) => write!(f, "the rules are not valid: {error}"),
        }
    }
}

impl std::error::Error for FromRefineError {}

/// A Refine query as a definition with the default order and no limit.
pub fn definition_from_refine_node(node: &Node) -> Result<Definition, FromRefineError> {
    let root = match convert(&node.ungrouped())? {
        RuleNode::Group(group) => group,
        leaf => RuleGroup::all(vec![leaf]),
    };
    let definition = Definition::v1(root);
    validate(&definition).map_err(FromRefineError::InvalidResult)?;
    Ok(definition)
}

fn convert(node: &Node) -> Result<RuleNode, FromRefineError> {
    let children = |nodes: &[Node]| nodes.iter().map(convert).collect::<Result<Vec<_>, _>>();
    match node {
        Node::Group(inner) => convert(inner),
        Node::All(nodes) => Ok(RuleNode::Group(RuleGroup::all(children(nodes)?))),
        Node::Any(nodes) if nodes.is_empty() => Err(FromRefineError::MatchesNothing),
        Node::Any(nodes) => Ok(RuleNode::Group(RuleGroup::any(children(nodes)?))),
        Node::Not(inner) => match inner.as_ref() {
            Node::Not(twice) => convert(twice),
            Node::Any(nodes) if nodes.is_empty() => Ok(RuleNode::Group(RuleGroup::all(Vec::new()))),
            Node::All(nodes) if nodes.is_empty() => Err(FromRefineError::MatchesNothing),
            inner => Ok(negate(convert(inner)?)),
        },
        Node::Is(field, values) => leaf(*field, values),
    }
}

/// The rule that holds exactly where `node` does not. An operator with an
/// opposite takes it, which reads better; the rest go in a "none of" group,
/// which keeps the tracks the rule cannot decide, as Refine's minus does.
fn negate(node: RuleNode) -> RuleNode {
    match node {
        RuleNode::Condition(condition) => {
            let opposite = match condition.op {
                Operator::Is => Some(Operator::IsNot),
                Operator::In => Some(Operator::NotIn),
                Operator::Contains => Some(Operator::NotContains),
                Operator::IsEmpty => Some(Operator::IsNotEmpty),
                Operator::Equal => Some(Operator::NotEqual),
                Operator::WithinDays => Some(Operator::NotWithinDays),
                _ => None,
            };
            match opposite.filter(|op| operator_allowed(condition.field, *op)) {
                Some(op) => RuleNode::Condition(Condition { op, ..condition }),
                None => RuleNode::Group(RuleGroup::none(vec![RuleNode::Condition(condition)])),
            }
        }
        RuleNode::Group(RuleGroup { match_mode: MatchMode::Any, rules }) => RuleNode::Group(RuleGroup::none(rules)),
        RuleNode::Group(RuleGroup { match_mode: MatchMode::None, rules }) => RuleNode::Group(RuleGroup::any(rules)),
        group => RuleNode::Group(RuleGroup::none(vec![group])),
    }
}

fn unsupported(field: RefineField, reason: impl Into<String>) -> FromRefineError {
    let field = if field == RefineField::Text { "text" } else { field.name() };
    FromRefineError::Unsupported { field, reason: reason.into() }
}

fn rule(field: Field, op: Operator, value: ConditionValue) -> RuleNode {
    RuleNode::Condition(Condition::new(field, op, value))
}

/// Refine takes what was typed as one run of words; the quotes keep it one.
fn run(words: &str) -> ConditionValue {
    let words = words.replace('"', " ");
    let words = words.trim();
    ConditionValue::Text(if words.contains(char::is_whitespace) { format!("\"{words}\"") } else { words.into() })
}

/// One rule as itself, several as a group that `join` makes.
fn grouped(mut rules: Vec<RuleNode>, join: fn(Vec<RuleNode>) -> RuleGroup) -> RuleNode {
    if rules.len() == 1 { rules.remove(0) } else { RuleNode::Group(join(rules)) }
}

fn leaf(field: RefineField, values: &Values) -> Result<RuleNode, FromRefineError> {
    match (field, values) {
        (RefineField::Genre | RefineField::Label | RefineField::Composer | RefineField::Tag | RefineField::Artist, Values::Any(names)) => {
            Ok(one_of(target(field), texts(field, names)?))
        }
        (RefineField::ExactGenre, Values::Any(names)) => match one_of(Field::Genre, texts(field, names)?) {
            RuleNode::Condition(condition) => Ok(RuleNode::Condition(condition.with_exact(true))),
            group => Ok(group),
        },
        (RefineField::Type, Values::Any(names)) => {
            let kinds = texts(field, names)?.iter()
                .map(|name| release_kind::normalize(name).map(str::to_string).ok_or_else(|| unsupported(field, format!("unknown release type `{name}`"))))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(one_of(Field::ReleaseType, kinds))
        }
        (RefineField::Quality, Values::Any(names)) => {
            let tiers: Vec<String> = texts(field, names)?.iter().map(|name| name.to_ascii_lowercase()).collect();
            if let Some(unknown) = tiers.iter().find(|tier| !QUALITIES.contains(&tier.as_str())) {
                return Err(unsupported(field, format!("unknown quality `{unknown}`")));
            }
            Ok(one_of(Field::Quality, tiers))
        }
        // Each value is a run of words of the title, and one is enough.
        (RefineField::Album, Values::Any(names)) => Ok(grouped(
            texts(field, names)?.into_iter().map(|words| rule(Field::Album, Operator::HasWords, ConditionValue::Text(words))).collect(),
            RuleGroup::any,
        )),
        (RefineField::Title, Values::Any(words)) => Ok(grouped(
            texts(field, words)?.into_iter().map(|word| rule(Field::Title, Operator::HasWords, run(&word))).collect(),
            RuleGroup::all,
        )),
        // Every word has to be in one of the three.
        (RefineField::Text | RefineField::Words, Values::Any(words)) => Ok(grouped(
            texts(field, words)?.into_iter().map(|word| {
                RuleNode::Group(RuleGroup::any([Field::Title, Field::Artist, Field::Album]
                    .map(|field| rule(field, Operator::HasWords, run(&word))).to_vec()))
            }).collect(),
            RuleGroup::all,
        )),
        (RefineField::Year | RefineField::Rating | RefineField::Plays | RefineField::Bits | RefineField::Rate, Values::Any(numbers)) => {
            let numbers = numbers.iter()
                .map(|raw| raw.trim().parse::<i64>().map_err(|_| unsupported(field, format!("`{raw}` is not a number"))))
                .collect::<Result<Vec<_>, _>>()?;
            if numbers.is_empty() { return Err(unsupported(field, "it has no values")); }
            Ok(grouped(numbers.into_iter().map(|n| rule(target(field), Operator::Equal, ConditionValue::Int(n))).collect(), RuleGroup::any))
        }
        (RefineField::Year | RefineField::Rating | RefineField::Plays | RefineField::Bits | RefineField::Rate, Values::Range(from, to)) => {
            let (op, value) = match (*from, *to) {
                (Some(from), Some(to)) => (Operator::Between, ConditionValue::IntRange(IntRange { from, to })),
                (Some(from), None) => (Operator::GreaterOrEqual, ConditionValue::Int(from)),
                (None, Some(to)) => (Operator::LessOrEqual, ConditionValue::Int(to)),
                (None, None) => return Err(unsupported(field, "the range has no bounds")),
            };
            Ok(rule(target(field), op, value))
        }
        (RefineField::Added, Values::Within(seconds)) => {
            if *seconds <= 0 || seconds % SECONDS_PER_DAY != 0 {
                return Err(unsupported(field, "the window has to be a whole number of days"));
            }
            Ok(rule(Field::AddedAt, Operator::WithinDays, ConditionValue::Int(seconds / SECONDS_PER_DAY)))
        }
        (RefineField::Added, Values::Range(from, to)) => {
            // `after` and `before` leave their own second out; a range keeps it.
            let (op, value) = match (*from, *to) {
                (Some(from), Some(to)) => (Operator::Between, ConditionValue::IntRange(IntRange { from, to })),
                (Some(from), None) => (Operator::After, ConditionValue::Int(from.saturating_sub(1))),
                (None, Some(to)) => (Operator::Before, ConditionValue::Int(to.saturating_add(1))),
                (None, None) => return Err(unsupported(field, "the range has no bounds")),
            };
            Ok(rule(Field::AddedAt, op, value))
        }
        (RefineField::Genre | RefineField::ExactGenre | RefineField::Label | RefineField::Composer | RefineField::Tag
            | RefineField::Year | RefineField::Bits | RefineField::Rate, Values::Missing) => {
            Ok(rule(target(field), Operator::IsEmpty, ConditionValue::None))
        }
        _ => Err(unsupported(field, "it does not take that kind of value")),
    }
}

/// The field a named or numbered Refine field asks about.
fn target(field: RefineField) -> Field {
    match field {
        RefineField::Genre | RefineField::ExactGenre => Field::Genre,
        RefineField::Label => Field::Label,
        RefineField::Composer => Field::Composer,
        RefineField::Tag => Field::Tag,
        RefineField::Artist => Field::Artist,
        RefineField::Album => Field::Album,
        RefineField::Year => Field::Year,
        // Refine's stars are the record's.
        RefineField::Rating => Field::AlbumRating,
        RefineField::Plays => Field::PlayCount,
        RefineField::Bits => Field::BitDepth,
        RefineField::Rate => Field::SampleRate,
        RefineField::Type => Field::ReleaseType,
        RefineField::Quality => Field::Quality,
        RefineField::Added => Field::AddedAt,
        RefineField::Title | RefineField::Text | RefineField::Words => Field::Title,
    }
}

fn texts(field: RefineField, items: &[String]) -> Result<Vec<String>, FromRefineError> {
    let kept: Vec<String> = items.iter().map(|item| item.trim().to_string()).filter(|item| !item.is_empty()).collect();
    if kept.is_empty() { Err(unsupported(field, "it has no values")) } else { Ok(kept) }
}

fn one_of(field: Field, mut names: Vec<String>) -> RuleNode {
    if names.len() == 1 {
        rule(field, Operator::Is, ConditionValue::Text(names.remove(0)))
    } else {
        rule(field, Operator::In, ConditionValue::TextList(names))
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

    fn rules(text: &str) -> Vec<RuleNode> {
        definition_from_refine_node(&parse(text).expect("valid Refine expression")).expect("converts").root.rules
    }

    #[test]
    fn a_minus_takes_the_opposite_operator_where_there_is_one() {
        let words = |field| rule(field, Operator::HasWords, ConditionValue::Text("miles".into()));
        assert_eq!(rules("miles -added:7d -genre:none -label:none plays:0 quality:hires,dsd -type:live"), [
            RuleNode::Group(RuleGroup::any(vec![words(Field::Title), words(Field::Artist), words(Field::Album)])),
            rule(Field::AddedAt, Operator::NotWithinDays, ConditionValue::Int(7)),
            rule(Field::Genre, Operator::IsNotEmpty, ConditionValue::None),
            rule(Field::Label, Operator::IsNotEmpty, ConditionValue::None),
            rule(Field::PlayCount, Operator::Equal, ConditionValue::Int(0)),
            rule(Field::Quality, Operator::In, ConditionValue::TextList(vec!["hires".into(), "dsd".into()])),
            rule(Field::ReleaseType, Operator::IsNot, ConditionValue::Text("live".into())),
        ]);
    }

    /// Refine's minus keeps the tracks that have no year; "before 1990 or
    /// after 2000" would lose them.
    #[test]
    fn a_minus_on_a_range_or_a_group_is_none_of() {
        let range = rule(Field::Year, Operator::Between, ConditionValue::IntRange(IntRange { from: 1990, to: 2000 }));
        assert_eq!(rules("plays:0 -year:1990..2000")[1], RuleNode::Group(RuleGroup::none(vec![range])));
        let jazz = rule(Field::Genre, Operator::Is, ConditionValue::Text("jazz".into()));
        let live = rule(Field::ReleaseType, Operator::Is, ConditionValue::Text("live".into()));
        assert_eq!(rules("plays:0 -(genre:jazz | type:live)")[1], RuleNode::Group(RuleGroup::none(vec![jazz.clone(), live.clone()])));
        assert_eq!(rules("plays:0 -(genre:jazz type:live)")[1],
            RuleNode::Group(RuleGroup::none(vec![RuleNode::Group(RuleGroup::all(vec![jazz, live]))])));
    }

    #[test]
    fn what_the_rules_cannot_say_is_an_error() {
        let hour = RefineNode::Is(RefineField::Added, Values::Within(3_600));
        assert!(matches!(definition_from_refine_node(&hour), Err(FromRefineError::Unsupported { field: "added", .. })));
        assert_eq!(definition_from_refine_node(&RefineNode::Any(vec![])), Err(FromRefineError::MatchesNothing));
    }
}
