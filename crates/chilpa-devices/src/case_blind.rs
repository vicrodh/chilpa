//! A storage that finds names without case, as a FAT or exFAT card does for accented letters too:
//! each existing part of a path resolves to the name its folder lists, and only new parts keep the
//! given spelling.
use crate::transport::{Entry, Listed, Transport};
use crate::{Cancellation, RelativePath, Result};
use std::io::{Read, Write};
use std::ops::DerefMut;

pub(crate) struct CaseBlind<T>(pub T);

/// Two names the card takes for one: equal after Unicode lowercase.
fn same(listed: &str, given: &str) -> bool {
    listed.chars().flat_map(char::to_lowercase).eq(given.chars().flat_map(char::to_lowercase))
}

impl<'t, T: DerefMut<Target = dyn Transport + 't>> CaseBlind<T> {
    /// The path as the storage holds it. The exact name wins; past the first missing part, the
    /// rest is new and keeps its spelling.
    fn find(&mut self, path: &RelativePath) -> Result<RelativePath> {
        let mut found: Option<RelativePath> = None;
        let mut missing = false;
        for part in path.as_str().split('/') {
            let mut name = part.to_owned();
            if !missing {
                let listed = self.0.list(found.as_ref()).unwrap_or_default();
                match listed.iter().find(|item| item.name == part).or_else(|| listed.iter().find(|item| same(&item.name, part))) {
                    Some(item) => name = item.name.clone(),
                    None => missing = true,
                }
            }
            found = Some(RelativePath::new(match &found { Some(folder) => format!("{folder}/{name}"), None => name })?);
        }
        Ok(found.expect("a relative path has a part"))
    }
}

impl<'t, T: DerefMut<Target = dyn Transport + 't>> Transport for CaseBlind<T> {
    fn set_cancellation(&mut self, cancel: &Cancellation) { self.0.set_cancellation(cancel) }
    fn begin_review(&mut self) { self.0.begin_review() }
    fn end_review(&mut self) { self.0.end_review() }
    fn available_bytes(&mut self) -> Result<u64> { self.0.available_bytes() }
    fn stat(&mut self, path: &RelativePath) -> Result<Option<Entry>> { let path = self.find(path)?; self.0.stat(&path) }
    fn create_dir_all(&mut self, path: &RelativePath) -> Result<()> { let path = self.find(path)?; self.0.create_dir_all(&path) }
    fn read(&mut self, path: &RelativePath, output: &mut dyn Write, cancel: &Cancellation) -> Result<()> {
        let path = self.find(path)?;
        self.0.read(&path, output, cancel)
    }
    fn write_new(&mut self, path: &RelativePath, input: &mut (dyn Read + Send), size: u64,
        cancel: &Cancellation, progress: &mut (dyn FnMut(u64) + Send)) -> Result<()> {
        let path = self.find(path)?;
        self.0.write_new(&path, input, size, cancel, progress)
    }
    fn rename_new(&mut self, from: &RelativePath, to: &RelativePath) -> Result<()> {
        let (from, to) = (self.find(from)?, self.find(to)?);
        self.0.rename_new(&from, &to)
    }
    fn remove_file(&mut self, path: &RelativePath) -> Result<()> { let path = self.find(path)?; self.0.remove_file(&path) }
    fn published(&mut self, path: &RelativePath, cancel: &Cancellation) -> Result<()> { let path = self.find(path)?; self.0.published(&path, cancel) }
    fn list(&mut self, folder: Option<&RelativePath>) -> Result<Vec<Listed>> {
        let folder = folder.map(|folder| self.find(folder)).transpose()?;
        self.0.list(folder.as_ref())
    }
    fn with_storage(&mut self, use_storage: &mut dyn FnMut(&mut dyn Transport, &RelativePath) -> Result<()>) -> Result<bool> {
        self.0.with_storage(&mut |whole: &mut dyn Transport, prefix: &RelativePath| use_storage(&mut CaseBlind(whole), prefix))
    }
    fn capacity_bytes(&mut self) -> Result<Option<u64>> { self.0.capacity_bytes() }
}

#[test]
fn a_case_blind_storage_reaches_an_existing_name_in_any_case_and_keeps_new_ones_as_given() {
    let card = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(card.path().join("Music/The Beatles")).unwrap();
    std::fs::write(card.path().join("Music/The Beatles/a.flac"), b"a").unwrap();
    let mut device = CaseBlind(Box::new(crate::transport::Mounted::open(card.path()).unwrap()) as Box<dyn Transport>);
    let path = |text: &str| RelativePath::new(text).unwrap();
    assert_eq!(device.stat(&path("MUSIC/the beatles/A.FLAC")).unwrap().map(|entry| entry.size), Some(1));
    device.create_dir_all(&path("Music/THE BEATLES/Help!")).unwrap();
    assert!(card.path().join("Music/The Beatles/Help!").is_dir() && !card.path().join("Music/THE BEATLES").exists());
    assert!(device.write_new(&path("music/the beatles/A.flac"), &mut b"b".as_slice(), 1, &Cancellation::default(), &mut |_| ()).is_err(),
        "a name taken in another case is taken");
    device.create_dir_all(&path("Music/ÑÁ Ö/ÉX")).unwrap();
    assert!(device.stat(&path("music/ñá ö/éx")).unwrap().is_some_and(|entry| entry.directory), "accented letters fold too");
    device.create_dir_all(&path("Music/ñá ö/éx/Ü")).unwrap();
    assert!(card.path().join("Music/ÑÁ Ö/ÉX/Ü").is_dir() && !card.path().join("Music/ñá ö").exists());
}
