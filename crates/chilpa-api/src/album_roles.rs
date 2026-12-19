//! The roles an album's header names beside its people: a conductor, an
//! orchestra, an ensemble, a choir, a soloist, and for a classical record
//! its composer, as in "Sir Georg Solti (Conductor) · Wiener Philharmoniker
//! (Orchestra) · Richard Wagner (Composer)".
//!
//! A local album takes them from its files' tags; a source's record from
//! the `role` (a key) or `roles` (a list of keys, the first that is not the
//! main artist) of each entry in its `credits`. The composer shows only on
//! a record the compositions view would call classical, under the name the
//! composer table gives it.

use serde_json::{json, Value};

/// The most composers a header names; a record of more is a programme of
/// several, and none of them is its composer.
const MOST_COMPOSERS: usize = 3;

/// A role as a lowercase word without separators: "Main-Artist" and
/// "mainArtist" are one.
fn key(role: &str) -> String {
    role.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The localized label of a role key; a role it has no word for is shown
/// as it is written, split at its capitals and separators.
pub(crate) fn label(role: &str) -> String {
    let text = match key(role).as_str() {
        "conductor" => chilpa_i18n::mark("Conductor"),
        "orchestra" => chilpa_i18n::mark("Orchestra"),
        "chamberorchestra" => chilpa_i18n::mark("Chamber Orchestra"),
        "ensemble" => chilpa_i18n::mark("Ensemble"),
        "choir" => chilpa_i18n::mark("Choir"),
        "choirconductor" => chilpa_i18n::mark("Choir Conductor"),
        "soloist" => chilpa_i18n::mark("Soloist"),
        "composer" => chilpa_i18n::mark("Composer"),
        _ => return humanize(role),
    };
    chilpa_i18n::t(text)
}

fn humanize(role: &str) -> String {
    let mut out = String::new();
    for (index, ch) in role.chars().enumerate() {
        if matches!(ch, '-' | '_') { out.push(' '); continue; }
        if index > 0 && ch.is_uppercase() && !out.ends_with(' ') { out.push(' '); }
        if out.is_empty() || out.ends_with(' ') { out.extend(ch.to_uppercase()); } else { out.push(ch); }
    }
    out.trim().to_string()
}

/// The first role of a credit that is not the main artist: its `role`, or
/// the first of its `roles`.
pub(crate) fn role_of(credit: &Value) -> Option<String> {
    let mut roles = credit["role"].as_str().into_iter().chain(credit["roles"].as_array().into_iter().flatten().filter_map(Value::as_str));
    roles.find(|role| !key(role).is_empty() && key(role) != "mainartist").map(str::to_string)
}

/// Discovery route (`screen`, `route_key`) for a classical credit role on a local album.
pub(crate) fn discovery_target(role: &str, name: &str) -> Option<(&'static str, String)> {
    let name = name.trim();
    if name.is_empty() { return None; }
    match key(role).as_str() {
        "conductor" => Some(("conductors", json!({"kind": "conductor", "name": name}).to_string())),
        "orchestra" | "chamberorchestra" | "ensemble" | "choir" | "choirconductor" => {
            Some(("ensembles", json!({"kind": "ensemble", "name": name}).to_string()))
        }
        "composer" => Some(("composers", json!({"kind": "composer", "name": name}).to_string())),
        _ => None,
    }
}

fn rank(role: &str) -> usize {
    ["conductor", "orchestra", "chamberorchestra", "ensemble", "choir", "choirconductor", "soloist"].iter().position(|known| *known == key(role)).unwrap_or(usize::MAX)
}

/// Lays an album's roles into `info["credits"]`, for the header to name.
/// `local` are the roles its files credit, `genres` its genre tags and
/// `composers` the composers its tracks name.
pub(crate) fn lay(info: &mut Value, local: &[(String, String)], genres: &[String], composers: &[String]) {
    let mut credits: Vec<Value> = info["credits"].as_array().cloned().unwrap_or_default();
    let is_composer = |credit: &Value| role_of(credit).is_some_and(|role| key(&role) == "composer");
    let credited: Vec<String> = credits.iter().filter(|credit| is_composer(credit)).filter_map(|credit| credit["name"].as_str().map(str::to_string)).collect();
    let named: Vec<String> = composers.iter().chain(&credited).cloned().collect();
    let classical = crate::discovery::album_is_classical(genres, &named);
    credits.retain(|credit| classical || !is_composer(credit));
    let canonical = chilpa_library::classical::canonical_composer_name;
    let mut writers: Vec<String> = Vec::new();
    for credit in &mut credits {
        if is_composer(credit) {
            let name = canonical(credit["name"].as_str().unwrap_or(""));
            if !writers.iter().any(|seen| seen.to_lowercase() == name.to_lowercase()) { writers.push(name.clone()); }
            credit["name"] = json!(name);
        }
    }
    let mut played: Vec<&(String, String)> = local.iter().collect();
    played.sort_by_key(|(role, _)| rank(role));
    let mut extra: Vec<Value> = played.into_iter().map(|(role, name)| json!({"name": name, "role": role})).collect();
    if classical {
        for name in composers.iter().map(|name| canonical(name)).filter(|name| !name.is_empty()) {
            if !writers.iter().any(|seen| seen.to_lowercase() == name.to_lowercase()) {
                writers.push(name.clone());
                extra.push(json!({"name": name, "role": "composer"}));
            }
        }
        if writers.len() > MOST_COMPOSERS {
            credits.retain(|credit| !is_composer(credit));
            extra.retain(|credit| credit["role"] != "composer");
        }
    }
    credits.extend(extra);
    if !credits.is_empty() { info["credits"] = json!(credits); }
}

/// A local album's roles, genre tags and composers, from the library.
pub(crate) fn local_inputs(lib: &chilpa_library::Library, album: i64) -> (Vec<(String, String)>, Vec<String>, Vec<String>) {
    (lib.album_role_credits(album).unwrap_or_default(), lib.album_genre_names(album).unwrap_or_default(), lib.album_composers(album).unwrap_or_default())
}

/// The composers a source's rows name, each once. A row's composers come
/// joined with commas; a name the table knows whole ("Bach, J. S.") is one.
pub(crate) fn composers_of(rows: &[crate::TrackRow]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for row in rows {
        let whole = row.composer.trim();
        let names: Vec<&str> = if chilpa_library::classical::composer(whole).is_some() { vec![whole] } else { whole.split(',').map(str::trim).collect() };
        for name in names.into_iter().filter(|name| !name.is_empty()) {
            if !found.iter().any(|seen| seen == name) { found.push(name.to_string()); }
        }
    }
    found
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn a_role_is_the_first_that_is_not_the_main_artist() {
        assert_eq!(role_of(&json!({"roles": ["main-artist", "conductor"]})).as_deref(), Some("conductor"));
        assert_eq!(role_of(&json!({"roles": ["main-artist"]})), None);
        assert_eq!(role_of(&json!({"name": "Someone"})), None);
    }

    #[test]
    fn labels_are_words_and_unknown_roles_are_split() {
        assert_eq!(label("conductor"), "Conductor");
        assert_eq!(label("Chamber-Orchestra"), "Chamber Orchestra");
        assert_eq!(label("associatedPerformer"), "Associated Performer");
    }

    #[test]
    fn composers_are_laid_only_on_a_classical_record_and_under_their_table_name() {
        let mut classical = json!({});
        lay(&mut classical, &[("orchestra".into(), "Wiener Philharmoniker".into()), ("conductor".into(), "Sir Georg Solti".into())], &["Classical".into()], &["Wagner, Richard".into()]);
        let names: Vec<_> = classical["credits"].as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap(), c["role"].as_str().unwrap())).collect();
        assert_eq!(names, [("Sir Georg Solti", "conductor"), ("Wiener Philharmoniker", "orchestra"), ("Richard Wagner", "composer")]);
        let mut pop = json!({});
        lay(&mut pop, &[], &["Rock".into()], &["Lennon".into()]);
        assert!(pop["credits"].is_null());
    }
}
