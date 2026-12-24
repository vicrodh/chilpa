//! Saving: deciding what a save does, doing it, and telling the library.
//!
//! Everything is decided before anything is written. What is written is
//! written beside where it goes, and moved over only when all of it is
//! ready; so a save that fails before that moment leaves no trace.

use super::artwork::Waiting;
use super::check::{self, Check};
use super::draft::{Cell, Draft, Row};
use super::fields::{ALBUM, TRACK};
use super::worker::{Done, Job};
use super::{Editor, Mode, State};
use crate::Chilpa;
use chilpa_library::sidecar::{split, stage, Home, Override, Sidecar, SidecarError, StagedHome, VERSION};
use chilpa_metadata_form::told::edits;
use chilpa_tags::edit::{self, Change, Cover, FileChanges, Options, Refusal, WriteError};
use chilpa_core::sacd_xml::{self, XmlChanges};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

/// What a save does to one home.
pub(crate) struct HomePlan {
    pub home: Home,
    /// A track of it.
    pub of: String,
    /// The sidecar as it has to end. Empty means: remove it.
    pub sidecar: Sidecar,
    /// The cover in wait goes beside it.
    pub cover: bool,
    /// The tracks that live in it.
    pub tracks: Vec<i64>,
}

/// Everything a save is going to do, decided before it does any of it.
pub(crate) struct Plan {
    pub files: Vec<FileChanges>,
    /// The track each of `files` is, in the same order.
    pub file_tracks: Vec<i64>,
    pub options: Options,
    /// The homes with a file to write: a folder's sidecar, a disc's.
    pub homes: Vec<HomePlan>,
    /// The homes on a server: written into the library by whoever holds
    /// it, once the worker has landed the rest (`hosted::land`).
    pub hosted: Vec<HomePlan>,
    pub xmls: Vec<XmlPlan>,
    pub cover: Option<Waiting>,
    pub now: i64,
}

pub(crate) struct XmlPlan {
    pub image: PathBuf,
    pub path: PathBuf,
    pub changes: XmlChanges,
    pub tracks: Vec<i64>,
}

/// What a save left on disk.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct Written {
    /// The tracks whose files were replaced.
    pub files: Vec<i64>,
    /// The tracks whose home's sidecar was written or removed.
    pub sidecars: Vec<i64>,
    pub xmls: Vec<i64>,
    /// The homes that changed, each with a track of it.
    pub homes: Vec<(Home, String)>,
    /// Where the record's cover is now. Empty if it did not change.
    pub cover: String,
}

impl Written {
    pub fn nothing(&self) -> bool {
        self.files.is_empty() && self.sidecars.is_empty() && self.xmls.is_empty()
    }
}

/// What a field's value is laid over a file as.
fn over(value: &str, file: &str) -> Override<String> {
    if value == file {
        Override::Absent
    } else if value.is_empty() {
        Override::Cleared
    } else {
        Override::Value(value.to_string())
    }
}

/// What a field's value is laid over a record on a server as, when what the
/// server says could not be read: there is nothing to type back to, so
/// what was typed is kept as it is, and nothing typed clears. Only a field
/// that changed gets here.
fn kept(value: &str) -> Override<String> {
    if value.is_empty() {
        Override::Cleared
    } else {
        Override::Value(value.to_string())
    }
}

