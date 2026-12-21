//! Candidate projections reuse the adapter's explicit file-to-release mapping.
use super::{
    fields::{self, Patch},
    lookup,
    model::Row,
    plans::{PlanRow, Targets},
    worker::Session,
};
use chilpa_meta::beets::Candidate;
use chilpa_meta::identity::{self, Claim, Member, Offer};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::AtomicBool;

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
/// The release a file names, as releases are counted.
fn named(claim: &Claim) -> Option<String> {
    Some(identity::id_key(&claim.release)).filter(|id| !id.is_empty())
}
/// A file of the album as [`identity::decide`] sees it.
pub(super) fn member(values: &Map<String, Value>, pair: Option<usize>) -> Member {
    Member {
        claim: claim(values),
        held: values.iter().filter(|(_, value)| identity::holds(value)).map(|(field, _)| field.clone()).collect(),
        pair,
        zero: values.get("track_number").and_then(Value::as_u64) == Some(0),
    }
}
/// Ids are the same in any case.
fn same(a: &Value, b: &Value) -> bool {
    match (a.as_str(), b.as_str()) {
        (Some(a), Some(b)) => identity::same_id(a, b),
        _ => a == b,
    }
}
fn put_row(session: &Session, id: i64, row: &PlanRow) -> Result<(), String> {
    session
        .manifest
        .put_plan_entry(id, &serde_json::to_string(row).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())
}

impl Session {
    pub fn candidate(&self, request: &Request) -> Result<(), String> {
        self.candidate_with(request, &AtomicBool::new(false))
    }

