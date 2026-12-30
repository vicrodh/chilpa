//! A storage in memory for the engine's tests: files by full path, folders kept explicitly.
use super::{Entry, Listed, Transport};
use crate::{conflict, Cancellation, RelativePath, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};

pub(crate) struct Memory {
    pub files: BTreeMap<String, Vec<u8>>,
    pub folders: BTreeSet<String>,
    pub capacity: u64,
    /// Removals that fail before the next one succeeds: a cable pulled between two steps.
    pub fail_removal: usize,
    /// A rename from this full path happens and then reports failure: the reply was lost.
    pub lose_rename_from: Option<String>,
    /// Full paths listed but marked unreadable, as a name this system cannot open.
    pub unreadable: BTreeSet<String>,
    pub max_file: Option<u64>,
    /// Writing a file whose bytes contain these fails as a full, a broken or a picky storage.
    pub fail_write: Option<(Vec<u8>, std::io::ErrorKind)>,
    root: String,
    whole: bool,
}
impl Memory {
    pub fn new(root: &str) -> Self {
        let mut memory = Self { files: BTreeMap::new(), folders: BTreeSet::new(), capacity: 1 << 40, fail_removal: 0, lose_rename_from: None, unreadable: BTreeSet::new(), max_file: None, fail_write: None, root: root.into(), whole: false };
        memory.add_folders(root);
        memory
    }
    pub fn put(&mut self, full: &str, bytes: &[u8]) {
        if let Some((parent, _)) = full.rsplit_once('/') { self.add_folders(parent); }
        self.files.insert(full.into(), bytes.into());
    }
    fn add_folders(&mut self, path: &str) {
        let mut prefix = String::new();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(part);
            self.folders.insert(prefix.clone());
        }
    }
    fn full(&self, path: &RelativePath) -> String {
        if self.whole || self.root.is_empty() { path.to_string() } else { format!("{}/{path}", self.root) }
    }
}
impl Transport for Memory {
    fn available_bytes(&mut self) -> Result<u64> {
        Ok(self.capacity.saturating_sub(self.files.values().map(|bytes| bytes.len() as u64).sum()))
    }
    fn capacity_bytes(&mut self) -> Result<Option<u64>> { Ok(Some(self.capacity)) }
    fn max_file_bytes(&mut self) -> Result<Option<u64>> { Ok(self.max_file) }
    fn remove_empty_dir(&mut self, path: &RelativePath) -> Result<bool> {
        let full = self.full(path);
        let inside = format!("{full}/");
        if self.files.keys().chain(&self.folders).any(|other| other.starts_with(&inside)) { return Ok(false); }
        Ok(self.folders.remove(&full))
    }
    fn stat(&mut self, path: &RelativePath) -> Result<Option<Entry>> {
        let full = self.full(path);
        Ok(self.files.get(&full).map(|bytes| Entry { size: bytes.len() as u64, directory: false })
            .or_else(|| self.folders.contains(&full).then_some(Entry { size: 0, directory: true })))
    }
    fn create_dir_all(&mut self, path: &RelativePath) -> Result<()> {
        let full = self.full(path);
        self.add_folders(&full);
        Ok(())
    }
    fn read(&mut self, path: &RelativePath, output: &mut dyn Write, _cancel: &Cancellation) -> Result<()> {
        let full = self.full(path);
        let bytes = self.files.get(&full).ok_or_else(|| conflict("memory file disappeared"))?.clone();
        output.write_all(&bytes)?;
        Ok(())
    }
    fn write_new(&mut self, path: &RelativePath, input: &mut (dyn Read + Send), _size: u64,
        _cancel: &Cancellation, _progress: &mut (dyn FnMut(u64) + Send)) -> Result<()> {
        let full = self.full(path);
        if self.files.contains_key(&full) { return Err(conflict("memory destination exists")); }
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes)?;
        if let Some((marked, kind)) = &self.fail_write {
            if bytes.windows(marked.len()).any(|part| part == marked.as_slice()) { return Err(std::io::Error::from(*kind).into()); }
        }
        let free = self.available_bytes()?;
        if bytes.len() as u64 > free { return Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into()); }
        self.put(&full, &bytes);
        Ok(())
    }
    fn rename_new(&mut self, from: &RelativePath, to: &RelativePath) -> Result<()> {
        let (from, to) = (self.full(from), self.full(to));
        if self.files.contains_key(&to) { return Err(conflict("memory destination exists")); }
        let bytes = self.files.remove(&from).ok_or_else(|| conflict("memory source disappeared"))?;
        self.files.insert(to, bytes);
        if self.lose_rename_from.as_ref() == Some(&from) {
            self.lose_rename_from = None;
            return Err(conflict("injected lost rename reply"));
        }
        Ok(())
    }
    fn remove_file(&mut self, path: &RelativePath) -> Result<()> {
        if self.fail_removal > 0 { self.fail_removal -= 1; return Err(conflict("injected removal failure")); }
        let full = self.full(path);
        self.files.remove(&full).map(|_| ()).ok_or_else(|| conflict("memory removal target disappeared"))
    }
    fn list(&mut self, folder: Option<&RelativePath>) -> Result<Vec<Listed>> {
        let base = match folder { Some(folder) => self.full(folder), None if self.whole => String::new(), None => self.root.clone() };
        let prefix = if base.is_empty() { String::new() } else { format!("{base}/") };
        let mut items = BTreeMap::new();
        for (path, bytes) in &self.files {
            if let Some(rest) = path.strip_prefix(&prefix).filter(|rest| !rest.contains('/')) {
                items.insert(rest.to_owned(), Listed { name: rest.into(), size: bytes.len() as u64, directory: false, unreadable: self.unreadable.contains(path) });
            }
        }
        for path in &self.folders {
            if let Some(rest) = path.strip_prefix(&prefix).filter(|rest| !rest.is_empty() && !rest.contains('/')) {
                items.insert(rest.to_owned(), Listed { name: rest.into(), size: 0, directory: true, unreadable: self.unreadable.contains(path) });
            }
        }
        Ok(items.into_values().collect())
    }
    fn with_storage(&mut self, use_storage: &mut dyn FnMut(&mut dyn Transport, &RelativePath) -> Result<()>) -> Result<bool> {
        if self.root.is_empty() { return Ok(false); }
        let prefix = RelativePath::new(self.root.clone())?;
        self.whole = true;
        let result = use_storage(self, &prefix);
        self.whole = false;
        result.map(|()| true)
    }
}
