//! The album a release match is judged over. The library says which files
//! will be one album once the session is saved, by its own assembly; the
//! batch only reads them. The session's files count with what they would
//! say once saved; a changed file the save skips counts twice, as it reads
//! now and as its changes leave it. The rest are read from the disk once
//! per session, without their pictures, the sidecar of a folder once. The
//! editor asks the same of the files it saves, with no session
//! ([`album_of`]).
use super::{files, model::{Row, Stamp}, worker::Session};
use chilpa_library::{store::Pending, Library};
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

/// The sidecars read for the files outside the session, by where they are.
type Sidecars = HashMap<PathBuf, Option<chilpa_library::Sidecar>>;

/// One file of the album: its entry in the session when it has one, its
/// path, and what it says.
pub(crate) struct File {
    pub entry: Option<i64>,
    pub path: String,
    pub values: Map<String, Value>,
}

/// The files of the album; `over` when there were more than are read, and
/// the first file that is there and could not be read.
pub(crate) struct Scope {
    pub files: Vec<File>,
    pub over: bool,
    pub unreadable: Option<String>,
}

/// A file at `path`, as the library names it, as the library will read it
/// once saved with `values`.
fn pending(path: &str, values: &Map<String, Value>) -> Pending {
    let text = |name: &str| values.get(name).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string);
    let number = |name: &str| values.get(name).and_then(Value::as_u64).and_then(|number| u16::try_from(number).ok());
    Pending {
        path: path.to_string(),
        album: text("album"),
        album_artist: text("album_artist"),
        // What the artist field says, the way the library reads it.
        artists: text("artist_credit").into_iter().collect(),
        disc: number("disc_number"),
        disc_total: number("disc_total"),
    }
}

/// Whether the save leaves `entry`, which holds changes, as it reads now:
/// it writes the selected files only (`worker.rs`, `save`).
fn skipped(entry: &chilpa_library::metadata_manifest::Entry) -> bool {
    entry.dirty && !entry.selected
}

/// The library at `path`, read only. Without one, the files are grouped
/// alone.
fn open(path: &Path) -> Result<Library, String> {
    let opened = if path.exists() { Library::open_read_only(path) } else { Library::in_memory() };
    opened.map_err(|error| error.to_string())
}

/// The files `library` puts in one album with `targets` once `saved` is
/// saved: `LISTED` and one more at most. Stops on `cancel`.
fn listed(library: &Library, targets: &[String], saved: &[Pending], cancel: &AtomicBool) -> Result<Vec<String>, String> {
    library
        .album_after_save(targets, saved, LISTED, cancel)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| chilpa_i18n::t("Pending work was cancelled."))
}

/// Reads into `files` the files of the album at `outside`, which no writer
/// holds, with `read`. Stops on `cancel`; a file that is there and cannot
/// be read stops it too, and is returned.
fn read_rest<'a>(outside: impl IntoIterator<Item = &'a String>, files: &mut Vec<File>, cancel: &AtomicBool,
    mut read: impl FnMut(&str) -> Result<Option<Map<String, Value>>, ()>) -> Result<Option<String>, String> {
    for path in outside {
        if cancel.load(Ordering::Acquire) {
            return Err(chilpa_i18n::t("Pending work was cancelled."));
        }
        match read(path) {
            Ok(Some(values)) => files.push(File { entry: None, path: path.clone(), values }),
            Ok(None) => {}
            // What a file says is not known: it is no file that says nothing.
            Err(()) => return Ok(Some(path.clone())),
        }
    }
    Ok(None)
}

/// How a file outside the session is on the disk. `None` when it is no
/// longer there; an error when it is there and cannot be read.
fn seen(path: &str) -> Result<Option<Seen>, ()> {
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
    Ok(Some((stamp, sidecar)))
}

/// The album the files of `saved` will be in once saved, for a writer
/// with no session: the editor. Each file of `saved` comes by the path the
/// library names it, with what it will say, and its entry is its place in
/// `saved`. The library at `library` lists the album; the files it lists
/// that `saved` does not hold are read from the disk. The same caps as a
/// session's scope, and `cancel` stops it the same way.
pub(crate) fn album_of(library: &Path, saved: &[(String, Map<String, Value>)], cancel: &AtomicBool) -> Result<Scope, String> {
    let targets: Vec<String> = saved.iter().map(|(path, _)| path.clone()).collect();
    let pending: Vec<Pending> = saved.iter().map(|(path, values)| pending(path, values)).collect();
    let listed = listed(&open(library)?, &targets, &pending, cancel)?;
    let mut members: Vec<File> = saved
        .iter()
        .enumerate()
        .map(|(at, (path, values))| File { entry: i64::try_from(at).ok(), path: path.clone(), values: values.clone() })
        .collect();
    let known: HashSet<&String> = targets.iter().collect();
    let outside: BTreeSet<&String> = listed.iter().filter(|path| !known.contains(path)).collect();
    if listed.len() > LISTED || outside.len() > MOST {
        return Ok(Scope { files: members, over: true, unreadable: None });
    }
    let mut sidecars = Sidecars::new();
    let unreadable = read_rest(outside, &mut members, cancel, |path| match seen(path)? {
        Some(_) => files::identity_of(Path::new(path), &mut sidecars).map(Some).map_err(|_| ()),
        None => Ok(None),
    })?;
    Ok(Scope { files: members, over: false, unreadable })
}

