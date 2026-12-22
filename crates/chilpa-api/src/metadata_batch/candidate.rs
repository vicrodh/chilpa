//! Candidate projections reuse the adapter's explicit file-to-release mapping.
use super::{
    fields::{self, Patch},
    lookup,
    model::Row,
    plans::{PlanRow, Targets},
    scope::{File, Scope},
    worker::Session,
};
use chilpa_meta::beets::{Candidate, Mapping};
use chilpa_meta::identity::{self, Claim, Decision, Member, Offer};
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

/// The fields that say which album a file is in once saved.
const GROUPING: [&str; 5] = ["album", "album_artist", "artist_credit", "disc_number", "disc_total"];

/// What a plan writes and says, before it is stored.
#[derive(Default)]
struct Planned {
    rows: Vec<(i64, PlanRow)>,
    choices: BTreeMap<String, Choice>,
    required: BTreeSet<&'static str>,
    errors: BTreeSet<String>,
    files: usize,
    changed: usize,
    unmatched: usize,
    skipped: usize,
    /// The release each file is written.
    written: HashMap<i64, String>,
}

impl Planned {
    /// What each file holds once the plan is applied, for the files it
    /// writes.
    fn after(&self, looked_up: &[(i64, Row, bool)]) -> HashMap<i64, Map<String, Value>> {
        self.rows
            .iter()
            .filter(|(_, row)| !row.patches.is_empty())
            .filter_map(|(id, row)| {
                let (_, file, _) = looked_up.iter().find(|(other, _, _)| other == id)?;
                let mut values = file.proposed();
                for patch in &row.patches {
                    let after = patch.result(values.get(&patch.field).unwrap_or(&Value::Null));
                    values.insert(patch.field.clone(), after);
                }
                Some((*id, values))
            })
            .collect()
    }

    fn same_rows(&self, other: &Planned) -> bool {
        let text = |rows: &[(i64, PlanRow)]| rows.iter().map(|(id, row)| (*id, serde_json::to_string(row).unwrap_or_default())).collect::<Vec<_>>();
        text(&self.rows) == text(&other.rows)
    }
}

/// A release match over the files of a lookup.
struct Match<'a> {
    request: &'a Request,
    fields: &'a BTreeSet<&'a str>,
    candidate: &'a Candidate,
    mappings: &'a HashMap<i64, &'a Mapping>,
    offer: &'a Offer,
    looked_up: &'a [(i64, Row, bool)],
}