    /// Plans a release match over the files of a lookup. Filling empty
    /// fields only, the whole album is judged with [`identity::decide`]:
    /// its files outside the session are read first, outside the plan's
    /// transaction, and `cancel` stops that read.
    pub fn candidate_with(&self, request: &Request, cancel: &AtomicBool) -> Result<(), String> {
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
            .filter(|mapping| mapping.index < candidate.release.tracks.len())
            .map(|mapping| (mapping.track, mapping))
            .collect();
        // A join or a split not saved yet decides which album its files end
        // up in: their releases are judged once it is.
        let mut after = 0;
        while let Some(entry) = self
            .manifest
            .next_in_group(after, Some(group.as_str()))
            .map_err(|error| error.to_string())?
        {
            after = entry.id;
            if Row::read(&entry)?.membership.is_some() {
                return Err(chilpa_i18n::t(
                    "Save the pending album grouping before applying a release match.",
                ));
            }
        }
        let mut looked_up = Vec::new();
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
            let chosen = targets.as_ref().map_or(entry.selected, |ids| ids.contains(&id));
            looked_up.push((id, row, chosen));
        }
        let offer = Offer::from(&candidate.release);
        // Replacing values, only a joined group keeps files of two releases
        // together: a plain one is keyed by its release, so its files part.
        let joined = group.starts_with("local:");
        let rows: Vec<(i64, &Row)> = looked_up.iter().map(|(id, row, _)| (*id, row)).collect();
        let scope = if request.fill_empty_only || joined {
            Some(self.album_scope(&group, &rows, cancel)?)
        } else {
            None
        };
        let decision = scope.as_ref().filter(|scope| !scope.over && scope.unreadable.is_none()).map(|scope| {
            let members = scope
                .files
                .iter()
                .map(|file| member(&file.values, file.entry.and_then(|id| mappings.get(&id)).map(|mapping| mapping.index)))
                .collect();
            identity::decide(members, &offer)
        });
        // Where each looked-up file is in the album.
        let at: HashMap<i64, usize> = scope
            .iter()
            .flat_map(|scope| scope.files.iter().enumerate())
            .filter_map(|(at, file)| file.entry.map(|id| (id, at)))
            .collect();
        let mut choices = BTreeMap::<String, Choice>::new();
        let mut required = BTreeSet::new();
        let mut files = 0;
        let mut changed = 0;
        let mut unmatched = 0;
        let mut skipped = 0;
        let mut errors = BTreeSet::new();
        // The release each file of the album names once the plan is applied:
        // the one it is written, or the one it holds.
        let mut written = HashMap::<i64, String>::new();
        let operation = || {
            self.manifest
                .clear_plan()
                .map_err(|error| error.to_string())?;
            for (id, row, chosen) in &looked_up {
                if !*chosen {
                    continue;
                }
                let id = *id;
                files += 1;
                let before = row.proposed();
                let held = claim(&before);
                let Some(mapping) = mappings.get(&id) else {
                    unmatched += 1;
                    let missing = PlanRow {
                        patches: Vec::new(),
                        membership: None,
                        issue: chilpa_i18n::t(
                            "This candidate has no matching track for this file.",
                        ),
                    };
                    put_row(self, id, &missing)?;
                    continue;
                };
                let in_album = at.get(&id).copied();
                // Filling empty fields only, a file that says it is another
                // track or another release takes nothing of this one.
                let contradicts = match (&decision, in_album) {
                    (Some(decision), Some(at)) => decision.verdicts[at].contradicts(),
                    _ => offer.judge(&held, Some(mapping.index)).contradicts(),
                };
                if request.fill_empty_only && contradicts {
                    skipped += 1;
                    let kept = PlanRow {
                        patches: Vec::new(),
                        membership: None,
                        issue: chilpa_i18n::t("This file says it is another track, so it takes nothing from this match."),
                    };
                    put_row(self, id, &kept)?;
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
                let offered: Vec<&str> = identity::IDENTITY.into_iter().filter(|field| proposed.contains_key(*field)).collect();
                let identity_requested = fields
                    .iter()
                    .any(|field| field.starts_with("musicbrainz_") && offered.contains(field));
                let identified = !held.release.trim().is_empty();
                let positions = fields.iter().any(|field| offered.contains(field));
                // Filling empty fields only, the decision keeps the identity
                // whole: what the file holds is never asked for again.
                if !request.fill_empty_only && (identity_requested || identified && positions) {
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
                    for field in &offered {
                        let value = &proposed[*field];
                        let validation = Patch {
                            field: (*field).into(),
                            operation: "set".into(),
                            value: value.clone(),
                            group_key: None,
                        }
                        .validate();
                        if !identity::holds(value) || validation.is_err() {
                            errors.insert(chilpa_i18n::t("This candidate does not contain a complete release identity and disc mapping."));
                        }
                        // What the file already says, in any case, is not
                        // asked for again.
                        if !same(before.get(*field).unwrap_or(&Value::Null), value) && !fields.contains(field) {
                            required.insert(*field);
                        }
                    }
                }
                let mut patches = Vec::new();
                for (field, value) in proposed.into_iter().filter(|(_, value)| identity::holds(value)) {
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
                    // Filling empty fields only, what the album's decision
                    // does not allow is not offered: a field with a value
                    // is never replaced, chosen by hand either.
                    if request.fill_empty_only
                        && (identity::holds(current)
                            || decision.as_ref().zip(in_album).is_some_and(|(decision, at)| !decision.allows(at, &field)))
                    {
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
                if let Some(release) = patches
                    .iter()
                    .find(|patch| patch.field == "musicbrainz_release_id")
                    .and_then(|patch| patch.value.as_str())
                {
                    written.insert(id, identity::id_key(release));
                }
                if !patches.is_empty() {
                    changed += 1;
                    put_row(self, id, &PlanRow { patches, membership: None, issue: String::new() })?;
                }
            }
            if files == 0 {
                return Err(chilpa_i18n::t(
                    "Select files from the captured lookup before preparing this candidate.",
                ));
            }
            if unmatched > 0 {
                errors.insert(chilpa_i18n::t("Some selected files have no mapping in this candidate. Adjust the selection before applying it."));
            }
            // What the album decides keeps the plan, or nothing of it.
            let refusal = match (&scope, &decision) {
                (Some(scope), _) if scope.over => Some(chilpa_i18n::t(
                    "This album has too many files to check, so nothing is filled from this match.",
                )),
                (Some(scope), _) if scope.unreadable.is_some() => scope.unreadable.as_deref().map(|path| {
                    let name = Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    chilpa_i18n::t_args("{} could not be read, so nothing is filled from this match.", &[&name])
                }),
                (Some(scope), Some(decision)) if request.fill_empty_only => decision.blocked.map(|at| {
                    let name = Path::new(&scope.files[at].path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    chilpa_i18n::t_args("{} names another release, so nothing is filled from this match.", &[&name])
                }),
                _ => None,
            };
            if let Some(refusal) = refusal {
                self.manifest
                    .clear_plan()
                    .map_err(|error| error.to_string())?;
                changed = 0;
                choices.clear();
                required.clear();
                errors.insert(refusal);
            }
            if !required.is_empty() {
                errors.insert(chilpa_i18n::t(
                    "Select the required release identity fields together.",
                ));
            }
            if !request.fill_empty_only && joined && !written.is_empty() {
                let releases: BTreeSet<String> = scope
                    .iter()
                    .flat_map(|scope| &scope.files)
                    .filter_map(|file| file.entry.and_then(|id| written.get(&id).cloned()).or_else(|| named(&claim(&file.values))))
                    .collect();
                if releases.len() > 1 {
                    errors.insert(chilpa_i18n::t("These files identify different releases. Choose a real release match before joining them."));
                }
            }
            if changed == 0 && errors.is_empty() && !fields.is_empty() {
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
