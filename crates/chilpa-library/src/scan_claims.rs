//! Which audio files a container holds, settled before a scan reads any.
//!
//! A CUE sheet cuts one audio file into tracks. If the walk happens to read
//! the audio first, or the sheet cannot be read this time, the whole file
//! would be listed as an album beside the tracks cut from it. QBZ's scan
//! resolves sheets in a pass of their own and records the audio each
//! references (`local_scan_cue_refs`, `SkipCueAudio`); this is that pass:
//!
//! - every container is asked what it holds before the first file is read;
//! - paths are compared canonical, so a link or a `..` cannot dodge it;
//! - a container that cannot say this time (`None`) keeps what it held last
//!   time, remembered in `container_claims`;
//! - two containers that hold the same file are not both used: the one with
//!   the shortest name, then the first by path, and the other is ignored.

use crate::scan::Containers;
use crate::store::Library;
use rusqlite::params;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What the containers of a walk hold and which of them are used.
///
/// The rule the scan keeps with it: for an audio file, identified by its
/// canonical path, at every committed point at most one thing is listed --
/// its own track, or the tracks of exactly one container. The scan hides
/// what loses in the batch where a claim changes, by the paths the walk
/// names (`walked`), which are not the canonical ones through a link or on
/// Windows.
#[derive(Default)]
pub(crate) struct Claims {
    /// Each held file, canonical, and the container that holds it.
    held: HashMap<PathBuf, PathBuf>,
    /// What each used container holds, canonical.
    by_container: HashMap<PathBuf, Vec<String>>,
    /// The walked path of each held file, and what a held file is named in
    /// the walk, by container.
    owner_of: HashMap<PathBuf, PathBuf>,
    walked: HashMap<PathBuf, Vec<String>>,
    /// File canonical -> containers that held it last time and do not now
    /// (gone, ignored, or holding something else): what they cut from it
    /// must not be listed beside what holds it now, or beside the file.
    rivals: HashMap<String, Vec<String>>,
    /// Names of the files in `rivals`, so only such a file is looked up.
    rival_names: HashSet<OsString>,
    /// Containers that held files which no longer exist anywhere: a moved
    /// or deleted folder. Nothing in the walk takes their place directly.
    orphans: Vec<String>,
    ignored: HashSet<PathBuf>,
}

impl Claims {
    /// True when a container holds this walked file and it is not a track of
    /// its own.
    pub fn holds(&self, file: &Path) -> bool {
        self.owner(file).is_some()
    }

    /// The container that holds this walked file, when one does.
    pub fn owner(&self, file: &Path) -> Option<&PathBuf> {
        self.owner_of.get(file)
    }

    /// The files a used container holds, canonical.
    pub fn files_of(&self, container: &Path) -> &[String] {
        self.by_container.get(container).map_or(&[], |files| files.as_slice())
    }

    /// How the walk names the files a used container holds.
    pub fn walked_of(&self, container: &Path) -> &[String] {
        self.walked.get(container).map_or(&[], |files| files.as_slice())
    }

    /// The containers that held this canonical file and do not now.
    pub fn rivals_of(&self, canonical_file: &str) -> &[String] {
        self.rivals.get(canonical_file).map_or(&[], |list| list.as_slice())
    }

