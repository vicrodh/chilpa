//! Candidate projections reuse the adapter's explicit file-to-release mapping.
use super::{
    fields::{self, Patch},
    lookup,
    model::Row,
    plans::{PlanRow, Targets},
    worker::Session,
};
use chilpa_meta::beets::Candidate;
use chilpa_meta::identity::{self, Claim, Offer, Place, Verdict};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    candidate_key: String,
    group_key: String,
    data_revision: u64,
    targets: Targets,
    fields: Vec<String>,
    #[serde(default = "add_genres")]
    genres_operation: String,
    #[serde(default)]
    fill_empty_only: bool,
}
fn add_genres() -> String {
    "append_unique".into()
}
const IDENTITY: [&str; 8] = [
    "musicbrainz_release_id",
    "musicbrainz_release_group_id",
    "musicbrainz_recording_id",
    "musicbrainz_track_id",
    "disc_number",
    "disc_total",
    "track_number",
    "track_total",
];
#[derive(Default)]
struct Choice {
    current: Option<Value>,
    proposed: Option<Value>,
    current_mixed: bool,
    proposed_mixed: bool,
    invalid: String,
}
impl Choice {
    fn observe(&mut self, current: &Value, proposed: &Value, invalid: &str) {
        self.current_mixed |= self.current.as_ref().is_some_and(|held| held != current);
        self.proposed_mixed |= self.proposed.as_ref().is_some_and(|held| held != proposed);
        self.current.get_or_insert_with(|| current.clone());
        self.proposed.get_or_insert_with(|| proposed.clone());
        if !invalid.is_empty() {
            self.invalid = invalid.into();
        }
    }
}
fn display(value: &Value) -> String {
    let text = match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(values) => values
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; "),
        value => value.to_string(),
    };
    lookup::summary_text(&text)
}

fn values(candidate: &Candidate, index: usize) -> Map<String, Value> {
    let release = &candidate.release;
    let track = &release.tracks[index];
    let credits = if track.credits.is_empty() {
        &release.credits
    } else {
        &track.credits
    };
    let line = |credits: &[chilpa_meta::beets::Credit]| {
        credits
            .iter()
            .map(|credit| format!("{}{}", credit.name, credit.join))
            .collect::<String>()
            .trim()
            .to_string()
    };
    let names = |credits: &[chilpa_meta::beets::Credit]| {
        credits
            .iter()
            .map(|credit| credit.name.clone())
            .collect::<Vec<_>>()
    };
    let ids = |credits: &[chilpa_meta::beets::Credit]| {
        credits
            .iter()
            .filter(|credit| !credit.id.is_empty())
            .map(|credit| credit.id.clone())
            .collect::<Vec<_>>()
    };
    let total = release
        .tracks
        .iter()
        .filter(|other| other.disc == track.disc)
        .count();
    let disc_total = release.discs.max(
        release
            .tracks
            .iter()
            .map(|track| track.disc)
            .max()
            .unwrap_or(0),
    );
    json!({"album":release.title,"album_artist":line(&release.credits),"album_artists":names(&release.credits),
        "date":release.date,"genres":release.genres,"label":release.label,"catalog_number":release.catalog_number,
        "title":track.title,"artist_credit":line(credits),"artists":names(credits),"track_number":track.number,"disc_number":track.disc,
        "track_total":total,"disc_total":disc_total,"disc_subtitle":release.media_titles.get(track.disc.saturating_sub(1) as usize),
        "musicbrainz_release_id":release.id,"musicbrainz_release_group_id":release.release_group_id,
        "musicbrainz_album_artist_ids":ids(&release.credits),"musicbrainz_artist_ids":ids(credits),
        "musicbrainz_recording_id":track.recording_id,"musicbrainz_track_id":track.track_id}).as_object().unwrap().clone()
}
/// Ids are the same in any case.
fn same(field: &str, a: &Value, b: &Value) -> bool {
    match (a.as_str(), b.as_str()) {
        (Some(a), Some(b)) if field.starts_with("musicbrainz_") => identity::same_id(a, b),
        _ => a == b,
    }
}
/// What a file says it is, from its values.
fn claim(values: &Map<String, Value>) -> Claim {
    let text = |field: &str| values.get(field).and_then(Value::as_str).unwrap_or_default().to_string();
    let number = |field: &str| {
        values
            .get(field)
            .and_then(Value::as_u64)
            .and_then(|number| u32::try_from(number).ok())
            .unwrap_or(0)
    };
    Claim {
        release: text("musicbrainz_release_id"),
        release_group: text("musicbrainz_release_group_id"),
        recording: text("musicbrainz_recording_id"),
        track: text("musicbrainz_track_id"),
        disc: number("disc_number"),
        disc_total: number("disc_total"),
        number: number("track_number"),
        track_total: number("track_total"),
    }
}
fn offer(release: &chilpa_meta::beets::Release) -> Offer {
    let tracks = release
        .tracks
        .iter()
        .map(|track| Place {
            disc: track.disc.into(),
            number: track.number.into(),
            recording: track.recording_id.clone(),
            track: track.track_id.clone(),
        })
        .collect();
    Offer::new(&release.id, &release.release_group_id, release.discs.into(), tracks)
}
/// The release a file names, as releases are counted.
fn named(claim: &Claim) -> Option<String> {
    Some(identity::id_key(&claim.release)).filter(|id| !id.is_empty())
}
fn has_value(value: &Value) -> bool {
    !value.is_null()
        && value.as_str() != Some("")
        && value.as_array().is_none_or(|values| !values.is_empty())
        && value.as_u64() != Some(0)
}

