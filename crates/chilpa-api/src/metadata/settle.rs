//! The end of a save: the library reads what was saved and puts the discs
//! that are one record now together, off the window's thread, and then the
//! editor lets the record go.

use super::worker::{Done, Job};
use super::State;
use crate::Chilpa;
use chilpa_library::sidecar::Home;
use chilpa_library::Library;
use std::path::{Path, PathBuf};

/// What a save left, kept until the library has read it.
pub(crate) struct After {
    /// The record the edits went to.
    pub album_id: i64,
    /// The tracks the save reached.
    pub reached: Vec<i64>,
    /// The homes that changed, each with a track of it.
    pub homes: Vec<(Home, String)>,
    /// Why the save stopped, when it did.
    pub failed: Option<String>,
    /// Why the library was not told, when it was not.
    pub told: Option<String>,
    pub nothing_landed: bool,
}

/// The record of each track once the library read it: none when it had
/// nothing to read.
pub(crate) type Settled = Result<Vec<i64>, String>;

fn settle(library: &Library, ids: &[i64]) -> Settled {
    chilpa_library::scan::settle_saved(library, ids, chilpa_core::track_containers::track_containers().as_ref(), Some(&chilpa_core::artwork_cache()))
}

/// Does it. Runs on the worker, on a connection of its own.
pub(crate) fn run(session: u64, library: &Path, ids: &[i64]) -> Done {
    let settled = Library::open_existing(library).map_err(|error| error.to_string()).and_then(|library| settle(&library, ids));
    Done::Settled { session, settled }
}

impl Chilpa {
    pub(super) fn metadata_settle(&mut self, after: After) {
        // A join is of every track, the ones that already said the same too.
        let whole = self.metadata.draft.as_ref().filter(|draft| draft.joins() && after.failed.is_none());
        let ids: Vec<i64> = whole.map_or_else(|| after.reached.clone(), |draft| draft.rows.iter().map(|row| row.track.id).collect());
        if ids.is_empty() || after.told.is_some() {
            return self.metadata_settled(after, Ok(Vec::new()));
        }
        let path = self.library.as_ref().and_then(|library| library.connection().path()).filter(|path| !path.is_empty()).map(PathBuf::from);
        let Some(library) = path else {
            // A library with no file has no other connection to do it.
            let settled = self.library().map_or(Ok(Vec::new()), |library| settle(library, &ids));
            return self.metadata_settled(after, settled);
        };
        let editor = &mut self.metadata;
        let job = Job::Settle { session: editor.session, library, ids };
        editor.after = Some(after);
        if editor.ask(job) {
            editor.refresh();
        } else if let Some(after) = self.metadata.after.take() {
            self.metadata_settled(after, Err("the editor's thread is gone".into()));
        }
    }

    /// The library has read what was saved: the editor is left as it has to
    /// be after a save.
    pub(super) fn metadata_settled(&mut self, after: After, settled: Settled) {
        let After { mut album_id, reached, homes, failed, told, nothing_landed } = after;
        let joins = self.metadata.draft.as_ref().is_some_and(|draft| draft.joins());
        let joined = match settled {
            Ok(albums) => {
                // Only once the library says what the sidecars say: one
                // written down as seen is one the next scan skips.
                if !reached.is_empty() && told.is_none() {
                    let now = crate::now_unix();
                    if let Some(library) = self.library() {
                        for (home, of) in &homes {
                            let _ = library.note_home(home, of, now);
                        }
                    }
                }
                let joined = albums.windows(2).all(|pair| pair[0] == pair[1]);
                album_id = albums.into_iter().find(|id| *id > 0).unwrap_or(album_id);
                joined
            }
            Err(error) => {
                eprintln!("chilpa-api: what was saved is read by the next scan: {error}");
                false
            }
        };
        // Whatever reached the library reaches its composers, off the window.
        self.settle_composers_later();
        let editor = &mut self.metadata;
        match failed {
            // Nothing was written: the form is as it was, and so is the record.
            Some(reason) if nothing_landed => {
                editor.state = State::Ready;
                editor.progress = (0, 0);
                editor.error = reason;
                editor.notice.clear();
            }
            failed => {
                // The picture the form was taken from is no longer true.
                editor.forget();
                editor.album_id = album_id;
                // Discs left apart are an error: the window stays and says it.
                let apart = (joins && !joined).then(|| chilpa_i18n::t("The discs were saved, but they could not be joined into one album."));
                editor.error = failed.or(told).or(apart).unwrap_or_default();
                editor.notice = if editor.error.is_empty() { chilpa_i18n::t("the changes were saved") } else { String::new() };
            }
        }
        editor.refresh();
    }
}
