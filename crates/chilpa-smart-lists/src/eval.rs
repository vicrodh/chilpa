//! Which tracks a definition chooses now.
//!
//! It reads and never writes, and keeps nothing: the caller holds the ids for
//! as long as it shows them. A read is one pass over the tracks at most, and
//! never gives out more than `MAX_EVALUATED_TRACKS`.

use crate::compile::{self, Moment, Sql};
use crate::model::{Definition, Field, LimitKind, MatchMode, RuleNode};
use crate::validate::{validate, ValidationError, MAX_EVALUATED_TRACKS};
use chilpa_library::Library;
use rusqlite::params_from_iter;
use std::collections::HashMap;
use std::fmt;

/// What a track of unknown length counts for in a limit of minutes.
pub const UNKNOWN_MS: i64 = 240_000;

/// The tracks chosen, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evaluation {
    pub ids: Vec<i64>,
    /// How many tracks the rules hold for, before the limit.
    pub matched: usize,
    pub duration_ms: i64,
}

/// Why a definition chooses nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Emptiness {
    /// No track to choose from: no source is on, or none in its scope.
    NoTracks,
    /// It asks for a tempo and no track has been analyzed.
    NoTempo,
    /// These rules of the top level hold for no track by themselves.
    Rules(Vec<usize>),
    /// Each rule holds for some track, and no track meets them together.
    Together,
}

#[derive(Debug)]
pub enum EvalError {
    Invalid(ValidationError),
    Library(rusqlite::Error),
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(error) => error.fmt(f),
            Self::Library(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for EvalError {}
impl From<ValidationError> for EvalError {
    fn from(error: ValidationError) -> Self { Self::Invalid(error) }
}
impl From<rusqlite::Error> for EvalError {
    fn from(error: rusqlite::Error) -> Self { Self::Library(error) }
}

/// Now, as Unix time.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |past| past.as_secs() as i64)
}

fn moment(lib: &Library, definition: &Definition, now: i64) -> rusqlite::Result<Moment> {
    let mut at = Moment { now, genres: Vec::new() };
    if compile::asks_genre(definition) {
        let mut names = lib.connection().prepare("SELECT name FROM genres")?;
        at.genres = names.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    }
    Ok(at)
}

fn count(lib: &Library, parts: &[&Sql]) -> rusqlite::Result<usize> {
    let texts: Vec<&str> = parts.iter().map(|part| part.text.as_str()).collect();
    let args = parts.iter().flat_map(|part| part.args.iter());
    lib.connection().query_row(&format!("SELECT count(*) {} WHERE {}", compile::FROM, texts.join(" AND ")),
        params_from_iter(args), |row| row.get::<_, i64>(0)).map(|n| n as usize)
}

/// How many tracks the rules hold for, before any limit.
pub fn count_matching(lib: &Library, definition: &Definition, now: i64) -> Result<usize, EvalError> {
    validate(definition)?;
    let at = moment(lib, definition, now)?;
    let scope = compile::eligible(&definition.source_scope, &lib.blacklist_track_clause("t")?);
    Ok(count(lib, &[&scope, &compile::group(&definition.root, &at)])?)
}

/// The tracks a definition chooses, in its order and under its limits.
pub fn evaluate(lib: &Library, definition: &Definition, now: i64) -> Result<Evaluation, EvalError> {
    validate(definition)?;
    let at = moment(lib, definition, now)?;
    let scope = compile::eligible(&definition.source_scope, &lib.blacklist_track_clause("t")?);
    let rules = compile::group(&definition.root, &at);
    let mut out = Evaluation::default();
    let most = MAX_EVALUATED_TRACKS as usize;
    let (tracks, budget_ms) = match definition.limit.map(|limit| limit.kind) {
        None => (most, None),
        Some(LimitKind::Tracks(n)) => (n as usize, None),
        Some(LimitKind::Minutes(n)) => (most, Some(i64::from(n) * 60_000)),
    };
    let per_artist = definition.limit.and_then(|limit| limit.max_per_artist);
    let mut chosen = lib.connection().prepare(&format!(
        "SELECT t.id, t.duration_ms, t.artist {} WHERE {} AND {} ORDER BY {}",
        compile::FROM, scope.text, rules.text, compile::order(definition.sort)))?;
    let mut rows = chosen.query(params_from_iter(scope.args.iter().chain(&rules.args)))?;
    let mut by_artist: HashMap<String, u32> = HashMap::new();
    let mut spent = 0;
    while let Some(row) = rows.next()? {
        // Every row is counted here, so the rules run once and not twice.
        out.matched += 1;
        if out.ids.len() >= tracks || budget_ms.is_some_and(|budget| spent >= budget) { continue; }
        if let Some(cap) = per_artist {
            let seen = by_artist.entry(row.get::<_, String>(2)?.trim().to_lowercase()).or_default();
            if *seen >= cap { continue; }
            *seen += 1;
        }
        let length: i64 = row.get(1)?;
        out.ids.push(row.get(0)?);
        out.duration_ms += length.max(0);
        spent += if length > 0 { length } else { UNKNOWN_MS };
    }
    Ok(out)
}

/// Why a definition that chose nothing did, for the note on its empty page.
pub fn why_empty(lib: &Library, definition: &Definition, now: i64) -> Result<Emptiness, EvalError> {
    validate(definition)?;
    let at = moment(lib, definition, now)?;
    let scope = compile::eligible(&definition.source_scope, &lib.blacklist_track_clause("t")?);
    if count(lib, &[&scope])? == 0 { return Ok(Emptiness::NoTracks); }
    let analyzed = || lib.connection().query_row("SELECT EXISTS (SELECT 1 FROM audio_features WHERE bpm IS NOT NULL)", [], |row| row.get::<_, bool>(0));
    if compile::asks(&definition.root, Field::Bpm) && !analyzed()? { return Ok(Emptiness::NoTempo); }
    if definition.root.match_mode == MatchMode::None { return Ok(Emptiness::Together); }
    let mut alone = Vec::new();
    for (i, rule) in definition.root.rules.iter().enumerate() {
        // An empty group holds for everything and is never the reason.
        if matches!(rule, RuleNode::Group(group) if group.rules.is_empty()) { continue; }
        if count(lib, &[&scope, &compile::node(rule, &at)])? == 0 { alone.push(i); }
    }
    Ok(if alone.is_empty() { Emptiness::Together } else { Emptiness::Rules(alone) })
}
