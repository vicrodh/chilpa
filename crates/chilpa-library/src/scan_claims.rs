//! Which audio files a container holds, settled before a scan reads any.
//!
//! A CUE sheet cuts one audio file into tracks. QBZ's scan resolves sheets
//! in a phase of its own before the audio (`local_scan_cue_refs`,
//! `SkipCueAudio`); this is the same shape:
//!
//! - phase one handles every container, one transaction each: what it
//!   holds is written, its tracks are listed, the audio's own track is
//!   hidden (by every path the walk names it) and what another container
//!   or the file itself had listed in its place is hidden, all together, so
//!   a scan that stops anywhere leaves a state in which no audio file is
//!   listed twice;
//! - phase two reads the audio, and a file a container holds is skipped;
//! - paths are compared canonical, so a link or a `..` cannot dodge it;
//! - a container that cannot be read this time keeps what it held last
//!   time, remembered in `container_claims`;
//! - two containers that hold the same file are not both used: the one with
//!   the shortest name, then the first by path.
//!
//! This module only reads: nothing here writes the database.

use crate::scan::Containers;
use crate::store::Library;
use rusqlite::params;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// A container of the walk, and what it holds.
pub(crate) struct Holder {
    pub path: PathBuf,
    pub key: String,
    /// What it says it holds now, canonical; `None` when it could not say.
    pub now: Option<BTreeSet<String>>,
    /// What it held at the last committed scan, canonical.
    pub remembered: BTreeSet<String>,
}

/// The containers of a walk in the order they are handled, those that left,
/// and how the walk names the files they hold.
#[derive(Default)]
pub(crate) struct Claims {
    /// The shortest file name first, then by path: the order that decides
    /// which of two sheets for the same audio is used.
    pub holders: Vec<Holder>,
    /// Containers that held files last time and are not in the walk, nor
    /// under a folder the walk could not enter.
    pub gone: Vec<(String, BTreeSet<String>)>,
    walked: HashMap<String, Vec<String>>,
}

impl Claims {
    /// How the walk names a file, by its canonical path: more than one when
    /// links point at it.
    pub fn walked_of(&self, canonical_file: &str) -> &[String] {
        self.walked.get(canonical_file).map_or(&[], |list| list.as_slice())
    }

    /// Every walked path of the files in `owned`.
    pub fn walked_paths<'a>(&'a self, owned: impl Iterator<Item = &'a String>) -> HashSet<PathBuf> {
        owned.flat_map(|file| self.walked_of(file).iter().map(PathBuf::from)).collect()
    }
}

pub(crate) fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Asks every container of the listing what it holds, and reads what the
/// library remembers of them. Writes nothing.
pub(crate) fn resolve(lib: &Library, root: &Path, files: &[PathBuf], blocked: &[PathBuf], containers: &dyn Containers) -> rusqlite::Result<Claims> {
    let under = crate::store::browse::folder_prefix(&root.display().to_string());
    let mut remembered: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    {
        let mut stmt = lib.db.prepare_cached("SELECT container, file FROM container_claims WHERE substr(container, 1, length(?1)) = ?1")?;
        for row in stmt.query_map(params![under], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (container, file) = row?;
            remembered.entry(container).or_default().insert(file);
        }
    }
    let mut paths: Vec<&PathBuf> = files.iter().filter(|file| containers.may_hold(file)).collect();
    paths.sort_by_key(|path| rank(path));
    let mut names: HashSet<OsString> = HashSet::new();
    let mut interesting: HashSet<String> = HashSet::new();
    let mut claims = Claims::default();
    for path in &paths {
        let key = path.display().to_string();
        let said = containers.claims(path);
        for file in said.iter().flatten() {
            if let Some(name) = file.file_name() {
                names.insert(name.to_os_string());
            }
        }
        let now: Option<BTreeSet<String>> = said.map(|list| list.iter().map(|file| canonical(file).display().to_string()).collect());
        let before = remembered.get(&key).cloned().unwrap_or_default();
        interesting.extend(now.iter().flatten().cloned());
        interesting.extend(before.iter().cloned());
        claims.holders.push(Holder { path: (*path).clone(), key, now, remembered: before });
    }
    // A folder the walk could not enter is not a folder without sheets: what
    // they held is kept until it can be read.
    let listed: HashSet<&str> = claims.holders.iter().map(|holder| holder.key.as_str()).collect();
    let in_blocked = |container: &str| blocked.iter().any(|folder| Path::new(container).starts_with(folder));
    for (container, held) in &remembered {
        if !listed.contains(container.as_str()) && !in_blocked(container) {
            interesting.extend(held.iter().cloned());
            claims.gone.push((container.clone(), held.clone()));
        }
    }
    for file in &interesting {
        if let Some(name) = Path::new(file).file_name() {
            names.insert(name.to_os_string());
        }
    }
    // How the walk names each file: looked up only when the name is one a
    // container gave or the file is a link, which can be named anything.
    if !interesting.is_empty() {
        for file in files {
            if containers.may_hold(file) {
                continue;
            }
            let named = file.file_name().is_some_and(|name| names.contains(name));
            if !named && !std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_symlink()) {
                continue;
            }
            let real = canonical(file).display().to_string();
            if interesting.contains(&real) {
                claims.walked.entry(real).or_default().push(file.display().to_string());
            }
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