impl Session {
    pub fn candidate_with(&self, request: &Request, cancel: &std::sync::atomic::AtomicBool) -> Result<(), String> {
        let _ = cancel;
        self.candidate(request)
    }

    pub fn candidate(&self, request: &Request) -> Result<(), String> {
        self.check_revision(request.data_revision)?;
        let group = self.group(&request.group_key)?;
        if request.fields.len() > 64
            || !matches!(request.genres_operation.as_str(), "set" | "append_unique")
        {
            return Err(chilpa_i18n::t(
                "Choose supported fields and a genre operation.",
            ));
        }
        let fields: BTreeSet<_> = request.fields.iter().map(String::as_str).collect();
        if fields
            .iter()
            .any(|field| fields::definition(field).is_none())
        {
            return Err(chilpa_i18n::t(
                "The candidate includes an unsupported metadata field.",
            ));
        }
        let body = self
            .manifest
            .document("candidate", &request.candidate_key)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| {
                chilpa_i18n::t("Look up this group again to choose a current candidate.")
            })?;
        let body: Value = serde_json::from_str(&body).map_err(|error| error.to_string())?;
        if body["group"] != group {
            return Err(chilpa_i18n::t(
                "The candidate belongs to another metadata group.",
            ));
        }
        let candidate: Candidate =
            serde_json::from_value(body["candidate"].clone()).map_err(|error| error.to_string())?;
        let evidence = body["evidence"]
            .as_object()
            .ok_or_else(|| chilpa_i18n::t("The metadata lookup has no saved selection."))?;
        let targets = self.target_ids(&request.targets)?;
        if targets
            .as_ref()
            .is_some_and(|ids| ids.iter().any(|id| !evidence.contains_key(&id.to_string())))
        {
            return Err(chilpa_i18n::t(
                "Some selected files were outside this lookup. Look up the selected group again.",
            ));
        }
        let mappings: HashMap<_, _> = candidate
            .mappings
            .iter()
            .map(|mapping| (mapping.track, mapping))
            .collect();
        let offer = offer(&candidate.release);
        let mut choices = BTreeMap::<String, Choice>::new();
        let mut required = BTreeSet::new();
        let mut files = 0;
        let mut changed = 0;
        let mut unmatched = 0;
        let mut errors = BTreeSet::new();
        let mut skipped = 0;
        // What the group is an album of, to find the rest of the album.
        let mut album = super::siblings::Album::default();
        // The release each file of the group names once the plan is applied,
        // from what it would say: its pending changes count. Replacing
        // values, only a joined group keeps files of two releases together:
        // a plain one is keyed by its release, so its files part.
        let joined = group.starts_with("local:");
        let mut releases = BTreeSet::new();
        let mut writes_release = false;
        // Filling empty fields only, a file of the group that names another
        // release, looked up or not, keeps this one out of all of them.
        let mut elsewhere = false;
        let operation = || {
            self.manifest
                .clear_plan()
                .map_err(|error| error.to_string())?;
            let mut after = 0;
            while let Some(entry) = self
                .manifest
                .next_in_group(after, Some(group.as_str()))
                .map_err(|error| error.to_string())?
            {
                after = entry.id;
                let row = Row::read(&entry)?;
                // A join or a split not saved yet decides which album its
                // files end up in: their releases are judged once it is.
                if row.membership.is_some() {
                    return Err(chilpa_i18n::t(
                        "Save the pending album grouping before applying a release match.",
                    ));
                }
                if evidence.contains_key(&entry.id.to_string()) {
                    continue;
                }
                let held = claim(&row.proposed());
                elsewhere |= offer.judge(&held, None) == Verdict::OtherRelease;
                releases.extend(named(&held));
                album.note(&row);
            }
            for (key, expected) in evidence {
                let id = key.parse::<i64>().map_err(|error| error.to_string())?;
                let entry = self
                    .manifest
                    .entry(id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| {
                        chilpa_i18n::t("A lookup file is no longer in the current selection.")
                    })?;
                let row = Row::read(&entry)?;
                if lookup::evidence(&row)? != expected.as_str().unwrap_or_default() {
                    return Err(chilpa_i18n::t(
                        "Metadata changed after lookup. Look up this group again.",
                    ));
                }
                album.note(&row);
                let before = row.proposed();
                let held = claim(&before);
                let mapping = mappings
                    .get(&id)
                    .filter(|mapping| mapping.index < candidate.release.tracks.len());
                let verdict = offer.judge(&held, mapping.map(|mapping| mapping.index));
                elsewhere |= verdict == Verdict::OtherRelease;
                if !targets
                    .as_ref()
                    .map_or(entry.selected, |ids| ids.contains(&id))
                {
                    releases.extend(named(&held));
                    continue;
                }
                files += 1;
                let Some(mapping) = mapping else {
                    unmatched += 1;
                    releases.extend(named(&held));
                    let missing = PlanRow {
                        patches: Vec::new(),
                        membership: None,
                        issue: chilpa_i18n::t(
                            "This candidate has no matching track for this file.",
                        ),
                    };
                    self.manifest
                        .put_plan_entry(
                            id,
                            &serde_json::to_string(&missing).map_err(|error| error.to_string())?,
                        )
                        .map_err(|error| error.to_string())?;
                    continue;
                };
                // Filling empty fields only, a file that says it is another
                // track or another release takes nothing of this one.
                if request.fill_empty_only && verdict.contradicts() {
                    releases.extend(named(&held));
                    skipped += 1;
                    let kept = PlanRow {
                        patches: Vec::new(),
                        membership: None,
                        issue: chilpa_i18n::t("This file says it is another track, so it takes nothing from this match."),
                    };
                    self.manifest
                        .put_plan_entry(
                            id,
                            &serde_json::to_string(&kept).map_err(|error| error.to_string())?,
                        )
                        .map_err(|error| error.to_string())?;
                    continue;
                }
                let mut proposed = values(&candidate, mapping.index);
                if !mapping.composers.is_empty() {
                    proposed.insert("composers".into(), json!(mapping.composers));
                }
                let title = candidate.release.tracks[mapping.index].title.as_str();
                if let Some(work) = chilpa_library::work_titles::proposed_work(&mapping.work, title) {
                    proposed.insert("work".into(), json!(work));
                }
                let identity_requested = fields
                    .iter()
                    .any(|field| field.starts_with("musicbrainz_") && IDENTITY.contains(field));
                let identified = !held.release.trim().is_empty();
                let positions = fields.iter().any(|field| IDENTITY.contains(field));
                if identity_requested || identified && positions {
                    let mut positions = std::collections::HashSet::new();
                    if candidate.release.tracks.iter().any(|track| {
                        track.disc == 0
                            || track.number == 0
                            || track.disc > candidate.release.discs
                            || !positions.insert((track.disc, track.number))
                    }) {
                        errors.insert(chilpa_i18n::t(
                            "This candidate contains inconsistent disc or track positions.",
                        ));
                    }
                    for field in IDENTITY {
                        let value = proposed.get(field).unwrap_or(&Value::Null);
                        let validation = Patch {
                            field: field.into(),
                            operation: "set".into(),
                            value: value.clone(),
                            group_key: None,
                        }
                        .validate();
                        if !has_value(value) || validation.is_err() {
                            errors.insert(chilpa_i18n::t("This candidate does not contain a complete release identity and disc mapping."));
                        }
                        // What the file already says, in any case, is not
                        // asked for again.
                        if !same(field, before.get(field).unwrap_or(&Value::Null), value)
                            && !fields.contains(field)
                        {
                            required.insert(field);
                        }
                    }
                }
                let mut patches = Vec::new();
                for (field, value) in proposed.into_iter().filter(|(_, value)| has_value(value)) {
                    let patch = Patch {
                        field: field.clone(),
                        operation: if field == "genres" {
                            request.genres_operation.clone()
                        } else {
                            "set".into()
                        },
                        value,
                        group_key: None,
                    };
                    let current = before.get(&field).unwrap_or(&Value::Null);
                    if request.fill_empty_only && has_value(current) {
                        continue;
                    }
                    let after = patch.result(current);
                    if after == *current {
                        continue;
                    }
                    let invalid = patch.validate().err().unwrap_or_else(|| {
                        if !row.placed.contains(&field) {
                            chilpa_i18n::t("This field cannot be written to every selected file.")
                        } else {
                            String::new()
                        }
                    });
                    choices
                        .entry(field.clone())
                        .or_default()
                        .observe(current, &after, &invalid);
                    if fields.contains(field.as_str()) {
                        if !invalid.is_empty() {
                            errors.insert(invalid);
                        }
                        patches.push(patch);
                    }
                }
                match patches
                    .iter()
                    .find(|patch| patch.field == "musicbrainz_release_id")
                    .and_then(|patch| patch.value.as_str())
                {
                    Some(written) => {
                        writes_release = true;
                        releases.insert(identity::id_key(written));
                    }
                    None => releases.extend(named(&held)),
                }
                if !patches.is_empty() {
                    changed += 1;
                    let plan = PlanRow {
                        patches,
                        membership: None,
                        issue: String::new(),
                    };
                    self.manifest
                        .put_plan_entry(
                            id,
                            &serde_json::to_string(&plan).map_err(|error| error.to_string())?,
                        )
                        .map_err(|error| error.to_string())?;
                }
            }
            if files == 0 {
                return Err(chilpa_i18n::t(
                    "Select files from the captured lookup before preparing this candidate.",
                ));
            }
            // Saved with a release, files of the album left this group for
            // one of their own; they still name the album's release.
            if request.fill_empty_only && !elsewhere {
                elsewhere = self.album_names_another(&group, &album, &offer, claim)?;
            }
            if unmatched > 0 {
                errors.insert(chilpa_i18n::t("Some selected files have no mapping in this candidate. Adjust the selection before applying it."));
            }
            if request.fill_empty_only && elsewhere {
                self.manifest
                    .clear_plan()
                    .map_err(|error| error.to_string())?;
                changed = 0;
                choices.clear();
                required.clear();
                errors.insert(chilpa_i18n::t(
                    "A file of this album names another release, so nothing is filled from this match.",
                ));
            }
            if !required.is_empty() {
                errors.insert(chilpa_i18n::t(
                    "Select the required release identity fields together.",
                ));
            }
            if !request.fill_empty_only && joined && writes_release && releases.len() > 1 {
                errors.insert(chilpa_i18n::t("These files identify different releases. Choose a real release match before joining them."));
            }
            if changed == 0 && errors.is_empty() {
                errors.insert(if skipped > 0 {
                    chilpa_i18n::t("The selected files say they are other tracks, so nothing is filled from this match.")
                } else {
                    chilpa_i18n::t("The selected files already hold these values, so nothing changes.")
                });
            }
            let field_choices:Vec<_>=choices.into_iter().map(|(field,choice)| json!({"key":field,"field":field,"label":fields::label(&field),"track":null,"title":"",
                "current":display(choice.current.as_ref().unwrap_or(&Value::Null)),"current_mixed":choice.current_mixed,
                "proposed":display(choice.proposed.as_ref().unwrap_or(&Value::Null)),"proposed_mixed":choice.proposed_mixed,
                "selected":fields.contains(field.as_str()),"invalid":choice.invalid})).collect();
            let mut plan = json!({"kind":"candidate","baseDataRevision":self.revision,"candidateKey":request.candidate_key,"groupKey":request.group_key,
                "title":lookup::summary_text(&candidate.release.title),"genresOperation":request.genres_operation,"fillEmptyOnly":request.fill_empty_only,"canApply":changed>0 && errors.is_empty(),
                "error":errors.into_iter().collect::<Vec<_>>().join(" "),"counts":{"files":files,"previewRows":self.manifest.plan_count().map_err(|error|error.to_string())?,"changed":changed,"unmatched":unmatched,"groupsBefore":1,"groupsAfter":1},
                "requiredFields":required,"fieldChoices":field_choices});
            plan["id"] = json!(self.plan_key(&plan)?);
            self.put_document("plan", &plan)
        };
        self.manifest.transaction(operation)
    }
}
