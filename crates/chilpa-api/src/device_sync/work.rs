//! I open device sessions only inside one requested background job.
mod playlist;
mod discovery;
pub(crate) use discovery::{discover, mounted_for};
pub(crate) use playlist::read_playlist;

use super::{
    catalog::{Pick, Profile, Root, Store},
    failure, selection, UiError,
};
use chilpa_sync::{transport::Transport, Action, Cancellation, Plan, State};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Destination {
    pub id: String,
    pub name: String,
    pub storage: String,
    pub available: String,
    pub capacity: String,
    pub writable: bool,
    #[serde(skip)]
    pub(crate) profiles: Vec<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct ChangeRow {
    pub action: String,
    /// The same, untranslated: `copy`, `update` or `remove`.
    pub change: &'static str,
    pub playlist: bool,
    /// `media`, `playlist` or `cover`.
    pub kind: String,
    /// `selected`, `unselected`, `duplicate` or `staged`.
    pub reason: String,
    pub reason_label: String,
    /// `this`, `other` or `foreign`.
    pub origin: String,
    pub origin_label: String,
    /// The approval a removal waits for: `managed`, `other` or `foreign`; empty for a copy.
    pub approval: String,
    /// The path is from the storage root, outside the sync folder.
    pub storage: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub size: String,
    pub path: String,
}
pub(crate) struct Ready {
    pub plan: Plan,
    pub profile: Profile,
    pub destination: String,
    pub tracks: usize,
    pub covers_missing: Vec<String>,
    /// Titles of selected tracks that stay off the device: no file at hand.
    pub left_out: Vec<String>,
    pub _episode_files: Option<tempfile::TempDir>,
    pub(super) songs: super::servers::Songs,
    pub sources: Arc<chilpa_device_sources::Sources>,
}

/// The local folder a sync to this destination writes into, or `None` for a
/// device that has no local path. `volume` is the resolved `volume:` destination.
pub(crate) fn local_target(root: &Root, destination: &str, volume: Option<&chilpa_devices::volumes::Volume>) -> Option<PathBuf> {
    if destination.starts_with("volume:") {
        let volume = volume?;
        return Some(volume.path.join(discovery::folder(root, Some(volume))));
    }
    match root {
        Root::Mounted { path } if destination == "mounted" => Some(path.clone()),
        _ => None,
    }
}

pub(crate) fn transport(root: &Root, destination: &str, create: bool, cancel: &Cancellation) -> Result<Box<dyn Transport>, UiError> {
    cancel.check().map_err(UiError::from)?;
    if destination.starts_with("volume:") {
        let volume = chilpa_devices::volumes::Volume::resolve(destination).map_err(UiError::from)?;
        let relative = discovery::folder(root, Some(&volume));
        let path = volume.folder(&relative, create).map_err(UiError::from)?;
        return volume_session(root, &path, &volume.path);
    }
    if destination == "mounted" {
        let Root::Mounted { path } = root else {
            return Err(failure(chilpa_i18n::mark("Choose the connected player and its storage first."), ""));
        };
        if !create && !path.join(".chilpa-sync/identity.json").is_file() {
            return Err(failure(chilpa_i18n::mark("The saved storage folder is unavailable. Reconnect its original memory."), ""));
        }
        return Ok(Box::new(chilpa_devices::transport::Mounted::open(path).map_err(UiError::from)?));
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        let invalid_connection = || failure(chilpa_i18n::mark("The USB connection changed. Refresh the device list."), "");
        let (location, volume) = destination.split_once('/').ok_or_else(invalid_connection)?;
        let location = location.parse().map_err(|_| invalid_connection())?;
        let volume = volume.parse().map_err(|_| invalid_connection())?;
        let folder = chilpa_sync::RelativePath::new(discovery::folder(root, None)).map_err(UiError::from)?;
        let device = chilpa_devices::transport::mtp::Mtp::open_cancellable(location, volume, folder, create, cancel);
        Ok(Box::new(device.map_err(UiError::from)?))
    }
    #[cfg(target_os = "android")]
    {
        let _ = (root, destination, create);
        Err(failure(chilpa_i18n::mark("USB host sync is available in the desktop application."), ""))
    }
}

/// The connected storage still carries this profile's marker.
pub(crate) fn matching(device: &mut dyn Transport, profile: &Profile, cancel: &Cancellation) -> Result<(), UiError> {
    let identity = chilpa_sync::inspect_target(device, cancel).map_err(UiError::from)?;
    if identity.as_ref().map(|t| t.id.as_str()) != Some(profile.target_id.as_str()) {
        return Err(failure(chilpa_i18n::mark("The selected storage changed or disconnected."), ""));
    }
    Ok(())
}

/// A sync folder on a card, opened with the card that holds it. A removal chosen in Device can
/// sit anywhere on the card, and the review, the sync and the recovery of an interrupted sync
/// all open this same session, so each one reaches it.
fn card_session(folder: &Path, card: &Path) -> Result<Box<dyn Transport>, UiError> {
    Ok(Box::new(chilpa_devices::transport::Mounted::open_in(folder, Some(card)).map_err(UiError::from)?))
}

/// A card profile reaches its whole card. A folder chosen by hand stays inside itself even when
/// it sits on a detected card, so its reads, removals and recovery keep the scope they have
/// through `mounted`.
fn volume_session(root: &Root, folder: &Path, card: &Path) -> Result<Box<dyn Transport>, UiError> {
    match root {
        Root::Mtp { .. } => card_session(folder, card),
        Root::Mounted { .. } => Ok(Box::new(chilpa_devices::transport::Mounted::open(folder).map_err(UiError::from)?)),
    }
}

fn checked_state(
    store: &Store,
    profile: &Profile,
    transport: &mut dyn Transport,
    cancel: &Cancellation,
) -> Result<State, UiError> {
    let target = chilpa_sync::inspect_target(transport, cancel).map_err(UiError::from)?;
    if target.as_ref().map(|t| t.id.as_str()) != Some(profile.target_id.as_str()) {
        return Err(failure(chilpa_i18n::mark("This storage does not match the saved profile. Choose its original memory or create a new profile."),""));
    }
    let mut state = State::open(&store.state_path(&profile.id)?).map_err(UiError::from)?;
    chilpa_sync::pair(&mut state, transport, &profile.name, cancel).map_err(UiError::from)?;
    Ok(state)
}
pub(crate) fn add(
    store: &Store,
    destination: &str,
    name: &str,
    folder: &str,
    cancel: &Cancellation,
) -> Result<Profile, UiError> {
    let name = super::catalog::label(name)?;
    let root = if destination == "mounted" {
        Root::Mounted {
            path: super::catalog::local_path(folder)?,
        }
    } else {
        chilpa_sync::RelativePath::new(folder.to_owned()).map_err(UiError::from)?;
        Root::Mtp {
            folder: folder.into(),
        }
    };
    let mut device = transport(&root, destination, true, cancel)?;
    let id = format!("{:032x}", rand::random::<u128>());
    let mut state = State::open(&store.state_path(&id)?).map_err(UiError::from)?;
    let target =
        chilpa_sync::pair(&mut state, device.as_mut(), &name, cancel).map_err(UiError::from)?;
    let profile = Profile {
        id,
        target_id: target.id,
        name,
        root,
        picks: Vec::new(),
        remove_unselected: false,
        revision: 0,
    };
    store.update(|catalog| {
        if catalog.profiles.len() >= super::catalog::MAX_PROFILES {
            return Err(failure(
                chilpa_i18n::mark("You can save at most 64 device storage profiles."),
                "",
            ));
        }
        if catalog
            .profiles
            .iter()
            .any(|p| p.target_id == profile.target_id)
        {
            return Err(failure(
                chilpa_i18n::mark("A profile already manages this device folder."),
                "",
            ));
        }
        catalog.profiles.push(profile.clone());
        Ok(())
    })?;
    store.remember_profile(&profile.id)?;
    Ok(profile)
}
pub(crate) fn save_selection(
    store: &Store,
    id: &str,
    picks: Vec<Pick>,
    remove_unselected: bool,
) -> Result<Profile, UiError> {
    if picks.len() > 512 {
        return Err(failure(
            chilpa_i18n::mark("Choose at most 512 playlists or queries for one storage."),
            "",
        ));
    }
    store.update(|catalog| {
        let profile = catalog
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| failure(chilpa_i18n::mark("Choose a saved device profile."), ""))?;
        if profile.picks != picks || profile.remove_unselected != remove_unselected {
            profile.picks = picks;
            profile.remove_unselected = remove_unselected;
            profile.revision = profile.revision.checked_add(1).ok_or_else(|| {
                failure(
                    chilpa_i18n::mark("The device profile revision is invalid."),
                    "",
                )
            })?;
        }
        Ok(profile.clone())
    })
}
/// The profile's history on this storage. An interrupted sync stops a review unless `recover`
/// asks to finish it first, in the session `device` the sync itself would open.
fn recovered(store: &Store, profile: &Profile, device: &mut dyn Transport, recover: bool, cancel: &Cancellation) -> Result<State, UiError> {
    let mut state = checked_state(store, profile, device, cancel)?;
    if state.interrupted().map_err(UiError::from)? {
        if !recover {
            let mut error = failure(
                chilpa_i18n::mark(
                    "An interrupted sync needs recovery before reviewing new changes.",
                ),
                "",
            );
            error.recovery = true;
            return Err(error);
        }
        // A recovery that stops leaves the sync interrupted, so Recover stays on offer.
        chilpa_sync::recover(&mut state, device, cancel).map_err(|error| {
            let mut error = UiError::from(error);
            error.recovery = state.interrupted().unwrap_or(true);
            error
        })?;
    }
    Ok(state)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare(
    store: &Store,
    library: &Path,
    access: &super::Access,
    folder: &Path,
    profile: Profile,
    destination: String,
    recover: bool,
    removals: Vec<chilpa_sync::Removal>,
    cancel: &Cancellation,
    progress: &Arc<Mutex<Option<chilpa_sync::ReviewProgress>>>,
) -> Result<Ready, UiError> {
    let mut report = |value| { if let Ok(mut slot) = progress.lock() { *slot = Some(value); } };
    report(chilpa_sync::ReviewProgress { stage:"selection", completed:0, total:profile.picks.len(), current_path:String::new(), selected_bytes:0 });
    let mut selection = if recover {
        None
    } else {
        Some(selection::resolve_with_progress(library, &profile.picks, cancel, &mut report)?)
    };
    let mut episode_files = if let Some(resolved) = &mut selection {
        super::episodes::resolve(&profile.picks, &mut resolved.inputs, cancel)?
    } else { None };
    report(chilpa_sync::ReviewProgress { stage:"connecting", completed:0, total:0, current_path:String::new(), selected_bytes:0 });
    cancel.check().map_err(UiError::from)?;
    let mut device = transport(&profile.root, &destination, false, cancel)?;
    device.set_cancellation(cancel);
    report(chilpa_sync::ReviewProgress { stage:"profile", completed:0, total:0, current_path:String::new(), selected_bytes:0 });
    let state = recovered(store, &profile, device.as_mut(), recover, cancel)?;
    let selection::Resolved { mut inputs, mut playlists, wants, mut left_out, songs } = match selection {
        Some(value) => value,
        None => selection::resolve_with_progress(library, &profile.picks, cancel, &mut report)?,
    };
    if recover { episode_files = super::episodes::resolve(&profile.picks, &mut inputs, cancel)?; }
    let sources = Arc::new(chilpa_device_sources::Sources::default());
    let instance = super::instance::load(&store.directory)?;
    // Podcast episodes were appended to the inputs after the selection, so they have no wants.
    let art = chilpa_device_sources::covers(&wants, cancel, &mut report, crate::covers::cover_derivative)?;
    let mut gone = None;
    let plan = loop {
        super::servers::measure(library, access, folder, &state, &songs, gone.as_ref(), &sources, &mut inputs, &mut left_out, cancel, &mut report)?;
        // A member that stays off this time is not in the list the device gets.
        let staying: std::collections::HashSet<&str> = left_out.iter().map(|track| track.key.as_str()).collect();
        for playlist in &mut playlists { playlist.tracks.retain(|key| !staying.contains(key.as_str())); }
        let kept: Vec<String> = left_out.iter().map(|track| track.key.clone()).collect();
        let request = chilpa_sync::Request { instance: &instance, inputs: &inputs, playlists: &playlists, covers: &art.covers,
            removals: &removals, kept: &kept, remove_unselected: profile.remove_unselected,
            render: Some(sources.clone()) };
        let plan = chilpa_sync::review(&state, device.as_mut(), &request, cancel, &mut report).map_err(UiError::from)?;
        // A song a past sync copied is not there any more: only now is its server asked for it.
        let unasked = sources.unasked(&plan.remote_recipes());
        if unasked.is_empty() || gone.is_some() { break plan; }
        gone = Some(unasked);
    };
    Ok(Ready {
        plan,
        profile,
        destination,
        tracks: inputs.len(),
        covers_missing: art.missing,
        left_out: left_out.into_iter().map(|track| track.title).collect(),
        _episode_files: episode_files,
        songs,
        sources,
    })
}
/// The songs of my servers come first, into a folder of this profile. It goes
/// away when the sync succeeds; after one that did not, the next sync finds
/// there what had arrived.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    store: &Store,
    library: &Path,
    access: &super::Access,
    folder: &Path,
    ready: Ready,
    approvals: chilpa_sync::Approvals,
    verify_copies: bool,
    cancel: &Cancellation,
    progress: &Arc<Mutex<Option<chilpa_sync::Progress>>>,
    fetching: &Arc<Mutex<Option<chilpa_sync::ReviewProgress>>>,
) -> Result<chilpa_sync::Synced, UiError> {
    let current = store
        .read()?
        .profiles
        .into_iter()
        .find(|p| p.id == ready.profile.id)
        .ok_or_else(|| {
            failure(
                chilpa_i18n::mark("The device profile changed. Review it again."),
                "",
            )
        })?;
    if current.revision != ready.profile.revision {
        return Err(failure(
            chilpa_i18n::mark("The device profile changed. Review it again."),
            "",
        ));
    }
    super::servers::bring(library, access, &ready.songs, &ready.sources, &ready.plan.remote_recipes(), folder, cancel,
        &mut |value| { if let Ok(mut slot) = fetching.lock() { *slot = Some(value); } })?;
    let mut device = transport(&current.root, &ready.destination, false, cancel)?;
    let mut state = checked_state(store, &current, device.as_mut(), cancel)?;
    let result = chilpa_sync::synchronize_with_approvals(
        &mut state,
        device.as_mut(),
        &ready.plan,
        ready.plan.id(),
        approvals,
        verify_copies,
        cancel,
        &mut |value| {
            if let Ok(mut slot) = progress.lock() {
                *slot = Some(value);
            }
        },
    );
    let synced = result.map_err(|error| {
        let mut error = UiError::from(error);
        error.recovery = state.interrupted().unwrap_or(false);
        error
    })?;
    // A song that was skipped is tried again next time, from what already arrived.
    if synced.skipped.is_empty() { chilpa_device_sources::clear(folder); }
    Ok(synced)
}
pub(crate) fn rows(plan: &Plan) -> Vec<ChangeRow> {
    use chilpa_sync::{Approval, AssetKind, Origin, Reason};
    plan.actions().iter().map(|action| {
        let (path, size, info, label, approval) = match action {
            Action::Copy { path, bytes, replaces, info } => (path, *bytes, info, if *replaces { chilpa_i18n::mark("Update") } else { chilpa_i18n::mark("Copy") }, ""),
            Action::Remove { path, bytes, info } => (path, *bytes, info, chilpa_i18n::mark("Remove"),
                match info.approval { Approval::Managed => "managed", Approval::Other => "other", Approval::Foreign => "foreign" }),
        };
        let (origin, name) = match &info.origin { Origin::This => ("this", ""), Origin::Other(id) => ("other", plan.instance_name(id).unwrap_or("")), Origin::Foreign => ("foreign", "") };
        let (reason, reason_label) = match info.reason {
            Reason::Selected => ("selected", String::new()),
            Reason::Unselected => ("unselected", chilpa_i18n::t("No longer selected")),
            Reason::Duplicate => ("duplicate", chilpa_i18n::t("Duplicate")),
            Reason::Staged => ("staged", chilpa_i18n::t("Chosen in Device")),
        };
        ChangeRow {
            change: match action { Action::Copy { replaces: false, .. } => "copy", Action::Copy { .. } => "update", Action::Remove { .. } => "remove" },
            action: chilpa_i18n::t(label), playlist: info.kind == AssetKind::Playlist,
            kind: match info.kind { AssetKind::Media => "media", AssetKind::Playlist => "playlist", AssetKind::Cover => "cover" }.into(),
            reason: reason.into(), reason_label, origin: origin.into(), origin_label: super::origin_label(origin, name),
            approval: approval.into(), storage: info.storage, title: info.title.clone(), artist: info.artist.clone(), album: info.album.clone(),
            size: super::bytes(size), path: path.to_string(),
        }
    }).collect()
}
pub(crate) fn default_library() -> PathBuf {
    chilpa_library::Library::default_path()
}

