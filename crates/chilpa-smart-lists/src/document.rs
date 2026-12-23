//! The JSON documents the window reads. Everything it shows about a rule
//! comes worded from here, so the window knows no field or operator by name.

use crate::eval::{count_matching, evaluate, why_empty, EvalError};
use crate::model::{Definition, Field, Operator, SortField, EXPLICIT_VALUES, FORMATS, QUALITIES, RELEASE_TYPES};
use crate::store::{self, SmartPlaylist};
use crate::validate::{from_json, operator_allowed, MAX_CONDITIONS, MAX_EDITOR_DEPTH, MAX_EVALUATED_TRACKS, MAX_MINUTES, MAX_PER_ARTIST};
use crate::{presets, weekly, words};
use chilpa_i18n as i18n;
use crate::from_refine::definition_from_refine_node;
use chilpa_library::store::query::{Field as RefineField, Node};
use chilpa_library::{BrowseTrack, Library};
use serde_json::{json, Value};

/// How many names a field offers while one is typed.
const SUGGESTIONS: usize = 12;
/// How many rows are read with one statement.
const ROWS_AT_ONCE: usize = 500;

/// A moment as its date where the listener is.
fn day(lib: &Library, at: i64) -> String {
    lib.connection().query_row("SELECT coalesce(date(?1, 'unixepoch', 'localtime'), '')", [at], |row| row.get(0)).unwrap_or_default()
}

/// What the editor asks for after an operator.
fn asks_for(field: Field, op: Operator) -> &'static str {
    match (field, op) {
        (_, Operator::IsEmpty | Operator::IsNotEmpty | Operator::Never | Operator::IsTrue | Operator::IsFalse) => "none",
        (Field::Format | Field::Quality | Field::ReleaseType | Field::Explicit, Operator::In | Operator::NotIn) => "choices",
        (Field::Format | Field::Quality | Field::ReleaseType | Field::Explicit, _) => "choice",
        (_, Operator::In | Operator::NotIn) => "text_list",
        (_, Operator::WithinDays | Operator::NotWithinDays) => "days",
        (Field::LastPlayed | Field::AddedAt, Operator::Between) => "date_range",
        (Field::LastPlayed | Field::AddedAt, _) => "date",
        (Field::DurationSec, Operator::Between) => "length_range",
        (Field::DurationSec, _) => "length",
        (Field::Bpm, Operator::Between) => "float_range",
        (Field::Bpm, _) => "float",
        (Field::SampleRate, Operator::Between) => "rate_range",
        (Field::SampleRate, _) => "rate",
        (Field::Year | Field::TrackRating | Field::AlbumRating | Field::PlayCount | Field::BitDepth, Operator::Between) => "int_range",
        (Field::Year | Field::TrackRating | Field::AlbumRating | Field::PlayCount | Field::BitDepth, _) => "int",
        _ => "text",
    }
}

fn choices(field: Field) -> &'static [&'static str] {
    match field {
        Field::Format => FORMATS,
        Field::Quality => QUALITIES,
        Field::ReleaseType => RELEASE_TYPES,
        Field::Explicit => EXPLICIT_VALUES,
        _ => &[],
    }
}

fn vocabulary(field: Field) -> Option<RefineField> {
    match field {
        Field::Artist => Some(RefineField::Artist),
        Field::Composer => Some(RefineField::Composer),
        Field::Genre => Some(RefineField::Genre),
        Field::Label => Some(RefineField::Label),
        Field::Tag => Some(RefineField::Tag),
        _ => None,
    }
}

