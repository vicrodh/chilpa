//! The album a release match is judged over. The library says which files
//! will be one album once the session is saved, by its own assembly; the
//! batch only reads them. The session's files count with what they would
//! say once saved; the rest are read from the disk once per session,
//! without their pictures, the sidecar of a folder once.
use super::{files, model::{Row, Stamp}, worker::Session};
use chilpa_library::store::Pending;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How many files of an album outside the session are read, at most.
pub(super) const MOST: usize = 1000;

/// How many files of an album the library lists, at most.
const LISTED: usize = 20_000;

/// A file outside the session as it was on the disk: the file and the
/// sidecar in force for it.
pub(super) type Seen = (Stamp, Option<(PathBuf, Stamp)>);

/// One file of the album: its entry in the session when it has one, its
/// path, and what it says.
pub(super) struct File {
    pub entry: Option<i64>,
    pub path: String,
    pub values: Map<String, Value>,
}

/// The files of the album; `over` when there were more than are read, and
/// the first file that is there and could not be read.
pub(super) struct Scope {
    pub files: Vec<File>,
    pub over: bool,
    pub unreadable: Option<String>,
}

/// A file of the session as the library will read it once saved with
/// `values`.
fn pending(row: &Row, values: &Map<String, Value>) -> Pending {
    let text = |name: &str| values.get(name).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string);
    let number = |name: &str| values.get(name).and_then(Value::as_u64).and_then(|number| u16::try_from(number).ok());
    Pending {
        path: row.library_path.clone(),
        album: text("album"),
        album_artist: text("album_artist"),
        // What the artist field says, the way the library reads it.
        artists: text("artist_credit").into_iter().collect(),
        disc: number("disc_number"),
        disc_total: number("disc_total"),
    }
}

impl Session {
    /// The album `targets` will be in once the session is saved, the
    /// files in `after` with those values: the files the library puts in
    /// it, and every file of the session that is in `group`, each with
    /// what it says now. Stops on `cancel`; over the cap, reads nothing
    /// more and says so; a file that is there and cannot be read stops it
    /// too.
    pub(super) fn album_scope(&self, group: &str, targets: &[(i64, &Row)], after: &HashMap<i64, Map<String, Value>>,
        cancel: &AtomicBool) -> Result<Scope, String> {
        let listed = self.library_album(targets, after, cancel)?;
        let over_listed = listed.len() > LISTED;
        let listed: HashSet<String> = listed.into_iter().collect();
        let mut files = Vec::new();
        let mut known = HashSet::new();
        let mut after = 0;
        while let Some(entry) = self.manifest.next(after).map_err(|error| error.to_string())? {
            after = entry.id;
            let row = Row::read(&entry)?;
            known.insert(row.path.clone());
            known.insert(row.library_path.clone());
            let target = targets.iter().any(|(id, _)| *id == entry.id);
            if target || entry.group == group || listed.contains(&row.path) || listed.contains(&row.library_path) {
                files.push(File { entry: Some(entry.id), path: row.path.clone(), values: row.proposed() });
            }
        }
        let outside: BTreeSet<&String> = listed.iter().filter(|path| !known.contains(*path)).collect();
        if over_listed || outside.len() > self.scope_cap.get() {
            return Ok(Scope { files, over: true, unreadable: None });
        }
        let mut sidecars = HashMap::<PathBuf, Option<chilpa_library::Sidecar>>::new();
        for path in outside {
            if cancel.load(Ordering::Acquire) {
                return Err(chilpa_i18n::t("Pending work was cancelled."));
            }
            match self.read_outside(path, &mut sidecars) {
                Ok(Some(values)) => files.push(File { entry: None, path: path.clone(), values }),
                Ok(None) => {}
                // What a file says is not known: it is no file that says nothing.
                Err(()) => return Ok(Scope { files, over: false, unreadable: Some(path.clone()) }),
            }
            // A test stands for the listener who cancels halfway.
            #[cfg(test)]
            if Some(self.scope_reads.get()) == self.cancel_at_read.get() {
                cancel.store(true, Ordering::Release);
            }
        }
        Ok(Scope { files, over: false, unreadable: None })
    }

    /// The files the library puts in one album with `targets` once the
    /// session is saved: every file the save writes, every file of
    /// `planned` with those values, and every file the library does not
    /// hold, goes in as it will read. A changed file the save skips stays
    /// as it reads now.
    pub(super) fn library_album(&self, targets: &[(i64, &Row)], planned: &HashMap<i64, Map<String, Value>>,
        cancel: &AtomicBool) -> Result<Vec<String>, String> {
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        let mut saved = Vec::new();
        let mut after = 0;
        while let Some(entry) = self.manifest.next(after).map_err(|error| error.to_string())? {
            after = entry.id;
            let row = Row::read(&entry)?;
            // What `save` writes, and nothing else, is pending.
            let written = entry.selected && entry.dirty && entry.state != "unsupported";
            if let Some(values) = planned.get(&entry.id) {
                saved.push(pending(&row, values));
            } else if written {
                saved.push(pending(&row, &row.proposed()));
            } else if row.track_id.is_none() {
                saved.push(pending(&row, &row.effective));
            }
        }
        let mut library = self.library.borrow_mut();
        if library.is_none() {
            // Without a library, the session's files are grouped alone.
            let opened = if self.library_path.exists() {
                chilpa_library::Library::open_read_only(&self.library_path)
            } else {
                chilpa_library::Library::in_memory()
            };
            *library = Some(opened.map_err(|error| error.to_string())?);
        }
        let targets: Vec<String> = targets.iter().map(|(_, row)| row.library_path.clone()).collect();
        library
            .as_ref()
            .unwrap()
            .album_after_save(&targets, &saved, LISTED, cancel)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| chilpa_i18n::t("Pending work was cancelled."))
    }

    /// What a file outside the session says, read once while it and its
    /// sidecar stay the same on the disk. `None` when it is no longer
    /// there; an error when it is there and cannot be read.
    fn read_outside(&self, path: &str, sidecars: &mut HashMap<PathBuf, Option<chilpa_library::Sidecar>>) -> Result<Option<Map<String, Value>>, ()> {
        let file = Path::new(path);
        let stamp = match Stamp::read(file) {
            Ok(stamp) => stamp,
            Err(_) if matches!(file.try_exists(), Ok(false)) => return Ok(None),
            Err(_) => return Err(()),
        };
        let home = chilpa_library::Home::of(path, None);
        let sidecar = chilpa_library::sidecar::in_force(&home, path)
            .map(|sidecar| Stamp::read(&sidecar).map(|stamp| (sidecar, stamp)))
            .transpose()
            .map_err(|_| ())?;
        let seen: Seen = (stamp, sidecar);
        if let Some((cached, values)) = self.scope_cache.borrow().get(path) {
            if *cached == seen {
                return Ok(Some(values.clone()));
            }
        }
        self.scope_reads.set(self.scope_reads.get() + 1);
        let values = files::identity_of(file, sidecars).map_err(|_| ())?;
        self.scope_cache.borrow_mut().insert(path.to_string(), (seen, values.clone()));
        Ok(Some(values))
    }
}
