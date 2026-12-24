//! I group people for the panel without losing their separate stored roles.

use chilpa_models::credits::{Contribution, Contributor, CreditRole, CreditScope};
use chilpa_meta::contributions::{Contribution as ExternalContribution, Entity};
use chilpa_i18n as i18n;
use serde_json::{json, Value};

fn label(role: CreditRole, relation: &str) -> &str {
    match role {
        CreditRole::Producer => i18n::mark("Producer"),
        CreditRole::RecordingEngineer => i18n::mark("Recording engineer"),
        CreditRole::Engineer => i18n::mark("Engineer"),
        CreditRole::MixEngineer => i18n::mark("Mixing engineer"),
        CreditRole::MasteringEngineer => i18n::mark("Mastering engineer"),
        CreditRole::Arranger => i18n::mark("Arranger"),
        CreditRole::Writer => i18n::mark("Writer"),
        CreditRole::Composer => i18n::mark("Composer"),
        CreditRole::Lyricist => i18n::mark("Lyricist"),
        CreditRole::Conductor => i18n::mark("Conductor"),
        CreditRole::Orchestra => i18n::mark("Orchestra"),
        CreditRole::Ensemble => i18n::mark("Ensemble"),
        CreditRole::Choir => i18n::mark("Choir"),
        CreditRole::Performer if relation == "instrument" => i18n::mark("Instrument"),
        CreditRole::Performer if relation == "vocal" => i18n::mark("Vocals"),
        CreditRole::Performer => i18n::mark("Performer"),
        CreditRole::Other => relation,
    }
}

pub(super) fn stored(credit: &ExternalContribution) -> Contribution {
    let role = match credit.relation.as_str() {
        "producer" | "executive producer" => CreditRole::Producer,
        "recording" => CreditRole::RecordingEngineer,
        "engineer" | "audio" => CreditRole::Engineer,
        "mix" | "mix-DJ" => CreditRole::MixEngineer,
        "mastering" => CreditRole::MasteringEngineer,
        "arranger" | "instrument arranger" | "vocal arranger" | "orchestrator" => CreditRole::Arranger,
        "writer" => CreditRole::Writer,
        "composer" => CreditRole::Composer,
        "lyricist" => CreditRole::Lyricist,
        "conductor" | "chief conductor" => CreditRole::Conductor,
        "orchestra" | "performing orchestra" => CreditRole::Orchestra,
        "ensemble" => CreditRole::Ensemble,
        "choir" | "choir vocals" => CreditRole::Choir,
        "instrument" | "vocal" | "performer" => CreditRole::Performer,
        _ => CreditRole::Other,
    };
    Contribution { contributor: Contributor { id: credit.id.clone(), name: credit.name.clone() },
        credited_name: credit.credited_name.clone(), role, relation: credit.relation.clone(), attributes: credit.attributes.clone(),
        scope: match credit.scope { Entity::Recording => CreditScope::Recording, Entity::Work => CreditScope::Work, Entity::Release => CreditScope::Release },
        entity_id: credit.entity_id.clone(), entity_title: credit.entity_title.clone() }
}

pub(super) fn rows(credits: &[ExternalContribution]) -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    for external in credits {
        let credit = stored(external);
        let role = json!({"label":label(credit.role, &credit.relation), "attributes":credit.attributes});
        if let Some(row) = rows.iter_mut().find(|row| row["id"] == credit.contributor.id) {
            let roles = row["role_labels"].as_array_mut().unwrap();
            if !roles.contains(&role) { roles.push(role); }
        } else {
            rows.push(json!({"id":credit.contributor.id, "name":credit.credited_name, "role_labels":[role],
                "source":"MusicBrainz", "link":format!("https://musicbrainz.org/artist/{}", credit.contributor.id)}));
        }
    }
    rows
}

