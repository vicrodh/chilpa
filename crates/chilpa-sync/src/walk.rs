//! I list a storage folder by folder within the sync budgets, without opening any file.
use crate::{transport::Transport, Cancellation, RelativePath, Result, MAX_ASSETS, MAX_METADATA_BYTES};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_FOLDERS: usize = 16_384;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, Default)]
pub struct Walk {
    /// Files by path inside the walked scope, with their sizes.
    pub files: BTreeMap<RelativePath, u64>,
    /// Folders inside the walked scope, empty ones too, without sync metadata.
    pub folders: BTreeSet<RelativePath>,
    /// Folders that hold a `.chilpa-sync` folder, each a Chilpa root; "" is the scope itself.
    pub roots: Vec<String>,
    /// The sync root inside the walked scope, when the whole storage was walked.
    pub prefix: Option<RelativePath>,
    /// False when a budget stopped the walk; skipped names do not make it false.
    pub complete: bool,
    /// Entries whose names cannot be portable paths: never registry candidates.
    pub skipped: usize,
    /// Entries the storage lists but this system cannot open, files or folders; never walked.
    pub unreadable: Vec<RelativePath>,
}

/// The sync root, without its metadata.
pub fn walk(transport: &mut dyn Transport, cancel: &Cancellation) -> Result<Walk> {
    walk_scope(transport, None, cancel)
}

/// The whole storage when this session can reach it, else the sync root.
pub fn walk_storage(transport: &mut dyn Transport, cancel: &Cancellation) -> Result<Walk> {
    let mut walked = None;
    let reached = transport.with_storage(&mut |storage: &mut dyn Transport, prefix: &RelativePath| -> Result<()> {
        walked = Some(walk_scope(storage, Some(prefix.clone()), cancel)?);
        Ok(())
    })?;
    match (reached, walked) { (true, Some(walked)) => Ok(walked), _ => walk(transport, cancel) }
}

/// A journal's temporary sibling: never music, never listed.
pub(crate) fn is_staging(name: &str) -> bool {
    name.starts_with(".chilpa-sync-") && (name.ends_with(".partial") || name.ends_with(".backup"))
}

/// What macOS leaves on a card without native extended attributes: the AppleDouble companion of
/// each file and folder written from a Mac (`._name`), and the volume's own folders and files.
/// Never music, never listed.
pub(crate) fn is_platform_metadata(name: &str) -> bool {
    name.starts_with("._") || matches!(name, ".DS_Store" | ".fseventsd" | ".Spotlight-V100" | ".Trashes" | ".TemporaryItems")
}

