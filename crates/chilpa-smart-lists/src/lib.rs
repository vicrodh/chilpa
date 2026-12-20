//! Smart playlists: versioned rule model, validation, starter presets, and
//! conversion from Refine expressions.
//!
//! This crate has no Qt dependency and does not know about `Chilpa`.

pub mod from_refine;
pub mod model;
pub mod presets;
pub mod validate;

pub use from_refine::{definition_from_refine_node, from_refine_node, FromRefineError};
pub use model::{
    Condition, ConditionValue, Definition, Field, FloatRange, IntRange, LimitKind, LimitSpec,
    MatchMode, Operator, RuleGroup, RuleNode, SortDirection, SortField, SortSpec, SourceScope,
    CURRENT_VERSION, EXPLICIT_VALUES, FORMATS, QUALITIES, RELEASE_TYPES,
};
pub use presets::{preset_by_key, starter_presets, Preset};
pub use validate::{
    from_json, to_json, validate, ValidationError, MAX_CONDITIONS, MAX_DEFINITION_BYTES,
    MAX_DEPTH, MAX_EDITOR_DEPTH, MAX_EVALUATED_TRACKS, MAX_MINUTES, MAX_PER_ARTIST,
};