/// What a rule can be made of: fields, operators, orders, templates, limits.
/// `stars` is whether the listener uses ratings, here and below.
pub fn editor(stars: bool) -> Value {
    let fields: Vec<Value> = words::FIELDS.iter().filter(|(field, _)| stars || !field.is_stars()).map(|(field, name)| {
        let operators: Vec<Value> = words::OPERATORS.iter().filter(|(op, _)| operator_allowed(*field, *op))
            .map(|(op, name)| json!({ "key": op.name(), "label": i18n::t(name), "asks": asks_for(*field, *op) })).collect();
        let choices: Vec<Value> = choices(*field).iter().map(|key| json!({ "key": key, "label": words::choice(*field, key) })).collect();
        json!({ "key": field.name(), "label": i18n::t(name), "operators": operators, "choices": choices, "names": vocabulary(*field).is_some() })
    }).collect();
    let sorts: Vec<Value> = words::SORTS.iter().filter(|(field, ..)| stars || !matches!(field, SortField::TrackRating | SortField::AlbumRating)).map(|(field, name, up, down)| json!({ "key": field, "label": i18n::t(name),
        "asc": if up.is_empty() { String::new() } else { i18n::t(up) }, "desc": if down.is_empty() { String::new() } else { i18n::t(down) } })).collect();
    let templates: Vec<Value> = presets::starter_presets().iter()
        .map(|preset| json!({ "key": preset.key, "name": i18n::t(preset.name), "definition": preset.definition })).collect();
    json!({ "fields": fields, "sorts": sorts, "templates": templates, "depth": MAX_EDITOR_DEPTH,
        "limits": { "rules": MAX_CONDITIONS, "tracks": MAX_EVALUATED_TRACKS, "minutes": MAX_MINUTES, "per_artist": MAX_PER_ARTIST } })
}

/// The names of the library that go with what is typed in a rule: those that
/// start with it first, then those that hold it.
pub fn suggestions(lib: &Library, field: &str, typed: &str) -> Vec<String> {
    let Some(kind) = words::FIELDS.iter().find(|(known, _)| known.name() == field).and_then(|(known, _)| vocabulary(*known)) else { return Vec::new() };
    let names = lib.query_vocabulary().unwrap_or_default().into_iter().find(|(known, _)| *known == kind).map(|(_, names)| names).unwrap_or_default();
    let fold = chilpa_library::store::query::fold;
    let wanted = fold(typed.trim());
    let mut found: Vec<(bool, String)> = names.into_iter().filter_map(|name| {
        let at = fold(&name).find(&wanted)?;
        Some((at > 0, name))
    }).collect();
    found.sort_by_key(|(inside, _)| *inside);
    found.into_iter().take(SUGGESTIONS).map(|(_, name)| name).collect()
}

fn worded(lib: &Library, definition: &Definition) -> (Vec<String>, Vec<String>) {
    let day = |at| day(lib, at);
    (definition.root.rules.iter().map(|rule| words::rule(rule, &day)).collect(), words::order_and_limit(definition))
}

/// The rules that apply now.
fn applied(definition: &Definition, stars: bool) -> Definition {
    if stars { definition.clone() } else { definition.clone().without_stars() }
}

fn summary(lib: &Library, list: &SmartPlaylist, stars: bool) -> Value {
    let (rules, bounds, mode, error) = match &list.definition {
        Ok(definition) => {
            let (rules, bounds) = worded(lib, &applied(definition, stars));
            (rules, bounds, words::mode(&definition.root), String::new())
        }
        Err(error) => (Vec::new(), Vec::new(), String::new(), words::invalid(error)),
    };
    json!({ "id": list.id, "name": list.name, "description": list.description, "visible": list.visible,
        "mode": mode, "rules": rules, "bounds": bounds, "error": error })
}

/// Every smart playlist by name and rules. No rule is run for it.
pub fn catalog(lib: &Library, stars: bool) -> Value {
    json!(store::list(lib).unwrap_or_default().iter().map(|list| summary(lib, list, stars)).collect::<Vec<_>>())
}