impl Match<'_> {
    /// What the match writes in each chosen file, what the album's
    /// `decision` allows when only empty fields are filled; `at` says
    /// where each file is in the album.
    fn plan(&self, decision: Option<&Decision>, at: &HashMap<i64, usize>) -> Planned {
        let (request, fields, candidate) = (self.request, self.fields, self.candidate);
        let mut planned = Planned::default();
        for (id, row, chosen) in self.looked_up {
            if !*chosen {
                continue;
            }
            let id = *id;
            planned.files += 1;
            let before = row.proposed();
            let held = claim(&before);
            let Some(mapping) = self.mappings.get(&id) else {
                planned.unmatched += 1;
                let issue = chilpa_i18n::t("This candidate has no matching track for this file.");
                planned.rows.push((id, PlanRow { patches: Vec::new(), membership: None, issue }));
                continue;
            };
            let in_album = at.get(&id).copied();
            let decided = decision.zip(in_album);
            // Filling empty fields only, a file that says it is another
            // track or another release takes nothing of this one.
            let contradicts = match decided {
                Some((decision, at)) => decision.verdicts[at].contradicts(),
                None => self.offer.judge(&held, Some(mapping.index)).contradicts(),
            };
            if request.fill_empty_only && contradicts {
                planned.skipped += 1;
                let issue = chilpa_i18n::t("This file says it is another track, so it takes nothing from this match.");
                planned.rows.push((id, PlanRow { patches: Vec::new(), membership: None, issue }));
                continue;
            }
            let mut proposed = values(candidate, mapping.index);
            if !mapping.composers.is_empty() {
                proposed.insert("composers".into(), json!(mapping.composers));
            }
            let title = candidate.release.tracks[mapping.index].title.as_str();
            if let Some(work) = chilpa_library::work_titles::proposed_work(&mapping.work, title) {
                proposed.insert("work".into(), json!(work));
            }
            let offered: Vec<&'static str> = identity::IDENTITY.into_iter().filter(|field| proposed.contains_key(*field)).collect();
            let current = |field: &str| before.get(field).unwrap_or(&Value::Null);
            // The identity written goes whole. Filling empty fields only,
            // it is what the file holds nothing for and the album allows,
            // once any of it is written; what the file holds is never
            // asked for again.
            let whole: Option<Vec<&'static str>> = if request.fill_empty_only {
                let open: Vec<&'static str> = offered
                    .iter()
                    .copied()
                    .filter(|field| !identity::holds(current(field)) && decided.is_none_or(|(decision, at)| decision.allows(at, field)))
                    .collect();
                open.iter().any(|field| fields.contains(field)).then_some(open)
            } else {
                let identity_requested = fields
                    .iter()
                    .any(|field| field.starts_with("musicbrainz_") && offered.contains(field));
                let identified = !held.release.trim().is_empty();
                let positions = fields.iter().any(|field| offered.contains(field));
                (identity_requested || identified && positions).then(|| offered.clone())
            };
            if let Some(whole) = whole {
                let mut positions = std::collections::HashSet::new();
                if candidate.release.tracks.iter().any(|track| {
                    track.disc == 0
                        || track.number == 0
                        || track.disc > candidate.release.discs
                        || !positions.insert((track.disc, track.number))
                }) {
                    planned.errors.insert(chilpa_i18n::t(
                        "This candidate contains inconsistent disc or track positions.",
                    ));
                }
                for field in whole {
                    let value = &proposed[field];
                    let validation = Patch {
                        field: field.into(),
                        operation: "set".into(),
                        value: value.clone(),
                        group_key: None,
                    }
                    .validate();
                    if !identity::holds(value) || validation.is_err() {
                        planned.errors.insert(chilpa_i18n::t("This candidate does not contain a complete release identity and disc mapping."));
                    }
                    // What the file already says, in any case, is not
                    // asked for again.
                    if !same(current(field), value) && !fields.contains(field) {
                        planned.required.insert(field);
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
                let current = current(&field);
                // Filling empty fields only, what the album's decision
                // does not allow is not offered: a field with a value
                // is never replaced, chosen by hand either.
                if request.fill_empty_only
                    && (identity::holds(current) || decided.is_some_and(|(decision, at)| !decision.allows(at, &field)))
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
                planned.choices.entry(field.clone()).or_default().observe(current, &after, &invalid);
                if fields.contains(field.as_str()) {
                    if !invalid.is_empty() {
                        planned.errors.insert(invalid);
                    }
                    patches.push(patch);
                }
            }
            if let Some(release) = patches
                .iter()
                .find(|patch| patch.field == "musicbrainz_release_id")
                .and_then(|patch| patch.value.as_str())
            {
                planned.written.insert(id, identity::id_key(release));
            }
            if !patches.is_empty() {
                planned.changed += 1;
                planned.rows.push((id, PlanRow { patches, membership: None, issue: String::new() }));
            }
        }
        planned
    }
}