/// The people the library credits on a track: its performers by role, and
/// then its composers.
pub(super) fn held(facts: &chilpa_library::TrackFacts) -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let composers = facts.composers.iter().map(|name| ("composer", "", name));
    for (role, played, name) in facts.roles.iter().map(|(role, played, name)| (role.as_str(), played.as_str(), name)).chain(composers) {
        // Said as MusicBrainz says it, so what both know is one role.
        let label = match role {
            "performer" if played.to_lowercase().contains("vocal") => label(CreditRole::Performer, "vocal").to_string(),
            "performer" if !played.is_empty() => label(CreditRole::Performer, "instrument").to_string(),
            _ => crate::album_roles::word(role),
        };
        let attributes: Vec<&str> = Some(played).filter(|played| !played.is_empty() && *played != "vocals").into_iter().collect();
        let role = json!({"label": label, "attributes": attributes});
        join(&mut rows, json!({"name": name, "role_labels": [role]}));
    }
    rows
}

/// Adds a person's row, or its roles to the row that already names them;
/// two identities under one name stay two people. A
/// role said with more detail, as an instrument, takes the plain one's place.
pub(super) fn join(rows: &mut Vec<Value>, person: Value) {
    let plain = |row: &Value| row["name"].as_str().unwrap_or_default().chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let name = plain(&person);
    let Some(row) = rows.iter_mut().find(|row| row["role_labels"].is_array() && plain(row) == name
        && (!row["id"].is_string() || !person["id"].is_string() || row["id"] == person["id"])) else { rows.push(person); return; };
    let mut roles = row["role_labels"].as_array().cloned().unwrap_or_default();
    for role in person["role_labels"].as_array().into_iter().flatten() {
        let detailed = |role: &Value| role["attributes"].as_array().is_some_and(|said| !said.is_empty());
        if detailed(role) { roles.retain(|known| known["label"] != role["label"] || detailed(known)); }
        else if roles.iter().any(|known| known["label"] == role["label"]) { continue; }
        if !roles.contains(role) { roles.push(role.clone()); }
    }
    row["role_labels"] = json!(roles);
    for key in ["id", "source", "link"] { if person[key].is_string() { row[key] = person[key].clone(); } }
}

pub(super) fn show(row: &mut Value) {
    let Some(roles) = row["role_labels"].as_array() else { return; };
    let roles: Vec<String> = roles.iter().map(|role| {
        let label = i18n::t(role["label"].as_str().unwrap_or_default());
        let attributes = role["attributes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        if attributes.is_empty() { label } else { format!("{label} ({attributes})") }
    }).collect();
    row["roles"] = json!(roles.join(", "));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ext(relation: &str) -> ExternalContribution {
        ExternalContribution {
            id: "00000000-0000-0000-0000-000000000001".into(),
            name: "Artist".into(),
            credited_name: "Artist".into(),
            relation: relation.into(),
            attributes: Vec::new(),
            scope: Entity::Recording,
            entity_id: "00000000-0000-0000-0000-000000000002".into(),
            entity_title: "Work".into(),
        }
    }

    #[test]
    fn classical_relations_map_to_distinct_credit_roles() {
        for (relation, expected, expected_label) in [
            ("conductor", CreditRole::Conductor, "Conductor"),
            ("chief conductor", CreditRole::Conductor, "Conductor"),
            ("orchestra", CreditRole::Orchestra, "Orchestra"),
            ("performing orchestra", CreditRole::Orchestra, "Orchestra"),
            ("ensemble", CreditRole::Ensemble, "Ensemble"),
            ("choir", CreditRole::Choir, "Choir"),
            ("choir vocals", CreditRole::Choir, "Choir"),
        ] {
            let credit = stored(&ext(relation));
            assert_eq!(credit.role, expected, "{relation}");
            assert_eq!(label(credit.role, relation), expected_label, "{relation}");
        }
        assert_eq!(stored(&ext("instrument")).role, CreditRole::Performer);
    }
}
