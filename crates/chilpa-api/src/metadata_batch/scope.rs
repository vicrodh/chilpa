//! The album a release match is judged over. The library says which files
//! are one album, or will be once the pending titles are saved; the batch
//! only reads them. The session's files count with what they would say
//! once saved, from any group; the rest are read from the disk once per
//! session, without their pictures, the sidecar of a folder once.
use super::{files, model::{Row, Stamp}, worker::Session};
use chilpa_library::store::versions::local_location;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How many files of an album outside the session are read, at most.
pub(super) const MOST: usize = 1000;

/// How many files of an album the library lists, at most.
const LISTED: usize = 20_000;

/// One file of the album: its entry in the session when it has one, its
/// path, and what it says.
pub(super) struct File {
    pub entry: Option<i64>,
    pub path: String,
    pub values: Map<String, Value>,
}

/// The files of the album; `over` when there were more than are read.
pub(super) struct Scope {
    pub files: Vec<File>,
    pub over: bool,
}

/// The library's album a file will be in: its folder and its title.
fn place(path: &str, row: &Row) -> Option<(String, String)> {
    let proposed = row.proposed();
    let title = proposed.get("album").and_then(Value::as_str).unwrap_or_default().trim();
    (!title.is_empty()).then(|| (local_location(path), title.to_string()))
}

impl Session {
    /// The album `targets` are in, or will be once saved: the files the
    /// library puts in their albums, and every file of the session that
    /// is in `group` or will end up in one of their albums. Stops on
    /// `cancel`; over the cap, reads nothing more and says so.
    pub(super) fn album_scope(&self, group: &str, targets: &[(i64, &Row)], cancel: &AtomicBool) -> Result<Scope, String> {
        let places: HashSet<(String, String)> = targets.iter().filter_map(|(_, row)| place(&row.path, row)).collect();
        let listed = self.library_album(targets)?;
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
            let inside = target
                || entry.group == group
                || listed.contains(&row.path)
                || listed.contains(&row.library_path)
                || place(&row.path, &row).is_some_and(|place| places.contains(&place));
            if inside {
                files.push(File { entry: Some(entry.id), path: row.path.clone(), values: row.proposed() });
            }
        }
        let outside: BTreeSet<&String> = listed.iter().filter(|path| !known.contains(*path)).collect();
        if over_listed || outside.len() > self.scope_cap.get() {
            return Ok(Scope { files, over: true });
        }
        let mut sidecars = HashMap::<PathBuf, Option<chilpa_library::Sidecar>>::new();
        for path in outside {
            if cancel.load(Ordering::Acquire) {
                return Err(chilpa_i18n::t("Pending work was cancelled."));
            }
            // A file that cannot be read says nothing.
            if let Some(values) = self.read_outside(path, &mut sidecars) {
                files.push(File { entry: None, path: path.clone(), values });
            }
            // A test stands for the listener who cancels halfway.
            #[cfg(test)]
            if Some(self.scope_reads.get()) == self.cancel_at_read.get() {
                cancel.store(true, Ordering::Release);
            }
        }
        Ok(Scope { files, over: false })
    }

    /// The files the library puts in the albums of `targets`, or in the
    /// albums their pending titles name in their folders.
    pub(super) fn library_album(&self, targets: &[(i64, &Row)]) -> Result<Vec<String>, String> {
        let tracks: Vec<i64> = targets.iter().filter_map(|(_, row)| row.track_id).collect();
        let pending: Vec<(String, String)> = targets
            .iter()
            .filter_map(|(_, row)| {
                let proposed = row.proposed();
                let title = proposed.get("album").and_then(Value::as_str).unwrap_or_default().trim().to_string();
                (!title.is_empty()).then(|| (row.library_path.clone(), title))
            })
            .collect();
        if tracks.is_empty() && pending.is_empty() || !self.library_path.exists() {
            return Ok(Vec::new());
        }
        let mut library = self.library.borrow_mut();
        if library.is_none() {
            *library = Some(chilpa_library::Library::open_read_only(&self.library_path).map_err(|error| error.to_string())?);
        }
        library.as_ref().unwrap().album_scope(&tracks, &pending, LISTED).map_err(|error| error.to_string())
    }

    /// What a file outside the session says, read once while it stays the
    /// same on the disk.
    fn read_outside(&self, path: &str, sidecars: &mut HashMap<PathBuf, Option<chilpa_library::Sidecar>>) -> Option<Map<String, Value>> {
        let stamp = Stamp::read(Path::new(path)).ok()?;
        if let Some((seen, values)) = self.scope_cache.borrow().get(path) {
            if *seen == stamp {
                return Some(values.clone());
            }
        }
        self.scope_reads.set(self.scope_reads.get() + 1);
        let values = files::identity_of(Path::new(path), sidecars).ok()?;
        self.scope_cache.borrow_mut().insert(path.to_string(), (stamp, values.clone()));
        Some(values)
    }
}
