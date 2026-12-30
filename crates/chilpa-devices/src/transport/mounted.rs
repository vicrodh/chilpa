use super::{native_fs, Entry, Listed, Transport};
use crate::{conflict, Cancellation, RelativePath, Result, BUFFER_BYTES};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// I accept an explicitly selected volume/folder; discovery never chooses a destination for me.
pub struct Mounted { root: PathBuf, anchor: File, _lease: File, storage: Option<(PathBuf, File, RelativePath)>, whole: bool, uncached: bool }

impl Mounted {
    pub fn open(root: &Path) -> Result<Self> { Self::open_in(root, None) }
    /// `storage` is the mounted volume that holds `root`. With it, removals the person chose can
    /// reach the whole card; without it, nothing outside `root` is addressable.
    pub fn open_in(root: &Path, storage: Option<&Path>) -> Result<Self> {
        let root = root.canonicalize()?;
        if !root.is_dir() { return Err(crate::invalid("the selected sync root is not a directory")); }
        let anchor = crate::volumes::directory_handle(&root)?;
        let metadata = root.join(".chilpa-sync");
        match std::fs::symlink_metadata(&metadata) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => return Err(conflict("sync metadata is not a real directory")),
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => { std::fs::create_dir(&metadata)?; native_fs::drop_companion(&metadata) }
            Err(e) => return Err(e.into()),
        }
        let lease_path = metadata.join("lock");
        if std::fs::symlink_metadata(&lease_path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(conflict("sync lock is a symbolic link"));
        }
        let lease = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lease_path)?;
        native_fs::drop_companion(&lease_path);
        lease.try_lock().map_err(|_| conflict("another sync session owns this storage"))?;
        crate::volumes::unchanged(&root, &anchor)?;
        let storage = match storage {
            None => None,
            Some(volume) => {
                let volume = volume.canonicalize()?;
                let inside = root.strip_prefix(&volume).map_err(|_| conflict("the sync folder is not on the selected storage"))?;
                if inside.as_os_str().is_empty() { None } else {
                    let prefix = inside.to_string_lossy().replace('\\', "/");
                    // Spelled as the walk lists the folder, which inventories compare it with.
                    #[cfg(target_os = "macos")] let prefix = composed(&volume, prefix, &std::fs::symlink_metadata(&root)?);
                    let prefix = RelativePath::new(prefix)?;
                    Some((volume.clone(), crate::volumes::directory_handle(&volume)?, prefix))
                }
            }
        };
        Ok(Self { root, anchor, _lease: lease, storage, whole: false, uncached: false })
    }
    fn base(&self) -> Result<&Path> {
        if !self.whole {
            crate::volumes::unchanged(&self.root, &self.anchor)?;
            return Ok(&self.root);
        }
        let (volume, anchor, _) = self.storage.as_ref().ok_or_else(|| conflict("this storage cannot be reached outside its sync folder"))?;
        crate::volumes::unchanged(volume, anchor)?;
        Ok(volume)
    }
    fn path(&self, relative: &RelativePath) -> Result<PathBuf> {
        let mut path = self.base()?.to_path_buf();
        for part in relative.as_str().split('/') {
            path.push(part);
            match std::fs::symlink_metadata(&path) {
                Ok(m) if m.file_type().is_symlink() => return Err(conflict(format!("a symbolic link occupies {relative}"))),
                Ok(_) => (), Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(path)
    }
}

impl Transport for Mounted {
    fn available_bytes(&mut self) -> Result<u64> { crate::volumes::unchanged(&self.root, &self.anchor)?; native_fs::available(&self.root) }
    fn stat(&mut self, path: &RelativePath) -> Result<Option<Entry>> {
        match std::fs::symlink_metadata(self.path(path)?) {
            Ok(m) if m.is_file() || m.is_dir() => Ok(Some(Entry { size: m.len(), directory: m.is_dir() })),
            Ok(_) => Err(conflict(format!("unsupported device entry at {path}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(e.into()),
        }
    }
    fn create_dir_all(&mut self, path: &RelativePath) -> Result<()> {
        let mut prefix = String::new();
        for part in path.as_str().split('/') {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(part);
            let path = self.path(&RelativePath::new(prefix.clone())?)?;
            match std::fs::create_dir(&path) {
                Ok(()) => { native_fs::drop_companion(&path); native_fs::sync_parent(&path)? }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    fn read(&mut self, path: &RelativePath, output: &mut dyn Write, cancel: &Cancellation) -> Result<()> {
        let path = self.path(path)?;
        let mut input = if self.uncached { native_fs::open_uncached(&path)? } else { File::open(path)? };
        // Windows reads past its cache only into memory aligned as the card's sectors are.
        let mut buffer = vec![0u8; BUFFER_BYTES + native_fs::ALIGNMENT];
        let start = buffer.as_ptr().align_offset(native_fs::ALIGNMENT);
        let buffer = &mut buffer[start..start + BUFFER_BYTES];
        loop {
            cancel.check()?;
            let n = input.read(buffer)?;
            if n == 0 { break; }
            output.write_all(&buffer[..n])?;
            // Only the end of a file gives part of a sector, and Windows takes no read from there.
            if cfg!(windows) && self.uncached && n % native_fs::ALIGNMENT != 0 { break; }
        }
        Ok(())
    }
    fn write_new(&mut self, path: &RelativePath, input: &mut (dyn Read + Send), size: u64,
        cancel: &Cancellation, progress: &mut (dyn FnMut(u64) + Send)) -> Result<()> {
        let path = self.path(path)?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        let mut buffer = vec![0; BUFFER_BYTES];
        let mut written = 0;
        loop {
            cancel.check()?;
            let n = input.read(&mut buffer)?;
            if n == 0 { break; }
            written += n as u64;
            if written > size { return Err(conflict("source grew during transfer")); }
            file.write_all(&buffer[..n])?;
            progress(written);
        }
        if written != size { return Err(conflict("source shrank during transfer")); }
        file.sync_all()?;
        native_fs::drop_companion(&path);
        native_fs::sync_parent(&path)
    }
    fn rename_new(&mut self, from: &RelativePath, to: &RelativePath) -> Result<()> {
        let (from, to) = (self.path(from)?, self.path(to)?);
        native_fs::rename_new(&from, &to)?;
        native_fs::sync_parent(&to)?;
        native_fs::sync_parent(&from)
    }
    fn remove_file(&mut self, path: &RelativePath) -> Result<()> {
        let path = self.path(path)?;
        std::fs::remove_file(&path)?;
        native_fs::sync_parent(&path)
    }
    fn list(&mut self, folder: Option<&RelativePath>) -> Result<Vec<Listed>> {
        let path = match folder { Some(folder) => self.path(folder)?, None => self.base()?.to_path_buf() };
        list_bounded(&path, crate::MAX_ASSETS, chilpa_sync::MAX_METADATA_BYTES)
    }
    fn with_storage(&mut self, use_storage: &mut dyn FnMut(&mut dyn Transport, &RelativePath) -> Result<()>) -> Result<bool> {
        let Some(prefix) = self.storage.as_ref().map(|(_, _, prefix)| prefix.clone()) else { return Ok(false) };
        self.whole = true;
        let result = use_storage(self, &prefix);
        self.whole = false;
        result.map(|()| true)
    }
    fn max_file_bytes(&mut self) -> Result<Option<u64>> {
        crate::volumes::unchanged(&self.root, &self.anchor)?;
        native_fs::max_file_bytes(&self.root)
    }
    fn remove_empty_dir(&mut self, path: &RelativePath) -> Result<bool> {
        let path = self.path(path)?;
        match std::fs::remove_dir(&path) {
            Ok(()) => { native_fs::drop_companion(&path); native_fs::sync_parent(&path)?; Ok(true) }
            Err(error) if matches!(error.kind(), std::io::ErrorKind::DirectoryNotEmpty | std::io::ErrorKind::NotFound) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
    /// The system answers a plain read of a fresh copy from memory. This one comes from the card.
    fn verify(&mut self, path: &RelativePath, cancel: &Cancellation, progress: &mut (dyn FnMut(u64) + Send)) -> Result<Option<chilpa_sync::Fingerprint>> {
        self.uncached = true;
        let found = self.fingerprint_with_progress(path, cancel, progress);
        self.uncached = false;
        found
    }
    fn capacity_bytes(&mut self) -> Result<Option<u64>> {
        crate::volumes::unchanged(&self.root, &self.anchor)?;
        native_fs::capacity(&self.root).map(Some)
    }
}

/// `text`, a name or a path under `base`, composed (NFC) when that form reaches the same entry.
/// macOS lists a name on FAT and exFAT decomposed though the card holds it composed, and the
/// composed form is what the card, Linux and a player's playlist lookup see. macOS keeps some
/// characters NFC replaces (a CJK compatibility ideograph, U+212B): such a name opens only as
/// listed. Both measured on macOS 26.6 with exFAT and FAT32 images.
#[cfg(target_os = "macos")]
fn composed(base: &Path, text: String, entry: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    let composed = chilpa_sync::compose(&text);
    if composed == text.as_str() { return text; }
    match std::fs::symlink_metadata(base.join(composed.as_ref())) {
        Ok(found) if (found.dev(), found.ino()) == (entry.dev(), entry.ino()) => composed.into_owned(),
        _ => text,
    }
}

/// One folder, bounded: every directory entry read counts against `max_entries`, listed or
/// skipped, and listed names count against `max_bytes`, so a hostile card cannot grow the listing.
fn list_bounded(path: &Path, max_entries: usize, max_bytes: usize) -> Result<Vec<Listed>> {
    let (mut items, mut read, mut bytes) = (Vec::new(), 0usize, 0usize);
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        read += 1;
        if read > max_entries { return Err(crate::invalid("a folder exceeds the sync listing budget")); }
        // DirEntry metadata does not follow links: a link is never listed, so never walked. A name
        // the system lists but cannot open is listed as unreadable: on macOS a FAT or exFAT name
        // stored decomposed, as text written decomposed elsewhere leaves it, opens in neither form
        // (measured on macOS 26.6 with a FAT32 image). An entry removed since reads the same.
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Ok(name) = entry.file_name().into_string() else { continue };
                let directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
                bytes = bytes.saturating_add(name.len() + std::mem::size_of::<Listed>() + 128);
                if bytes > max_bytes { return Err(crate::invalid("a folder exceeds the sync listing budget")); }
                items.push(Listed { name, size: 0, directory, unreadable: true });
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if metadata.file_type().is_symlink() || !(metadata.is_file() || metadata.is_dir()) { continue; }
        let Ok(name) = entry.file_name().into_string() else { continue };
        #[cfg(target_os = "macos")] let name = composed(path, name, &metadata);
        bytes = bytes.saturating_add(name.len() + std::mem::size_of::<Listed>() + 128);
        if bytes > max_bytes { return Err(crate::invalid("a folder exceeds the sync listing budget")); }
        items.push(Listed { name, size: if metadata.is_dir() { 0 } else { metadata.len() }, directory: metadata.is_dir(), unreadable: false });
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_goes_only_when_it_holds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Music/A/B")).unwrap();
        std::fs::write(dir.path().join("Music/A/.hidden"), b"mine").unwrap();
        let mut device = Mounted::open(dir.path()).unwrap();
        let path = |text: &str| RelativePath::new(text).unwrap();
        assert!(!device.remove_empty_dir(&path("Music/A")).unwrap());
        assert!(device.remove_empty_dir(&path("Music/A/B")).unwrap());
        assert!(!device.remove_empty_dir(&path("Music/A/B")).unwrap(), "one that is gone is no error");
        assert!(!device.remove_empty_dir(&path("Music/A")).unwrap(), "a hidden file holds it");
        assert_eq!(std::fs::read(dir.path().join("Music/A/.hidden")).unwrap(), b"mine");
    }

    /// Pages of `path` the system holds in memory.
    #[cfg(target_os = "linux")]
    fn cached_pages(path: &Path) -> usize {
        use std::os::fd::AsRawFd;
        let file = File::open(path).unwrap();
        let length = file.metadata().unwrap().len() as usize;
        // SAFETY: the mapping covers the file and `seen` has a byte for each of its pages.
        unsafe {
            let page = libc::sysconf(libc::_SC_PAGESIZE) as usize;
            let map = libc::mmap(std::ptr::null_mut(), length, libc::PROT_READ, libc::MAP_SHARED, file.as_raw_fd(), 0);
            assert_ne!(map, libc::MAP_FAILED);
            let mut seen = vec![0u8; length.div_ceil(page)];
            assert_eq!(libc::mincore(map, length, seen.as_mut_ptr()), 0);
            libc::munmap(map, length);
            seen.iter().filter(|flags| **flags & 1 == 1).count()
        }
    }

    /// The reader finds nothing in memory when it starts, so every byte it gives is the disk's.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_verification_starts_with_the_copy_out_of_memory() {
        // Beside the build and not in the system's temporary folder, which can itself be memory.
        let dir = tempfile::tempdir_in(std::env::current_exe().unwrap().parent().unwrap()).unwrap();
        let mut device = Mounted::open(dir.path()).unwrap();
        let (name, bytes) = (RelativePath::new("a.flac").unwrap(), vec![7u8; 4 * 1024 * 1024]);
        device.write_new(&name, &mut bytes.as_slice(), bytes.len() as u64, &Cancellation::default(), &mut |_| ()).unwrap();
        let path = dir.path().join("a.flac");
        assert!(cached_pages(&path) > 1000, "a fresh copy is in memory");
        drop(native_fs::open_uncached(&path).unwrap());
        assert_eq!(cached_pages(&path), 0);
        let mut first = None;
        let found = device.verify(&name, &Cancellation::default(), &mut |read| { if first.is_none() { first = Some((read, cached_pages(&path))); } }).unwrap();
        assert_eq!(first, Some((0, 0)), "nothing was read before the first report");
        assert_eq!(found, device.fingerprint(&name, &Cancellation::default()).unwrap());
        assert!(!device.uncached);
    }

    #[test]
    fn a_folder_over_the_entry_budget_is_refused_counting_skipped_entries() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), b"x").unwrap();
        std::fs::write(dir.path().join("b"), b"x").unwrap();
        #[cfg(unix)] std::os::unix::fs::symlink("a", dir.path().join("link-1")).unwrap();
        #[cfg(unix)] std::os::unix::fs::symlink("a", dir.path().join("link-2")).unwrap();
        assert_eq!(list_bounded(dir.path(), 4, usize::MAX).unwrap().len(), 2);
        assert!(list_bounded(dir.path(), 3, usize::MAX).is_err(), "skipped symlinks must count against the budget");
    }

    #[test]
    fn a_folder_over_the_name_byte_budget_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..4 { std::fs::write(dir.path().join(format!("{i}{}", "n".repeat(200))), b"x").unwrap(); }
        let per_name = 201 + std::mem::size_of::<Listed>() + 128;
        assert_eq!(list_bounded(dir.path(), 100, per_name * 4).unwrap().len(), 4);
        assert!(list_bounded(dir.path(), 100, per_name * 4 - 1).is_err());
    }

    #[test]
    fn a_card_profile_reaches_the_whole_card_only_through_its_storage_view() {
        let card = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(card.path().join("Chilpa/Music")).unwrap();
        std::fs::create_dir_all(card.path().join("Other")).unwrap();
        std::fs::write(card.path().join("Other/old.mp3"), b"old").unwrap();
        std::fs::write(card.path().join("Chilpa/Music/a.flac"), b"a").unwrap();
        #[cfg(unix)] std::os::unix::fs::symlink(card.path().join("Other"), card.path().join("Chilpa/Music/link")).unwrap();
        let cancel = Cancellation::default();
        let mut alone = Mounted::open(&card.path().join("Chilpa")).unwrap();
        assert!(!alone.with_storage(&mut |_, _| Ok(())).unwrap(), "a folder chosen by hand stays inside itself");
        drop(alone);
        let mut device = Mounted::open_in(&card.path().join("Chilpa"), Some(card.path())).unwrap();
        let root = chilpa_sync::walk(&mut device, &cancel).unwrap();
        assert_eq!(root.files.keys().map(RelativePath::as_str).collect::<Vec<_>>(), ["Music/a.flac"], "links are never listed");
        let whole = chilpa_sync::walk_storage(&mut device, &cancel).unwrap();
        assert_eq!(whole.prefix.as_ref().map(RelativePath::as_str), Some("Chilpa"));
        assert!(whole.files.contains_key(&RelativePath::new("Other/old.mp3").unwrap()));
        assert_eq!(whole.roots, vec!["Chilpa".to_string()]);
        let old = RelativePath::new("Other/old.mp3").unwrap();
        assert!(device.with_storage(&mut |storage, _| storage.remove_file(&old)).unwrap());
        assert!(!card.path().join("Other/old.mp3").exists());
        assert!(device.stat(&RelativePath::new("Music/a.flac").unwrap()).unwrap().is_some(), "the root scope returns after the storage step");
        assert!(device.capacity_bytes().unwrap().unwrap() > 0);
        drop(device);
        assert!(Mounted::open_in(&card.path().join("Chilpa"), Some(&card.path().join("Other"))).is_err());
    }

    #[test]
    fn what_this_creates_on_a_mac_leaves_no_appledouble_companion_and_elsewhere_nothing_is_touched() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Music")).unwrap();
        // Companions a Mac left before: they belong to the names this test then creates.
        for stale in ["Music/._01.flac", "._Album", "._.chilpa-sync"] { std::fs::write(dir.path().join(stale), b"appledouble").unwrap(); }
        let mut device = Mounted::open(dir.path()).unwrap();
        device.create_dir_all(&RelativePath::new("Album").unwrap()).unwrap();
        device.write_new(&RelativePath::new("Music/01.flac").unwrap(), &mut b"a".as_slice(), 1, &Cancellation::default(), &mut |_| ()).unwrap();
        for stale in ["Music/._01.flac", "._Album", "._.chilpa-sync"] {
            assert_eq!(dir.path().join(stale).exists(), !cfg!(target_os = "macos"), "{stale}");
        }
        assert_eq!(std::fs::read(dir.path().join("Music/01.flac")).unwrap(), b"a");
    }

    /// macOS lists names on FAT and exFAT decomposed; listed composed, they match the card, Linux
    /// and the history. A CJK compatibility ideograph, which NFC replaces and macOS keeps, lists
    /// in a form that opens. Elsewhere a name lists as the storage holds it.
    #[test]
    fn a_decomposed_name_lists_composed_on_a_mac_and_as_stored_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Music")).unwrap();
        for name in ["E\u{301}x.flac", "\u{fa10}y.flac"] { std::fs::write(dir.path().join("Music").join(name), b"a").unwrap(); }
        let mut device = Mounted::open(dir.path()).unwrap();
        // The list is raw: on exFAT the fixture's own AppleDouble file is there, and the walk skips it.
        let names: Vec<String> = device.list(Some(&RelativePath::new("Music").unwrap())).unwrap().into_iter().map(|item| item.name)
            .filter(|name| !name.starts_with("._")).collect();
        let expected = if cfg!(target_os = "macos") { "\u{c9}x.flac" } else { "E\u{301}x.flac" };
        assert!(names.iter().any(|name| name == expected), "{names:?}");
        assert_eq!(names.len(), 2, "{names:?}");
        for name in &names {
            assert!(device.stat(&RelativePath::new(format!("Music/{name}")).unwrap()).unwrap().is_some(), "{name} opens as listed");
        }
    }
}