fn walk_scope(transport: &mut dyn Transport, prefix: Option<RelativePath>, cancel: &Cancellation) -> Result<Walk> {
    let mut walked = Walk { prefix, complete: true, ..Walk::default() };
    let mut pending: Vec<(Option<RelativePath>, usize)> = vec![(None, 0)];
    let (mut folders, mut bytes) = (0usize, 0usize);
    while let Some((folder, depth)) = pending.pop() {
        cancel.check()?;
        folders += 1;
        for item in transport.list(folder.as_ref())? {
            cancel.check()?;
            if item.directory && item.name == ".chilpa-sync" {
                walked.roots.push(folder.as_ref().map_or_else(String::new, ToString::to_string));
                continue;
            }
            if is_staging(&item.name) || is_platform_metadata(&item.name) { continue; }
            let joined = match &folder { Some(folder) => format!("{folder}/{}", item.name), None => item.name.clone() };
            let Ok(path) = RelativePath::new(joined) else { walked.skipped += 1; continue };
            bytes = bytes.saturating_add(path.as_str().len() + 64);
            if item.unreadable {
                if walked.unreadable.len() >= MAX_ASSETS || bytes > MAX_METADATA_BYTES { walked.complete = false; return Ok(walked); }
                walked.unreadable.push(path);
                continue;
            }
            if item.directory {
                if depth + 1 >= MAX_DEPTH || folders + pending.len() >= MAX_FOLDERS || bytes > MAX_METADATA_BYTES { walked.complete = false; continue; }
                walked.folders.insert(path.clone());
                pending.push((Some(path), depth + 1));
                continue;
            }
            if walked.files.len() >= MAX_ASSETS || bytes > MAX_METADATA_BYTES { walked.complete = false; return Ok(walked); }
            walked.files.insert(path, item.size);
        }
    }
    Ok(walked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::memory::Memory;

    #[test]
    fn a_walk_lists_files_skips_sync_metadata_and_names_chilpa_roots() {
        let mut storage = Memory::new("Chilpa");
        storage.put("Chilpa/.chilpa-sync/identity.json", b"{}");
        storage.put("Chilpa/Music/A/B/01 - a--0123456789abcdef.flac", b"audio");
        storage.put("Chilpa/Music/A/B/.chilpa-sync-run-0.partial", b"half");
        storage.put("Other/.chilpa-sync/identity.json", b"{}");
        storage.put("Other/song.mp3", b"mp3");
        storage.put("notes.txt", b"n");
        storage.put("Chilpa/Music/A/B/._01 - a--0123456789abcdef.flac", b"appledouble");
        storage.put("Chilpa/Music/._A", b"appledouble");
        storage.put("Chilpa/Music/A/.DS_Store", b"finder");
        storage.put("._Chilpa", b"appledouble");
        storage.put(".fseventsd/0000000000a1b2c3", b"events");
        storage.put(".Spotlight-V100/Store-V2/index", b"index");
        storage.put(".Trashes/501/old.flac", b"trash");
        let cancel = Cancellation::default();
        let root = walk(&mut storage, &cancel).unwrap();
        assert_eq!(root.files.keys().map(RelativePath::as_str).collect::<Vec<_>>(), ["Music/A/B/01 - a--0123456789abcdef.flac"]);
        assert_eq!(root.roots, vec![String::new()]);
        assert_eq!(root.folders.iter().map(RelativePath::as_str).collect::<Vec<_>>(), ["Music", "Music/A", "Music/A/B"], "sync metadata is no folder of the walk");
        assert!(root.prefix.is_none() && root.complete);
        let whole = walk_storage(&mut storage, &cancel).unwrap();
        assert_eq!(whole.prefix.as_ref().map(RelativePath::as_str), Some("Chilpa"));
        assert_eq!(whole.files.len(), 3);
        assert!(whole.files.contains_key(&RelativePath::new("Other/song.mp3").unwrap()));
        let mut roots = whole.roots.clone();
        roots.sort();
        assert_eq!(roots, ["Chilpa", "Other"]);
    }

    #[test]
    fn a_walk_stops_at_its_file_budget_and_says_so() {
        let mut storage = Memory::new("");
        for index in 0..=MAX_ASSETS { storage.files.insert(format!("f{index}"), Vec::new()); }
        let walked = walk(&mut storage, &Cancellation::default()).unwrap();
        assert_eq!(walked.files.len(), MAX_ASSETS);
        assert!(!walked.complete);
    }

    #[test]
    fn names_that_cannot_be_portable_paths_are_skipped_and_counted_without_cutting_the_walk() {
        let mut storage = Memory::new("");
        storage.put("ok.flac", b"a");
        storage.put("trailing.", b"b");
        storage.put("what?.flac", b"c");
        storage.put(&format!("{}.flac", "\u{9898}".repeat(100)), b"d");
        let walked = walk(&mut storage, &Cancellation::default()).unwrap();
        assert!(walked.complete);
        assert_eq!((walked.skipped, walked.files.len()), (3, 1));
    }

    #[test]
    fn a_cancelled_walk_stops_before_listing() {
        let mut storage = Memory::new("Chilpa");
        let cancel = Cancellation::default();
        cancel.cancel();
        assert!(matches!(walk(&mut storage, &cancel), Err(crate::Error::Cancelled)));
    }
}
