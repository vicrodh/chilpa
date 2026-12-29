//! Which addresses each artist has, kept on disk so a page seen before asks
//! nobody: 4,096 artists and 4 MiB at most. The pictures of an artist stay
//! known; that there is none is asked again.
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, io::{Read, Write}, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

const ENTRIES: usize = 4_096;
const BYTES: usize = 4 * 1024 * 1024;
const DAY: u64 = 86_400;

#[derive(Deserialize, Serialize)]
struct Entry { key: String, expires: u64, addresses: Vec<String> }

pub(crate) struct Index { path: PathBuf, entries: VecDeque<Entry> }

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }

impl Index {
    /// The index at `path`, or the pictures of the one `before` it.
    pub(crate) fn open(path: PathBuf, before: Option<PathBuf>) -> Self {
        let read = |path: &PathBuf| -> Option<VecDeque<Entry>> {
            let mut bytes = Vec::new();
            std::fs::File::open(path).ok()?.take(BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() > BYTES { return None; }
            serde_json::from_slice(&bytes).ok().filter(|entries: &VecDeque<Entry>| entries.len() <= ENTRIES)
        };
        let entries = read(&path).or_else(|| {
            let mut entries = read(&before?)?;
            entries.retain(|entry| !entry.addresses.is_empty());
            Some(entries)
        }).unwrap_or_default();
        Self { path, entries }
    }

    /// What is known of `key`.
    pub(crate) fn get(&self, key: &str) -> Option<Vec<String>> { self.at(key, now()) }

    fn at(&self, key: &str, at: u64) -> Option<Vec<String>> {
        self.entries.iter().find(|entry| entry.key == key && (entry.expires > at || !entry.addresses.is_empty()))
            .map(|entry| entry.addresses.clone())
    }

    /// The pictures another page of `name` has, and their key: of the person
    /// `id` says, or of the only one known by that name when it says nobody.
    pub(crate) fn shared(&self, name: &str, id: &str) -> Option<(String, Vec<String>)> {
        let namesakes: Vec<_> = self.entries.iter().rev().filter_map(|entry| {
            let mut parts = entry.key.splitn(3, ':').skip(1);
            let (whose, called) = (parts.next()?, parts.next()?);
            (called == name).then_some((whose, entry))
        }).collect();
        let mut people = namesakes.iter().map(|(whose, _)| *whose).filter(|whose| !whose.is_empty());
        let whose = if id.is_empty() { people.next()? } else { id };
        if id.is_empty() && people.any(|other| other != whose) { return None; }
        namesakes.iter().find(|(other, entry)| *other == whose && !entry.addresses.is_empty())
            .map(|(_, entry)| (entry.key.clone(), entry.addresses.clone()))
    }

    /// Pictures stay; thirty days for none, ten minutes for an error.
    pub(crate) fn put(&mut self, key: String, addresses: Vec<String>, transient: bool) {
        let kept = self.entries.iter().position(|entry| entry.key == key).and_then(|at| self.entries.remove(at));
        let lifetime = if transient { 600 } else { 30 * DAY };
        // An error does not forget the pictures an earlier answer named.
        let addresses = if transient { kept.map(|entry| entry.addresses).unwrap_or_default() } else { addresses };
        self.entries.push_back(Entry { key, expires: now().saturating_add(lifetime), addresses });
        while self.entries.len() > ENTRIES { self.entries.pop_front(); }
        self.save();
    }

    /// Forgets the addresses of `key` for an hour.
    pub(crate) fn rest(&mut self, key: String) {
        self.entries.retain(|entry| entry.key != key);
        self.entries.push_back(Entry { key, expires: now().saturating_add(3600), addresses: Vec::new() });
        self.save();
    }

    fn save(&mut self) {
        let bytes = loop {
            let Ok(bytes) = serde_json::to_vec(&self.entries) else { return; };
            if bytes.len() <= BYTES || self.entries.pop_front().is_none() { break bytes; }
        };
        let write = || -> std::io::Result<()> {
            let Some(folder) = self.path.parent() else { return Ok(()); };
            std::fs::create_dir_all(folder)?;
            let mut file = tempfile::NamedTempFile::new_in(folder)?;
            file.write_all(&bytes)?;
            file.persist(&self.path)?;
            Ok(())
        };
        // Without the file the next run asks again; nothing else is lost.
        let _ = write();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_stay_known_and_an_absence_ends() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("index.json");
        let mut index = Index::open(path.clone(), None);
        index.put("a".into(), vec!["https://fanart.tv/1.jpg".into()], false);
        index.put("b".into(), Vec::new(), false);
        let index = Index::open(path, None);
        assert_eq!(index.get("a").unwrap(), ["https://fanart.tv/1.jpg"]);
        assert_eq!(index.get("b"), Some(Vec::new()));
        let later = now() + 3_650 * DAY;
        assert!(index.at("a", later).is_some());
        assert_eq!(index.at("b", later), None);
    }

    #[test]
    fn the_pictures_of_the_index_before_are_taken_over_and_its_absences_are_not() {
        let folder = tempfile::tempdir().unwrap();
        let (old, new) = (folder.path().join("old.json"), folder.path().join("new.json"));
        let mut before = Index::open(old.clone(), None);
        before.put("a".into(), vec!["https://fanart.tv/1.jpg".into()], false);
        before.put("b".into(), Vec::new(), false);
        let mut index = Index::open(new.clone(), Some(old.clone()));
        assert!(index.get("a").is_some());
        assert_eq!(index.get("b"), None, "asked again, by the new way to look");
        index.put("c".into(), Vec::new(), false);
        before.put("late".into(), vec!["https://fanart.tv/2.jpg".into()], false);
        assert_eq!(Index::open(new, Some(old)).get("late"), None, "taken over once");
    }

    #[test]
    fn an_error_keeps_the_pictures_known_and_the_index_stays_bounded() {
        let folder = tempfile::tempdir().unwrap();
        let mut index = Index::open(folder.path().join("index.json"), None);
        for artist in 0..ENTRIES + 4 { index.put(artist.to_string(), vec!["https://fanart.tv/1.jpg".into()], false); }
        assert_eq!(index.entries.len(), ENTRIES);
        index.put("300".into(), Vec::new(), true);
        assert_eq!(index.get("300").unwrap(), ["https://fanart.tv/1.jpg"]);
    }
}
