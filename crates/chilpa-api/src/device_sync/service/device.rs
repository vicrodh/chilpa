//! I read the paired storage for the Device view and keep the removals the person chose until a
//! review lists them. Nothing here removes a file.
use super::{Outcome, Service, UiError};
use crate::device_sync::{catalog::Root, failure, inventory::{self, Class, Inventory}};
use serde_json::json;
use std::collections::{BTreeSet, HashMap, HashSet};

pub(crate) struct Staged { pub removal: chilpa_sync::Removal, pub title: String, pub class: Class, pub instance: String }

/// The drawing for a connected destination, by how Chilpa reaches it.
pub(crate) fn destination_kind(destination: &str) -> &'static str {
    if destination == "mounted" { "folder" } else if destination.starts_with("volume:") { "card" } else { "player" }
}

/// The drawing a profile gets, in the profile list and in Device alike: a folder chosen by hand
/// is a folder wherever it sits; any other profile draws as how Chilpa reaches it, and a player
/// while it is disconnected.
pub(crate) fn device_kind(destination: &str, root: &Root) -> &'static str {
    match root {
        Root::Mounted { .. } => "folder",
        Root::Mtp { .. } if destination.is_empty() => "player",
        Root::Mtp { .. } => destination_kind(destination),
    }
}

impl Service {
    /// Drops the staged removals and the snapshot, whose checks go with it: after a sync lands
    /// they describe a storage that changed, and after a profile change, another storage.
    pub(super) fn forget_device(&mut self) {
        self.staged.clear();
        self.inventory = None;
        self.device_error = None;
        self.picture_error = None;
    }
    pub(super) fn staged_removals(&self) -> Vec<chilpa_sync::Removal> { self.staged.iter().map(|staged| staged.removal.clone()).collect() }
    pub(in crate::device_sync) fn device_kind(&self) -> &'static str {
        self.profile().map_or("player", |profile| device_kind(&self.status.destination, &profile.root))
    }
    /// I list the whole storage behind the selected profile once; nothing refreshes it by itself.
    pub fn read_device(&mut self) -> Result<(), UiError> {
        self.idle()?;
        let profile = self.profile().cloned().ok_or_else(|| failure(chilpa_i18n::mark("Choose a saved device profile."), ""))?;
        if !self.selected_storage_matches() { return Err(failure(chilpa_i18n::mark("Connect the storage paired with this profile."), "")); }
        let destination = self.status.destination.clone();
        let kind = device_kind(&destination, &profile.root);
        let previous = self.status.clone();
        self.inventory = None;
        self.device_error = None;
        self.launch("reading", move |store, library, cancel| {
            let result = inventory::read(&store, &library, &profile, &destination, &cancel).map(|snapshot| Inventory::new(snapshot, kind));
            Ok(Outcome::Inventory(result))
        })?;
        self.device_previous = Some(previous);
        self.revision += 1;
        Ok(())
    }
    /// A read that ends after the view left is dropped; a cancelled one says so and keeps nothing,
    /// even when its walk had finished, which also keeps the screen from asking again on its own.
    /// Staged means checked: the new listing checks the files still staged for removal.
    pub(super) fn finish_reading(&mut self, result: Result<Inventory, UiError>) {
        if let Some(previous) = self.device_previous.take() { self.status = previous; }
        match result {
            _ if !self.view_loaded => (),
            _ if self.cancel.check().is_err() => self.device_error = Some(failure(chilpa_i18n::mark("Reading the player was cancelled."), "")),
            Ok(mut inventory) => {
                let staged: BTreeSet<_> = self.staged.iter().map(|staged| (staged.removal.storage, &staged.removal.path)).collect();
                inventory.check_staged(&staged);
                self.inventory = Some(inventory);
            }
            Err(error) => self.device_error = Some(error),
        }
    }
    /// Files a review found already removed, by an earlier sync that was cut or failed, leave
    /// Changes and their checks, so staging again does not bring them back.
    pub(super) fn forget_removed(&mut self, removed: &[(bool, chilpa_sync::RelativePath)]) {
        if removed.is_empty() { return; }
        let removed: BTreeSet<(bool, &chilpa_sync::RelativePath)> = removed.iter().map(|(storage, path)| (*storage, path)).collect();
        self.staged.retain(|staged| !removed.contains(&(staged.removal.storage, &staged.removal.path)));
        if let Some(inventory) = &mut self.inventory { inventory.uncheck_removed(&removed); }
    }
    /// Cancels a read in progress and drops the snapshot; staged removals stay for Changes.
    pub(super) fn release_device(&mut self) {
        if self.device_previous.is_some() { self.cancel.cancel(); }
        self.inventory = None;
        self.device_error = None;
    }
    pub fn device_view(&mut self, view: &str) -> Result<(), UiError> {
        if let Some(inventory) = &mut self.inventory { inventory.set_view(view)?; }
        self.revision += 1;
        Ok(())
    }
    pub fn device_origin(&mut self, origin: &str) -> Result<(), UiError> {
        if let Some(inventory) = &mut self.inventory { inventory.set_origin(origin)?; }
        self.revision += 1;
        Ok(())
    }
    pub fn device_search(&mut self, text: &str) {
        if let Some(inventory) = &mut self.inventory { inventory.filter(text); }
        self.revision += 1;
    }
    pub fn device_page(&mut self, page: usize) {
        if let Some(inventory) = &mut self.inventory { inventory.change_page(page); }
        self.revision += 1;
    }
    pub fn device_open(&mut self, id: &str) -> Result<(), UiError> {
        if let Some(inventory) = &mut self.inventory { inventory.open(id)?; }
        self.revision += 1;
        Ok(())
    }
    pub fn device_back(&mut self) {
        if let Some(inventory) = &mut self.inventory { inventory.back(); }
        self.revision += 1;
    }
    pub fn device_toggle(&mut self, id: &str) -> Result<(), UiError> {
        let inventory = self.inventory.as_mut().ok_or_else(|| failure(chilpa_i18n::mark("This album is no longer in the current view."), ""))?;
        inventory.toggle(id)?;
        self.revision += 1;
        Ok(())
    }
    /// Checked files wait in Changes until a review lists them, each with its own approval. The
    /// checks stay, so a refused or failed sync loses nothing. Over the limit nothing is staged.
    /// A file staged again from a newer listing takes what that listing says of it, so a file that
    /// changed on the player since it was staged can be reviewed.
    pub fn stage_device_removals(&mut self) -> Result<(), UiError> {
        self.idle()?;
        let Some(inventory) = &self.inventory else { return Ok(()) };
        let known: HashMap<(String, bool), usize> = self.staged.iter().enumerate()
            .map(|(at, staged)| ((staged.removal.path.to_string(), staged.removal.storage), at)).collect();
        let (mut seen, mut fresh, mut renewed) = (HashSet::new(), Vec::new(), Vec::new());
        for (removal, title, class, instance) in inventory.checked() {
            let key = (removal.path.to_string(), removal.storage);
            if !seen.insert(key.clone()) { continue; }
            let entry = Staged { removal, title, class, instance };
            match known.get(&key) {
                None => fresh.push(entry),
                Some(&at) => {
                    let staged = &self.staged[at];
                    if (staged.removal.size, staged.removal.from_chilpa, staged.class) != (entry.removal.size, entry.removal.from_chilpa, entry.class) {
                        renewed.push((at, entry));
                    }
                }
            }
        }
        if self.staged.len().saturating_add(fresh.len()) > chilpa_sync::MAX_ASSETS {
            return Err(failure(chilpa_i18n::mark("Choose at most 50,000 files to remove at once."), ""));
        }
        if fresh.is_empty() && renewed.is_empty() { return Ok(()); }
        for (at, entry) in renewed { self.staged[at] = entry; }
        self.staged.extend(fresh);
        self.invalidate();
        self.revision += 1;
        Ok(())
    }
    /// The checks go except those staged for removal (staged means checked, so Changes stays
    /// intact); the view and its page stay.
    pub fn clear_device_checks(&mut self) {
        let staged: BTreeSet<_> = self.staged.iter().map(|staged| (staged.removal.storage, &staged.removal.path)).collect();
        if let Some(inventory) = &mut self.inventory { inventory.clear_unstaged(&staged); }
        self.revision += 1;
    }
    /// Takes a removal back from Changes and unchecks its file, named by its scope (`storage` for
    /// a path from the storage root) and path. A running job keeps its list.
    pub fn unstage_device_removal(&mut self, path: &str, storage: bool) {
        if let Err(error) = self.idle() { self.show_error(error); return; }
        let before = self.staged.len();
        self.staged.retain(|staged| (staged.removal.storage, staged.removal.path.as_str()) != (storage, path));
        if let Some(inventory) = &mut self.inventory { inventory.uncheck(storage, path); }
        if self.staged.len() != before { self.invalidate(); }
        self.revision += 1;
    }
    /// Empties the removals in Changes and the checks behind them. A running job keeps its list.
    pub fn clear_staged_removals(&mut self) {
        if let Err(error) = self.idle() { self.show_error(error); return; }
        if let Some(inventory) = &mut self.inventory { inventory.clear_checked(); }
        if !self.staged.is_empty() {
            self.staged.clear();
            self.invalidate();
        }
        self.revision += 1;
    }
    pub fn device_json(&self) -> String {
        let mut document = self.inventory.as_ref().map(Inventory::document)
            .unwrap_or_else(|| json!({"loaded":false,"kind":self.device_kind(),"rows":[],"page":0,"pages":1,"total":0}));
        document["loading"] = json!(self.device_previous.is_some());
        document["error"] = json!(self.device_error);
        let bytes = self.staged.iter().map(|staged| staged.removal.size).fold(0u64, u64::saturating_add);
        let staged_keys: BTreeSet<_> = self.staged.iter().map(|staged| (staged.removal.storage, &staged.removal.path)).collect();
        document["unstaged_count"] = json!(self.inventory.as_ref().map_or(0, |inventory| inventory.unstaged_count(&staged_keys)));
        document["staged_count"] = json!(self.staged.len());
        document["staged_bytes"] = json!(crate::device_sync::bytes(bytes));
        document["staged"] = json!(self.staged.iter().take(200).map(|staged| json!({
            "path":staged.removal.path.as_str(),"storage":staged.removal.storage,"title":staged.title,"origin":staged.class.key(),
            "origin_label":crate::device_sync::origin_label(staged.class.key(), &staged.instance),"size":crate::device_sync::bytes(staged.removal.size)
        })).collect::<Vec<_>>());
        document.to_string()
    }
    /// The picture is decoded and re-encoded on a worker; the window never waits for it.
    pub fn set_device_picture(&mut self, source: &str) -> Result<(), UiError> {
        self.idle()?;
        let profile = self.status.profile.clone();
        if profile.is_empty() { return Err(failure(chilpa_i18n::mark("Choose a saved device profile."), "")); }
        let source = crate::device_sync::catalog::local_path(source).map_err(|_| failure(chilpa_i18n::mark("Choose a picture file."), ""))?;
        let previous = self.status.clone();
        self.picture_error = None;
        self.launch("picture", move |store, _, _| {
            // A picture that cannot be used is not a sync failure: the status stays as it was.
            let error = crate::device_sync::picture::save(&store, &profile, &source).err();
            Ok(Outcome::Pictured(previous, error))
        })
    }
    pub fn clear_device_picture(&mut self) -> Result<(), UiError> {
        self.idle()?;
        if self.status.profile.is_empty() { return Err(failure(chilpa_i18n::mark("Choose a saved device profile."), "")); }
        self.picture_error = None;
        crate::device_sync::picture::clear(&self.store, &self.status.profile)?;
        self.revision += 1;
        Ok(())
    }
    pub(in crate::device_sync) fn picture_error(&self) -> Option<&UiError> { self.picture_error.as_ref() }
    pub(in crate::device_sync) fn device_picture(&self) -> (String, u64) {
        crate::device_sync::picture::url(&self.store, &self.status.profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_sync::inventory::{Item, Kind, Snapshot, Space};
    use std::{collections::BTreeMap, path::Path, sync::mpsc::sync_channel};

    fn item(full: &str) -> Item {
        Item { full: full.into(), path: chilpa_sync::RelativePath::new(full).unwrap(), storage: false, size: 10, class: Class::Foreign,
            instance: String::new(), kind: Kind::Media, title: full.into(), artist: String::new(), album: String::new(), duplicate: false, key: None }
    }
    /// An open Device view over two foreign files, both checked.
    fn checked(directory: &Path) -> Service {
        let mut service = Service::new(directory.join("absent-library"), directory.join("profiles"));
        service.view_loaded = true;
        let mut inventory = Inventory::new(Snapshot { items: vec![item("Old/a.mp3"), item("Old/b.mp3")], space: Space::default(), covers: BTreeMap::new() }, "folder");
        inventory.set_view("folders").unwrap();
        inventory.toggle("folder:Old").unwrap();
        service.inventory = Some(inventory);
        service
    }
    fn finish(service: &mut Service, outcome: Result<Outcome, UiError>) {
        let (sender, receiver) = sync_channel(1);
        service.pending = Some(receiver);
        sender.send(outcome).unwrap();
        service.poll();
    }
    fn counts(service: &Service) -> (Option<u64>, Option<u64>) {
        let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        (device["staged_count"].as_u64(), device["checked_count"].as_u64())
    }

    #[test]
    fn clearing_device_checks_keeps_the_staged_files_checked_and_counts_the_rest() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        service.stage_device_removals().unwrap();
        service.unstage_device_removal("Old/b.mp3", false);
        service.inventory.as_mut().unwrap().toggle("folder:Old").unwrap();
        let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        assert_eq!((device["staged_count"].as_u64(), device["unstaged_count"].as_u64()), (Some(1), Some(1)));
        service.clear_device_checks();
        let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        assert_eq!((device["staged_count"].as_u64(), device["checked_count"].as_u64(), device["unstaged_count"].as_u64()), (Some(1), Some(1), Some(0)));
        assert_eq!(device["view"], "folders");
    }

    #[test]
    fn a_removal_taken_back_is_unchecked_and_clearing_empties_the_checks() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        service.stage_device_removals().unwrap();
        service.stage_device_removals().unwrap();
        assert_eq!(counts(&service), (Some(2), Some(2)), "staging twice lists each file once and keeps the checks");
        service.unstage_device_removal("Old/a.mp3", false);
        service.stage_device_removals().unwrap();
        assert_eq!(counts(&service), (Some(1), Some(1)), "a removal taken back does not return with the next staging");
        service.clear_staged_removals();
        assert_eq!(counts(&service), (Some(0), Some(0)));
    }

    #[test]
    fn taking_back_a_removal_leaves_the_same_path_in_the_other_scope_staged() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = Service::new(directory.path().join("absent-library"), directory.path().join("profiles"));
        service.view_loaded = true;
        let inside = Item { full: "Chilpa/Podcasts/a.mp3".into(), ..item("Podcasts/a.mp3") };
        let outside = Item { storage: true, ..item("Podcasts/a.mp3") };
        let mut inventory = Inventory::new(Snapshot { items: vec![inside, outside], space: Space::default(), covers: BTreeMap::new() }, "card");
        inventory.toggle("file:0").unwrap();
        inventory.toggle("file:1").unwrap();
        service.inventory = Some(inventory);
        service.stage_device_removals().unwrap();
        assert_eq!(counts(&service), (Some(2), Some(2)));
        service.unstage_device_removal("Podcasts/a.mp3", false);
        assert_eq!(counts(&service), (Some(1), Some(1)), "the file outside the sync folder stays staged and checked");
        let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        assert_eq!(device["staged"][0]["storage"], true);
    }

    #[test]
    fn a_running_job_keeps_the_staged_list() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        service.stage_device_removals().unwrap();
        let (_sender, receiver) = sync_channel::<Result<Outcome, UiError>>(1);
        service.pending = Some(receiver);
        service.unstage_device_removal("Old/a.mp3", false);
        service.clear_staged_removals();
        assert!(service.stage_device_removals().is_err());
        assert_eq!(counts(&service), (Some(2), Some(2)));
        assert!(service.status.error.is_some(), "the person learns why nothing changed");
    }

    #[test]
    fn a_landed_sync_or_another_profile_drops_the_snapshot_and_the_staged_list_and_a_failed_sync_keeps_them() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        service.stage_device_removals().unwrap();
        finish(&mut service, Err(failure("The player is not responding.", "")));
        assert_eq!(counts(&service), (Some(2), Some(2)), "a failed sync loses nothing the person chose");
        finish(&mut service, Ok(Outcome::Applied(Default::default())));
        assert_eq!(counts(&service), (Some(0), None));
        let profile = crate::device_sync::Profile { id: "a".repeat(32), target_id: "b".repeat(32), name: "Card".into(),
            root: Root::Mtp { folder: "Chilpa".into() }, picks: vec![], remove_unselected: false, revision: 0 };
        for change in ["added", "selected"] {
            let mut service = checked(directory.path());
            service.stage_device_removals().unwrap();
            if change == "added" {
                finish(&mut service, Ok(Outcome::Added(profile.clone())));
            } else {
                service.catalog.profiles.push(profile.clone());
                service.select_profile(&profile.id).unwrap();
            }
            assert_eq!(counts(&service), (Some(0), None), "{change}");
        }
    }

    #[test]
    fn leaving_the_view_during_a_read_cancels_it_and_drops_the_review_it_would_restore() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = Service::new(directory.path().join("absent-library"), directory.path().join("profiles"));
        service.view_loaded = true;
        let mut previous = service.status.clone();
        (previous.phase, previous.plan) = ("review".into(), "token".into());
        service.device_previous = Some(previous);
        (service.status.phase, service.status.busy) = ("reading".into(), true);
        let (sender, receiver) = sync_channel(1);
        service.pending = Some(receiver);
        service.release_view();
        assert!(service.cancel.check().is_err());
        sender.send(Ok(Outcome::Inventory(Err(failure("Device sync was cancelled.", ""))))).unwrap();
        service.poll();
        assert_eq!((service.status.phase.as_str(), service.status.plan.as_str(), service.status.busy), ("idle", "", false));
        assert!(service.device_error.is_none() && service.inventory.is_none(), "a read that ends after the view left leaves nothing behind");
    }

    #[test]
    fn a_cancelled_read_says_so_and_keeps_nothing_even_when_its_walk_had_finished() {
        let directory = tempfile::tempdir().unwrap();
        for walked in [false, true] {
            let mut service = Service::new(directory.path().join("absent-library"), directory.path().join("profiles"));
            service.view_loaded = true;
            service.device_previous = Some(service.status.clone());
            service.cancel.cancel();
            let result = if walked {
                Ok(Inventory::new(Snapshot { items: vec![item("Old/a.mp3")], space: Space::default(), covers: BTreeMap::new() }, "folder"))
            } else { Err(failure("Device sync was cancelled.", "")) };
            finish(&mut service, Ok(Outcome::Inventory(result)));
            let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
            assert_eq!(device["error"]["message"], "Reading the player was cancelled.", "walked: {walked}");
            assert_eq!((device["loaded"].as_bool(), device["loading"].as_bool()), (Some(false), Some(false)), "walked: {walked}");
        }
    }

    /// A sync cut after it removed a staged file: the next review leaves that file out, and it
    /// leaves Changes and its check with it, so staging again does not bring it back.
    #[test]
    fn a_review_takes_a_file_already_removed_off_the_staged_list() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        service.stage_device_removals().unwrap();
        let folder = directory.path().join("player");
        std::fs::create_dir_all(folder.join("Old")).unwrap();
        std::fs::write(folder.join("Old/b.mp3"), [0u8; 10]).unwrap();
        let cancel = chilpa_sync::Cancellation::default();
        let mut device = chilpa_devices::transport::Mounted::open(&folder).unwrap();
        let mut state = chilpa_sync::State::open(&directory.path().join("sync.sqlite3")).unwrap();
        chilpa_sync::pair(&mut state, &mut device, "Player", &cancel).unwrap();
        let instance = crate::device_sync::instance::load(directory.path()).unwrap();
        let removals = service.staged_removals();
        let request = chilpa_sync::Request { instance: &instance, inputs: &[], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
        let plan = chilpa_sync::review(&state, &mut device, &request, &cancel, &mut |_| ()).unwrap();
        let profile = crate::device_sync::Profile { id: "a".repeat(32), target_id: "b".repeat(32), name: "Player".into(),
            root: Root::Mounted { path: folder.clone() }, picks: vec![], remove_unselected: false, revision: 0 };
        *service.review_result.lock().unwrap() = (true, Some(crate::device_sync::work::Ready { plan, profile: profile.clone(),
            destination: "mounted".into(), tracks: 0, covers_missing: Vec::new(), left_out: Vec::new(), _episode_files: None, songs: Default::default(), sources: Default::default() }));
        finish(&mut service, Ok(Outcome::Prepared(profile)));
        assert_eq!(service.status.phase, "review");
        assert_eq!(counts(&service), (Some(1), Some(1)), "the removed file left Changes and its check");
        service.stage_device_removals().unwrap();
        assert_eq!(counts(&service), (Some(1), Some(1)), "staging again does not bring it back");
    }

    /// A real review of the two staged files in a paired folder, finished as its worker finishes it.
    fn review(service: &mut Service, directory: &Path) {
        let folder = directory.join("player");
        std::fs::create_dir_all(folder.join("Old")).unwrap();
        for name in ["a", "b"] { std::fs::write(folder.join(format!("Old/{name}.mp3")), [0u8; 10]).unwrap(); }
        let cancel = chilpa_sync::Cancellation::default();
        let mut device = chilpa_devices::transport::Mounted::open(&folder).unwrap();
        let mut state = chilpa_sync::State::open(&directory.join("sync.sqlite3")).unwrap();
        chilpa_sync::pair(&mut state, &mut device, "Player", &cancel).unwrap();
        let instance = crate::device_sync::instance::load(directory).unwrap();
        let removals = service.staged_removals();
        let request = chilpa_sync::Request { instance: &instance, inputs: &[], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
        let plan = chilpa_sync::review(&state, &mut device, &request, &cancel, &mut |_| ()).unwrap();
        let profile = crate::device_sync::Profile { id: "a".repeat(32), target_id: "b".repeat(32), name: "Player".into(),
            root: Root::Mounted { path: folder }, picks: vec![], remove_unselected: false, revision: 0 };
        *service.review_result.lock().unwrap() = (true, Some(crate::device_sync::work::Ready { plan, profile: profile.clone(),
            destination: "mounted".into(), tracks: 0, covers_missing: Vec::new(), left_out: Vec::new(), _episode_files: None, songs: Default::default(), sources: Default::default() }));
        finish(service, Ok(Outcome::Prepared(profile)));
    }

    /// A ready, failed or cancelled review never holds the staged list: discarding it drops the
    /// review and its token and keeps the removals and their checks.
    #[test]
    fn discarding_a_review_drops_it_and_keeps_the_staged_removals() {
        for phase in ["review", "error", "cancelled"] {
            let directory = tempfile::tempdir().unwrap();
            let mut service = checked(directory.path());
            service.stage_device_removals().unwrap();
            review(&mut service, directory.path());
            assert_eq!(service.status.phase, "review");
            let token = service.status.plan.clone();
            assert!(!token.is_empty() && service.change_count() == 2);
            if phase != "review" {
                service.status.phase = phase.into();
                service.status.error = Some(failure("The device review needs attention before continuing.", "Old/a.mp3 changed after it was listed"));
            }
            let revision = service.revision();
            service.discard_review().unwrap();
            assert_eq!((service.status.phase.as_str(), service.status.plan.as_str(), service.change_count()), ("idle", "", 0), "{phase}");
            assert!(service.status.error.is_none(), "{phase}");
            assert!(service.revision() > revision, "{phase}: the window reads the change");
            assert_eq!(counts(&service), (Some(2), Some(2)), "{phase}: the staged removals and their checks stay");
            let refused = service.apply_with_approvals(&token, false, false, true, false).unwrap_err();
            assert_eq!(refused.message, "Review the device changes before syncing.", "{phase}: the old token syncs nothing");
        }
    }

    #[test]
    fn a_running_job_keeps_its_review() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        (service.status.phase, service.status.plan) = ("transferring".into(), "token".into());
        let (_sender, receiver) = sync_channel::<Result<Outcome, UiError>>(1);
        service.pending = Some(receiver);
        assert!(service.discard_review().is_err());
        assert_eq!((service.status.phase.as_str(), service.status.plan.as_str()), ("transferring", "token"));
    }

    /// A file that changed on the player after it was staged can be reviewed: staging it again from a
    /// newer listing takes its new size and drops the review of the old one. The same sizes keep it.
    #[test]
    fn staging_a_staged_file_again_takes_the_size_of_the_newer_listing() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        service.stage_device_removals().unwrap();
        service.status.plan = "token".into();
        service.stage_device_removals().unwrap();
        assert_eq!(service.status.plan, "token", "the same sizes keep the review");
        let mut newer = Inventory::new(Snapshot { items: vec![Item { size: 25, ..item("Old/a.mp3") }, item("Old/b.mp3")], space: Space::default(), covers: BTreeMap::new() }, "folder");
        newer.set_view("folders").unwrap();
        newer.toggle("folder:Old").unwrap();
        service.inventory = Some(newer);
        service.stage_device_removals().unwrap();
        assert_eq!(service.staged.iter().map(|staged| staged.removal.size).collect::<Vec<_>>(), [25, 10]);
        assert!(service.status.plan.is_empty(), "the review of the old size goes");
        assert_eq!(counts(&service), (Some(2), Some(2)));
    }

    /// Staged means checked: reading the player again checks the files still staged, each in its own
    /// scope, and not one taken back.
    #[test]
    fn reading_the_player_again_checks_the_staged_files() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        service.stage_device_removals().unwrap();
        service.unstage_device_removal("Old/b.mp3", false);
        service.device_previous = Some(service.status.clone());
        let items = vec![item("Old/a.mp3"), item("Old/b.mp3"), Item { storage: true, ..item("Old/a.mp3") }];
        let fresh = Inventory::new(Snapshot { items, space: Space::default(), covers: BTreeMap::new() }, "folder");
        finish(&mut service, Ok(Outcome::Inventory(Ok(fresh))));
        let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        assert_eq!((device["staged_count"].as_u64(), device["checked_count"].as_u64(), device["unstaged_count"].as_u64()), (Some(1), Some(1), Some(0)));
        let checked = service.inventory.as_ref().unwrap().checked();
        assert_eq!((checked[0].0.path.as_str(), checked[0].0.storage), ("Old/a.mp3", false), "the same path outside the sync folder stays unchecked");
    }

    #[test]
    fn staging_past_the_limit_stages_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = checked(directory.path());
        service.staged = (1..chilpa_sync::MAX_ASSETS).map(|index| Staged { removal: chilpa_sync::Removal {
            path: chilpa_sync::RelativePath::new(format!("Kept/{index}.mp3")).unwrap(), storage: false, size: 1, from_chilpa: false },
            title: String::new(), class: Class::Foreign, instance: String::new() }).collect();
        assert!(service.stage_device_removals().is_err());
        assert_eq!(service.staged.len(), chilpa_sync::MAX_ASSETS - 1);
    }

    #[test]
    fn a_profile_draws_as_how_chilpa_reaches_it() {
        let (player, folder) = (Root::Mtp { folder: "Chilpa".into() }, Root::Mounted { path: "/media/card/Chilpa".into() });
        assert_eq!([device_kind("1-2/65537", &folder), device_kind("volume:card", &folder), device_kind("volume:card", &player),
            device_kind("1-2/65537", &player), device_kind("mounted", &folder), device_kind("", &player), device_kind("", &folder)],
            ["folder", "folder", "card", "player", "folder", "player", "folder"]);
    }

    #[test]
    fn the_profile_list_and_device_draw_a_folder_chosen_by_hand_on_a_card_alike() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = Service::new(directory.path().join("absent-library"), directory.path().join("profiles"));
        let profile = crate::device_sync::Profile { id: "a".repeat(32), target_id: "b".repeat(32), name: "Card".into(),
            root: Root::Mounted { path: "/media/card/Chilpa".into() }, picks: vec![], remove_unselected: false, revision: 0 };
        service.destinations.push(crate::device_sync::work::Destination { id: "volume:card".into(), name: String::new(), storage: String::new(),
            available: String::new(), capacity: String::new(), writable: true, profiles: vec![profile.id.clone()] });
        (service.status.profile, service.status.destination) = (profile.id.clone(), "volume:card".into());
        service.catalog.profiles.push(profile);
        let catalog: serde_json::Value = serde_json::from_str(&service.catalog_json("")).unwrap();
        let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        assert_eq!([&catalog["profiles"][0]["kind"], &catalog["device_kind"], &device["kind"]], ["folder", "folder", "folder"]);
    }

    fn with_profile(directory: &Path) -> Service {
        let mut service = Service::new(directory.join("absent-library"), directory.join("profiles"));
        service.status.profile = "c".repeat(32);
        service
    }

    #[test]
    fn clearing_the_picture_waits_for_a_save_in_flight_and_needs_a_profile() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = with_profile(directory.path());
        let (_sender, receiver) = sync_channel(1);
        service.pending = Some(receiver);
        let target = crate::device_sync::picture::path(&service.store, &service.status.profile).unwrap();
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"kept").unwrap();
        assert!(service.clear_device_picture().is_err());
        assert!(target.exists(), "a clear during a save leaves the file for the save to replace");
        service.pending = None;
        service.status.profile.clear();
        assert_eq!(service.clear_device_picture().unwrap_err().message, "Choose a saved device profile.");
    }

    #[test]
    fn a_picture_that_cannot_be_used_is_not_a_sync_failure() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = with_profile(directory.path());
        (service.status.phase, service.status.plan) = ("review".into(), "token".into());
        let bad = directory.path().join("bad.png");
        std::fs::write(&bad, b"not a picture").unwrap();
        service.set_device_picture(bad.to_str().unwrap()).unwrap();
        while service.idle().is_err() { std::thread::sleep(std::time::Duration::from_millis(10)); }
        assert_eq!((service.status.phase.as_str(), service.status.plan.as_str(), service.status.busy), ("review", "token", false));
        assert!(service.status.error.is_none());
        assert!(service.picture_error().is_some());
    }
}
