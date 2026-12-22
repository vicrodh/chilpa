//! Bounded, atomic JSON persistence for output device profiles and the
//! output the user wants.

use crate::{Profile, Route};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::path::Path;

/// On-disk schema version written into `output-profiles.json`. Version 1
/// never shipped in a release and is read as empty: the settings are moved
/// to profiles again.
const FORMAT_VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
struct StoreFile {
    version: u32,
    /// The output the user wants, and its device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wanted: Option<Route>,
    #[serde(default)]
    profiles: Vec<Profile>,
    /// Whether the options the settings held were moved to profiles.
    #[serde(default)]
    migrated: bool,
    /// Whether the output is locked. Missing in a file kept before the lock
    /// moved here, which takes the settings' lock once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    locked: Option<bool>,
}

/// Default filename under Chilpa's configuration directory.
pub const FILE_NAME: &str = "output-profiles.json";

/// Maximum number of profiles retained before evicting the least recently used.
pub const DEFAULT_MAX_PROFILES: usize = 64;

/// Maximum file size in bytes read from or written to disk (256 KiB).
pub const DEFAULT_MAX_FILE_BYTES: usize = 256 * 1024;

/// In-memory and on-disk store of saved output profiles ordered most-recently-used first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileStore {
    profiles: Vec<Profile>,
    wanted: Option<Route>,
    migrated: bool,
    locked: Option<bool>,
    max_profiles: usize,
    max_file_bytes: usize,
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ProfileStore {
    /// Creates an empty store using [`DEFAULT_MAX_PROFILES`] and [`DEFAULT_MAX_FILE_BYTES`].
    pub fn new() -> Self {
        Self::with_limits(DEFAULT_MAX_PROFILES, DEFAULT_MAX_FILE_BYTES)
    }

    /// Creates an empty store with explicit profile count and file size caps.
    pub fn with_limits(max_profiles: usize, max_file_bytes: usize) -> Self {
        Self { profiles: Vec::new(), wanted: None, migrated: false, locked: None, max_profiles, max_file_bytes }
    }

    /// Loads profiles from `path` with default limits.
    ///
    /// Missing, unreadable, oversized, or corrupt files produce an empty store and never panic.
    pub fn load(path: &Path) -> Self {
        Self::load_with_limits(path, DEFAULT_MAX_PROFILES, DEFAULT_MAX_FILE_BYTES)
    }

    /// Loads profiles from `path` with explicit profile count and file size caps.
    pub fn load_with_limits(path: &Path, max_profiles: usize, max_file_bytes: usize) -> Self {
        let empty = || Self::with_limits(max_profiles, max_file_bytes);
        let Ok(file) = std::fs::File::open(path) else {
            return empty();
        };

        let read_cap = (max_file_bytes as u64).saturating_add(1);
        let mut bytes = Vec::new();
        if file.take(read_cap).read_to_end(&mut bytes).is_err() {
            return empty();
        }
        if bytes.len() > max_file_bytes {
            return empty();
        }

        let Ok(doc) = serde_json::from_slice::<StoreFile>(&bytes) else {
            return empty();
        };
        if doc.version != FORMAT_VERSION {
            return empty();
        }

        let mut seen = BTreeSet::new();
        let mut profiles = Vec::with_capacity(doc.profiles.len().min(max_profiles));
        for profile in doc.profiles {
            if profiles.len() >= max_profiles {
                break;
            }
            if !profile.is_valid() || !seen.insert(profile.device_key.clone()) {
                continue;
            }
            profiles.push(profile.sanitized());
        }

        let wanted = doc.wanted.filter(Route::is_valid);
        Self { profiles, wanted, migrated: doc.migrated, locked: doc.locked, max_profiles, max_file_bytes }
    }

    /// Writes profiles atomically via a temporary file beside `path` and rename.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let doc = StoreFile {
            version: FORMAT_VERSION,
            wanted: self.wanted.clone(),
            profiles: self.profiles.clone(),
            migrated: self.migrated,
            locked: self.locked,
        };
        let bytes = serde_json::to_vec_pretty(&doc)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if bytes.len() > self.max_file_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "output profiles exceed maximum file size",
            ));
        }

        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)?;

        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        // Closing the handle before persist ensures atomic replacement works on
        // Windows (MoveFileExW with MOVEFILE_REPLACE_EXISTING) as well as Unix.
        temporary
            .into_temp_path()
            .persist(path)
            .map_err(|error| error.error)?;
        Ok(())
    }

    /// Inserts or updates a profile and marks it most recently used, evicting LRU past the cap.
    pub fn remember(&mut self, profile: Profile) {
        if !profile.is_valid() || self.max_profiles == 0 {
            return;
        }
        let profile = profile.sanitized();
        self.profiles.retain(|entry| entry.device_key != profile.device_key);
        self.profiles.insert(0, profile);
        self.profiles.truncate(self.max_profiles);
    }

    /// Updates the options and output of `profile.device_key` where it
    /// stands in the order, keeping whether it was chosen, or adds it as the
    /// least recently used. Choosing an output moves its profile to the
    /// front (`remember`); changing an option of the device in use does
    /// not, so the order keeps saying which device was chosen last.
    pub fn keep_options(&mut self, profile: Profile) {
        if !profile.is_valid() || self.max_profiles == 0 {
            return;
        }
        let profile = profile.sanitized();
        if let Some(entry) = self.profiles.iter_mut().find(|entry| entry.device_key == profile.device_key) {
            entry.options = profile.options;
            entry.output_id = profile.output_id;
            return;
        }
        if self.profiles.len() >= self.max_profiles {
            self.profiles.pop();
        }
        self.profiles.push(profile);
    }

    /// Marks an existing profile as most recently used. Returns whether it existed.
    pub fn touch(&mut self, device_key: &str) -> bool {
        let Some(pos) = self.profiles.iter().position(|entry| entry.device_key == device_key) else {
            return false;
        };
        if pos > 0 {
            let entry = self.profiles.remove(pos);
            self.profiles.insert(0, entry);
        }
        true
    }

    /// Removes and returns the profile for `device_key`, if present.
    pub fn remove(&mut self, device_key: &str) -> Option<Profile> {
        let pos = self.profiles.iter().position(|entry| entry.device_key == device_key)?;
        Some(self.profiles.remove(pos))
    }

    /// The output a device is opened by from now on, where it stands in the
    /// order: a card that came back under another number.
    pub fn set_output(&mut self, device_key: &str, output_id: &str) {
        if let Some(entry) = self.profiles.iter_mut().find(|entry| entry.device_key == device_key) {
            entry.output_id = output_id.to_string();
        }
    }

    /// The output the user wants, and its device.
    pub fn wanted(&self) -> Option<&Route> {
        self.wanted.as_ref()
    }

    pub fn set_wanted(&mut self, wanted: Option<Route>) {
        self.wanted = wanted.filter(Route::is_valid);
    }

    /// Whether the options the settings held were moved to profiles.
    pub fn migrated(&self) -> bool {
        self.migrated
    }

    pub fn set_migrated(&mut self, migrated: bool) {
        self.migrated = migrated;
    }

    /// Whether the output is locked; `None` until it is kept here.
    pub fn locked(&self) -> Option<bool> {
        self.locked
    }

    pub fn set_locked(&mut self, locked: bool) {
        self.locked = Some(locked);
    }

    /// Looks up a profile by stable device key.
    pub fn get(&self, device_key: &str) -> Option<&Profile> {
        self.profiles.iter().find(|entry| entry.device_key == device_key)
    }

    /// Returns whether a profile exists for `device_key`.
    pub fn contains(&self, device_key: &str) -> bool {
        self.get(device_key).is_some()
    }

    /// Number of stored profiles.
    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    /// Returns whether the store holds no profiles.
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    /// Stored profiles ordered from most recently used to least recently used.
    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Route, OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_FORCE_RATE, OPTION_RESERVE};
    use std::collections::BTreeMap;

    fn sample_profile(idx: usize) -> Profile {
        Profile::new(
            format!("usb-dac-{idx}"),
            format!("pipewire:alsa_output.usb-dac-{idx}"),
            BTreeMap::new(),
        )
        .with_option(OPTION_EXCLUSIVE, "true")
    }

    #[test]
    fn round_trip_save_and_load_preserves_profiles_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);

        let mut store = ProfileStore::new();
        let first = Profile::new("dac-a", "alsa:hw:1,0", BTreeMap::new())
            .with_option(OPTION_EXCLUSIVE, "true")
            .with_option(OPTION_RESERVE, "true")
            .with_option(OPTION_DSD_MODE, "native");
        let second = Profile::new("dac-b", "pipewire:alsa_output.usb-b", BTreeMap::new())
            .with_option(OPTION_FORCE_RATE, "true");

        store.remember(first.clone());
        store.remember(second.clone());
        store.save(&file).unwrap();

        let loaded = ProfileStore::load(&file);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded.profiles(), &[second, first]);
        // Atomic save leaves only the destination file in the directory.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn corrupt_or_invalid_files_yield_empty_store_without_panicking() {
        let dir = tempfile::tempdir().unwrap();

        let corrupt = dir.path().join("corrupt.json");
        std::fs::write(&corrupt, b"{ not valid json !!!").unwrap();
        assert!(ProfileStore::load(&corrupt).is_empty());

        let invalid_utf8 = dir.path().join("bad-utf8.json");
        std::fs::write(&invalid_utf8, [0xff, 0xfe, 0x00]).unwrap();
        assert!(ProfileStore::load(&invalid_utf8).is_empty());

        let wrong_version = dir.path().join("future.json");
        std::fs::write(
            &wrong_version,
            r#"{"version": 99, "profiles": [{"device_key": "d", "output_id": "alsa:hw:0,0"}]}"#,
        )
        .unwrap();
        assert!(ProfileStore::load(&wrong_version).is_empty());

        let missing = dir.path().join("does-not-exist.json");
        assert!(ProfileStore::load(&missing).is_empty());
    }

    #[test]
    fn oversized_file_yields_empty_store() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);

        let mut payload = String::from(r#"{"version":2,"profiles":[],"pad":""#);
        while payload.len() <= DEFAULT_MAX_FILE_BYTES {
            payload.push_str("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        }
        payload.push_str(r#""}"#);
        std::fs::write(&file, payload).unwrap();

        assert!(ProfileStore::load(&file).is_empty());
    }

    #[test]
    fn cap_drops_least_recently_used_profiles() {
        let mut store = ProfileStore::new();
        for i in 0..DEFAULT_MAX_PROFILES {
            store.remember(sample_profile(i));
        }
        assert_eq!(store.len(), DEFAULT_MAX_PROFILES);

        // Refresh the oldest entry (0) so entry 1 becomes the least recently used.
        assert!(store.touch("usb-dac-0"));
        store.remember(sample_profile(DEFAULT_MAX_PROFILES));

        assert_eq!(store.len(), DEFAULT_MAX_PROFILES);
        assert!(store.contains("usb-dac-0"), "touched profile must survive eviction");
        assert!(store.contains(&format!("usb-dac-{DEFAULT_MAX_PROFILES}")));
        assert!(!store.contains("usb-dac-1"), "least recently used profile must be evicted");
    }

    #[test]
    fn an_option_changed_keeps_the_order_of_choices() {
        let mut store = ProfileStore::with_limits(2, DEFAULT_MAX_FILE_BYTES);
        store.remember(sample_profile(1));
        store.remember(sample_profile(2));
        let mut changed = sample_profile(1);
        changed.set_option(OPTION_EXCLUSIVE, "false");
        store.keep_options(changed);
        let order: Vec<&str> = store.profiles().iter().map(|p| p.device_key.as_str()).collect();
        assert_eq!(order, ["usb-dac-2", "usb-dac-1"], "an option change moved the device up");
        assert_eq!(store.get("usb-dac-1").unwrap().options.get(OPTION_EXCLUSIVE).map(String::as_str), Some("false"));
        // A device without a profile comes in last, in place of the oldest.
        store.keep_options(sample_profile(3));
        let order: Vec<&str> = store.profiles().iter().map(|p| p.device_key.as_str()).collect();
        assert_eq!(order, ["usb-dac-2", "usb-dac-3"]);
    }

    #[test]
    fn load_enforces_cap_and_strips_unknown_options() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);

        let json = r#"{
            "version": 2,
            "profiles": [
                {"device_key": "dac-1", "output_id": "alsa:hw:1,0", "options": {"audio.exclusive": "true", "audio.rogue": "1"}},
                {"device_key": "dac-2", "output_id": "alsa:hw:2,0", "options": {}},
                {"device_key": "dac-3", "output_id": "alsa:hw:3,0", "options": {}}
            ]
        }"#;
        std::fs::write(&file, json).unwrap();

        let loaded = ProfileStore::load_with_limits(&file, 2, DEFAULT_MAX_FILE_BYTES);
        assert_eq!(loaded.len(), 2);
        assert!(loaded.contains("dac-1"));
        assert!(loaded.contains("dac-2"));
        assert!(!loaded.contains("dac-3"));
        let dac1 = loaded.get("dac-1").unwrap();
        assert_eq!(dac1.options.len(), 1);
        assert_eq!(dac1.options.get(OPTION_EXCLUSIVE).map(String::as_str), Some("true"));
    }

    #[test]
    fn save_overwrites_existing_file_atomically_and_rejects_oversized_writes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);

        let mut first = ProfileStore::new();
        first.remember(sample_profile(1));
        first.save(&file).unwrap();

        let mut second = ProfileStore::new();
        second.remember(sample_profile(2));
        second.save(&file).unwrap();

        let loaded = ProfileStore::load(&file);
        assert_eq!(loaded.len(), 1);
        assert!(loaded.contains("usb-dac-2"));
        assert!(!loaded.contains("usb-dac-1"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        let mut tiny = ProfileStore::with_limits(8, 16);
        tiny.remember(sample_profile(3));
        assert!(tiny.save(&file).is_err());
        // A rejected save leaves the previous file intact.
        assert!(ProfileStore::load(&file).contains("usb-dac-2"));
    }
    #[test]
    fn the_wanted_output_and_the_chosen_marks_survive_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        let mut store = ProfileStore::new();
        let mut chosen = sample_profile(1);
        chosen.chosen = true;
        store.remember(chosen);
        store.keep_options(sample_profile(2));
        store.set_wanted(Some(Route::new("usb-dac-1", "pipewire:alsa_output.usb-dac-1")));
        store.set_migrated(true);
        store.save(&file).unwrap();
        let loaded = ProfileStore::load(&file);
        assert_eq!(loaded, store);
        assert!(loaded.get("usb-dac-1").unwrap().chosen);
        assert!(!loaded.get("usb-dac-2").unwrap().chosen, "an option change marked a device chosen");
        // An option change keeps the mark.
        let mut store = loaded;
        store.keep_options(sample_profile(1).with_option(OPTION_RESERVE, "true"));
        assert!(store.get("usb-dac-1").unwrap().chosen, "an option change lost the mark");
    }

    #[test]
    fn a_first_version_file_is_read_as_empty_and_not_migrated() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        let v1 = r#"{"version": 1, "profiles": [{"device_key": "d", "output_id": "alsa:hw:1,0"}], "fallen_from": "d"}"#;
        std::fs::write(&file, v1).unwrap();
        let loaded = ProfileStore::load(&file);
        assert!(loaded.is_empty() && loaded.wanted().is_none() && !loaded.migrated());
    }
}
