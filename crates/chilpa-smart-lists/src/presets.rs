//! Starter smart playlist presets with rolling time windows.

use crate::model::{
    Condition, ConditionValue, Definition, Field, FloatRange, LimitKind, LimitSpec, Operator,
    RuleGroup, RuleNode, SortDirection, SortField, SortSpec, SourceScope, CURRENT_VERSION,
};

use chilpa_i18n as i18n;

/// A starter template offered when creating a new smart playlist.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub key: &'static str,
    /// The catalog's msgid; `chilpa_i18n::t` says it in the listener's language.
    pub name: &'static str,
    pub definition: Definition,
}

fn single_rule_preset(
    key: &'static str,
    name: &'static str,
    condition: Condition,
    sort_field: SortField,
    sort_direction: SortDirection,
    max_tracks: u32,
) -> Preset {
    Preset {
        key,
        name,
        definition: Definition {
            version: CURRENT_VERSION,
            root: RuleGroup::all(vec![RuleNode::Condition(condition)]),
            source_scope: SourceScope::AllEnabled,
            sort: SortSpec { field: sort_field, direction: sort_direction },
            limit: Some(LimitSpec { kind: LimitKind::Tracks(max_tracks), max_per_artist: None }),
        },
    }
}

/// Returns the eight built-in starter presets.
pub fn starter_presets() -> Vec<Preset> {
    vec![
        single_rule_preset(
            "never_played",
            i18n::mark("Never played"),
            Condition::new(Field::LastPlayed, Operator::Never, ConditionValue::None),
            SortField::Random,
            SortDirection::Asc,
            200,
        ),
        single_rule_preset(
            "added_last_30_days",
            i18n::mark("Added in the last 30 days"),
            Condition::new(Field::AddedAt, Operator::WithinDays, ConditionValue::Int(30)),
            SortField::AddedAt,
            SortDirection::Desc,
            200,
        ),
        single_rule_preset(
            "most_played",
            i18n::mark("Most played"),
            Condition::new(Field::PlayCount, Operator::GreaterOrEqual, ConditionValue::Int(2)),
            SortField::PlayCount,
            SortDirection::Desc,
            100,
        ),
        single_rule_preset(
            "high_resolution",
            i18n::mark("High resolution"),
            Condition::new(
                Field::Quality,
                Operator::In,
                ConditionValue::TextList(vec!["hires".into(), "dsd".into()]),
            ),
            SortField::Artist,
            SortDirection::Asc,
            500,
        ),
        single_rule_preset(
            "played_last_7_days",
            i18n::mark("Played in the last 7 days"),
            Condition::new(Field::LastPlayed, Operator::WithinDays, ConditionValue::Int(7)),
            SortField::PlayCount,
            SortDirection::Desc,
            100,
        ),
        single_rule_preset(
            "long_tracks",
            i18n::mark("Long tracks (8+ min)"),
            Condition::new(Field::DurationSec, Operator::GreaterThan, ConditionValue::Int(480)),
            SortField::Artist,
            SortDirection::Asc,
            200,
        ),
        single_rule_preset(
            "calm_bpm",
            i18n::mark("Calm (50–95 BPM)"),
            Condition::new(
                Field::Bpm,
                Operator::Between,
                ConditionValue::FloatRange(FloatRange { from: 50.0, to: 95.0 }),
            ),
            SortField::Random,
            SortDirection::Asc,
            200,
        ),
        single_rule_preset(
            "upbeat_bpm",
            i18n::mark("Upbeat (118–145 BPM)"),
            Condition::new(
                Field::Bpm,
                Operator::Between,
                ConditionValue::FloatRange(FloatRange { from: 118.0, to: 145.0 }),
            ),
            SortField::Random,
            SortDirection::Asc,
            200,
        ),
    ]
}

/// Finds a starter preset by its stable key.
pub fn preset_by_key(key: &str) -> Option<Preset> {
    starter_presets().into_iter().find(|preset| preset.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::{from_json, to_json, validate};
    use std::collections::HashSet;

    #[test]
    fn every_starter_preset_is_valid_unique_and_roundtrips_json() {
        let presets = starter_presets();
        assert_eq!(presets.len(), 8);

        let mut keys = HashSet::new();
        for preset in &presets {
            assert!(!preset.key.is_empty());
            assert!(!preset.name.is_empty());
            assert!(keys.insert(preset.key), "duplicate preset key: {}", preset.key);
            assert_eq!(validate(&preset.definition), Ok(()), "preset {} failed validation", preset.key);

            let json = to_json(&preset.definition).expect("preset encodes to JSON");
            let round_tripped = from_json(&json).expect("preset decodes from JSON");
            assert_eq!(round_tripped, preset.definition, "preset {} changed on roundtrip", preset.key);
            assert_eq!(preset_by_key(preset.key).as_ref(), Some(preset));
        }
        assert_eq!(preset_by_key("nonexistent"), None);
    }
}
