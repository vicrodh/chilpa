//! I keep at most 6,000 ISRCs and 8 MiB of credits per catalog, without truncation.
//! An ISRC whose answer came back malformed is kept a day, without credits.
//! An ISRC a server error or an unreachable read failed keeps its count of
//! tries here, so a restart does not reset it; it is not an answer.
//! The JSON read is capped at 8 MiB; writes stream into an atomic replacement.
use chilpa_meta::musicbrainz::{isrc_key, credit_bytes, COMPOSER_BYTES};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io::Read, path::Path};

pub(super) const ENTRIES: usize = 6_000;
const BYTES: u64 = 8 * 1024 * 1024;
const DAY: u64 = 86_400;
const FOUND: u64 = 90 * DAY;
const NONE: u64 = 30 * DAY;
const FAILED: u64 = DAY;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Entry {
    at: u64,
    composers: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    failed: bool,
    /// Server errors or unreachable reads in a row; from the last of them
    /// on, kept a day.
    #[serde(default, skip_serializing_if = "is_zero")]
    tries: u8,
}

fn is_zero(tries: &u8) -> bool { *tries == 0 }

impl Entry {
    fn expires(&self) -> u64 {
        self.at.saturating_add(if self.failed { FAILED } else if self.composers.is_empty() { NONE } else { FOUND })
    }

    /// A failed read waiting to be asked again, rather than an answer.
    fn retrying(&self) -> bool {
        self.failed && self.tries > 0 && self.tries < super::DEFERRED_TRIES
    }

    /// When it may be asked again: the wait doubles with each try.
    fn due(&self) -> u64 {
        self.at.saturating_add(super::RETRY.saturating_mul(1u64 << u32::from(self.tries.saturating_sub(1)).min(63)))
    }

