use super::{native_fs, Entry, Listed, Transport};
use crate::{conflict, Cancellation, RelativePath, Result, BUFFER_BYTES};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// I accept an explicitly selected volume/folder; discovery never chooses a destination for me.
pub struct Mounted { root: PathBuf, anchor: File, _lease: File, storage: Option<(PathBuf, File, RelativePath)>, whole: bool }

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
            Ok(_) => (), Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir(&metadata)?,
            Err(e) => return Err(e.into()),
        }
        let lease_path = metadata.join("lock");
        if std::fs::symlink_metadata(&lease_path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(conflict("sync lock is a symbolic link"));
        }
        let lease = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lease_path)?;
        lease.try_lock().map_err(|_| conflict("another sync session owns this storage"))?;
        crate::volumes::unchanged(&root, &anchor)?;
        let storage = match storage {
            None => None,
            Some(volume) => {
                let volume = volume.canonicalize()?;
                let inside = root.strip_prefix(&volume).map_err(|_| conflict("the sync folder is not on the selected storage"))?;
                if inside.as_os_str().is_empty() { None } else {
                    let prefix = RelativePath::new(inside.to_string_lossy().replace('\\', "/"))?;
                    Some((volume.clone(), crate::volumes::directory_handle(&volume)?, prefix))
                }
            }
        };
        Ok(Self { root, anchor, _lease: lease, storage, whole: false })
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
                Ok(()) => native_fs::sync_parent(&path)?,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    fn read(&mut self, path: &RelativePath, output: &mut dyn Write, cancel: &Cancellation) -> Result<()> {
        let mut input = File::open(self.path(path)?)?;
        let mut buffer = vec![0; BUFFER_BYTES];
        loop {
            cancel.check()?;
            let n = input.read(&mut buffer)?;
            if n == 0 { break; }
            output.write_all(&buffer[..n])?;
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
        let mut items = Vec::new();
        for entry in std::fs::read_dir(&path)? {
            let entry = entry?;
            if items.len() >= crate::MAX_ASSETS { return Err(crate::invalid("a folder exceeds the sync listing budget")); }
            // DirEntry metadata does not follow links: a link is never listed, so never walked.
            let metadata = entry.metadata()?;
            if metadata.file_type().is_symlink() || !(metadata.is_file() || metadata.is_dir()) { continue; }
            let Ok(name) = entry.file_name().into_string() else { continue };
            items.push(Listed { name, size: if metadata.is_dir() { 0 } else { metadata.len() }, directory: metadata.is_dir() });
        }
        Ok(items)
    }
    fn with_storage(&mut self, use_storage: &mut dyn FnMut(&mut dyn Transport, &RelativePath) -> Result<()>) -> Result<bool> {
        let Some(prefix) = self.storage.as_ref().map(|(_, _, prefix)| prefix.clone()) else { return Ok(false) };
        self.whole = true;
        let result = use_storage(self, &prefix);
        self.whole = false;
        result.map(|()| true)
    }
    fn capacity_bytes(&mut self) -> Result<Option<u64>> {
        crate::volumes::unchanged(&self.root, &self.anchor)?;
        native_fs::capacity(&self.root).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