    /// The containers that held this walked file last time and do not now, so
    /// the file is a track of its own again and what they cut from it is not.
    pub fn released_by(&self, file: &Path) -> &[String] {
        if self.rivals.is_empty() {
            return &[];
        }
        let named = file.file_name().is_some_and(|name| self.rival_names.contains(name));
        if !named && !std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_symlink()) {
            return &[];
        }
        self.rivals_of(&canonical(file).display().to_string())
    }

    /// Containers whose files exist nowhere now.
    pub fn orphans(&self) -> &[String] {
        &self.orphans
    }

    /// True for a container that is left out because another holds the same
    /// file.
    pub fn ignores(&self, container: &Path) -> bool {
        self.ignored.contains(container)
    }
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Asks every container of the listing what it holds.
pub(crate) fn resolve(lib: &Library, root: &Path, files: &[PathBuf], blocked: &[PathBuf], containers: &dyn Containers) -> rusqlite::Result<Claims> {
    let holders: Vec<&PathBuf> = files.iter().filter(|file| containers.may_hold(file)).collect();
    let under = crate::store::browse::folder_prefix(&root.display().to_string());
    let mut remembered: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    {
        let mut stmt = lib.db.prepare_cached("SELECT container, file FROM container_claims WHERE substr(container, 1, length(?1)) = ?1")?;
        for row in stmt.query_map(params![under], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (container, file) = row?;
            remembered.entry(container).or_default().insert(file);
        }
    }
    // What each holder holds now, in the order the listing has them.
    let mut names: HashSet<OsString> = HashSet::new();
    let mut held: Vec<(&PathBuf, BTreeSet<String>)> = Vec::with_capacity(holders.len());
    for holder in &holders {
        let key = holder.display().to_string();
        let said = containers.claims(holder);
        for file in said.iter().flatten() {
            if let Some(name) = file.file_name() {
                names.insert(name.to_os_string());
            }
        }
        let now: Option<BTreeSet<String>> = said.map(|list| list.iter().map(|file| canonical(file).display().to_string()).collect());
        let effective = match now {
            Some(now) => {
                if remembered.get(&key) != Some(&now) && !(now.is_empty() && !remembered.contains_key(&key)) {
                    lib.db.prepare_cached("DELETE FROM container_claims WHERE container = ?1")?.execute(params![key])?;
                    for file in &now {
                        lib.db.prepare_cached("INSERT INTO container_claims (container, file) VALUES (?1, ?2)")?.execute(params![key, file])?;
                    }
                }
                now
            }
            None => remembered.get(&key).cloned().unwrap_or_default(),
        };
        held.push((holder, effective));
    }
    // Containers that are not in the walk any more take what they held with
    // them.
    let listed: HashSet<String> = holders.iter().map(|holder| holder.display().to_string()).collect();
    // A folder the walk could not enter is not a folder without sheets: what
    // they held is kept until it can be read.
    let in_blocked = |container: &str| blocked.iter().any(|folder| Path::new(container).starts_with(folder));
    for container in remembered.keys().filter(|container| !listed.contains(*container) && !in_blocked(container)) {
        lib.db.prepare_cached("DELETE FROM container_claims WHERE container = ?1")?.execute(params![container])?;
    }
    let ignored = ignored_containers(&held);
    let mut claims = Claims::default();
    for (holder, files) in &held {
        if ignored.contains(*holder) {
            claims.ignored.insert((*holder).clone());
            continue;
        }
        for file in files {
            claims.held.insert(PathBuf::from(file), (*holder).clone());
        }
        claims.by_container.insert((*holder).clone(), files.iter().cloned().collect());
    }
    // How the walk names each held file. A file is looked up only when its
    // name is one a container gave or it is a link, which can be named
    // anything.
    if !claims.held.is_empty() {
        let mut held_names: HashSet<OsString> = claims.held.keys().filter_map(|file| file.file_name().map(|name| name.to_os_string())).collect();
        held_names.extend(names.iter().cloned());
        for file in files {
            if containers.may_hold(file) {
                continue;
            }
            let named = file.file_name().is_some_and(|name| held_names.contains(name));
            if !named && !std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_symlink()) {
                continue;
            }
            if let Some(owner) = claims.held.get(&canonical(file)).cloned() {
                claims.walked.entry(owner.clone()).or_default().push(file.display().to_string());
                claims.owner_of.insert(file.clone(), owner);
            }
        }
    }
    // What each container that held a file last time lets go of.
    for (container, files) in &remembered {
        let mut still_holds_one = false;
        for file in files {
            if claims.held.get(Path::new(file)).is_some_and(|owner| owner.display().to_string() == *container) {
                still_holds_one = true;
                continue;
            }
            if let Some(name) = Path::new(file).file_name() {
                claims.rival_names.insert(name.to_os_string());
            }
            claims.rivals.entry(file.clone()).or_default().push(container.clone());
        }
        // A folder that moved or went: neither the sheet nor its audio is
        // anywhere, and nothing in the walk takes its place directly.
        let gone = !listed.contains(container) && !in_blocked(container) && !still_holds_one;
        if gone && files.iter().all(|file| !claims.held.contains_key(Path::new(file)) && !Path::new(file).exists()) {
            claims.orphans.push(container.clone());
        }
    }
    Ok(claims)
}

/// The shortest name first, then the first by path: a rip's `album.cue`
/// before its `album (UTF-8).cue`.
fn rank(path: &&PathBuf) -> (usize, PathBuf) {
    (path.file_name().map_or(0, |name| name.len()), (*path).clone())
}

/// The containers left out because another holds the same files: for each
/// file the one with the shortest name wins, then the first by path, and a
/// container that wins nothing is ignored. Folder listings use the same rule
/// as the scan.
pub fn ignored_containers<P: std::borrow::Borrow<PathBuf>>(held: &[(P, BTreeSet<String>)]) -> HashSet<PathBuf> {
    let mut owners: HashMap<&str, &PathBuf> = HashMap::new();
    for (holder, files) in held {
        let holder: &PathBuf = holder.borrow();
        for file in files {
            owners
                .entry(file)
                .and_modify(|best| {
                    if rank(&holder) < rank(best) {
                        *best = holder;
                    }
                })
                .or_insert(holder);
        }
    }
    held.iter()
        .filter(|(holder, files)| !files.is_empty() && files.iter().all(|file| owners[file.as_str()] != holder.borrow()))
        .map(|(holder, _)| holder.borrow().clone())
        .collect()
}
