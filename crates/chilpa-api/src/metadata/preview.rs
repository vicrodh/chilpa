//! Field proposals over a stable editor draft. Creating a projection is read-only;
//! selections mutate the form only when Apply is requested, never the files.
//!
//! What a release may fill is decided by [`identity::decide`], the question
//! the batch asks too. What the listener marks or unmarks by hand lives in
//! `Editor::choices`, apart from the projection, so a projection made again
//! never loses it.
use super::{apply, draft::{Cell, Draft}, fields, Editor};
use chilpa_library::sidecar::join;
use chilpa_meta::identity::{self, Claim, Member, Offer, Reach};
use chilpa_meta::{display, Provider, Release};
use std::collections::{BTreeSet, HashMap};

/// What was marked or unmarked by hand, by the proposal's key and value.
pub(crate) type Choices = HashMap<(String, String), bool>;

pub(crate) struct Change {
    pub key: String,
    pub field: &'static str,
    pub row: Option<usize>,
    pub value: String,
    pub selected: bool,
    /// Marked unless chosen otherwise: everything but the genres and the
    /// classical fields.
    pub default: bool,
    pub restore: bool,
    /// Why the release may not fill it, when it may not. Empty otherwise.
    refused: String,
    /// Filling empty fields only, the form holds a value for it: it is
    /// never filled, by hand either.
    held: bool,
    at: usize,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ChangeView {
    pub key: String,
    pub field: &'static str,
    pub label: String,
    pub track: Option<i64>,
    pub title: String,
    pub current: String,
    pub current_mixed: bool,
    pub proposed: String,
    pub proposed_mixed: bool,
    pub selected: bool,
    pub invalid: String,
    /// The form holds a value and only empty fields are filled: it cannot
    /// be marked.
    pub held: bool,
    /// Of the works and credits, which are proposed unmarked.
    pub classical: bool,
}

impl Change {
    fn cell<'a>(&self, draft: &'a Draft) -> &'a Cell {
        self.row.map_or_else(|| &draft.album[self.at], |row| &draft.rows[row].cells[self.at])
    }
    fn proposed<'a>(&'a self, draft: &'a Draft) -> (&'a str, bool) {
        if self.restore { self.cell(draft).initial() } else { (self.value.as_str(), false) }
    }
    /// The field as the tags and [`identity::RECORD`] name it.
    fn tag_name(&self) -> &'static str {
        if self.row.is_none() && self.field == "title" { "album" } else { self.field }
    }
    pub fn differs(&self, draft: &Draft) -> bool {
        let cell = self.cell(draft);
        let (value, mixed) = self.proposed(draft);
        let field = if self.row.is_some() { &fields::TRACK[self.at] } else { &fields::ALBUM[self.at] };
        cell.mixed != mixed || !fields::same(field.kind, &cell.now, value)
    }
    /// Why it cannot be marked: the release may not fill it, or the value
    /// cannot be saved. Empty when it can.
    fn invalid(&self, draft: &Draft) -> String {
        let (proposed, mixed) = self.proposed(draft);
        let definition = if self.row.is_some() { &fields::TRACK[self.at] } else { &fields::ALBUM[self.at] };
        if !self.refused.is_empty() { self.refused.clone() } else if mixed { String::new() } else { fields::invalid(definition, self.row.is_some(), proposed) }
    }
    /// Whether the form holds a value for it.
    fn holds(&self, draft: &Draft) -> bool {
        let field = if self.row.is_some() { &fields::TRACK[self.at] } else { &fields::ALBUM[self.at] };
        holds(field.kind, self.cell(draft))
    }
    /// Whether it can be marked, by hand or by default.
    pub fn markable(&self, draft: &Draft) -> bool {
        !self.held && self.invalid(draft).is_empty()
    }
    pub fn view(&self, draft: &Draft) -> ChangeView {
        let cell = self.cell(draft);
        let (proposed, mixed) = self.proposed(draft);
        ChangeView { key:self.key.clone(), field:self.field, label:fields::label(self.field,self.row.is_some()), track:self.row.map(|row| draft.rows[row].track.id),
            title:self.row.map(|row| draft.rows[row].track.title.clone()).unwrap_or_default(), current:cell.now.clone(),
            current_mixed:cell.mixed, proposed:proposed.to_string(), proposed_mixed:mixed, selected:self.selected,
            invalid:self.invalid(draft), held:self.held, classical:CLASSICAL.contains(&self.field) }
    }
    pub fn apply(&self, draft: &mut Draft) {
        if self.restore {
            if let Some(row) = self.row { draft.rows[row].cells[self.at].revert(); }
            else { draft.album[self.at].revert(); }
        } else if let Some(row) = self.row {
            draft.set_track(draft.rows[row].track.id, self.field, &self.value);
        } else { draft.set_album(self.field, &self.value); }
    }
}

pub(crate) struct Projection { pub changes:Vec<Change>, pub matched:usize }

/// What the work graph adds to a release. It is proposed for every release,
/// classical or not, and left unmarked for the listener to choose.
const CLASSICAL: [&str; 20] = ["album_composers", "work", "section", "movement", "movement_number", "movement_total",
    "work_type", "opus", "composers", "composer_sort", "musicbrainz_composer_ids", "musicbrainz_work_id",
    "musicbrainz_recording_work_id", "lyricists", "arrangers", "conductors", "orchestras", "ensembles", "choirs", "performers"];

