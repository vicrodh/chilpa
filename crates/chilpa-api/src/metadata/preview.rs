//! Field proposals over a stable editor draft. Creating a projection is read-only;
//! selections mutate the form only when Apply is requested, never the files.
use super::{apply, draft::{Cell, Draft}, fields, Editor};
use chilpa_library::sidecar::join;
use chilpa_meta::{display, Provider, Release};

pub(crate) struct Change {
    pub key: String,
    pub field: &'static str,
    pub row: Option<usize>,
    pub value: String,
    pub selected: bool,
    /// Marked or unmarked by hand: a change of mode keeps it.
    pub chosen: bool,
    pub restore: bool,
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
}

impl Change {
    fn cell<'a>(&self, draft: &'a Draft) -> &'a Cell {
        self.row.map_or_else(|| &draft.album[self.at], |row| &draft.rows[row].cells[self.at])
    }
    pub fn differs(&self, draft: &Draft) -> bool {
        let cell = self.cell(draft);
        let (value, mixed) = if self.restore { cell.initial() } else { (self.value.as_str(), false) };
        let field = if self.row.is_some() { &fields::TRACK[self.at] } else { &fields::ALBUM[self.at] };
        cell.mixed != mixed || !fields::same(field.kind, &cell.now, value)
    }
    pub fn view(&self, draft: &Draft) -> ChangeView {
        let cell = self.cell(draft);
        let (proposed, mixed) = if self.restore { let (value, mixed) = cell.initial(); (value, mixed) } else { (self.value.as_str(), false) };
        let definition = if self.row.is_some() { &fields::TRACK[self.at] } else { &fields::ALBUM[self.at] };
        ChangeView { key:self.key.clone(), field:self.field, label:fields::label(self.field,self.row.is_some()), track:self.row.map(|row| draft.rows[row].track.id),
            title:self.row.map(|row| draft.rows[row].track.title.clone()).unwrap_or_default(), current:cell.now.clone(),
            current_mixed:cell.mixed, proposed:proposed.to_string(), proposed_mixed:mixed, selected:self.selected,
            invalid:if mixed { String::new() } else { fields::invalid(definition, self.row.is_some(), proposed) } }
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

/// What names the record a file holds and its place in it: written whole or
/// not at all when only empty fields are filled.
const IDENTITY: [&str; 7] = ["musicbrainz_release_id", "musicbrainz_release_group_id", "discogs_release_id",
    "musicbrainz_recording_id", "musicbrainz_track_id", "disc_number", "track_number"];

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
        let mut change = Change { key, field:name, row, value, selected:name != "genres", chosen:false, restore, at };
        let view = change.view(draft);
        if view.current_mixed == view.proposed_mixed && fields::same(field.kind, &view.current, &view.proposed) { return; }
        if !view.invalid.is_empty() { change.selected = false; }
        self.changes.push(change);
    }

    /// A field of the release as proposed: marked, unless it is one of
    /// [`CLASSICAL`].
    fn propose(&mut self, draft: &Draft, row: Option<usize>, name: &'static str, value: String) {
        let at = self.changes.len();
        self.push(draft, row, name, value, false);
        if CLASSICAL.contains(&name) {
            if let Some(change) = self.changes.get_mut(at) { change.selected = false; }
        }
    }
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
    let mut plan = Projection { changes:Vec::new(), matched:0 };
    let from_musicbrainz = release.provider == Provider::MusicBrainz;
    let at_disc = fields::track("disc_number").unwrap_or(0);
    let local_discs: std::collections::BTreeSet<u16> = draft.rows.iter().filter_map(|row| row.cells[at_disc].now.parse().ok()).collect();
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
    if fill_empty_only {
        let held = |change: &Change| { let cell = change.cell(draft); cell.mixed || !cell.now.trim().is_empty() };
        // A change exists only where the release says something else. A held
        // id or position names another track: none of the record's identity
        // is filled in, on any row, and that row takes nothing of the track.
        // A held release id names another release: nothing of it is filled in.
        let contradicted: Vec<Option<usize>> = plan.changes.iter()
            .filter(|change| !change.restore && IDENTITY.contains(&change.field) && held(change)).map(|change| change.row).collect();
        let other_release = contradicted.contains(&None);
        for change in &mut plan.changes {
            if change.restore { continue; }
            let from_elsewhere = other_release || change.row.is_some() && contradicted.contains(&change.row);
            if held(change) || from_elsewhere || !contradicted.is_empty() && IDENTITY.contains(&change.field) {
                change.selected = false;
            }
        }
    }
    plan
}

impl Editor {
    pub(crate) fn rebuild_preview(&mut self) {
        self.changes.clear(); self.preview_matched = 0;
        let (Some(draft), Some(release)) = (&self.draft, &self.release) else { return };
        let pairs = self.beets.pairs(draft, release);
        let mut plan = project_with_mode(draft, release, self.selected_disc, &str::to_string, pairs.as_deref(), self.fill_empty_only);
        if let Some(candidate) = self.beets.selected_candidate() {
            for mapping in &candidate.mappings {
                let Some(row) = draft.row(mapping.track) else { continue };
                if self.selected_disc > 0 && release.tracks.get(mapping.index).is_none_or(|track| track.disc != self.selected_disc) { continue; }
                plan.propose(draft, Some(row), "composers", join(&mapping.composers));
                let title = release.tracks.get(mapping.index).map_or("", |track| track.title.as_str());
                plan.propose(draft, Some(row), "work", chilpa_library::work_titles::proposed_work(&mapping.work, title).unwrap_or_default());
            }
        }
        self.preview_matched = plan.matched;
        self.changes = plan.changes;
    }

    /// Projects the release again for another mode, keeping what was
    /// marked or unmarked by hand.
    pub(crate) fn rebuild_keeping_choices(&mut self) {
        let chosen: std::collections::HashMap<(String, String), bool> = self.changes.iter().filter(|change| change.chosen)
            .map(|change| ((change.key.clone(), change.value.clone()), change.selected)).collect();
        self.rebuild_preview();
        let Some(draft) = &self.draft else { return };
        for change in &mut self.changes {
            // Another value is another proposal: the choice was not made on it.
            let Some(&selected) = chosen.get(&(change.key.clone(), change.value.clone())) else { continue };
            if selected && !change.view(draft).invalid.is_empty() { continue; }
            change.selected = selected;
            change.chosen = true;
        }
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
            }],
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
        // The record has a title, so only filling empty fields leaves it unmarked.
        assert!(!selected(&api, "album:title"));
        assert!(api.metadata_choose_change("album:title", true));
        api.metadata_set_fill_empty_only(false);
        api.metadata_set_fill_empty_only(true);
        assert!(selected(&api, "album:title"), "marked by hand, it stays marked");
        assert!(!selected(&api, "album:musicbrainz_release_id"));
    }
}

impl crate::Chilpa {
    pub fn metadata_choose_change(&mut self, key: &str, selected: bool) -> bool {
        let editor = &mut self.metadata;
        if editor.state != super::State::Ready { return false; }
        let Some(change) = editor.changes.iter_mut().find(|change| change.key == key) else { return false };
        if selected && editor.draft.as_ref().is_none_or(|draft| !change.view(draft).invalid.is_empty()) { return false; }
        change.selected = selected; change.chosen = true; editor.refresh(); true
    }
}
