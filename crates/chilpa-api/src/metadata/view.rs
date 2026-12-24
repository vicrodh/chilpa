//! What the window is handed. It goes out as JSON, field for field.

use super::artwork::Candidate;
use super::draft::{Cell, Draft, Row};
use super::fields::{self, Field, ALBUM, TRACK};
use super::{Editor, Mode};
use chilpa_meta::{Hit, Release};
use chilpa_tags::edit::{Id3Version, Layers, Refusal};
pub use super::preview::ChangeView;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct MetadataView {
    /// Moves with every change, for the bindings that read it.
    pub rev: u32,
    /// "closed" | "opening" | "ready" | "checking" | "saving"
    pub state: &'static str,
    pub session: u64,
    pub album_id: i64,
    /// The records a save joins as the discs of one. Empty for one record
    /// alone.
    pub joined: Vec<i64>,
    /// The row to show first; -1 for none.
    pub focus: i32,
    /// Somebody changed something that a save would write.
    pub dirty: bool,
    /// The last refusal or failure, in the user's language. Empty if none.
    pub error: String,
    /// The last thing that went well. Empty if none.
    pub notice: String,
    pub album: Vec<FieldView>,
    pub tracks: Vec<TrackView>,
    pub cover: CoverView,
    pub save: SaveView,
    pub layers: LayersView,
    pub lookup: LookupView,
    pub artwork: ArtworkView,
    /// The fields text can be replaced in.
    pub replaceable: Vec<super::ReplaceField>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct FieldView {
    pub name: &'static str,
    pub value: String,
    pub mixed: bool,
    pub dirty: bool,
    pub overridden: bool,
    pub editable: bool,
    /// Why the value cannot be saved. Empty when it can.
    pub invalid: String,
    /// What is under what a sidecar lays over it: what the file or the
    /// server says. Empty when nothing is laid over it. Typed back, the
    /// sidecar stops laying the field.
    pub beneath: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct TrackView {
    pub id: i64,
    /// The file's name, or what the track goes by inside its disc.
    pub file: String,
    pub inside_a_disc: bool,
    pub fields: Vec<FieldView>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct CoverView {
    /// A file on disk: what is in wait, or what the record has.
    pub path: String,
    pub waiting: bool,
    pub width: u32,
    pub height: u32,
    /// "file" | "musicbrainz" | "discogs" | "" for the one it already had.
    pub from: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ServerView {
    /// The server's name, as Settings shows it.
    pub name: String,
    /// A save can go to the server.
    pub allowed: bool,
    /// Why not. Empty when it can.
    pub refused: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct SaveView {
    /// "sidecar" | "files" | "xml" | "server", or "" for a record on a
    /// server nothing is chosen for yet.
    pub mode: &'static str,
    /// The record is on a server: its changes go to the server, or stay on
    /// this device in a sidecar when the listener chooses that; never into
    /// a file.
    pub hosted: bool,
    pub server: ServerView,
    pub files_allowed: bool,
    /// Why not. Empty when allowed.
    pub files_refused: String,
    pub xml_allowed: bool,
    pub xml_refused: String,
    /// Protect my library is on: files, the SACD XML and the server are
    /// refused, and `files_refused`, `xml_refused` and `server.refused`
    /// say so.
    pub protected: bool,
    /// False only when the library is protected without sidecars: then
    /// nothing can be saved.
    pub sidecar_allowed: bool,
    /// A sidecar on this machine says something of the record, and can be
    /// deleted.
    pub sidecar_kept: bool,
    /// "2.4" | "2.3"
    pub id3: &'static str,
    pub secondary_layers: bool,
    pub fill_empty_only: bool,
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct LayerView {
    pub name: &'static str,
    pub files: usize,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct LayersView {
    pub files: usize,
    pub canonical: Vec<LayerView>,
    pub present: Vec<LayerView>,
    pub conflicting: usize,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct LookupView {
    pub engine: &'static str,
    pub runtime: String,
    pub engine_version: String,
    pub recommendation: String,
    pub probing: bool,
    pub beets_busy: bool,
    /// The works and credits of the release shown are still being asked
    /// for.
    pub completing: bool,
    pub changes: Vec<ChangeView>,
    /// "musicbrainz" | "discogs"
    pub provider: &'static str,
    pub searching: bool,
    pub loading: bool,
    pub hits: Vec<Hit>,
    /// The release loaded, ready to be applied.
    pub release: Option<Release>,
    /// Zero applies all discs; otherwise the numbered medium to apply.
    pub selected_disc: u16,
    /// How many of the record's tracks that release has a track for.
    pub matched: usize,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct CandidateView {
    /// Its place in the list, which is what choosing one takes.
    pub index: usize,
    /// A file on disk.
    pub preview: String,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ArtworkView {
    pub provider: &'static str,
    pub searching: bool,
    pub loading: bool,
    pub candidates: Vec<CandidateView>,
}

fn field_view(field: &Field, cell: &Cell, of_a_track: bool, editable: bool, beneath: &str) -> FieldView {
    FieldView {
        name: field.name,
        value: cell.now.clone(),
        mixed: cell.mixed,
        dirty: cell.dirty(),
        overridden: cell.overridden,
        editable,
        // What cannot be changed is not asked to be valid: a side and place
        // ("A1") is no number, and it stays as the file says it.
        invalid: if cell.mixed || !editable { String::new() } else { fields::invalid(field, of_a_track, &cell.now) },
        beneath: if cell.overridden { beneath.to_string() } else { String::new() },
    }
}

/// A field's view, saving to a server: a field the server does not keep
/// cannot be changed there, and one already changed says so until it is
/// put back or saved to the sidecar.
fn server_field(mut view: FieldView, keeps: bool) -> FieldView {
    if !keeps {
        if view.dirty {
            if view.invalid.is_empty() {
                view.invalid = super::server::not_kept();
            }
        } else {
            view.editable = false;
        }
    }
    view
}

/// Why the files cannot be written to, with the first reason that applies.
/// Empty when they can.
pub(crate) fn files_refused(draft: &Draft, layers: &Layers) -> String {
    if draft.rows.iter().any(Row::hosted) {
        return chilpa_i18n::t("a record on a server has no files here to write to");
    }
    if draft.rows.iter().any(|row| row.inside_a_disc()) {
        return chilpa_i18n::t("tracks inside a disc image or a CUE sheet keep their changes in a sidecar");
    }
    let refused = |why: Refusal| layers.refusals.iter().any(|r| *r == Some(why));
    if refused(Refusal::Dsd) {
        return chilpa_i18n::t("DSD files keep their changes in a sidecar");
    }
    if refused(Refusal::Missing) {
        return chilpa_i18n::t("one or more files are not where they were");
    }
    if refused(Refusal::ReadOnly) {
        return chilpa_i18n::t("one or more files cannot be written to");
    }
    if !layers.all_writable() {
        return chilpa_i18n::t("one or more files cannot take tags");
    }
    String::new()
}

/// All selected tracks must belong to verified XML-backed SACD images.
pub(crate) fn xml_refused(draft: &Draft) -> String {
    if draft.rows.iter().any(|row| !row.inside_a_disc()) {
        return chilpa_i18n::t("XML can be edited only for SACD images");
    }
    if draft.homes.iter().any(|home| home.xml.is_none()) {
        return chilpa_i18n::t("one or more SACD images have no matching external XML");
    }
    String::new()
}

fn layers_view(layers: &Layers) -> LayersView {
    LayersView {
        files: layers.files,
        canonical: layers.layers.iter().filter(|l| l.canonical > 0).map(|l| LayerView { name: l.name, files: l.canonical }).collect(),
        present: layers.layers.iter().map(|l| LayerView { name: l.name, files: l.files }).collect(),
        conflicting: layers.conflicting,
    }
}

fn candidate_view(index: usize, candidate: &Candidate) -> CandidateView {
    CandidateView {
        index,
        preview: candidate.preview.to_string_lossy().into_owned(),
        title: candidate.title.clone(),
        detail: candidate.detail.clone(),
    }
}

impl Editor {
    /// Writes down what the window is to see. Called after every change.
    pub(crate) fn refresh(&mut self) {
        let rev = self.view.rev.wrapping_add(1);
        let mut view = MetadataView {
            rev,
            state: self.state.name(),
            session: self.session,
            album_id: self.album_id,
            focus: self.focus,
            // What was said stays said until something else is.
            error: self.error.clone(),
            notice: self.notice.clone(),
            joined: if self.albums.len() > 1 { self.albums.iter().map(|(album, _)| album.id).collect() } else { Vec::new() },
            replaceable: super::substitute::offered(),
            ..MetadataView::default()
        };

        if let Some(draft) = &self.draft {
            view.dirty = self.waiting.is_some()
                || (draft.touched && draft.album.iter().chain(draft.rows.iter().flat_map(|r| r.cells.iter())).any(Cell::dirty));
            let to_server = self.mode == Mode::Server;
            let state = self.server.clone().unwrap_or_default();
            let first = draft.rows.first();
            view.album = ALBUM
                .iter()
                .enumerate()
                .zip(&draft.album)
                .map(|((at, f), cell)| {
                    let beneath = first.map_or("", |row| row.album_file[at].as_str());
                    let view = field_view(f, cell, false, true, beneath);
                    if to_server { server_field(view, state.keeps(false, f.name)) } else { view }
                })
                .collect();
            view.tracks = draft
                .rows
                .iter()
                .map(|row| TrackView {
                    id: row.track.id,
                    file: row.key.clone(),
                    inside_a_disc: row.inside_a_disc(),
                    fields: TRACK
                        .iter()
                        .enumerate()
                        .zip(&row.cells)
                        .map(|((at, f), cell)| {
                            let view = field_view(f, cell, true, !(f.name == "track_number" && row.number_locked()), &row.file[at]);
                            if to_server { server_field(view, state.keeps(true, f.name)) } else { view }
                        })
                        .collect(),
                })
                .collect();
            let refused = files_refused(draft, &self.layers);
            let protection = self.protection;
            let blocked = protection.writes_refused();
            let refused = if blocked.is_empty() { refused } else { blocked.clone() };
            view.save = SaveView {
                mode: self.mode.name(),
                hosted: draft.rows.iter().any(Row::hosted),
                server: ServerView {
                    name: state.name.clone(),
                    allowed: state.writable && blocked.is_empty(),
                    refused: if !blocked.is_empty() {
                        blocked.clone()
                    } else if state.writable || self.server.is_none() {
                        String::new()
                    } else if state.why.is_empty() {
                        chilpa_i18n::t("Chilpa cannot change this server's metadata")
                    } else {
                        state.why.clone()
                    },
                },
                files_allowed: refused.is_empty(),
                files_refused: refused,
                xml_allowed: xml_refused(draft).is_empty(),
                xml_refused: if blocked.is_empty() { xml_refused(draft) } else { blocked.clone() },
                protected: protection.on,
                sidecar_allowed: protection.sidecar_refused().is_empty(),
                sidecar_kept: draft.homes.iter().any(|state| !state.home.is_hosted() && state.sidecar.is_some()),
                id3: if self.id3 == Id3Version::V23 { "2.3" } else { "2.4" },
                secondary_layers: self.secondary_layers,
                fill_empty_only: self.fill_empty_only,
                done: self.progress.0,
                total: self.progress.1,
            };
            view.lookup.matched = self.preview_matched;
            view.lookup.changes = self.changes.iter().filter(|change| change.differs(draft)).map(|change| change.view(draft)).collect();
        }
        view.cover = match &self.waiting {
            Some(waiting) => CoverView {
                path: waiting.preview.to_string_lossy().into_owned(),
                waiting: true,
                width: waiting.width,
                height: waiting.height,
                from: waiting.from,
            },
            None => CoverView { path: self.cover.clone(), ..CoverView::default() },
        };
        view.layers = layers_view(&self.layers);
        view.lookup.provider = self.provider.name();
        view.lookup.engine = if self.beets.enabled { "beets" } else { "native" };
        view.lookup.runtime = self.beets.runtime.clone();
        view.lookup.engine_version = self.beets.version.clone();
        view.lookup.recommendation = self.beets.recommendation.clone();
        view.lookup.probing = self.beets.probing;
        view.lookup.beets_busy = self.beets.busy();
        view.lookup.completing = self.completing;
        view.lookup.searching = self.searching;
        view.lookup.loading = self.loading;
        view.lookup.hits = self.hits.clone();
        view.lookup.release = self.release.clone();
        view.lookup.selected_disc = self.selected_disc;
        view.artwork = ArtworkView {
            provider: self.artwork_provider.name(),
            searching: self.artwork_searching,
            loading: self.artwork_loading,
            candidates: self.candidates.iter().enumerate().map(|(i, c)| candidate_view(i, c)).collect(),
        };
        self.view = view;
    }
}