#[cfg(test)]
mod local_target_tests {
    use super::*;
    use chilpa_devices::volumes::Volume;

    fn volume(path: &str) -> Volume {
        Volume { id: "volume:x".into(), name: "card".into(), path: path.into(), available: 0, capacity: 0, writable: true }
    }

    #[test]
    fn a_removable_volume_resolves_to_its_path_joined_with_the_profile_folder() {
        let root = Root::Mtp { folder: "Music/Sync".into() };
        let target = local_target(&root, "volume:x", Some(&volume("/media/card")));
        assert_eq!(target, Some(PathBuf::from("/media/card/Music/Sync")));
        assert_eq!(local_target(&root, "volume:x", None), None, "an unresolved volume has no path");
    }

    #[test]
    fn a_mounted_destination_resolves_to_its_folder_and_a_usb_device_to_none() {
        let mounted = Root::Mounted { path: "/mnt/player".into() };
        assert_eq!(local_target(&mounted, "mounted", None), Some(PathBuf::from("/mnt/player")));
        let usb = Root::Mtp { folder: "Music".into() };
        assert_eq!(local_target(&usb, "1/2", None), None);
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use chilpa_sync::{Approvals, RelativePath, Removal, Request};

    /// A removal chosen on the whole card stops after its journal row is written and before its
    /// first step. Recovery reaches it only through a session that reaches the card.
    #[test]
    fn recovery_reaches_a_removal_journaled_on_the_whole_card() {
        let (profiles, card) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let folder = card.path().join("Chilpa");
        std::fs::create_dir_all(card.path().join("Podcasts")).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(card.path().join("Podcasts/old.mp3"), b"outside").unwrap();
        let store = Store { directory: profiles.path().to_path_buf() };
        let cancel = Cancellation::default();
        let mut device = card_session(&folder, card.path()).unwrap();
        let mut state = State::open(&store.state_path(&"b".repeat(32)).unwrap()).unwrap();
        let target = chilpa_sync::pair(&mut state, device.as_mut(), "Card", &cancel).unwrap();
        let profile = Profile { id: "b".repeat(32), target_id: target.id, name: "Card".into(), root: Root::Mtp { folder: "Chilpa".into() },
            picks: Vec::new(), remove_unselected: false, revision: 0 };
        let instance = super::super::instance::load(profiles.path()).unwrap();
        let removals = [Removal { path: RelativePath::new("Podcasts/old.mp3").unwrap(), storage: true, size: 7, from_chilpa: false }];
        let request = Request { instance: &instance, inputs: &[], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
        let plan = chilpa_sync::review(&state, device.as_mut(), &request, &cancel, &mut |_| ()).unwrap();
        let (stop, foreign) = (Cancellation::default(), Approvals { foreign: true, ..Approvals::default() });
        let cut = chilpa_sync::synchronize_with_approvals(&mut state, device.as_mut(), &plan, plan.id(), foreign, false, &stop, &mut |_| stop.cancel());
        assert!(cut.is_err() && state.interrupted().unwrap());
        drop((state, device));
        let interrupted = || State::open(&store.state_path(&profile.id).unwrap()).unwrap().interrupted().unwrap();
        let mut alone: Box<dyn Transport> = Box::new(chilpa_devices::transport::Mounted::open(&folder).unwrap());
        let failed = recovered(&store, &profile, alone.as_mut(), true, &cancel).err().expect("a session inside the sync folder cannot reach the removal");
        assert!(failed.recovery, "the sync stays interrupted, so a failed recovery still offers Recover");
        drop(alone);
        assert!(interrupted());
        let mut device = card_session(&folder, card.path()).unwrap();
        let state = recovered(&store, &profile, device.as_mut(), true, &cancel).unwrap();
        assert!(!state.interrupted().unwrap());
        assert_eq!(std::fs::read(card.path().join("Podcasts/old.mp3")).unwrap(), b"outside", "a step that never ran keeps its file");
        assert_eq!(std::fs::read_dir(card.path().join("Podcasts")).unwrap().count(), 1, "no backup or stage is left behind");
    }
}

#[cfg(test)]
mod hand_picked_tests {
    use super::*;
    use crate::device_sync::inventory::{classify, Inventory, Snapshot};
    use chilpa_sync::{Approvals, RelativePath, Removal, Request};

    /// A folder chosen by hand that sits on a card, reached as that card: Device lists, stages and
    /// removes only inside the folder.
    #[test]
    fn a_folder_chosen_by_hand_on_a_card_lists_stages_and_removes_only_inside_itself() {
        let (profiles, card) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let folder = card.path().join("Chilpa");
        std::fs::create_dir_all(card.path().join("Podcasts")).unwrap();
        std::fs::create_dir_all(folder.join("Old")).unwrap();
        std::fs::write(card.path().join("Podcasts/old.mp3"), b"outside").unwrap();
        std::fs::write(folder.join("Old/a.mp3"), b"inside").unwrap();
        let store = Store { directory: profiles.path().to_path_buf() };
        let cancel = Cancellation::default();
        let mut device = volume_session(&Root::Mounted { path: folder.clone() }, &folder, card.path()).unwrap();
        let mut state = State::open(&store.state_path(&"b".repeat(32)).unwrap()).unwrap();
        chilpa_sync::pair(&mut state, device.as_mut(), "Folder", &cancel).unwrap();
        let instance = super::super::instance::load(profiles.path()).unwrap();
        let walk = chilpa_sync::walk_storage(device.as_mut(), &cancel).unwrap();
        let items = classify(&walk, None, &[], &instance);
        let listed: Vec<_> = items.iter().map(|item| (item.full.clone(), item.storage)).collect();
        assert_eq!(listed, [("Old/a.mp3".to_owned(), false)], "Device lists the folder alone");
        let mut view = Inventory::new(Snapshot { items, space: Default::default(), covers: Default::default() }, "folder");
        view.toggle("file:0").unwrap();
        let staged: Vec<Removal> = view.checked().into_iter().map(|(removal, ..)| removal).collect();
        assert!(staged.iter().all(|removal| !removal.storage), "nothing outside the folder is staged");
        let outside = [Removal { path: RelativePath::new("Podcasts/old.mp3").unwrap(), storage: true, size: 7, from_chilpa: false }];
        let request = Request { instance: &instance, inputs: &[], playlists: &[], covers: &[], removals: &outside, kept: &[], remove_unselected: false, render: None };
        assert!(chilpa_sync::review(&state, device.as_mut(), &request, &cancel, &mut |_| ()).is_err(), "a removal outside the folder is refused");
        let request = Request { removals: &staged, ..request };
        let plan = chilpa_sync::review(&state, device.as_mut(), &request, &cancel, &mut |_| ()).unwrap();
        let foreign = Approvals { foreign: true, ..Approvals::default() };
        chilpa_sync::synchronize_with_approvals(&mut state, device.as_mut(), &plan, plan.id(), foreign, false, &cancel, &mut |_| ()).unwrap();
        assert!(!folder.join("Old/a.mp3").exists());
        assert_eq!(std::fs::read(card.path().join("Podcasts/old.mp3")).unwrap(), b"outside", "the file outside the folder stays");
    }
}