impl Projection {
    fn push(&mut self, draft: &Draft, row: Option<usize>, name: &'static str, value: String, restore: bool) {
        if !restore && value.is_empty() { return; }
        let at = if row.is_some() { fields::track(name) } else { fields::album(name) };
        let Some(at) = at else { return };
        if row.is_some_and(|row| name == "track_number" && draft.rows[row].number_locked()) { return; }
        let field = if row.is_some() { &fields::TRACK[at] } else { &fields::ALBUM[at] };
        let value = fields::normalize(field.kind, &value);
        let key = row.map_or_else(|| format!("album:{name}"), |row| format!("track:{}:{name}", draft.rows[row].track.id));
        let default = name != "genres";
        let change = Change { key, field:name, row, value, selected:default, default, restore, refused:String::new(), held:false, at };
        let cell = change.cell(draft);
        let (proposed, mixed) = change.proposed(draft);
        if cell.mixed == mixed && fields::same(field.kind, &cell.now, proposed) { return; }
        self.changes.push(change);
    }

    /// A field of the release as proposed: marked, unless it is one of
    /// [`CLASSICAL`].
    fn propose(&mut self, draft: &Draft, row: Option<usize>, name: &'static str, value: String) {
        let at = self.changes.len();
        self.push(draft, row, name, value, false);
        if CLASSICAL.contains(&name) {
            if let Some(change) = self.changes.get_mut(at) { change.default = false; }
        }
    }

    /// Filling empty fields only: asks [`identity::decide`] about every
    /// file of the record. A field the form holds is never filled; one the
    /// release may not fill says why. The record has one cell for all its
    /// files, so its fields are filled only when every file may take them.
    fn keep_to_empty(&mut self, draft: &Draft, release: &Release, medium: u16, pairs: &[Option<usize>]) {
        let paired: Vec<Option<usize>> = (0..draft.rows.len()).map(|row| pairs.get(row).copied().flatten()
            .filter(|at| release.tracks.get(*at).is_some_and(|track| medium == 0 || track.disc == medium))).collect();
        let record: BTreeSet<String> = self.changes.iter().filter(|change| change.row.is_none() && !change.restore && change.holds(draft))
            .map(|change| change.tag_name().to_string()).collect();
        let mut held = vec![record; draft.rows.len()];
        for change in self.changes.iter().filter(|change| !change.restore && change.holds(draft)) {
            if let Some(row) = change.row { held[row].insert(change.field.to_string()); }
        }
        let scope = held.into_iter().enumerate().map(|(row, held)| Member { claim: claim(draft, row, release.provider), held,
            pair: paired[row], zero: zero(draft, row) }).collect();
        let decision = identity::decide(scope, &Offer::from(release));
        let contradicted = decision.blocked.is_some() || decision.verdicts.iter().any(|verdict| verdict.contradicts());
        let why = chilpa_i18n::t("A file of this record says it is another track or release, so nothing is filled from this match.");
        let unpaired = chilpa_i18n::t("A file of this record has no track in this match, so the record's fields are not filled.");
        for change in &mut self.changes {
            if change.restore { continue; }
            change.held = change.holds(draft);
            // A track's field for its row, a record's for every row.
            let allowed = match change.row {
                Some(row) => decision.allows(row, change.tag_name()),
                None => decision.allows_every(change.tag_name()),
            };
            if allowed || change.held { continue; }
            let contradicts = match change.row {
                Some(row) => decision.blocked.is_some() || decision.verdicts[row].contradicts(),
                None => contradicted,
            };
            change.refused = if contradicts { why.clone() } else { unpaired.clone() };
        }
    }

    /// Marks each proposal as `choices` say, or as it is by default: never
    /// one the release may not fill, one that cannot be saved, or one the
    /// form holds a value for when only empty fields are filled.
    fn settle(&mut self, draft: &Draft, choices: &Choices) {
        for change in &mut self.changes {
            let chosen = choices.get(&(change.key.clone(), change.value.clone())).copied();
            change.selected = change.markable(draft) && chosen.unwrap_or(change.default);
        }
    }
}

/// Whether the form holds a value in `cell`, as [`identity::holds`] says
/// for the batch: a number field is read as a number.
fn holds(kind: fields::Kind, cell: &Cell) -> bool {
    let number = matches!(kind, fields::Kind::Number).then(|| cell.now.trim().parse::<u64>().ok()).flatten();
    cell.mixed || identity::holds(&number.map_or_else(|| serde_json::Value::from(cell.now.as_str()), serde_json::Value::from))
}

/// What a row of the form says it is, pending edits included, in the ids
/// of the provider that is asked.
fn claim(draft: &Draft, row: usize, provider: Provider) -> Claim {
    let from_musicbrainz = provider == Provider::MusicBrainz;
    let cells = &draft.rows[row].cells;
    let cell = |name: &str| fields::track(name).map_or(String::new(), |at| cells[at].now.trim().to_string());
    let number = |name: &str| cell(name).parse::<u32>().unwrap_or(0);
    let id = |text: String| if from_musicbrainz { text } else { String::new() };
    Claim {
        release: draft.album_value(row, if from_musicbrainz { "musicbrainz_release_id" } else { "discogs_release_id" }),
        release_group: id(draft.album_value(row, "musicbrainz_release_group_id")),
        recording: id(cell("musicbrainz_recording_id")),
        track: id(cell("musicbrainz_track_id")),
        disc: number("disc_number"),
        disc_total: draft.rows[row].disc_total,
        number: number("track_number"),
        track_total: draft.rows[row].track_total,
    }
}

/// Whether a row's number is written and is zero: a pregap, where the
/// release has one.
fn zero(draft: &Draft, row: usize) -> bool {
    fields::track("track_number").is_some_and(|at| draft.rows[row].cells[at].now.trim().parse::<u32>() == Ok(0))
}