/// One smart playlist to edit, with its rules as they are stored.
pub fn stored(lib: &Library, id: i64, stars: bool) -> Value {
    let Ok(Some(list)) = store::get(lib, id) else { return json!({ "id": 0 }) };
    let mut out = summary(lib, &list, stars);
    out["definition"] = list.definition.map(|definition| json!(definition)).unwrap_or(Value::Null);
    out
}

/// The name of a smart playlist or of one of the week's lists.
pub fn name(lib: &Library, id: i64) -> String {
    if id < 0 { weekly::name(id) } else { store::get(lib, id).ok().flatten().map(|list| list.name).unwrap_or_default() }
}

/// A smart playlist run now: what its page says, and the tracks chosen, in
/// their order. A read that fails is said and gives none.
pub fn page(lib: &Library, id: i64, now: i64, stars: bool) -> (Value, Vec<BrowseTrack>) {
    if id < 0 { return weekly::page(lib, id, now); }
    let Ok(Some(list)) = store::get(lib, id) else { return (json!({ "id": 0 }), Vec::new()) };
    let mut out = summary(lib, &list, stars);
    out["at"] = json!(now);
    let Ok(definition) = list.definition.as_ref().map(|definition| applied(definition, stars)) else { return (out, Vec::new()) };
    let read = evaluate(lib, &definition, now).and_then(|chosen| {
        let rows = chosen.ids.chunks(ROWS_AT_ONCE).map(|ids| lib.tracks_by_ids(ids)).collect::<Result<Vec<_>, _>>()?;
        Ok((chosen, rows.concat()))
    });
    match read {
        Ok((chosen, rows)) => {
            out["matched"] = json!(chosen.matched);
            out["count"] = json!(rows.len());
            out["duration_ms"] = json!(chosen.duration_ms);
            out["empty"] = json!(if rows.is_empty() { empty(lib, &definition, now) } else { String::new() });
            (out, rows)
        }
        Err(error) => {
            out["error"] = json!(failure(&error));
            (out, Vec::new())
        }
    }
}

/// What rules being edited would choose: how many tracks, or why none, or
/// what is wrong with them.
pub fn preview(lib: &Library, raw: &str, now: i64, stars: bool) -> Value {
    let definition = match from_json(raw) {
        Ok(definition) => applied(&definition, stars),
        Err(error) => return json!({ "matched": 0, "error": words::invalid(&error), "empty": "" }),
    };
    match count_matching(lib, &definition, now) {
        Ok(matched) => json!({ "matched": matched, "error": "", "empty": if matched == 0 { empty(lib, &definition, now) } else { String::new() } }),
        Err(error) => json!({ "matched": 0, "error": failure(&error), "empty": "" }),
    }
}

/// What a write answers: the list it left, or why it was refused; `None`
/// when there is no library to write to.
pub fn written(done: Option<Result<i64, store::StoreError>>) -> Value {
    match done {
        Some(Ok(id)) => json!({ "id": id, "error": "" }),
        Some(Err(error)) => json!({ "id": 0, "error": words::store_error(&error) }),
        None => json!({ "id": 0, "error": i18n::t(chilpa_i18n::mark("the library is not open")) }),
    }
}

/// A Refine query, its names resolved, as rules; or why it cannot be.
pub fn from_query(query: Result<Node, String>) -> Value {
    match query.and_then(|node| definition_from_refine_node(&node).map_err(|error| words::from_refine(&error))) {
        Ok(definition) => json!({ "definition": definition, "error": "" }),
        Err(error) => json!({ "error": error }),
    }
}

fn empty(lib: &Library, definition: &Definition, now: i64) -> String {
    why_empty(lib, definition, now).map(|why| words::emptiness(&why, definition, &|at| day(lib, at))).unwrap_or_default()
}

pub(crate) fn failure(error: &EvalError) -> String {
    match error {
        EvalError::Invalid(error) => words::invalid(error),
        EvalError::Library(error) => chilpa_i18n::t_args(chilpa_i18n::mark("The library could not be read: {}"), &[&error.to_string()]),
    }
}