impl Session {
    /// The album `targets` will be in once the session is saved, the
    /// files in `after` with those values: the files the library puts in
    /// it, and every file of the session that is in `group`, each with
    /// what it would say once saved. A changed file the save skips is in
    /// it twice, as it reads now and as its changes leave it, and either
    /// can refuse a match. Stops on `cancel`; over the cap, reads nothing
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
                if skipped(&entry) {
                    files.push(File { entry: Some(entry.id), path: row.path.clone(), values: row.effective.clone() });
                }
                // Last, so the place `candidate::decide` gives the
                // entry is what the plan reads: its pending values.
                files.push(File { entry: Some(entry.id), path: row.path.clone(), values: row.proposed() });
            }
        }
        let outside: BTreeSet<&String> = listed.iter().filter(|path| !known.contains(*path)).collect();
        if over_listed || outside.len() > self.scope_cap.get() {
            return Ok(Scope { files, over: true, unreadable: None });
        }
        let mut sidecars = Sidecars::new();
        let unreadable = read_rest(outside, &mut files, cancel, |path| {
            let read = self.read_outside(path, &mut sidecars);
            // A test stands for the listener who cancels halfway.
            #[cfg(test)]
            if Some(self.scope_reads.get()) == self.cancel_at_read.get() {
                cancel.store(true, Ordering::Release);
            }
            read
        })?;
        Ok(Scope { files, over: false, unreadable })
    }

    /// The files the library puts in one album with `targets` once the
    /// session is saved: every changed file of the session, every file
    /// of `planned` with those values, and every file the library does
    /// not hold, goes in as it will read. A changed file the save skips
    /// stays as it reads now, and its changes are saved later: the album
    /// is the one of either moment, together.
    pub(super) fn library_album(&self, targets: &[(i64, &Row)], planned: &HashMap<i64, Map<String, Value>>,
        cancel: &AtomicBool) -> Result<Vec<String>, String> {
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        // The files as this save leaves them, and as a later one does.
        let (mut now, mut later) = (Vec::new(), Vec::new());
        let mut skips = false;
        let mut after = 0;
        while let Some(entry) = self.manifest.next(after).map_err(|error| error.to_string())? {
            after = entry.id;
            let row = Row::read(&entry)?;
            let file = if let Some(values) = planned.get(&entry.id) {
                pending(&row.library_path, values)
            } else if skipped(&entry) {
                skips = true;
                later.push(pending(&row.library_path, &row.proposed()));
                // A file the library holds reads now as the library has it.
                if row.track_id.is_none() {
                    now.push(pending(&row.library_path, &row.effective));
                }
                continue;
            } else if entry.dirty || row.track_id.is_none() {
                pending(&row.library_path, &row.proposed())
            } else {
                continue;
            };
            now.push(file.clone());
            later.push(file);
        }
        let mut library = self.library.borrow_mut();
        if library.is_none() {
            *library = Some(open(&self.library_path)?);
        }
        let library = library.as_ref().unwrap();
        let targets: Vec<String> = targets.iter().map(|(_, row)| row.library_path.clone()).collect();
        let mut files = listed(library, &targets, &now, cancel)?;
        if skips {
            let mut seen: HashSet<String> = files.iter().cloned().collect();
            let then = listed(library, &targets, &later, cancel)?;
            files.extend(then.into_iter().filter(|file| seen.insert(file.clone())));
        }
        Ok(files)
    }

    /// What a file outside the session says, read once while it and its
    /// sidecar stay the same on the disk. `None` when it is no longer
    /// there; an error when it is there and cannot be read.
    fn read_outside(&self, path: &str, sidecars: &mut Sidecars) -> Result<Option<Map<String, Value>>, ()> {
        let Some(seen) = seen(path)? else { return Ok(None) };
        if let Some((cached, values)) = self.scope_cache.borrow().get(path) {
            if *cached == seen {
                return Ok(Some(values.clone()));
            }
        }
        self.scope_reads.set(self.scope_reads.get() + 1);
        let values = files::identity_of(Path::new(path), sidecars).map_err(|_| ())?;
        self.scope_cache.borrow_mut().insert(path.to_string(), (seen, values.clone()));
        Ok(Some(values))
    }
}
