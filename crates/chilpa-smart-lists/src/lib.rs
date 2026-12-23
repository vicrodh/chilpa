//! Smart playlists: a list that is its rules. The versioned rule model, the
//! SQL it makes, what it chooses now, where it is kept, and the documents the
//! window reads.
//!
//! This crate has no Qt dependency and does not know about `Chilpa`.

mod compile;
pub mod document;
pub mod eval;
pub mod from_refine;
pub mod model;
pub mod presets;
pub mod store;
pub mod validate;
pub mod weekly;
pub mod words;
#[cfg(test)]
mod tests;

pub use eval::{evaluate, Emptiness, EvalError, Evaluation};
pub use from_refine::{definition_from_refine_node, FromRefineError};
pub use model::{
    Condition, ConditionValue, Definition, Field, FloatRange, IntRange, LimitKind, LimitSpec,
    MatchMode, Operator, RuleGroup, RuleNode, SortDirection, SortField, SortSpec, SourceScope,
    CURRENT_VERSION, EXPLICIT_VALUES, FORMATS, QUALITIES, RELEASE_TYPES,
};
pub use presets::{preset_by_key, starter_presets, Preset};
pub use store::{SmartPlaylist, StoreError, MAX_SMART_PLAYLISTS};
pub use validate::{
    from_json, to_json, validate, ValidationError, MAX_CONDITIONS, MAX_DEFINITION_BYTES,
    MAX_DEPTH, MAX_EDITOR_DEPTH, MAX_EVALUATED_TRACKS, MAX_MINUTES, MAX_PER_ARTIST,
};
