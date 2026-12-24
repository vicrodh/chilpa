//! Which addresses each artist has, kept on disk so a page seen before asks
//! nobody: 256 artists and 256 KiB at most.
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, io::{Read, Write}, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

const ENTRIES: usize = 256;
const BYTES: usize = 256 * 1024;
const DAY: u64 = 86_400;

#[derive(Deserialize, Serialize)]
struct Entry { key: String, expires: u64, addresses: Vec<String> }

pub(crate) struct Index { path: PathBuf, entries: VecDeque<Entry> }

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }

impl Index {
    pub(crate) fn open(path: PathBuf) -> Self {
        let read = || -> Option<VecDeque<Entry>> {
            let mut bytes = Vec::new();
            std::fs::File::open(&path).ok()?.take(BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() > BYTES { return None; }
            serde_json::from_slice(&bytes).ok().filter(|entries: &VecDeque<Entry>| entries.len() <= ENTRIES)
        };
        let entries = read().unwrap_or_default();
        Self { path, entries }
    }

    /// What is known of `key`. Offline, an old answer still serves.
    pub(crate) fn get(&self, key: &str, offline: bool) -> Option<Vec<String>> { self.at(key, offline, now()) }

    fn at(&self, key: &str, offline: bool, at: u64) -> Option<Vec<String>> {
        self.entries.iter().find(|entry| entry.key == key && (entry.expires > at || offline && !entry.addresses.is_empty()))
            .map(|entry| entry.addresses.clone())
    }

    /// The pictures another page of `name` has, and their key: of the person
    /// `id` says, or of the only one known by that name when it says nobody.
    pub(crate) fn shared(&self, name: &str, id: &str, offline: bool) -> Option<(String, Vec<String>)> {
        let at = now();
        let namesakes: Vec<_> = self.entries.iter().rev().filter_map(|entry| {
            let mut parts = entry.key.splitn(3, ':').skip(1);
            let (whose, called) = (parts.next()?, parts.next()?);
            (called == name).then_some((whose, entry))
        }).collect();
        let mut people = namesakes.iter().map(|(whose, _)| *whose).filter(|whose| !whose.is_empty());
        let whose = if id.is_empty() { people.next()? } else { id };
        if id.is_empty() && people.any(|other| other != whose) { return None; }
        namesakes.iter().find(|(other, entry)| *other == whose && !entry.addresses.is_empty() && (offline || entry.expires > at))
            .map(|(_, entry)| (entry.key.clone(), entry.addresses.clone()))
    }

    /// Sixty days for pictures, thirty for none, ten minutes for an error.
    pub(crate) fn put(&mut self, key: String, addresses: Vec<String>, transient: bool) {
        let kept = self.entries.iter().position(|entry| entry.key == key).and_then(|at| self.entries.remove(at));
        let lifetime = if transient { 600 } else if addresses.is_empty() { 30 * DAY } else { 60 * DAY };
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
    fn an_answer_is_read_back_expires_and_still_serves_offline() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("index.json");
        let mut index = Index::open(path.clone());
        index.put("a".into(), vec!["https://fanart.tv/1.jpg".into()], false);
        index.put("b".into(), Vec::new(), false);
        let index = Index::open(path);
        assert_eq!(index.get("a", false).unwrap(), ["https://fanart.tv/1.jpg"]);
        assert_eq!(index.get("b", false), Some(Vec::new()));
        let later = now() + 61 * DAY;
        assert_eq!(index.at("a", false, later), None);
        assert!(index.at("a", true, later).is_some());
        assert_eq!(index.at("b", true, later), None);
    }

    #[test]
    fn an_error_keeps_the_pictures_known_and_the_index_stays_bounded() {
        let folder = tempfile::tempdir().unwrap();
        let mut index = Index::open(folder.path().join("index.json"));
        for artist in 0..300 { index.put(artist.to_string(), vec!["https://fanart.tv/1.jpg".into()], false); }
        assert_eq!(index.entries.len(), ENTRIES);
        index.put("299".into(), Vec::new(), true);
        assert_eq!(index.get("299", false).unwrap(), ["https://fanart.tv/1.jpg"]);
    }
}