    fn live(&self, now: u64) -> bool {
        self.at <= now && now < self.expires()
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Cache {
    entries: BTreeMap<String, Entry>,
    #[serde(skip)]
    bytes: usize,
}

impl Cache {
    pub fn read(path: &Path, now: u64) -> Self {
        let read = || -> Option<Self> {
            let file = std::fs::File::open(path).ok()?;
            if file.metadata().ok()?.len() > BYTES { return None; }
            let mut bytes = Vec::new();
            file.take(BYTES + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() as u64 > BYTES { return None; }
            serde_json::from_slice(&bytes).ok()
        };
        let mut cache = read().unwrap_or_default();
        cache.entries.retain(|key, value| isrc_key(key).as_ref() == Some(key) && value.at <= now
            && value.expires() > now && credit_bytes(&value.composers) <= COMPOSER_BYTES
            && value.composers.iter().all(|name| !name.trim().is_empty()));
        cache.recount();
        while cache.entries.len() > ENTRIES || cache.bytes > BYTES as usize {
            if let Some((_, entry)) = cache.entries.pop_last() { cache.bytes -= 256 + credit_bytes(&entry.composers); }
        }
        cache
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
        let directory = path.parent().ok_or_else(|| std::io::Error::other("No cache directory"))?;
        std::fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        {
            let mut writer = std::io::BufWriter::new(file.as_file_mut());
            serde_json::to_writer(&mut writer, self).map_err(std::io::Error::other)?;
            writer.flush()?;
        }
        file.as_file().sync_all()?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
    }

    pub fn live_signature(&self, now: u64, hash: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        for (key, entry) in &self.entries {
            if !entry.retrying() && entry.live(now) { (key, &entry.composers).hash(hash); }
        }
    }

    pub fn next_change(&self, now: u64) -> u64 {
        self.entries.values().filter(|entry| !entry.retrying()).flat_map(|entry| [entry.at, entry.expires()])
            .filter(|at| *at > now).min().unwrap_or(u64::MAX)
    }

    pub fn get(&self, isrc: &str, now: u64) -> Option<&[String]> {
        self.entries.get(&isrc_key(isrc)?).filter(|e| !e.retrying() && e.live(now)).map(|e| e.composers.as_slice())
    }

    /// An ISRC waiting to be asked again: its tries so far and when it is due.
    pub fn retry(&self, isrc: &str, now: u64) -> Option<(u8, u64)> {
        self.entries.get(&isrc_key(isrc)?).filter(|e| e.retrying() && e.live(now)).map(|e| (e.tries, e.due()))
    }

    pub fn insert(&mut self, isrc: &str, composers: Vec<String>, now: u64) {
        self.put(isrc, Entry { at: now, composers, failed: false, tries: 0 });
    }

    /// An ISRC whose answer came back malformed, not asked again for a day.
    pub fn insert_failure(&mut self, isrc: &str, now: u64) {
        self.put(isrc, Entry { at: now, composers: Vec::new(), failed: true, tries: 0 });
    }

    /// One more server error or unreachable read for an ISRC. It is asked
    /// again after its wait, and after the third try kept a day as failed.
    /// Returns the tries so far.
    pub fn insert_retry(&mut self, isrc: &str, now: u64) -> u8 {
        let tries = self.retry(isrc, now).map_or(0, |(tries, _)| tries).saturating_add(1);
        self.put(isrc, Entry { at: now, composers: Vec::new(), failed: true, tries });
        tries
    }

    fn put(&mut self, isrc: &str, entry: Entry) {
        let Some(key) = isrc_key(isrc) else { return; };
        if self.full() && !self.entries.contains_key(&key) { return; }
        if credit_bytes(&entry.composers) > COMPOSER_BYTES || entry.composers.iter().any(|s| s.trim().is_empty()) { return; }
        let old_bytes = self.entries.get(&key).map_or(0, |entry| 256 + credit_bytes(&entry.composers));
        if self.bytes - old_bytes + 256 + credit_bytes(&entry.composers) > BYTES as usize { return; }
        if let Some(old) = self.entries.remove(&key) { self.bytes -= 256 + credit_bytes(&old.composers); }
        self.bytes += 256 + credit_bytes(&entry.composers);
        self.entries.insert(key, entry);
    }

    pub fn full(&self) -> bool { self.entries.len() >= ENTRIES || self.bytes + COMPOSER_BYTES + 256 > BYTES as usize }
    fn recount(&mut self) { self.bytes = self.entries.values().map(|entry| 256 + credit_bytes(&entry.composers)).sum(); }
    pub fn retain(&mut self, isrcs: &std::collections::HashSet<String>) {
        self.entries.retain(|isrc, _| isrcs.contains(isrc));
        self.recount();
    }
    pub fn has_composers(&self) -> bool { self.entries.values().any(|entry| !entry.composers.is_empty()) }
    pub fn expiry(&self) -> u64 { self.entries.values().map(Entry::expires).min().unwrap_or(u64::MAX) }
    pub fn expire(&mut self, now: u64) -> bool {
        let changed = self.entries.values().any(|entry| !entry.composers.is_empty() && (entry.at > now || now >= entry.expires()));
        self.entries.retain(|_, entry| entry.at <= now && now < entry.expires());
        self.recount();
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_and_none_expire_after_ninety_and_thirty_days_and_fold_isrc_case() {
        let mut cache = Cache::default();
        cache.insert("usabc1200001", vec!["Composer".into()], 100);
        cache.insert("USABC1200002", vec![], 100);
        assert_eq!(cache.get("USABC1200001", 100 + FOUND - 1).unwrap(), ["Composer"]);
        assert!(cache.get("USABC1200001", 100 + FOUND).is_none());
        assert!(cache.get("usabc1200002", 100 + NONE - 1).unwrap().is_empty());
        assert!(cache.get("USABC1200002", 100 + NONE).is_none());
        assert!(cache.get("USABC1200001", 99).is_none());
        assert!(!cache.expire(100 + NONE));
        assert_eq!(cache.expiry(), 100 + FOUND);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("composers.json");
        cache.write(&path).unwrap();
        assert_eq!(Cache::read(&path, 101).get("usabc1200001", 101).unwrap(), ["Composer"]);
        assert!(Cache::read(&path, 100 + FOUND).entries.is_empty());
        assert!(cache.expire(100 + FOUND));
    }

    #[test]
    fn a_failure_expires_after_a_day_and_survives_a_restart() {
        let mut cache = Cache::default();
        cache.insert_failure("usabc1200001", 100);
        assert!(cache.get("USABC1200001", 100 + DAY - 1).unwrap().is_empty());
        assert!(cache.get("USABC1200001", 100 + DAY).is_none());
        assert_eq!(cache.expiry(), 100 + DAY);
        assert!(!cache.expire(100 + DAY), "a failure had no credits to redraw");
        cache.insert_failure("USABC1200001", 100);
        cache.insert("USABC1200002", vec![], 100);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("composers.json");
        cache.write(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("failed").count(), 1, "{text}");
        let read = Cache::read(&path, 101);
        assert!(read.get("USABC1200001", 101).is_some());
        assert!(Cache::read(&path, 100 + DAY).get("USABC1200001", 100 + DAY).is_none());
        assert!(Cache::read(&path, 100 + DAY).get("USABC1200002", 100 + DAY).is_some());
    }

    #[test]
    fn a_retry_keeps_its_count_across_a_restart_and_in_a_full_cache() {
        use super::super::RETRY;
        let mut cache = Cache::default();
        assert_eq!(cache.insert_retry("usabc1200001", 100), 1);
        assert!(cache.get("USABC1200001", 100).is_none(), "a retry is not an answer");
        assert_eq!(cache.retry("USABC1200001", 100), Some((1, 100 + RETRY)));
        for n in 0..ENTRIES { cache.insert(&format!("USDEF{n:07}"), vec![], 100); }
        assert!(cache.full());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("composers.json");
        cache.write(&path).unwrap();
        let mut cache = Cache::read(&path, 100 + RETRY);
        assert_eq!(cache.retry("USABC1200001", 100 + RETRY), Some((1, 100 + RETRY)), "a restart keeps the count");
        assert_eq!(cache.insert_retry("USABC1200001", 100 + RETRY), 2, "a full cache keeps it too");
        assert_eq!(cache.retry("USABC1200001", 100 + RETRY), Some((2, 100 + 3 * RETRY)));
        assert_eq!(cache.insert_retry("USABC1200001", 100 + 3 * RETRY), 3);
        assert!(cache.retry("USABC1200001", 100 + 3 * RETRY).is_none());
        assert!(cache.get("USABC1200001", 100 + 3 * RETRY + DAY - 1).is_some(), "the third failure is kept a day");
        assert!(cache.get("USABC1200001", 100 + 3 * RETRY + DAY).is_none());
    }

    #[test]
    fn entry_and_byte_budgets_bound_the_cache_without_truncating_names() {
        let mut cache = Cache::default();
        for n in 0..ENTRIES + 10 { cache.insert(&format!("USABC{n:07}"), vec![], 1); }
        assert_eq!(cache.entries.len(), ENTRIES);
        assert!(cache.full());
        cache.retain(&["USABC0000001".to_string()].into_iter().collect());
        assert!(!cache.full());
        let names: Vec<_> = (0..100).map(|n| format!("Composer {n}")).collect();
        cache.insert("USABC9999999", names.clone(), 2);
        assert_eq!(cache.get("USABC9999999", 2).unwrap(), names);
        for n in 0..ENTRIES {
            cache.insert(&format!("USDEF{n:07}"), vec!["x".repeat(9_000)], 2);
        }
        assert!(cache.full());
        assert!(cache.entries.len() < ENTRIES);
        assert!(cache.bytes <= BYTES as usize);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("composers.json");
        cache.write(&path).unwrap();
        assert!(path.metadata().unwrap().len() <= BYTES);
        assert_eq!(Cache::read(&path, 2).entries.len(), cache.entries.len());
    }

    #[test]
    fn disk_reads_discard_invalid_expired_future_and_oversized_entries() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("composers.json");
        std::fs::write(&path, serde_json::json!({
            "invalid":{"at":1,"composers":["Composer"]},
            "usabc1200001":{"at":1,"composers":["Composer"]},
            "USABC1200002":{"at":200,"composers":["Composer"]},
            "USABC1200003":{"at":1,"composers":[""]},
            "USABC1200004":{"at":1,"composers":["x".repeat(COMPOSER_BYTES)]}
        }).to_string()).unwrap();
        assert!(Cache::read(&path, 100).entries.is_empty());
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(BYTES + 1).unwrap();
        assert!(Cache::read(&path, 100).entries.is_empty());
    }
}