/// The name a message gives a file.
fn name(path: &str) -> String {
    Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Decides over the album `scope`, the files of the lookup paired by
/// `mappings`, and says where each looked-up file is in it.
pub(crate) fn decide(scope: &Scope, mappings: &HashMap<i64, &Mapping>, offer: &Offer) -> (Decision, HashMap<i64, usize>) {
    let members = scope
        .files
        .iter()
        .map(|file| member(&file.values, file.entry.and_then(|id| mappings.get(&id)).map(|mapping| mapping.index)))
        .collect();
    let at = scope.files.iter().enumerate().filter_map(|(at, file)| file.entry.map(|id| (id, at))).collect();
    (identity::decide(members, offer), at)
}

impl Session {
    pub fn candidate(&self, request: &Request) -> Result<(), String> {
        self.candidate_with(request, &AtomicBool::new(false))
    }

    /// Plans a release match over the files of a lookup. Filling empty
    /// fields only, the whole album is judged with [`identity::decide`]:
    /// its files outside the session are read first, outside the plan's
    /// transaction, and `cancel` stops that read. The album is judged as
    /// the plan leaves it: a file the plan puts in another album refuses
    /// the plan when that album decides otherwise.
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
        let none = HashMap::new();
        let mut scope = if request.fill_empty_only || joined {
            Some(self.album_scope(&group, &rows, &none, cancel)?)
        } else {
            None
        };
        let decided = scope
            .as_ref()
            .filter(|scope| !scope.over && scope.unreadable.is_none())
            .map(|scope| decide(scope, &mappings, &offer));
        let at = decided.as_ref().map(|(_, at)| at.clone()).unwrap_or_default();
        let decision = decided.map(|(decision, _)| decision);
        let matched = Match { request, fields: &fields, candidate: &candidate, mappings: &mappings, offer: &offer, looked_up: &looked_up };
        let mut planned = matched.plan(decision.as_ref(), &at);
        if planned.files == 0 {
            return Err(chilpa_i18n::t(
                "Select files from the captured lookup before preparing this candidate.",
            ));
        }
        // Filling empty fields only, the album is judged again as the plan
        // leaves it. A file it gains is judged with the rest, once: if the
        // plan changes, the file the plan moves is named and nothing is
        // filled.
        let mut moved = None;
        if let (true, Some(scope), Some(_)) = (request.fill_empty_only, scope.as_mut(), &decision) {
            let after = planned.after(&looked_up);
            if !after.is_empty() {
                let then = self.album_scope(&group, &rows, &after, cancel)?;
                let gained: Vec<File> = then
                    .files
                    .into_iter()
                    .filter(|file| !scope.files.iter().any(|known| known.entry.zip(file.entry).map_or(known.path == file.path, |(a, b)| a == b)))
                    .collect();
                let outside = scope.files.iter().chain(&gained).filter(|file| file.entry.is_none()).count();
                if then.over || outside > self.scope_cap.get() {
                    scope.over = true;
                } else if then.unreadable.is_some() {
                    scope.unreadable = then.unreadable;
                } else if !gained.is_empty() {
                    scope.files.extend(gained);
                    let (decision, at) = decide(scope, &mappings, &offer);
                    if !matched.plan(Some(&decision), &at).same_rows(&planned) {
                        moved = planned
                            .rows
                            .iter()
                            .find(|(_, row)| row.patches.iter().any(|patch| GROUPING.contains(&patch.field.as_str())))
                            .or(planned.rows.iter().find(|(_, row)| !row.patches.is_empty()))
                            .and_then(|(id, _)| looked_up.iter().find(|(other, _, _)| other == id))
                            .map(|(_, row, _)| name(&row.path));
                    }
                }
            }
        }
        // What the album decides keeps the plan, or nothing of it.
        let refusal = match (&scope, &decision) {
            (Some(scope), _) if scope.over => Some(chilpa_i18n::t(
                "This album has too many files to check, so nothing is filled from this match.",
            )),
            (Some(scope), _) if scope.unreadable.is_some() => scope.unreadable.as_deref().map(|path| {
                chilpa_i18n::t_args("{} could not be read, so nothing is filled from this match.", &[&name(path)])
            }),
            (Some(scope), Some(decision)) if request.fill_empty_only && decision.blocked.is_some() => decision.blocked.map(|at| {
                chilpa_i18n::t_args("{} names another release, so nothing is filled from this match.", &[&name(&scope.files[at].path)])
            }),
            _ => moved.map(|file| chilpa_i18n::t_args("{} would join another album once saved, so nothing is filled from this match.", &[&file])),
        };
        if let Some(refusal) = refusal {
            planned.rows.clear();
            planned.changed = 0;
            planned.choices.clear();
            planned.required.clear();
            planned.errors.insert(refusal);
        }
        let Planned { rows: planned_rows, choices, required, mut errors, files, changed, unmatched, skipped, written } = planned;
        if unmatched > 0 {
            errors.insert(chilpa_i18n::t("Some selected files have no mapping in this candidate. Adjust the selection before applying it."));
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
        let operation = || {
            self.manifest
                .clear_plan()
                .map_err(|error| error.to_string())?;
            for (id, row) in &planned_rows {
                put_row(self, *id, row)?;
            }
            let field_choices:Vec<_>=choices.iter().map(|(field,choice)| json!({"key":field,"field":field,"label":fields::label(field),"track":null,"title":"",
                "current":display(choice.current.as_ref().unwrap_or(&Value::Null)),"current_mixed":choice.current_mixed,
                "proposed":display(choice.proposed.as_ref().unwrap_or(&Value::Null)),"proposed_mixed":choice.proposed_mixed,
                "selected":fields.contains(field.as_str()),"invalid":choice.invalid})).collect();
            let mut plan = json!({"kind":"candidate","baseDataRevision":self.revision,"candidateKey":request.candidate_key,"groupKey":request.group_key,
                "title":lookup::summary_text(&candidate.release.title),"genresOperation":request.genres_operation,"fillEmptyOnly":request.fill_empty_only,"canApply":changed>0 && errors.is_empty(),
                "error":errors.iter().cloned().collect::<Vec<_>>().join(" "),"counts":{"files":files,"previewRows":self.manifest.plan_count().map_err(|error|error.to_string())?,"changed":changed,"unmatched":unmatched,"groupsBefore":1,"groupsAfter":1},
                "requiredFields":required,"fieldChoices":field_choices});
            plan["id"] = json!(self.plan_key(&plan)?);
            self.put_document("plan", &plan)
        };
        self.manifest.transaction(operation)
    }
}