/// What a release proposes for the form, nothing judged or marked yet.
fn proposals(draft: &Draft, release: &Release, medium: u16, spelled: &dyn Fn(&str) -> String, pairs: &[Option<usize>]) -> Projection {
    let mut plan = Projection { changes:Vec::new(), matched:0 };
    let from_musicbrainz = release.provider == Provider::MusicBrainz;
    let at_disc = fields::track("disc_number").unwrap_or(0);
    let local_discs: BTreeSet<u16> = draft.rows.iter().filter_map(|row| row.cells[at_disc].now.parse().ok()).collect();
    let whole_box = local_discs.len() > 1;
    if whole_box && release.catalog_numbers.len() > 1 {
        let cell = draft.album_cell("catalog_number");
        if cell.dirty() && release.catalog_numbers.iter().any(|number| number.eq_ignore_ascii_case(&cell.now)) {
            plan.push(draft, None, "catalog_number", String::new(), true);
        }
    }
    let genres: Vec<_> = release.genres.iter().map(|genre| spelled(genre)).collect();
    let mut album = vec![("title",release.title.clone()), ("album_artist",display(&release.credits)),
        ("album_artists",apply::names(&release.credits)), ("album_composers",join(&release.album_composers)),
        ("genres",join(&genres)), ("label",release.label.clone())];
    let catalog = if whole_box || medium == 0 && release.catalog_numbers.len() > 1 { String::new() }
        else if medium > 0 { release.catalog_numbers.get(usize::from(medium - 1)).cloned().unwrap_or_else(|| release.catalog_number.clone()) }
        else { release.catalog_number.clone() };
    album.push(("catalog_number",catalog));
    if fields::is_date(&release.date) { album.push(("date",release.date.clone())); }
    if from_musicbrainz {
        album.extend([("musicbrainz_release_id",release.id.clone()), ("musicbrainz_release_group_id",release.release_group_id.clone()),
            ("musicbrainz_album_artist_ids",apply::ids(&release.credits))]);
    } else { album.push(("discogs_release_id",release.id.clone())); }
    if medium == 0 || !whole_box { for (name, value) in album { plan.propose(draft, None, name, value); } }
    for (row, found) in pairs.iter().enumerate().take(draft.rows.len()) {
        let Some(track) = found.and_then(|at| release.tracks.get(at)).filter(|track| medium == 0 || track.disc == medium) else { continue };
        plan.matched += 1;
        let mut values = vec![("title",track.title.clone())];
        if track.disc > 0 {
            values.push(("disc_number",track.disc.to_string()));
            if let Some(title) = release.media_titles.get(usize::from(track.disc - 1)).filter(|title| !title.trim().is_empty()) {
                values.push(("disc_subtitle",title.trim().to_string()));
            }
        }
        if track.number > 0 { values.push(("track_number",track.number.to_string())); }
        if !track.credits.is_empty() {
            values.extend([("artist_credit",display(&track.credits)), ("artists",apply::names(&track.credits))]);
            if from_musicbrainz { values.push(("musicbrainz_artist_ids",apply::ids(&track.credits))); }
        }
        if from_musicbrainz { values.extend([("musicbrainz_recording_id",track.recording_id.clone()), ("musicbrainz_track_id",track.track_id.clone())]); }
        values.extend([
            ("work", track.work.clone()),
            ("section", track.section.clone()),
            ("movement", track.movement.clone()),
            ("movement_number", if track.movement_number > 0 { track.movement_number.to_string() } else { String::new() }),
            ("movement_total", if track.movement_total > 0 { track.movement_total.to_string() } else { String::new() }),
            ("work_type", track.work_type.clone()),
            ("opus", track.opus.clone()),
            ("composers", join(&track.composers)),
            ("composer_sort", join(&track.composer_sort)),
            ("musicbrainz_composer_ids", join(&track.composer_ids)),
            ("musicbrainz_work_id", track.work_id.clone()),
            ("musicbrainz_recording_work_id", track.recording_work_id.clone()),
            ("lyricists", join(&track.lyricists)),
            ("arrangers", join(&track.arrangers)),
            ("conductors", join(&track.conductors)),
            ("orchestras", join(&track.orchestras)),
            ("ensembles", join(&track.ensembles)),
            ("choirs", join(&track.choirs)),
            ("performers", join(&track.performers)),
        ]);
        for (name,value) in values { plan.propose(draft, Some(row), name, value); }
    }
    plan
}

pub(crate) fn project(draft: &Draft, release: &Release, medium: u16, spelled: &dyn Fn(&str) -> String, explicit: Option<&[Option<usize>]>) -> Projection {
    project_with_mode(draft, release, medium, spelled, explicit, false)
}

pub(crate) fn project_with_mode(
    draft: &Draft,
    release: &Release,
    medium: u16,
    spelled: &dyn Fn(&str) -> String,
    explicit: Option<&[Option<usize>]>,
    fill_empty_only: bool,
) -> Projection {
    let pairs = explicit.map(|pairs| pairs.to_vec()).unwrap_or_else(|| apply::pair_for(draft, release, medium));
    let mut plan = proposals(draft, release, medium, spelled, &pairs);
    if fill_empty_only { plan.keep_to_empty(draft, release, medium, &pairs); }
    plan.settle(draft, &Choices::new());
    plan
}

