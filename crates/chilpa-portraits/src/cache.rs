//! At most 256 identity records and 1 MiB, shared by two workers. The atomic
//! disk index has the same bounds; downloaded rasters use the artwork budget.
use chilpa_meta::portrait::Portrait;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, io::{Read, Write}, path::PathBuf, sync::{Mutex, OnceLock}, time::{SystemTime, UNIX_EPOCH}};

const LIMIT: usize = 1024 * 1024;
#[derive(Deserialize, Serialize)]
struct Entry { key: String, expires: u64, info: Option<Portrait> }
impl Entry {
    fn available(&self, at: u64, offline: bool) -> bool { self.expires > at || offline && self.info.is_some() }
}
fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
pub(super) struct Cache { path: PathBuf, entries: OnceLock<Mutex<VecDeque<Entry>>> }
impl Cache {
    pub(super) fn new(path: PathBuf) -> Self { Self { path, entries: OnceLock::new() } }
    fn entries(&self) -> &Mutex<VecDeque<Entry>> {
        self.entries.get_or_init(|| {
            let read = || -> Option<VecDeque<Entry>> {
                let file = std::fs::File::open(&self.path).ok()?;
                if file.metadata().ok()?.len() > LIMIT as u64 { return None; }
                let mut bytes = Vec::new(); file.take(LIMIT as u64).read_to_end(&mut bytes).ok()?;
                let rows: VecDeque<Entry> = serde_json::from_slice(&bytes).ok()?;
                (rows.len() <= 256).then_some(rows)
            };
            Mutex::new(read().unwrap_or_default())
        })
    }
    pub(super) fn get(&self, key: &str, offline: bool) -> Option<Option<Portrait>> {
        self.entries().lock().unwrap_or_else(|error| error.into_inner()).iter()
            .find(|entry| entry.key == key && entry.available(now(), offline)).map(|entry| entry.info.clone())
    }
    pub(super) fn put(&self, key: String, info: Option<Portrait>, transient: bool) {
        let mut entries = self.entries().lock().unwrap_or_else(|error| error.into_inner());
        entries.retain(|entry| entry.key != key && (entry.info.is_some() || entry.expires > now()));
        let lifetime = if transient { 600 } else if info.is_some() { 30 * 86400 } else { 86400 };
        entries.push_back(Entry { key, info, expires:now().saturating_add(lifetime) });
        while entries.len() > 256 { entries.pop_front(); }
        let bytes = loop {
            let Ok(bytes) = serde_json::to_vec(&*entries) else { return; };
            if bytes.len() <= LIMIT { break bytes; }
            entries.pop_front();
        };
        let save = || -> Option<()> {
            std::fs::create_dir_all(self.path.parent()?).ok()?;
            let mut file = tempfile::NamedTempFile::new_in(self.path.parent()?).ok()?;
            file.write_all(&bytes).ok()?; file.persist(&self.path).ok()?; Some(())
        };
        let _ = save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cached_identity_still_serves_offline_after_its_refresh_date() {
        let image = Entry { key:"artist".into(),expires:10,info:Some(Portrait::default()) };
        assert!(!image.available(20,false));
        assert!(image.available(20,true));
        let absent = Entry { key:"missing".into(),expires:10,info:None };
        assert!(!absent.available(20,true));
    }
    #[test]
    fn an_identity_found_once_is_read_back_by_the_next_run() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("portraits.json");
        let cache = Cache::new(path.clone());
        assert!(cache.get("artist", false).is_none());
        cache.put("artist".into(), Some(Portrait { mbid: "id".into(), ..Default::default() }), false);
        assert_eq!(Cache::new(path).get("artist", false).unwrap().unwrap().mbid, "id");
    }
}