/// What a field is called where tags are written. The record's title is
/// the file's album.
fn tag_name(of_the_record: bool, name: &'static str) -> &'static str {
    if of_the_record && name == "title" {
        "album"
    } else {
        name
    }
}

/// Puts one field's value into a file's changes.
fn put(changes: &mut FileChanges, of_the_record: bool, name: &str, value: &str) {
    let text = || if value.is_empty() { Change::Clear } else { Change::Set(value.to_string()) };
    let list = || {
        let values = split(value);
        if values.is_empty() {
            Change::Clear
        } else {
            Change::Set(values)
        }
    };
    let number = || value.parse::<u32>().map_or(Change::Clear, Change::Set);
    match (of_the_record, name) {
        (true, "title") => changes.album = text(),
        (true, "album_artist") => changes.album_artist = text(),
        (true, "album_artists") => changes.album_artists = list(),
        (true, "album_composers") => changes.album_composers = list(),
        (true, "compilation") => changes.compilation = Change::Set(value == "true"),
        (true, "date") => changes.date = text(),
        (true, "genres") => changes.genres = list(),
        (true, "catalog_number") => changes.catalog_number = text(),
        (true, "label") => changes.label = text(),
        (true, "musicbrainz_release_id") => changes.musicbrainz_release_id = text(),
        (true, "musicbrainz_release_group_id") => changes.musicbrainz_release_group_id = text(),
        (true, "musicbrainz_album_artist_ids") => changes.musicbrainz_album_artist_ids = list(),
        (true, "replaygain_album_gain") => changes.replaygain_album_gain = text(),
        (true, "replaygain_album_peak") => changes.replaygain_album_peak = text(),
        (false, "title") => changes.title = text(),
        (false, "artist_credit") => changes.artist_credit = text(),
        (false, "artists") => changes.artists = list(),
        (false, "explicit") => changes.explicit = match value { "true" => Change::Set(true), "false" => Change::Set(false), _ => Change::Clear },
        (false, "track_number") => changes.track_number = number(),
        (false, "disc_number") => changes.disc_number = number(),
        (false, "disc_subtitle") => changes.disc_subtitle = text(),
        (false, "work") => changes.work = text(),
        (false, "section") => changes.section = text(),
        (false, "movement") => changes.movement = text(),
        (false, "movement_number") => changes.movement_number = number(),
        (false, "movement_total") => changes.movement_total = number(),
        (false, "work_type") => changes.work_type = text(),
        (false, "opus") => changes.opus = text(),
        (false, "composers") => changes.composers = list(),
        (false, "composer_sort") => changes.composer_sort = list(),
        (false, "musicbrainz_composer_ids") => changes.musicbrainz_composer_ids = list(),
        (false, "musicbrainz_work_id") => changes.musicbrainz_work_id = text(),
        (false, "musicbrainz_recording_work_id") => changes.musicbrainz_recording_work_id = text(),
        (false, "lyricists") => changes.lyricists = list(),
        (false, "arrangers") => changes.arrangers = list(),
        (false, "conductors") => changes.conductors = list(),
        (false, "orchestras") => changes.orchestras = list(),
        (false, "ensembles") => changes.ensembles = list(),
        (false, "choirs") => changes.choirs = list(),
        (false, "performers") => changes.performers = list(),
        (false, "musicbrainz_recording_id") => changes.musicbrainz_recording_id = text(),
        (false, "musicbrainz_track_id") => changes.musicbrainz_track_id = text(),
        (false, "musicbrainz_artist_ids") => changes.musicbrainz_artist_ids = list(),
        (false, "replaygain_track_gain") => changes.replaygain_track_gain = text(),
        (false, "replaygain_track_peak") => changes.replaygain_track_peak = text(),
        // The Discogs release has no tag to go in.
        _ => {}
    }
}

/// Whether a save writes this field.
pub(super) fn goes(cell: &Cell, mode: Mode) -> bool {
    match mode {
        // The server's mode is planned apart (`server::plan`).
        Mode::Sidecar | Mode::Server | Mode::Undecided => cell.dirty(),
        Mode::Files | Mode::Xml => cell.materializes(),
    }
}

/// Decides what a save does. Nothing is read and nothing is written.
pub(crate) fn plan(draft: &Draft, mode: Mode, options: Options, cover: Option<Waiting>, now: i64) -> Plan {
    let mut files: Vec<FileChanges> = draft.rows.iter().map(|row| FileChanges::none(PathBuf::from(&row.track.external_id))).collect();
    let mut sidecars: Vec<Sidecar> = draft.homes.iter().map(|h| h.sidecar.clone().unwrap_or_else(|| Sidecar::new(now))).collect();
    let mut xmls: Vec<Option<XmlPlan>> = draft.homes.iter().enumerate().map(|(home, state)| {
        if mode != Mode::Xml { return None; }
        let path = state.xml.as_ref()?.clone();
        let image = draft.rows.iter().find(|row| row.home == home)?.track.container.as_ref()?;
        Some(XmlPlan { image: PathBuf::from(image), path, changes: XmlChanges::default(),
            tracks: draft.rows.iter().filter(|row| row.home == home).map(|row| row.track.id).collect() })
    }).collect();
    let in_home = |home: usize| draft.rows.iter().enumerate().filter(move |(_, row)| row.home == home);
    let to_the_file = |row: &Row, of_the_record: bool, name: &'static str| mode == Mode::Files && row.placed.contains(&tag_name(of_the_record, name));

    for (at, field) in ALBUM.iter().enumerate() {
        let cell = &draft.album[at];
        if !goes(cell, mode) {
            continue;
        }
        for (home, sidecar) in sidecars.iter_mut().enumerate() {
            if let Some(xml) = xmls[home].as_mut().filter(|_| sacd_xml::album_field(field.name)) {
                xml.changes.album.insert(field.name.to_owned(), cell.now.clone());
                sidecar.album.put(field.name, if cell.now.is_empty() { Override::Cleared } else { Override::Absent });
                continue;
            }
            // Said on each track where the folder has files of other records.
            // What the folder already says of them all is left as it is.
            if draft.homes[home].shared {
                let whole = !sidecar.album.get(field.name).is_absent();
                let mask = format!("album.{}", field.name);
                for (i, row) in in_home(home) {
                    let mut laid = Override::Absent;
                    if to_the_file(row, true, field.name) {
                        if cell.now != row.album_file[at] { put(&mut files[i], true, field.name, &cell.now); }
                    } else {
                        laid = over(&cell.now, &row.album_file[at]);
                    }
                    let track = sidecar.track_mut(&row.key);
                    if whole && laid.is_absent() { track.file_fields.insert(mask.clone()); } else { track.file_fields.remove(&mask); }
                    track.album.put(field.name, laid);
                }
                continue;
            }
            // What every file of the home ends up saying is not laid over
            // any of them.
            let mut laid = Override::Absent;
            for (i, row) in in_home(home) {
                if to_the_file(row, true, field.name) {
                    if cell.now != row.album_file[at] {
                        put(&mut files[i], true, field.name, &cell.now);
                    }
                } else if laid.is_absent() {
                    laid = if row.hosted() && !row.known { kept(&cell.now) } else { over(&cell.now, &row.album_file[at]) };
                }
            }
            sidecar.album.put(field.name, laid);
            for (_, row) in in_home(home) {
                if let Some(track) = sidecar.tracks.get_mut(&row.key) {
                    track.file_fields.remove(&format!("album.{}", field.name));
                    track.album.put(field.name, Override::Absent);
                }
            }
        }
    }
    for (i, row) in draft.rows.iter().enumerate() {
        for (at, field) in TRACK.iter().enumerate() {
            let cell = &row.cells[at];
            if !goes(cell, mode) {
                continue;
            }
            if let Some(xml) = xmls[row.home].as_mut().filter(|_| sacd_xml::track_field(field.name)) {
                if let Some((_, number)) = chilpa_core::sacd_tracks::parse(std::path::Path::new(&row.track.external_id)) {
                    xml.changes.tracks.entry(number).or_default().insert(field.name.to_owned(), cell.now.clone());
                    let sidecar = &mut sidecars[row.home];
                    if sidecar.tracks.contains_key(&row.key) || cell.now.is_empty() {
                        sidecar.track_mut(&row.key).put(field.name, if cell.now.is_empty() { Override::Cleared } else { Override::Absent });
                    }
                    continue;
                }
            }
            let laid = if to_the_file(row, false, field.name) {
                if cell.now != row.file[at] {
                    put(&mut files[i], false, field.name, &cell.now);
                }
                Override::Absent
            } else if row.hosted() && !row.known {
                kept(&cell.now)
            } else {
                over(&cell.now, &row.file[at])
            };
            // A track the sidecar did not name is not named to say nothing.
            let sidecar = &mut sidecars[row.home];
            if !laid.is_absent() || sidecar.tracks.contains_key(&row.key) {
                sidecar.track_mut(&row.key).put(field.name, laid);
            }
        }
    }
    // The discs of a join say how many they are, which is what makes the
    // library read them as one set.
    if let Some(total) = draft.set_total() {
        for (i, row) in draft.rows.iter().enumerate() {
            let said = row.said.disc_total;
            let of_the_file = to_the_file(row, false, "disc_number");
            if of_the_file && said != Some(total) {
                files[i].disc_total = Change::Set(total);
            }
            let laid = if of_the_file || said == Some(total) { Override::Absent } else { Override::Value(total.to_string()) };
            let sidecar = &mut sidecars[row.home];
            if !laid.is_absent() || sidecar.tracks.contains_key(&row.key) {
                sidecar.track_mut(&row.key).put("disc_total", laid);
            }
        }
    }
    // A file the folder editor joined stays in its album once its tags
    // change, under the title and the artist it has in the form. One joined
    // here goes by what it says from now on.
    for (i, row) in draft.rows.iter().enumerate() {
        let sidecar = &mut sidecars[row.home];
        if draft.joins() {
            sidecar.drop_presentation(&row.key);
        } else if let Some(mut kept) = sidecar.presentation(&row.key, &row.said) {
            for (name, value) in [("title", &mut kept.title), ("album_artist", &mut kept.artist)] {
                let cell = draft.album_cell(name);
                if cell.dirty() && !cell.now.is_empty() { *value = cell.now.clone(); }
            }
            if mode == Mode::Files && !files[i].is_empty() {
                kept.evidence = chilpa_library::sidecar::presentation_evidence_written(&row.said, &files[i]);
            }
            sidecar.put_presentation(&row.key, &kept);
        }
    }
    for sidecar in &mut sidecars {
        sidecar.tracks.retain(|_, track| !track.is_empty());
    }

    if let Some(waiting) = &cover {
        match mode {
            Mode::Sidecar | Mode::Xml | Mode::Server | Mode::Undecided => {}
            Mode::Files => {
                for changes in &mut files {
                    changes.cover = Change::Set(Cover { bytes: waiting.bytes.clone(), mime: waiting.mime });
                }
                // The files carry the cover now: a sidecar that named one
                // stops naming it.
                for sidecar in &mut sidecars {
                    sidecar.album.cover = Override::Absent;
                }
            }
        }
    }

    let beside = cover.is_some() && mode != Mode::Files;
    let (hosted, homes): (Vec<HomePlan>, Vec<HomePlan>) = draft
        .homes
        .iter()
        .zip(sidecars)
        .enumerate()
        // A home nothing changes in is not written again.
        .filter(|(_, (state, sidecar))| beside || state.sidecar.as_ref().map_or(!sidecar.is_empty(), |was| was != sidecar))
        .map(|(at, (state, sidecar))| HomePlan {
            home: state.home.clone(),
            of: state.of.clone(),
            sidecar,
            cover: beside,
            tracks: in_home(at).map(|(_, row)| row.track.id).collect(),
        })
        .partition(|home| home.home.is_hosted());

    let file_tracks = draft.rows.iter().map(|row| row.track.id).collect();
    let xmls = xmls.into_iter().flatten().filter(|xml| !xml.changes.album.is_empty() || !xml.changes.tracks.is_empty()).collect();
    Plan { files, file_tracks, options, homes, hosted, xmls, cover, now }
}

fn refusal(why: Refusal) -> String {
    match why {
        Refusal::Missing => chilpa_i18n::t("it is not where it was"),
        Refusal::ReadOnly => chilpa_i18n::t("it cannot be written to"),
        Refusal::Dsd => chilpa_i18n::t("it is a DSD file"),
        Refusal::Unreadable | Refusal::Format => chilpa_i18n::t("it cannot take tags"),
    }
}

/// What went wrong writing the files, in the user's language, and what
/// was replaced before it did.
fn said(error: WriteError) -> (String, Vec<PathBuf>) {
    let name = |path: &PathBuf| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match error {
        WriteError::Refused { path, why } => (chilpa_i18n::t_args("{} could not be written: {}", &[&name(&path), &refusal(why)]), Vec::new()),
        WriteError::Copy { path, error } => (chilpa_i18n::t_args("{} could not be copied: {}", &[&name(&path), &error.to_string()]), Vec::new()),
        WriteError::Write { path, reason } => (chilpa_i18n::t_args("{} could not be written: {}", &[&name(&path), &reason]), Vec::new()),
        WriteError::Verify { path, field } => (
            chilpa_i18n::t_args("{} was written and does not say what it should in \"{}\"; nothing was replaced", &[&name(&path), field]),
            Vec::new(),
        ),
        WriteError::Audio { path } => (chilpa_i18n::t_args("{} came out with different audio; nothing was replaced", &[&name(&path)]), Vec::new()),
        WriteError::NoPlace { path, field } => (chilpa_i18n::t_args("{} has no place for \"{}\"", &[&name(&path), field]), Vec::new()),
        WriteError::Replace { path, error, replaced } => (chilpa_i18n::t_args("{} could not be replaced: {}", &[&name(&path), &error.to_string()]), replaced),
    }
}

fn sidecar_said(error: SidecarError) -> String {
    match error {
        SidecarError::Newer(_) => chilpa_i18n::t("a newer Chilpa wrote this sidecar; update Chilpa to change it"),
        other => chilpa_i18n::t_args("the sidecar could not be written: {}", &[&other.to_string()]),
    }
}

/// Does what was planned. Runs on the worker.
pub(crate) fn run(session: u64, plan: Plan, finished: &Sender<Done>) -> Done {
    let failed = |reason: String, written: Written| Done::SaveFailed { session, reason, written };
    let mut written = Written::default();

    // 1. The files, written beside themselves and checked.
    let mut progress = |done: usize, total: usize| {
        let _ = finished.send(Done::Progress { session, done, total });
    };
    let staged = match edit::stage(&plan.files, plan.options, &mut progress) {
        Ok(staged) => staged,
        Err(e) => return failed(said(e).0, written),
    };

    let mut xmls = Vec::with_capacity(plan.xmls.len());
    for xml in &plan.xmls {
        match sacd_xml::stage(&xml.image, &xml.path, &xml.changes) {
            Ok(staged) => xmls.extend(staged.into_iter().map(|staged| (staged, xml))),
            Err(reason) => return failed(chilpa_i18n::t_args("the SACD XML could not be written: {}", &[&reason]), written),
        }
    }

    // 2. The sidecars and their covers, written beside themselves.
    let cover = plan.cover.as_ref().map(|w| (w.bytes.as_slice(), w.extension));
    let mut homes: Vec<(StagedHome, &HomePlan)> = Vec::with_capacity(plan.homes.len());
    for home in &plan.homes {
        match stage(&home.home, home.sidecar.clone(), cover.filter(|_| home.cover), plan.now) {
            Ok(staged) => homes.push((staged, home)),
            // What was staged is dropped here, and dropping it removes it.
            Err(e) => return failed(sidecar_said(e), written),
        }
    }

    // 3. From here on, things change. The files first.
    let changed: Vec<PathBuf> = plan.files.iter().filter(|f| !f.is_empty()).map(|f| f.path.clone()).collect();
    let track_of = |path: &PathBuf| plan.files.iter().position(|f| f.path == *path).and_then(|at| plan.file_tracks.get(at).copied());
    match staged.commit() {
        Ok(replaced) => written.files = replaced.iter().filter_map(track_of).collect(),
        Err(e) => {
            let (reason, replaced) = said(e);
            written.files = replaced.iter().filter_map(track_of).collect();
            let reason = chilpa_i18n::t_args(
                "{} of {} files were changed before it failed: {}",
                &[&written.files.len().to_string(), &changed.len().to_string(), &reason],
            );
            return failed(reason, written);
        }
    }

    // 4. External XML is replaced only after every stage has succeeded.
    for (staged, xml) in xmls {
        if let Err(reason) = staged.land() {
            return failed(chilpa_i18n::t_args("the SACD XML could not be written: {}", &[&reason]), written);
        }
        written.xmls.extend(&xml.tracks);
    }

    // 5. Then the sidecars.
    for (staged, home) in homes {
        let cover_at = staged.cover().map(|p| p.to_string_lossy().into_owned());
        if let Err(e) = staged.land() {
            return failed(sidecar_said(e), written);
        }
        written.sidecars.extend(&home.tracks);
        written.homes.push((home.home.clone(), home.of.clone()));
        if written.cover.is_empty() && home.cover {
            written.cover = cover_at.unwrap_or_default();
        }
    }

    // 6. A cover that went into the files is shown from the first of them.
    if plan.cover.is_some() && written.cover.is_empty() {
        if let Some(first) = changed.first() {
            let kept = chilpa_tags::extract_artwork(first, &chilpa_core::artwork_cache()).ok().flatten();
            written.cover = kept.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        }
    }
    Done::Saved { session, written }
}

impl Editor {
    /// Hands the worker the save `made` plans.
    fn start_save(&mut self, made: Plan) -> bool {
        self.state = State::Saving;
        self.progress = (0, made.files.iter().filter(|f| !f.is_empty()).count());
        let session = self.session;
        if !self.ask(Job::Save { session, plan: made }) {
            self.state = State::Ready;
            return self.refuse(chilpa_i18n::t("the editor could not be started"));
        }
        self.refresh();
        true
    }
}

impl Chilpa {
    /// Saves what the form holds. False when it is refused; why is in the
    /// view. A save that writes a release's identity waits in "checking"
    /// for the album it leaves to be judged first.
    pub fn metadata_save(&mut self) -> bool {
        if self.metadata.state != State::Ready {
            return false;
        }
        // Saving the current form supersedes an outstanding proposal. Stop
        // its child before the shared metadata worker reaches the save job.
        if self.metadata.beets.busy() { self.metadata_cancel_lookup(); }
        let protection = crate::library_protection::Protection::kept();
        let blocked = match self.metadata.mode {
            Mode::Sidecar => protection.sidecar_refused(),
            // Nothing is chosen yet: a protected library says why, not the server.
            Mode::Undecided => protection.writes_refused(),
            Mode::Files | Mode::Xml | Mode::Server => protection.writes_refused(),
        };
        if !blocked.is_empty() {
            return self.metadata.refuse(blocked);
        }
        match self.metadata.mode {
            Mode::Undecided => return self.metadata.refuse(chilpa_i18n::t("choose where to save the changes: the server cannot take them, the sidecar keeps them on this device")),
            Mode::Server => {
                let editor = &mut self.metadata;
                let Some(draft) = editor.draft.as_ref() else { return false };
                let changed = draft.touched && draft.album.iter().chain(draft.rows.iter().flat_map(|r| r.cells.iter())).any(Cell::dirty);
                if !changed && editor.waiting.is_none() {
                    return editor.refuse(chilpa_i18n::t("there is nothing to save"));
                }
                if let Some(why) = draft.first_invalid() {
                    return editor.refuse(why);
                }
                return self.metadata_save_to_server();
            }
            Mode::Sidecar | Mode::Files | Mode::Xml => {}
        }
        let scanning = self.scan.is_some();
        // `now.path` keeps the last track after a stop, for the player bar;
        // only a track playing or paused holds its file open.
        let loaded = if self.now.playing || self.now.paused { self.now.path.clone() } else { String::new() };
        let library = self
            .library
            .as_ref()
            .and_then(|library| library.connection().path())
            .map(PathBuf::from)
            .unwrap_or_else(chilpa_library::Library::default_path);
        let beside = self.metadata_set_beside();
        let editor = &mut self.metadata;
        let Some(draft) = editor.draft.as_ref() else { return false };

        if scanning {
            return editor.refuse(chilpa_i18n::t("a scan is running; save when it is done"));
        }
        let changed = draft.touched && draft.album.iter().chain(draft.rows.iter().flat_map(|r| r.cells.iter())).any(Cell::dirty);
        if !changed && editor.waiting.is_none() {
            return editor.refuse(chilpa_i18n::t("there is nothing to save"));
        }
        if let Some(why) = draft.first_invalid() {
            return editor.refuse(why);
        }
        if editor.mode == Mode::Files {
            if !loaded.is_empty() && draft.rows.iter().any(|row| row.track.external_id == loaded) {
                return editor.refuse(chilpa_i18n::t("stop what is playing before writing to its file, or save to a sidecar"));
            }
            let refused = super::view::files_refused(draft, &editor.layers);
            if !refused.is_empty() {
                return editor.refuse(refused);
            }
        }
        if editor.mode == Mode::Xml {
            let refused = super::view::xml_refused(draft);
            if !refused.is_empty() { return editor.refuse(refused); }
        }
        if let Some(name) = &beside {
            return editor.refuse(chilpa_i18n::t_args("This would split the album \"{}\" in that folder: its disc numbers do not fit with these. Select them all and join them, or change the title.", &[name]));
        }
        let mut made = plan(draft, editor.mode, Options { id3: editor.id3, secondary_layers: editor.secondary_layers }, editor.waiting.clone(), crate::now_unix());
        for home in made.homes.iter().chain(&made.hosted) {
            let state = draft.homes.iter().find(|h| h.home == home.home);
            if let Some(why) = state.filter(|h| !h.unreadable.is_empty()) {
                if home.home.is_hosted() {
                    return editor.refuse(chilpa_i18n::t_args("the changes could not be kept in the library: {}", &[&why.unreadable]));
                }
                let name = why.home.sidecar().to_string_lossy().into_owned();
                return editor.refuse(chilpa_i18n::t_args("{} is not a sidecar Chilpa can read; move it away or fix it", &[&name]));
            }
            if home.sidecar.version > VERSION {
                return editor.refuse(chilpa_i18n::t("a newer Chilpa wrote this sidecar; update Chilpa to change it"));
            }
        }
        // A save that writes a release's identity waits for the album it
        // leaves to be judged, on a thread that reads the library.
        let checked = check::writes_identity(draft, editor.mode).then(|| Check::start(library, draft, editor.release.as_ref()));
        // The homes on a server are written by the window's thread once the
        // worker has landed the rest: the worker does not touch the library.
        editor.pending_hosted = std::mem::take(&mut made.hosted);

        editor.error.clear();
        editor.notice.clear();
        // What could still come back for this record comes back to nobody.
        editor.next_lookup();
        editor.artwork_turn += 1;
        editor.searching = false;
        editor.loading = false;
        editor.artwork_searching = false;
        editor.artwork_loading = false;
        match checked {
            None => editor.start_save(made),
            Some(Some(check)) => {
                editor.check = Some((check, made));
                editor.state = State::Checking;
                editor.refresh();
                true
            }
            Some(None) => {
                editor.pending_hosted.clear();
                editor.refuse(chilpa_i18n::t("the editor could not be started"))
            }
        }
    }

    /// The check a save waits for is over: the save goes on, or is refused
    /// and the form stays as it is.
    pub(super) fn metadata_checked(&mut self) {
        let Some(outcome) = self.metadata.check.as_ref().and_then(|(check, _)| check.finished()) else { return };
        let loaded = if self.now.playing || self.now.paused { self.now.path.clone() } else { String::new() };
        let editor = &mut self.metadata;
        let Some((_, made)) = editor.check.take() else { return };
        editor.state = State::Ready;
        // Something may have started playing meanwhile.
        let playing = editor.mode == Mode::Files
            && !loaded.is_empty()
            && editor.draft.as_ref().is_some_and(|draft| draft.rows.iter().any(|row| row.track.external_id == loaded));
        let refused = match outcome {
            Ok(()) if playing => chilpa_i18n::t("stop what is playing before writing to its file, or save to a sidecar"),
            Ok(()) => {
                editor.start_save(made);
                return;
            }
            Err(why) => why,
        };
        editor.pending_hosted.clear();
        editor.refuse(refused);
    }

    /// Stops the check a save waits for: nothing is saved, and the form
    /// stays as it is.
    pub fn metadata_cancel_save(&mut self) {
        let editor = &mut self.metadata;
        if editor.check.take().is_none() {
            return;
        }
        editor.pending_hosted.clear();
        editor.state = State::Ready;
        editor.refresh();
    }

    /// What a save left is told to the library, which then reads it
    /// (`metadata_settle`).
    pub(super) fn metadata_saved(&mut self, written: Written, failed: Option<String>) {
        let reached: Vec<i64> = written.files.iter().chain(&written.sidecars).chain(&written.xmls).copied().collect();
        let edits = self.metadata.draft.as_ref().map(|draft| edits(draft, &reached, &written.cover)).unwrap_or_default();
        let now = crate::now_unix();

        let mut album_id = self.metadata.album_id;
        let mut told = None;
        if let (false, Some(lib)) = (edits.is_empty(), self.library()) {
            for edit in &edits {
                match lib.apply_edit(edit) {
                    Ok(edited) => album_id = edited.album_id,
                    Err(e) => {
                        told = Some(chilpa_i18n::t_args("what was saved could not be written down in the library: {}; rescan to see it", &[&e.to_string()]));
                        break;
                    }
                }
            }
        }

        // The homes on a server, once the files and the sidecars are where
        // they go. Not after a save that failed before them.
        let hosted = std::mem::take(&mut self.metadata.pending_hosted);
        let mut hosted_landed = false;
        let mut hosted_failed = None;
        if failed.is_none() && !hosted.is_empty() {
            let cover = self.metadata.waiting.clone();
            let words = self.metadata.draft.as_ref().map(|draft| super::hosted::words(draft, &hosted)).unwrap_or_default();
            match self.library().map(|lib| super::hosted::land(lib, &hosted, cover.as_ref(), now, &words)) {
                Some((landed, why)) => {
                    hosted_landed = !landed.is_empty();
                    hosted_failed = why;
                }
                None => hosted_failed = Some(self.now.error.clone()),
            }
        }

        let nothing_landed = written.nothing() && !hosted_landed;
        self.metadata_settle(super::settle::After { album_id, reached, homes: written.homes, failed: failed.or(hosted_failed), told, nothing_landed });
    }
}

#[cfg(test)]
mod tests {
    use super::super::artwork::testing::picture;
    use super::super::draft::testing::*;
    use super::*;
    use chilpa_library::Put;

    #[test]
    fn advisory_saves_project_all_three_states_and_fall_back_to_sidecars() {
        for (text, expected) in [("true", Some(true)), ("false", Some(false)), ("", None)] {
            let mut source = read(1);
            source.said.explicit = if expected.is_none() { Some(true) } else { None };
            let mut draft = Draft::open(&album(), vec![track(1, 1)], vec![source], vec![home(None)]);
            assert!(draft.set_track(1, "explicit", text));
            let made = plan(&draft, Mode::Files, options(), None, 1);
            assert_eq!(made.files[0].explicit, expected.map_or(Change::Clear, Change::Set));
            assert_eq!(edits(&draft, &[1], "").remove(0).tracks[0].explicit, Put::Set(expected));
            draft.rows[0].placed.retain(|field| *field != "explicit");
            let made = plan(&draft, Mode::Files, options(), None, 1);
            assert!(made.files[0].explicit.is_keep());
            assert_eq!(made.homes[0].sidecar.tracks["01.flac"].explicit, expected.map_or(Override::Cleared, Override::Value));
        }
    }

    #[test]
    fn a_side_and_place_is_shown_as_the_file_says_it_and_never_written_as_a_number() {
        // A vinyl rip's track field says "A1", which the library sorts as 101.
        let mut sided = read(1);
        sided.said.track_number = None;
        sided.said.track_position = Some("A1".into());
        let mut stored = track(1, 101);
        stored.position = Some("A1".into());
        let at = crate::metadata::fields::track("track_number").unwrap();
        let mut draft = Draft::open(&album(), vec![stored.clone(), track(2, 2)], vec![sided, read(2)], vec![home(None)]);
        assert_eq!(draft.rows[0].cells[at].now, "A1", "the side and place, not the number it sorts by");
        assert!(!draft.set_track(1, "track_number", "7"), "it is not typed over");
        assert!(draft.set_track(1, "title", "Renamed"));
        assert!(draft.set_album("date", "1984"));
        assert_eq!(draft.first_invalid(), None, "a side and place is no invalid number");
        let key = draft.rows[0].key.clone();
        for mode in [Mode::Files, Mode::Sidecar] {
            let made = plan(&draft, mode, options(), None, 5);
            assert_eq!(made.files[0].track_number, Change::Keep, "the file keeps its A1");
            for laid in made.homes.iter().filter_map(|home| home.sidecar.tracks.get(&key)) {
                assert!(laid.track_number.is_absent(), "and no number is laid over it");
            }
        }
        assert_eq!(edits(&draft, &[1], "").remove(0).tracks[0].track_number, Put::Keep, "nor does the library get one");
        // A file that cannot be read now shows what the library keeps.
        let unread = Draft::open(&album(), vec![stored], vec![super::super::draft::Read::default()], vec![home(None)]);
        assert_eq!(unread.rows[0].cells[at].now, "A1");
        assert!(unread.rows[0].number_locked());
    }

    fn options() -> Options {
        Options::default()
    }

    fn waiting() -> Waiting {
        Waiting {
            bytes: picture(8, image::ImageFormat::Png),
            extension: "png",
            mime: "image/png",
            width: 8,
            height: 8,
            preview: PathBuf::from("/nowhere/preview.png"),
            from: "file",
        }
    }

    #[test]
    fn sacd_xml_save_writes_supported_fields_and_keeps_other_fields_in_sidecar() {
        let mut first = track(1, 1);
        first.external_id = "sacd:/m/disc.iso#1".into();
        first.container = Some("/m/disc.iso".into());
        let mut second = track(2, 2);
        second.external_id = "sacd:/m/disc.iso#2".into();
        second.container = first.container.clone();
        let home = super::super::draft::HomeState {
            home: Home::of("", Some("/m/disc.iso")), of: first.external_id.clone(),
            sidecar: None, unreadable: String::new(), xml: Some(PathBuf::from("/m/disc.xml")), shared: false,
        };
        let mut draft = Draft::open(&album(), vec![first, second], vec![read(1), read(2)], vec![home]);
        draft.set_album("title", "New album");
        draft.set_album("label", "New label");
        draft.set_track(1, "title", "New track");
        let made = plan(&draft, Mode::Xml, options(), None, 5);
        assert!(made.files.iter().all(FileChanges::is_empty));
        assert_eq!(made.xmls.len(), 1);
        assert_eq!(made.xmls[0].changes.album["title"], "New album");
        assert_eq!(made.xmls[0].changes.tracks[&1]["title"], "New track");
        assert_eq!(made.homes.len(), 1);
        assert_eq!(made.homes[0].sidecar.album.label, Override::Value("New label".into()));
        assert!(made.homes[0].sidecar.album.title.is_absent());
    }

    #[test]
    fn a_save_to_the_files_keeps_a_joined_file_in_its_album() {
        let said = read(1).said;
        let joined = chilpa_library::sidecar::Presentation { key: "local:joined".into(), title: "Joined".into(), artist: String::new(),
            evidence: chilpa_library::sidecar::presentation_evidence(&said) };
        let mut sidecar = Sidecar::new(0);
        sidecar.put_presentation("01.flac", &joined);
        let mut draft = Draft::open(&album(), vec![track(1, 1), track(2, 2)], vec![read(1), read(2)], vec![home(Some(sidecar))]);
        let release = "c0ffee00-0000-4000-8000-000000000001";
        assert!(draft.set_album("musicbrainz_release_id", release));
        let made = plan(&draft, Mode::Files, options(), None, 5);
        assert_eq!(made.files[0].musicbrainz_release_id, Change::Set(release.into()));
        let mut written = said.clone();
        written.musicbrainz_release_id = Some(release.into());
        let kept = made.homes.iter().find_map(|home| home.sidecar.presentation("01.flac", &written));
        assert_eq!(kept.map(|kept| kept.key).as_deref(), Some("local:joined"), "the file stays in the album it was joined to");
    }

    #[test]
    fn a_new_title_reaches_the_album_a_file_was_joined_to_and_a_join_here_ends_it() {
        let said = read(1).said;
        let joined = chilpa_library::sidecar::Presentation { key: "local:joined".into(), title: "Joined".into(), artist: "Them".into(),
            evidence: chilpa_library::sidecar::presentation_evidence(&said) };
        let mut sidecar = Sidecar::new(0);
        sidecar.put_presentation("01.flac", &joined);
        let mut draft = Draft::open(&album(), vec![track(1, 1)], vec![read(1)], vec![home(Some(sidecar.clone()))]);
        assert!(draft.set_album("title", "Renamed"));
        let made = plan(&draft, Mode::Sidecar, options(), None, 5);
        let kept = made.homes[0].sidecar.presentation("01.flac", &said).expect("it stays joined");
        assert_eq!((kept.title.as_str(), kept.artist.as_str()), ("Renamed", "Them"));

        let other = chilpa_library::StoredAlbum { id: 2, title: "Second".into(), ..album() };
        let set = Draft::open_set(&[(album(), 1), (other, 1)], vec![track(1, 1), track(2, 1)], vec![read(1), read(1)], vec![home(Some(sidecar))]);
        let made = plan(&set, Mode::Sidecar, options(), None, 5);
        assert!(made.homes[0].sidecar.presentation("01.flac", &said).is_none(), "it goes by what it says now");
    }

    #[test]
    fn a_folder_with_files_of_another_album_says_the_album_on_each_track() {
        let mut sidecar = Sidecar::new(0);
        sidecar.album.label = Override::Value("Of them all".into());
        let shared = |sidecar| super::super::draft::HomeState { shared: true, ..home(sidecar) };
        let mut draft = Draft::open(&album(), vec![track(1, 1), track(2, 2)], vec![read(1), read(2)], vec![shared(Some(sidecar))]);
        draft.set_album("title", "Renamed");
        draft.set_album("label", "");
        let made = plan(&draft, Mode::Sidecar, options(), None, 5);
        let sidecar = &made.homes[0].sidecar;
        assert!(sidecar.album.title.is_absent(), "it would rename the others");
        assert_eq!(sidecar.album.label, Override::Value("Of them all".into()), "theirs still");
        for key in ["01.flac", "02.flac"] {
            let own = sidecar.effective_album(key);
            assert_eq!(own.title, Override::Value("Renamed".into()));
            assert!(!matches!(own.label, Override::Value(_)));
        }
        assert!(sidecar.effective_album("another.flac").title.is_absent());

        let mut draft = Draft::open(&album(), vec![track(1, 1)], vec![read(1)], vec![shared(None)]);
        draft.set_album("title", "Renamed");
        let made = plan(&draft, Mode::Files, options(), None, 5);
        assert_eq!(made.files[0].album, Change::Set("Renamed".into()));
    }

    #[test]
    fn a_save_to_a_sidecar_lays_over_only_what_changed() {
        let mut draft = plain();
        draft.set_album("genres", "Blues; Soul");
        draft.set_track(2, "title", "Another");
        let made = plan(&draft, Mode::Sidecar, options(), None, 5);
        assert!(made.files.iter().all(FileChanges::is_empty), "no file is written to");
        assert_eq!(made.homes.len(), 1);
        let sidecar = &made.homes[0].sidecar;
        assert_eq!(sidecar.album.genres, Override::Value(vec!["Blues".into(), "Soul".into()]));
        assert_eq!(sidecar.album.title, Override::Absent, "the title was not touched");
        assert_eq!(sidecar.album.date, Override::Absent);
        assert_eq!(sidecar.tracks.len(), 1);
        assert_eq!(sidecar.tracks["02.flac"].title, Override::Value("Another".into()));
        assert_eq!(made.homes[0].tracks, [1, 2]);
    }

    #[test]
    fn a_field_typed_back_to_what_the_file_says_stops_being_overridden() {
        let mut sidecar = Sidecar::new(0);
        sidecar.track_mut("01.flac").title = Override::Value("Laid over".into());
        sidecar.album.catalog_number = Override::Value("CAT-1".into());
        let mut draft = Draft::open(&album(), vec![track(1, 1), track(2, 2)], vec![read(1), read(2)], vec![home(Some(sidecar))]);
        draft.set_track(1, "title", "Track 1");
        let made = plan(&draft, Mode::Sidecar, options(), None, 5);
        let sidecar = &made.homes[0].sidecar;
        assert!(sidecar.tracks.get("01.flac").is_none_or(|t| t.is_empty()));
        assert_eq!(sidecar.album.catalog_number, Override::Value("CAT-1".into()), "what was not touched stays laid over");
    }

    #[test]
    fn clearing_a_field_lays_nothing_over_it() {
        let mut draft = plain();
        draft.set_album("date", "");
        let made = plan(&draft, Mode::Sidecar, options(), None, 5);
        assert_eq!(made.homes[0].sidecar.album.date, Override::Cleared);
    }

    #[test]
    fn a_sidecar_with_nothing_left_in_it_is_planned_empty() {
        let mut sidecar = Sidecar::new(0);
        sidecar.track_mut("01.flac").title = Override::Value("Laid over".into());
        let mut draft = Draft::open(&album(), vec![track(1, 1), track(2, 2)], vec![read(1), read(2)], vec![home(Some(sidecar))]);
        draft.set_track(1, "title", "Track 1");
        let made = plan(&draft, Mode::Sidecar, options(), None, 5);
        assert_eq!(made.homes.len(), 1, "it changed, so it is written: as nothing");
        assert!(made.homes[0].sidecar.is_empty());
    }

    #[test]
    fn a_save_to_the_files_writes_what_changed_and_what_was_laid_over() {
        let mut sidecar = Sidecar::new(0);
        sidecar.album.catalog_number = Override::Value("CAT-1".into());
        sidecar.track_mut("01.flac").title = Override::Value("Laid over".into());
        let mut draft = Draft::open(&album(), vec![track(1, 1), track(2, 2)], vec![read(1), read(2)], vec![home(Some(sidecar))]);
        draft.set_album("date", "1984-09-03");
        let made = plan(&draft, Mode::Files, options(), None, 5);

        assert_eq!(made.files[0].title, Change::Set("Laid over".into()), "what the sidecar laid over goes into the file");
        assert_eq!(made.files[1].title, Change::Keep, "a title nobody touched is not rewritten");
        for file in &made.files {
            assert_eq!(file.date, Change::Set("1984-09-03".into()));
            assert_eq!(file.catalog_number, Change::Set("CAT-1".into()));
            assert_eq!(file.genres, Change::Keep);
            assert_eq!(file.album, Change::Keep);
        }
        assert_eq!(made.homes.len(), 1);
        assert!(made.homes[0].sidecar.is_empty(), "and the sidecar is left with nothing to say");
    }

    #[test]
    fn what_a_file_has_no_place_for_stays_in_the_sidecar() {
        let mut first = read(1);
        first.placed.retain(|name| *name != "composers");
        let mut draft = Draft::open(&album(), vec![track(1, 1), track(2, 2)], vec![first, read(2)], vec![home(None)]);
        draft.set_track(1, "composers", "Somebody");
        draft.set_track(2, "composers", "Somebody");
        draft.set_album("discogs_release_id", "1001");
        let made = plan(&draft, Mode::Files, options(), None, 5);
        assert_eq!(made.files[0].composers, Change::Keep);
        assert_eq!(made.files[1].composers, Change::Set(vec!["Somebody".into()]));
        let sidecar = &made.homes[0].sidecar;
        assert_eq!(sidecar.tracks["01.flac"].composers, Override::Value(vec!["Somebody".into()]));
        assert!(sidecar.tracks.get("02.flac").is_none_or(|t| t.is_empty()));
        assert_eq!(sidecar.album.discogs_release_id, Override::Value("1001".into()), "no tag holds it");
    }

    #[test]
    fn a_record_in_two_folders_gets_a_sidecar_in_each() {
        let mut second = track(2, 2);
        second.external_id = "/m/A record/CD2/02.flac".into();
        let other = super::super::draft::HomeState {
            home: Home::of("/m/A record/CD2/02.flac", None),
            of: "/m/A record/CD2/02.flac".into(),
            sidecar: None,
            unreadable: String::new(),
            xml: None,
            shared: false,
        };
        let mut draft = Draft::open(&album(), vec![track(1, 1), second], vec![read(1), read(2)], vec![home(None), other]);
        draft.set_album("title", "Renamed");
        let made = plan(&draft, Mode::Sidecar, options(), None, 5);
        assert_eq!(made.homes.len(), 2);
        assert_eq!(made.homes[0].tracks, [1]);
        assert_eq!(made.homes[1].tracks, [2]);
        assert!(made.homes.iter().all(|h| h.sidecar.album.title == Override::Value("Renamed".into())));
    }

    #[test]
    fn a_home_nothing_changes_in_is_not_written_again() {
        let mut second = track(2, 2);
        second.external_id = "/m/A record/CD2/02.flac".into();
        let other = super::super::draft::HomeState {
            home: Home::of("/m/A record/CD2/02.flac", None),
            of: "/m/A record/CD2/02.flac".into(),
            sidecar: None,
            unreadable: String::new(),
            xml: None,
            shared: false,
        };
        let mut draft = Draft::open(&album(), vec![track(1, 1), second], vec![read(1), read(2)], vec![home(None), other]);
        draft.set_track(2, "title", "Another");
        let made = plan(&draft, Mode::Sidecar, options(), None, 5);
        assert_eq!(made.homes.len(), 1);
        assert_eq!(made.homes[0].tracks, [2]);
    }

    #[test]
    fn a_cover_goes_beside_the_sidecar_or_into_the_files() {
        let draft = plain();
        let beside = plan(&draft, Mode::Sidecar, options(), Some(waiting()), 5);
        assert!(beside.files.iter().all(FileChanges::is_empty));
        assert_eq!(beside.homes.len(), 1);
        assert!(beside.homes[0].cover);

        let inside = plan(&draft, Mode::Files, options(), Some(waiting()), 5);
        assert!(inside.files.iter().all(|f| matches!(&f.cover, Change::Set(c) if c.mime == "image/png")));
        assert!(inside.homes.is_empty(), "there was no sidecar and there is none to write");
    }

    #[test]
    fn the_library_is_told_what_went_out_and_nothing_else() {
        let mut draft = plain();
        draft.set_album("date", "1984-09-03");
        draft.set_track(1, "title", "Another");
        draft.set_track(1, "disc_number", "2");
        draft.set_track(1, "artists", "One; Two");
        let edit = edits(&draft, &[1, 2], "").remove(0);
        assert_eq!((edit.title.as_str(), edit.album_artist.as_str()), ("A record", "Someone"));
        assert_eq!(edit.year, Put::Set(Some(1984)));
        assert_eq!(edit.artwork, Put::Keep);
        assert_eq!(edit.tracks.len(), 2);
        assert_eq!(edit.tracks[0].title, Put::Set("Another".into()));
        assert_eq!(edit.tracks[0].disc_number, Put::Set(Some(2)));
        assert_eq!(edit.tracks[0].artist, Put::Keep);
        assert_eq!(edit.tracks[0].artists, Put::Set(vec!["One".into(), "Two".into()]));
        assert_eq!(edit.tracks[0].genres, Put::Keep);
        assert_eq!(edit.tracks[1].title, Put::Keep);
        assert_eq!(edit.tracks[1].artists, Put::Keep);

        let only = edits(&draft, &[2], "/covers/new.png").remove(0);
        assert_eq!(only.tracks.len(), 1, "a track the save did not reach is not told");
        assert_eq!(only.artwork, Put::Set("/covers/new.png".into()));
    }

    const R1: &str = "00000000-0000-0000-0000-0000000000c1";
    const R2: &str = "00000000-0000-0000-0000-0000000000c2";

    /// An mp3 of `album` by Artist A, numbered `track`, naming `release`.
    fn tagged(folder: &std::path::Path, name: &str, album: &str, track: u32, release: Option<&str>) -> PathBuf {
        let path = folder.join(format!("{name}.mp3"));
        let mut frame = vec![0; 417];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0]);
        std::fs::write(&path, frame.repeat(40)).unwrap();
        let mut changes = FileChanges::none(path.clone());
        changes.title = Change::Set(name.into());
        changes.album = Change::Set(album.into());
        changes.album_artist = Change::Set("Artist A".into());
        changes.artist_credit = Change::Set("Artist A".into());
        changes.track_number = Change::Set(track);
        if let Some(release) = release {
            changes.musicbrainz_release_id = Change::Set(release.into());
        }
        edit::stage(&[changes], Options::default(), &mut |_, _| {}).unwrap().commit().unwrap();
        path
    }

    /// Polls until the editor is neither opening, checking nor saving.
    fn settled(api: &mut crate::Chilpa) {
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while std::time::Instant::now() < limit {
            if !matches!(api.metadata_poll().state, "opening" | "checking" | "saving") {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the editor never settled: {:?}", api.metadata_view());
    }

    /// Record A is given R1 and the title of record B, which names R2 in
    /// the same folder: once saved, A's files would be B's album. The save
    /// is refused, and no file is written.
    #[test]
    fn a_title_that_joins_a_record_of_another_release_refuses_the_save() {
        let directory = tempfile::tempdir().unwrap();
        let music = directory.path().join("music");
        let folder = music.join("Record");
        std::fs::create_dir_all(&folder).unwrap();
        let files: Vec<PathBuf> = (1..=2).map(|n| tagged(&folder, &format!("a{n}"), "A", n, None))
            .chain((3..=4).map(|n| tagged(&folder, &format!("b{n}"), "B", n, Some(R2)))).collect();
        let library = chilpa_library::Library::open(&directory.path().join("library.sqlite")).unwrap();
        chilpa_library::scan::scan_root(&library, &music).unwrap();
        let track = library.metadata_track_id(&files[0]).unwrap().unwrap();
        let album: i64 = library.connection().query_row("SELECT album_id FROM tracks WHERE id=?1", [track], |row| row.get(0)).unwrap();
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.library = Some(library);
        // Started here, so opening the record asks no account of anything.
        let editor = &mut api.metadata;
        editor.worker = super::super::worker::Worker::start(editor.network.clone(), editor.credential.clone(), editor.credential_epoch.clone());
        let before: Vec<Vec<u8>> = files.iter().map(|path| std::fs::read(path).unwrap()).collect();

        assert!(api.metadata_open(album, 0));
        settled(&mut api);
        assert_eq!(api.metadata_view().tracks.len(), 2, "{:?}", api.metadata_view());
        assert!(api.metadata_set_mode("files"), "{:?}", api.metadata_view().error);
        assert!(api.metadata_set_album("musicbrainz_release_id", R1));
        assert!(api.metadata_set_album("title", "B"));
        api.metadata_save();
        settled(&mut api);
        let view = api.metadata_view();
        assert_eq!(view.state, "ready", "{view:?}");
        assert!(view.error.contains("would join another album") && view.error.contains(".mp3"), "{}", view.error);
        let after: Vec<Vec<u8>> = files.iter().map(|path| std::fs::read(path).unwrap()).collect();
        assert!(before == after, "a file was written");
        assert!(!Home::of(&files[0].to_string_lossy(), None).sidecar().exists(), "a sidecar was written");
    }
}