impl Editor {
    /// Proposes the release over the form, decides what it may fill, and
    /// marks what the listener chose. Every hand edit of the form waits for
    /// the end of the edit, a change of mode or of disc, or Apply.
    pub(crate) fn rebuild_preview(&mut self) {
        self.changes.clear(); self.preview_matched = 0; self.stale = false;
        let (Some(draft), Some(release)) = (&self.draft, &self.release) else { return };
        #[cfg(test)]
        { self.decisions += 1; }
        // What was chosen on another release is not a choice on this one.
        if self.chosen_for != release.id {
            self.choices.clear();
            self.chosen_for = release.id.clone();
        }
        let pairs = self.beets.pairs(draft, release).unwrap_or_else(|| apply::pair_for(draft, release, self.selected_disc));
        let mut plan = proposals(draft, release, self.selected_disc, &str::to_string, &pairs);
        if let Some(candidate) = self.beets.selected_candidate() {
            for mapping in &candidate.mappings {
                let Some(row) = draft.row(mapping.track) else { continue };
                if self.selected_disc > 0 && release.tracks.get(mapping.index).is_none_or(|track| track.disc != self.selected_disc) { continue; }
                let track = release.tracks.get(mapping.index);
                // What the release itself says of its works stands.
                if track.is_none_or(|track| track.composers.is_empty()) {
                    plan.propose(draft, Some(row), "composers", join(&mapping.composers));
                }
                if track.is_none_or(|track| track.work.is_empty()) {
                    let title = track.map_or("", |track| track.title.as_str());
                    plan.propose(draft, Some(row), "work", chilpa_library::work_titles::proposed_work(&mapping.work, title).unwrap_or_default());
                }
            }
        }
        // What the lookup adds is judged like the rest.
        if self.fill_empty_only { plan.keep_to_empty(draft, release, self.selected_disc, &pairs); }
        plan.settle(draft, &self.choices);
        self.preview_matched = plan.matched;
        self.changes = plan.changes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::draft::testing;
    use chilpa_meta::{Credit, ReleaseTrack};

    #[test]
    fn fill_empty_only_deselects_existing_fields_and_projects_classical_metadata() {
        let draft = testing::plain();
        let mut release = Release {
            provider: Provider::MusicBrainz,
            id: "3d3207f9-c4c2-425c-a364-f359b4320805".into(),
            title: "New Title".into(),
            credits: vec![Credit { name: "Artist".into(), join: String::new(), id: "11111111-1111-1111-1111-111111111111".into() }],
            album_composers: vec!["Wolfgang Amadeus Mozart".into()],
            discs: 1,
            tracks: vec![ReleaseTrack {
                disc: 1,
                number: 1,
                title: "Duettino".into(),
                work: "The Marriage of Figaro".into(),
                section: "Act I".into(),
                movement: "No. 1 Duettino".into(),
                movement_number: 1,
                movement_total: 28,
                work_type: "Opera".into(),
                opus: "K. 492".into(),
                conductors: vec!["Sir Georg Solti".into()],
                orchestras: vec!["London Philharmonic Orchestra".into()],
                ..ReleaseTrack::default()
            }],
            ..Release::default()
        };
        release.tracks[0].choirs = vec!["London Opera Chorus".into()];
        // The record's second file has its track too: the record's fields reach both.
        release.tracks.push(ReleaseTrack { disc: 1, number: 2, title: "Track 2".into(), ..ReleaseTrack::default() });

        let full = project_with_mode(&draft, &release, 0, &str::to_string, None, false);
        assert!(full.changes.iter().any(|c| c.field == "album_composers" && !c.selected));
        assert!(full.changes.iter().any(|c| c.field == "section" && !c.selected));
        assert!(full.changes.iter().any(|c| c.field == "orchestras" && !c.selected));
        assert!(full.changes.iter().any(|c| c.field == "title" && c.row == Some(0) && c.selected));

        let fill = project_with_mode(&draft, &release, 0, &str::to_string, None, true);
        let title_change = fill.changes.iter().find(|c| c.field == "title" && c.row == Some(0)).unwrap();
        assert!(!title_change.selected, "existing title stays unselected under fill_empty_only");
        let section_change = fill.changes.iter().find(|c| c.field == "section" && c.row == Some(0)).unwrap();
        assert!(!section_change.selected, "a classical field stays unmarked under fill_empty_only");
        let ac_change = fill.changes.iter().find(|c| c.field == "album_composers" && c.row.is_none()).unwrap();
        assert!(!ac_change.selected, "album_composers stays unmarked under fill_empty_only");
        assert!(fill.changes.iter().any(|c| c.field == "musicbrainz_release_id" && c.selected), "an empty field stays marked");
    }

    fn classical_release() -> Release {
        Release {
            provider: Provider::MusicBrainz,
            id: "3d3207f9-c4c2-425c-a364-f359b4320805".into(),
            title: "New Title".into(),
            album_composers: vec!["Wolfgang Amadeus Mozart".into()],
            discs: 1,
            tracks: vec![ReleaseTrack {
                disc: 1,
                number: 1,
                title: "Duettino".into(),
                work: "The Marriage of Figaro".into(),
                section: "Act I".into(),
                movement: "No. 1 Duettino".into(),
                movement_number: 1,
                movement_total: 28,
                work_type: "Opera".into(),
                opus: "K. 492".into(),
                composers: vec!["Wolfgang Amadeus Mozart".into()],
                composer_sort: vec!["Mozart, Wolfgang Amadeus".into()],
                composer_ids: vec!["b972f589-fb0e-474e-b64a-803b0364fa75".into()],
                work_id: "00000000-0000-0000-0000-000000000003".into(),
                recording_work_id: "00000000-0000-0000-0000-000000000001".into(),
                lyricists: vec!["A Librettist".into()],
                arrangers: vec!["An Arranger".into()],
                conductors: vec!["Sir Georg Solti".into()],
                orchestras: vec!["London Philharmonic Orchestra".into()],
                ensembles: vec!["An Ensemble".into()],
                choirs: vec!["London Opera Chorus".into()],
                performers: vec!["A Singer (vocal)".into()],
                ..ReleaseTrack::default()
            }, ReleaseTrack { disc: 1, number: 2, title: "Track 2".into(), ..ReleaseTrack::default() }],
            ..Release::default()
        }
    }

    fn opened() -> crate::Chilpa {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.metadata.state = super::super::State::Ready;
        api.metadata.draft = Some(testing::plain());
        api.metadata.release = Some(classical_release());
        api.metadata.rebuild_preview();
        api
    }

    fn selected(api: &crate::Chilpa, key: &str) -> bool {
        api.metadata.changes.iter().find(|change| change.key == key).unwrap_or_else(|| panic!("no change {key}")).selected
    }

    #[test]
    fn a_loaded_release_proposes_classical_fields_unmarked() {
        let api = opened();
        let classical = ["work", "section", "movement", "movement_number", "movement_total", "work_type", "opus", "composers",
            "composer_sort", "musicbrainz_composer_ids", "musicbrainz_work_id", "musicbrainz_recording_work_id", "lyricists",
            "arrangers", "conductors", "orchestras", "ensembles", "choirs", "performers"];
        for field in classical {
            assert!(!selected(&api, &format!("track:1:{field}")), "{field} is proposed unmarked");
        }
        assert!(!selected(&api, "album:album_composers"), "album_composers is proposed unmarked");
        assert!(selected(&api, "track:1:title"), "the other fields keep their mark");
        assert!(selected(&api, "album:title"));
        assert!(selected(&api, "album:musicbrainz_release_id"));
    }

    #[test]
    fn a_choice_by_hand_holds_for_its_value_only() {
        let mut api = opened();
        assert!(api.metadata_choose_change("album:musicbrainz_release_id", false));
        if let Some(release) = api.metadata.release.as_mut() { release.id = "c0ffee00-0000-4000-8000-000000000001".into(); }
        api.metadata_set_fill_empty_only(true);
        assert!(selected(&api, "album:musicbrainz_release_id"), "another value is another proposal");
    }

    #[test]
    fn switching_fill_empty_only_keeps_what_was_chosen_by_hand() {
        let mut api = opened();
        // Empty in the record, so both modes would mark it.
        assert!(selected(&api, "album:musicbrainz_release_id"));
        assert!(api.metadata_choose_change("album:musicbrainz_release_id", false));
        api.metadata_set_fill_empty_only(true);
        assert!(!selected(&api, "album:musicbrainz_release_id"), "unmarked by hand, it stays unmarked");
        // The record has a title: filling empty fields only, it cannot be
        // marked, by hand either.
        assert!(!selected(&api, "album:title"));
        assert!(!api.metadata_choose_change("album:title", true), "a field with a value is never replaced");
        api.metadata_set_fill_empty_only(false);
        assert!(selected(&api, "album:title"), "replacing values, it is marked by default");
        assert!(api.metadata_choose_change("album:title", false));
        api.metadata_set_fill_empty_only(true);
        api.metadata_set_fill_empty_only(false);
        assert!(!selected(&api, "album:title"), "unmarked by hand, it stays unmarked");
        assert!(!selected(&api, "album:musicbrainz_release_id"));
    }

    const R1: &str = "c0ffee00-0000-4000-8000-000000000001";
    const R2: &str = "c0ffee00-0000-4000-8000-000000000002";

    fn uuid(kind: u32, number: u32) -> String {
        format!("{kind:08x}-0000-4000-8000-{number:012}")
    }

    /// A release of `discs` discs of `tracks` credited tracks each, every
    /// track with ids of its own release.
    fn identified(id: &str, discs: u16, tracks: u16) -> Release {
        let kind = if id == R1 { 1 } else { 2 };
        let mut release = Release { provider: Provider::MusicBrainz, id: id.into(), title: "Found".into(), label: "A label".into(),
            release_group_id: uuid(kind, 999), discs, ..Release::default() };
        for disc in 1..=discs {
            for number in 1..=tracks {
                let at = u32::from(disc) * 100 + u32::from(number);
                release.tracks.push(ReleaseTrack { disc, number, title: format!("Found {disc}-{number}"),
                    credits: vec![Credit { name: "Found artist".into(), join: String::new(), id: uuid(9, 1) }],
                    recording_id: uuid(kind, at), track_id: uuid(kind + 4, at), ..ReleaseTrack::default() });
            }
        }
        release
    }

    /// A record whose files say `(disc, number, track total)` and name `release`.
    fn record(files: &[(u32, u32, Option<u32>)], release: Option<&str>) -> Draft {
        let tracks = files.iter().enumerate().map(|(at, (disc, number, _))| {
            let mut track = testing::track(at as i64 + 1, *number as u16);
            track.disc_number = Some(*disc as u16);
            track
        }).collect();
        let reads = files.iter().map(|(disc, number, total)| {
            let mut read = testing::read(*number);
            read.said.disc_number = Some(*disc);
            read.said.track_total = *total;
            read.said.musicbrainz_release_id = release.map(str::to_string);
            read
        }).collect();
        Draft::open(&testing::album(), tracks, reads, vec![testing::home(None)])
    }

    fn marked(plan: &Projection) -> Vec<String> {
        plan.changes.iter().filter(|change| change.selected).map(|change| change.key.clone()).collect()
    }

    #[test]
    fn a_disc_of_a_box_takes_nothing_of_another_release() {
        // Both discs name R1. R2 is another edition, and its disc 2 is chosen.
        let draft = record(&[(1, 1, None), (2, 1, None)], Some(R1));
        let plan = project_with_mode(&draft, &identified(R2, 2, 1), 2, &str::to_string, None, true);
        assert_eq!(plan.matched, 1);
        assert!(marked(&plan).is_empty(), "{:?}", marked(&plan));
        let same = project_with_mode(&draft, &identified(R1, 2, 1), 2, &str::to_string, None, true);
        assert!(marked(&same).contains(&"track:2:musicbrainz_recording_id".to_string()), "{:?}", marked(&same));
    }

    #[test]
    fn a_file_of_a_three_track_disc_takes_nothing_of_a_five_track_one() {
        let short = record(&[(1, 1, Some(3)), (1, 2, Some(3))], None);
        let plan = project_with_mode(&short, &identified(R1, 1, 5), 0, &str::to_string, None, true);
        assert!(marked(&plan).is_empty(), "{:?}", marked(&plan));
        let whole = record(&[(1, 1, Some(5)), (1, 2, Some(5))], None);
        let plan = project_with_mode(&whole, &identified(R1, 1, 5), 0, &str::to_string, None, true);
        for key in ["track:1:musicbrainz_recording_id", "album:musicbrainz_release_id", "album:label"] {
            assert!(marked(&plan).contains(&key.to_string()), "{key}: {:?}", marked(&plan));
        }
    }

    #[test]
    fn a_pending_release_on_one_disc_keeps_another_off_the_next() {
        let mut draft = record(&[(1, 1, None), (2, 1, None)], None);
        // Disc 1 takes R1 by hand, and is not saved.
        let first = project_with_mode(&draft, &identified(R1, 2, 1), 1, &str::to_string, None, false);
        for change in first.changes.iter().filter(|change| change.selected) { change.apply(&mut draft); }
        assert_eq!(draft.rows[0].cells[fields::track("musicbrainz_track_id").unwrap()].now, uuid(5, 101));
        let plan = project_with_mode(&draft, &identified(R2, 2, 1), 2, &str::to_string, None, true);
        assert_eq!(plan.matched, 1);
        assert!(marked(&plan).is_empty(), "{:?}", marked(&plan));
    }

    #[test]
    fn a_file_with_no_track_in_the_match_keeps_the_record_fields_out() {
        // Thirteen files of a deluxe edition against the ten of the normal one.
        let files: Vec<_> = (1..=13).map(|number| (1, number, None)).collect();
        let plan = project_with_mode(&record(&files, None), &identified(R1, 1, 10), 0, &str::to_string, None, true);
        assert_eq!(plan.matched, 10);
        let draft = record(&files, None);
        for key in ["album:musicbrainz_release_id", "album:label", "album:musicbrainz_release_group_id"] {
            let change = plan.changes.iter().find(|change| change.key == key).unwrap_or_else(|| panic!("no change {key}"));
            assert!(!change.selected, "{key} reaches files the release does not have");
            assert!(!change.view(&draft).invalid.is_empty(), "{key} can be marked by hand");
        }
        let whole: Vec<_> = (1..=10).map(|number| (1, number, None)).collect();
        let plan = project_with_mode(&record(&whole, None), &identified(R1, 1, 10), 0, &str::to_string, None, true);
        assert!(marked(&plan).contains(&"album:label".to_string()), "{:?}", marked(&plan));
    }

    /// The editor with `draft` open and `release` loaded, filling empty
    /// fields only.
    fn loaded(draft: Draft, release: Release) -> crate::Chilpa {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.metadata.state = super::super::State::Ready;
        api.metadata.draft = Some(draft);
        api.metadata.release = Some(release);
        api.metadata.fill_empty_only = true;
        api.metadata.rebuild_preview();
        api
    }

    fn now(api: &crate::Chilpa, row: usize, name: &str) -> String {
        let draft = api.metadata.draft.as_ref().unwrap();
        draft.rows[row].cells[fields::track(name).unwrap()].now.clone()
    }

    fn release_now(api: &crate::Chilpa) -> String {
        api.metadata.draft.as_ref().unwrap().album_cell("musicbrainz_release_id").now.clone()
    }

    #[test]
    fn a_track_moved_by_hand_after_the_preview_takes_its_new_place() {
        let mut api = loaded(record(&[(1, 1, None), (1, 2, None)], None), identified(R1, 1, 5));
        assert!(selected(&api, "track:2:musicbrainz_track_id"));
        assert!(api.metadata_set_track(2, "track_number", "3"));
        api.metadata_apply();
        assert_eq!(now(&api, 1, "musicbrainz_track_id"), uuid(5, 103), "the second file is track 3 now");
        assert_eq!(now(&api, 1, "musicbrainz_recording_id"), uuid(1, 103));
    }

    #[test]
    fn a_release_typed_after_the_preview_keeps_the_match_out() {
        let mut api = loaded(record(&[(1, 1, None), (1, 2, None)], None), identified(R1, 1, 5));
        assert!(selected(&api, "album:musicbrainz_release_id"));
        assert!(api.metadata_set_album("musicbrainz_release_id", R2));
        api.metadata_apply();
        assert_eq!(release_now(&api), R2, "filling empty fields replaced a value");
        assert_eq!(api.metadata.draft.as_ref().unwrap().album_cell("label").now, "");
        assert_eq!(now(&api, 0, "musicbrainz_recording_id"), "");
    }

    #[test]
    fn a_release_reverted_after_the_preview_keeps_the_match_out() {
        // The files say R2; R1 was typed over it before R1 was loaded.
        let mut draft = record(&[(1, 1, None), (1, 2, None)], Some(R2));
        assert!(draft.set_album("musicbrainz_release_id", R1));
        let mut api = loaded(draft, identified(R1, 1, 5));
        assert!(selected(&api, "track:1:musicbrainz_recording_id"));
        api.metadata_revert();
        api.metadata_apply();
        assert_eq!(release_now(&api), R2);
        assert_eq!(now(&api, 0, "musicbrainz_recording_id"), "", "a file that says R2 took a recording of R1");
    }

    #[test]
    fn a_held_field_is_not_written_even_marked_by_hand() {
        let mut draft = record(&[(1, 1, None), (1, 2, None)], None);
        // The label the files hold.
        draft.album[fields::album("label").unwrap()] = Cell::of("EMI".into(), false);
        let mut api = loaded(draft, identified(R1, 1, 5));
        assert!(!selected(&api, "album:label"));
        assert!(!api.metadata_choose_change("album:label", true), "filling empty fields never replaces a value");
        api.metadata_apply();
        assert_eq!(api.metadata.draft.as_ref().unwrap().album_cell("label").now, "EMI");
        assert_eq!(now(&api, 0, "musicbrainz_recording_id"), uuid(1, 101), "the empty fields are filled");
    }

    #[test]
    fn a_choice_survives_a_moment_without_a_pair() {
        let files: Vec<_> = (1..=6).map(|number| (1, number, None)).collect();
        let mut release = identified(R1, 1, 6);
        release.genres = vec!["Jazz".into()];
        let mut api = loaded(record(&files, None), release);
        api.metadata_set_fill_empty_only(false);
        assert!(api.metadata_choose_change("album:genres", true));
        assert!(api.metadata_choose_change("track:6:artist_credit", false));
        // Row 2 is typed over as 6 and back: for a moment row 6 has no pair.
        for number in ["6", "2"] {
            assert!(api.metadata_set_track(2, "track_number", number));
            api.metadata_finish_edit();
        }
        assert!(selected(&api, "album:genres"), "marked by hand");
        assert!(!selected(&api, "track:6:artist_credit"), "unmarked by hand");
    }

    #[test]
    fn a_refused_choice_comes_back_when_allowed() {
        let mut draft = record(&[(1, 1, None), (1, 2, None)], None);
        draft.album[fields::album("genres").unwrap()] = Cell::of(String::new(), false);
        let mut release = identified(R1, 1, 5);
        release.genres = vec!["Jazz".into()];
        let mut api = loaded(draft, release);
        assert!(!selected(&api, "album:genres"), "genres start unmarked");
        assert!(api.metadata_choose_change("album:genres", true));
        // For a while row 2 says it is on a disc the release does not have.
        assert!(api.metadata_set_track(2, "disc_number", "2"));
        api.metadata_finish_edit();
        assert!(!selected(&api, "album:genres"), "a refusal wins over a choice");
        assert!(api.metadata_set_track(2, "disc_number", ""));
        api.metadata_finish_edit();
        assert!(selected(&api, "album:genres"), "the choice comes back once the refusal is gone");
    }

    #[test]
    fn a_keystroke_does_not_project() {
        let mut api = loaded(record(&[(1, 1, None), (1, 2, None)], None), identified(R1, 1, 5));
        let decided = api.metadata.decisions;
        assert!(api.metadata_set_track(2, "title", "Typed"));
        assert!(api.metadata_set_album("label", "Typed"));
        assert_eq!(api.metadata.decisions, decided, "a keystroke decides nothing");
        api.metadata_finish_edit();
        assert_eq!(api.metadata.decisions, decided + 1, "the end of an edit decides once");
        api.metadata_finish_edit();
        assert_eq!(api.metadata.decisions, decided + 1, "nothing was typed since");
    }

    /// What the editor marks, filling empty fields only, is what
    /// `identity::decide` allows over the form's rows: a track's field for
    /// its row, a record's for every row.
    fn inside_the_decision(draft: &Draft, release: &Release) -> usize {
        let plan = project_with_mode(draft, release, 0, &str::to_string, None, true);
        let pairs = apply::pair_for(draft, release, 0);
        let held = |row: usize| -> BTreeSet<String> {
            let album = fields::ALBUM.iter().zip(&draft.album).filter(|(field, cell)| holds(field.kind, cell))
                .map(|(field, _)| if field.name == "title" { "album".to_string() } else { field.name.to_string() });
            let track = fields::TRACK.iter().zip(&draft.rows[row].cells).filter(|(field, cell)| holds(field.kind, cell))
                .map(|(field, _)| field.name.to_string());
            album.chain(track).collect()
        };
        let scope = (0..draft.rows.len())
            .map(|row| Member { claim: claim(draft, row, release.provider), held: held(row), pair: pairs[row], zero: zero(draft, row) })
            .collect();
        let decision = identity::decide(scope, &Offer::from(release));
        let marked: Vec<_> = plan.changes.iter().filter(|change| change.selected).collect();
        for change in &marked {
            let allowed = match change.row {
                Some(row) => decision.allows(row, change.tag_name()),
                None => decision.allows_every(change.tag_name()),
            };
            assert!(allowed, "{} is marked and not allowed", change.key);
        }
        marked.len()
    }

    #[test]
    fn batch_and_editor_stay_inside_one_decision() {
        let mut held = record(&[(1, 1, None), (1, 2, None)], None);
        held.album[fields::album("label").unwrap()] = Cell::of("EMI".into(), false);
        let capitals = R1.to_uppercase();
        let scenarios = [
            ("agrees", record(&[(1, 1, None), (1, 2, None)], None), identified(R1, 1, 5), true),
            ("another release", record(&[(1, 1, None), (1, 2, None)], Some(R2)), identified(R1, 1, 5), false),
            ("another track", record(&[(1, 1, Some(3)), (1, 2, Some(3))], None), identified(R1, 1, 5), false),
            ("a held label", held, identified(R1, 1, 5), true),
            ("a file without a pair", record(&[(1, 1, None), (1, 2, None), (1, 3, None)], None), identified(R1, 1, 2), true),
            ("its release in capitals", record(&[(1, 1, None), (1, 2, None)], Some(&capitals)), identified(R1, 1, 5), true),
        ];
        for (name, draft, release, fills) in scenarios {
            assert_eq!(inside_the_decision(&draft, &release) > 0, fills, "{name}");
        }
    }

    #[test]
    fn a_box_of_three_hundred_rows_is_decided_in_time() {
        let files: Vec<_> = (1..=10).flat_map(|disc| (1..=30).map(move |number| (disc, number, None))).collect();
        let mut api = loaded(record(&files, None), identified(R1, 10, 30));
        assert_eq!(api.metadata.preview_matched, 300);
        let mut slowest = std::time::Duration::ZERO;
        for round in 0..5 {
            assert!(api.metadata_set_track(2, "title", &format!("Typed {round}")));
            let started = std::time::Instant::now();
            api.metadata_finish_edit();
            slowest = slowest.max(started.elapsed());
        }
        eprintln!("300 rows: the end of an edit decides and shows the match in {} ms at most", slowest.as_millis());
        assert!(slowest < std::time::Duration::from_secs(2), "{slowest:?}");
    }

    #[test]
    fn a_written_zero_holds_nothing_as_in_the_batch() {
        // The batch reads a zero as an empty field; the editor asks the same.
        let mut draft = record(&[(1, 1, None), (1, 2, None)], None);
        assert!(draft.set_track(1, "movement_number", "0"));
        let mut release = identified(R1, 1, 5);
        release.tracks[0].movement_number = 2;
        let plan = project_with_mode(&draft, &release, 0, &str::to_string, None, true);
        let change = plan.changes.iter().find(|change| change.key == "track:1:movement_number").expect("proposed");
        assert!(!change.held, "a zero is no value");
        assert!(change.markable(&draft));
    }

    #[test]
    fn a_set_numbered_straight_through_pairs_by_its_offset() {
        // Disc 2 of two discs of three, numbered 4 to 6 the way beets numbers by default.
        let draft = record(&[(2, 4, None), (2, 5, None), (2, 6, None)], Some(R1));
        let plan = project_with_mode(&draft, &identified(R1, 2, 3), 0, &str::to_string, None, true);
        assert_eq!(plan.matched, 3);
        for number in 1..=3 {
            let key = format!("track:{number}:musicbrainz_recording_id");
            let change = plan.changes.iter().find(|change| change.key == key).expect(&key);
            assert_eq!(change.value, uuid(1, 200 + number), "{key}");
            assert!(change.selected, "{key}");
        }
    }

    #[test]
    fn track_zero_pairs_with_the_pregap() {
        // A hidden track before the first, ripped as "0".
        let draft = record(&[(1, 0, None), (1, 1, None), (1, 2, None)], None);
        let mut release = identified(R1, 1, 2);
        release.media_lengths = vec![3];
        release.pregap_discs = vec![1];
        let plan = project_with_mode(&draft, &release, 0, &str::to_string, None, true);
        for key in ["album:label", "album:musicbrainz_release_id"] {
            assert!(marked(&plan).contains(&key.to_string()), "{key}: {:?}", marked(&plan));
        }
        release.media_lengths.clear();
        release.pregap_discs.clear();
        let plan = project_with_mode(&draft, &release, 0, &str::to_string, None, true);
        assert!(!marked(&plan).contains(&"album:label".to_string()), "without a pregap the zero has no pair");
    }
}

impl crate::Chilpa {
    /// Marks or unmarks a proposal by hand. What cannot be marked is not:
    /// what the release may not fill, what cannot be saved, and, filling
    /// empty fields only, a field the form holds a value for.
    pub fn metadata_choose_change(&mut self, key: &str, selected: bool) -> bool {
        let editor = &mut self.metadata;
        if editor.state != super::State::Ready { return false; }
        // A click comes after the edit it ends: it is decided first.
        if editor.stale { editor.rebuild_preview(); }
        let Some(draft) = editor.draft.as_ref() else { return false };
        let Some(change) = editor.changes.iter_mut().find(|change| change.key == key) else { return false };
        if selected && !change.markable(draft) { return false; }
        change.selected = selected;
        editor.choices.insert((change.key.clone(), change.value.clone()), selected);
        editor.refresh();
        true
    }

    /// Marks every work and credit the release proposes, as if each were
    /// marked by hand. Returns how many it marked.
    pub fn metadata_mark_classical(&mut self) -> usize {
        let editor = &mut self.metadata;
        if editor.state != super::State::Ready { return 0; }
        if editor.stale { editor.rebuild_preview(); }
        let Some(draft) = editor.draft.as_ref() else { return 0 };
        let mut marked = 0;
        for change in editor.changes.iter_mut().filter(|change| CLASSICAL.contains(&change.field)) {
            if change.selected || !change.markable(draft) { continue; }
            change.selected = true;
            editor.choices.insert((change.key.clone(), change.value.clone()), true);
            marked += 1;
        }
        editor.refresh();
        marked
    }
}
