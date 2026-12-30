//! I give one requested job the session; idle services hold no worker or transport.
use super::{browser::Browser, library};
use super::{
    catalog::{Catalog, Pick, Profile, Root, Store},
    failure,
    selection::{self, OptionRow},
    work::{self, ChangeRow, Destination, Ready},
    UiError,
};
use chilpa_sync::Cancellation;
mod browsing;
mod connections;
pub(super) mod device;
mod ending;
mod summary;
mod transfer;
pub(super) use transfer::transfer_text;
use serde::Serialize;
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        mpsc::{sync_channel, Receiver, TryRecvError},
        Arc, Mutex,
    },
};

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub phase: String,
    pub busy: bool,
    pub profile: String,
    pub destination: String,
    pub error: Option<UiError>,
    pub copies: usize,
    pub updates: usize,
    pub removals: usize,
    pub unchanged: usize,
    pub tracks: usize,
    pub remove_unselected: bool,
    pub required: String,
    pub plan: String,
    pub completed: usize,
    pub total: usize,
    pub current: String,
    pub transferred: String,
    pub metadata_review: bool,
    pub verifying: bool,
    pub review_stage: String,
    pub selected_bytes: String,
    pub adopted: usize,
    pub released: usize,
    pub covers: usize,
    pub kept_covers: usize,
    pub covers_missing: Vec<String>,
    /// Up to 20 titles of selected tracks that stay off the device, and how many there are.
    pub left_out: Vec<String>,
    pub left_out_count: usize,
    pub duplicates: usize,
    pub removals_managed: usize,
    pub removals_other: usize,
    pub removals_foreign: usize,
    pub kept_staged: usize,
    /// The job this status began with; a stopped job is named by it.
    pub job: String,
    pub copy_bytes: u64,
    pub removal_bytes: u64,
    pub available_after: u64,
    /// Bytes of the whole sync, done and to do; a copy read back counts twice.
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// Bytes a second and seconds to go; 0 and none until there is enough to say.
    pub speed: u64,
    pub seconds_left: Option<u64>,
    /// Tracks of this computer that leave because they are no longer selected, of those it has there.
    pub leaving: usize,
    pub leaving_of: usize,
    /// Up to 20 selected tracks over the storage's file size limit, and how many there are.
    pub too_large: Vec<String>,
    pub too_large_count: usize,
    /// What the last sync could not copy: up to 200 files, and how many there are.
    pub skipped: Vec<SkippedRow>,
    pub skipped_count: usize,
    pub written: u64,
    pub ejected: bool,
}
/// A file a sync went on without.
#[derive(Clone, Debug, Serialize)]
pub struct SkippedRow {
    pub title: String,
    pub reason: String,
    pub detail: String,
    pub path: String,
}
enum Outcome {
    Refreshed(
        Catalog,
        Vec<Destination>,
        Vec<OptionRow>,
        library::Labels,
        Option<UiError>,
    ),
    Added(Profile),
    Forgotten(String, Catalog, Option<UiError>),
    Connections(Vec<Destination>, Option<UiError>, Status),
    Reopened(Vec<OptionRow>, library::Labels, Vec<Destination>, Option<UiError>, Status),
    Browsed(Result<Browser, UiError>),
    Inventory(Result<crate::device_sync::inventory::Inventory, UiError>),
    PlaylistRead(Option<UiError>),
    Saved(Profile),
    Selected(Vec<OptionRow>),
    Prepared(Profile),
    Applied(chilpa_sync::Synced),
    /// The storage that was ejected, or why it was not.
    Ejected(Status, String, Option<UiError>),
    Pictured(Status, Option<UiError>),
}
pub struct Service {
    store: Store,
    library: PathBuf,
    catalog: Catalog,
    destinations: Vec<Destination>,
    options: Vec<OptionRow>,
    available_options: Vec<OptionRow>,
    rows: Vec<ChangeRow>,
    /// The one kind of change the list shows, or none for all.
    shown: Option<&'static str>,
    transfer: transfer::Transfer,
    status: Status,
    ready: Option<Ready>,
    review_result: Arc<Mutex<(bool, Option<Ready>)>>,
    pending: Option<Receiver<Result<Outcome, UiError>>>,
    cancel: Cancellation,
    progress: Arc<Mutex<Option<chilpa_sync::Progress>>>,
    review_progress: Arc<Mutex<Option<chilpa_sync::ReviewProgress>>>,
    revision: u64,
    view_loaded: bool,
    drafts: super::drafts::Drafts,
    incoming_ids: VecDeque<Vec<i64>>,
    /// A playlist's key asked for from its menu, checked once the options are read.
    incoming_playlist: Option<String>,
    labels: library::Labels,
    browser: Option<Browser>,
    browse_previous: Option<Status>,
    browse_source: String,
    browse_title: String,
    browser_error: Option<UiError>,
    reading_playlist: bool,
    playlist_result: Arc<Mutex<Option<Browser>>>,
    inventory: Option<crate::device_sync::inventory::Inventory>,
    device_previous: Option<Status>,
    device_error: Option<UiError>,
    picture_error: Option<UiError>,
    staged: Vec<device::Staged>,
    access: super::Access,
}
impl Default for Service {
    fn default() -> Self {
        Self::new(
            work::default_library(),
            chilpa_dirs::data().join("device-sync"),
        )
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.cancel.cancel();
        let mut result = self.review_result.lock().unwrap_or_else(|e| e.into_inner());
        *result = (false, None);
    }
}
impl Service {
    pub fn new(library: PathBuf, directory: PathBuf) -> Self {
        Self {
            store: Store { directory },
            library,
            catalog: Catalog::default(),
            destinations: Vec::new(),
            options: Vec::new(),
            available_options: Vec::new(),
            rows: Vec::new(),
            shown: None,
            transfer: Default::default(),
            status: Status {
                phase: "idle".into(),
                ..Default::default()
            },
            ready: None,
            review_result: Arc::new(Mutex::new((false, None))),
            pending: None,
            cancel: Cancellation::default(),
            progress: Arc::new(Mutex::new(None)),
            review_progress: Arc::new(Mutex::new(None)),
            revision: 0,
            view_loaded: false,
            drafts: Default::default(),
            incoming_ids: VecDeque::new(),
            incoming_playlist: None,
            labels: library::Labels::new(),
            browser: None,
            browse_previous: None,
            browse_source: String::new(),
            browse_title: String::new(),
            browser_error: None,
            reading_playlist: false,
            playlist_result: Arc::new(Mutex::new(None)),
            inventory: None,
            device_previous: None,
            device_error: None,
            picture_error: None,
            staged: Vec::new(),
            access: super::Access::default(),
        }
    }
    pub fn status(&self) -> &Status {
        &self.status
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn destinations(&self) -> &[Destination] {
        &self.destinations
    }
    pub fn options(&self) -> &[OptionRow] {
        &self.options
    }
    pub fn profiles(&self) -> &[Profile] {
        &self.catalog.profiles
    }
    /// Whether this view read the saved profiles yet: before that, no profile is not a first run.
    pub(crate) fn view_loaded(&self) -> bool {
        self.view_loaded
    }
    pub fn profile(&self) -> Option<&Profile> {
        self.catalog
            .profiles
            .iter()
            .find(|p| p.id == self.status.profile)
    }
    /// The changes of the kind in view.
    fn changes_shown(&self) -> impl Iterator<Item = &ChangeRow> {
        self.rows.iter().filter(|row| self.shown.is_none_or(|kind| row.change == kind))
    }
    pub fn change_page(&self, offset: usize, limit: usize) -> Vec<&ChangeRow> {
        self.changes_shown().skip(offset).take(limit.min(200)).collect()
    }
    /// How many changes the list shows; `change_count` is all of them.
    pub fn shown_count(&self) -> usize { self.changes_shown().count() }
    pub fn shown_changes(&self) -> &'static str { self.shown.unwrap_or("") }
    /// Shows one kind of change, or all again when that kind is already the one shown.
    pub fn show_changes(&mut self, kind: &str) {
        let kind = ["copy", "update", "remove"].into_iter().find(|known| *known == kind);
        self.shown = kind.filter(|_| kind != self.shown);
        self.revision += 1;
    }
    pub fn change_count(&self) -> usize {
        self.rows.len()
    }
    fn idle(&mut self) -> Result<(), UiError> {
        self.poll();
        if self.pending.is_some() {
            Err(failure(
                chilpa_i18n::mark("A device operation is still running."),
                "",
            ))
        } else {
            Ok(())
        }
    }
    fn invalidate(&mut self) {
        self.close_browser();
        self.ready = None;
        self.rows.clear();
        self.shown = None;
        self.status.plan.clear();
        self.status.phase = "idle".into();
        self.status.error = None;
        self.status.copies = 0;
        self.status.updates = 0;
        self.status.removals = 0;
        self.status.unchanged = 0;
        self.status.tracks = 0;
        self.status.required.clear();
        self.status.metadata_review = false;
        self.status.verifying = false;
        self.status.forget_review();
    }
    fn launch(
        &mut self,
        phase: &str,
        job: impl FnOnce(Store, PathBuf, Cancellation) -> Result<Outcome, UiError> + Send + 'static,
    ) -> Result<(), UiError> {
        if self.pending.is_some() { return Err(failure(chilpa_i18n::mark("A device operation is still running."), "")); }
        self.cancel = Cancellation::default();
        self.status.phase = phase.into();
        self.status.job = phase.into();
        self.status.busy = true;
        self.status.error = None;
        self.status.completed = 0;
        self.status.total = 0;
        self.status.current.clear();
        self.status.review_stage.clear();
        self.status.selected_bytes.clear();
        if let Ok(mut slot) = self.review_progress.lock() { *slot = None; }
        self.status.transferred.clear();
        self.start_transfer();
        if let Ok(mut slot) = self.progress.lock() {
            *slot = None;
        }
        let (store, library, cancel) = (
            self.store.clone(),
            self.library.clone(),
            self.cancel.clone(),
        );
        let (sender, receiver) = sync_channel(1);
        std::thread::Builder::new()
            .name("chilpa-device-sync".into())
            .spawn(move || {
                let _ = sender.send(job(store, library, cancel));
            })
            .map_err(|e| {
                self.status.busy = false;
                failure(chilpa_i18n::mark("I could not start the device task."), e)
            })?;
        self.pending = Some(receiver);
        Ok(())
    }
    /// I restore the surface on demand while keeping a completed task's summary.
    pub fn open_view(&mut self) -> Result<(), UiError> {
        self.review_result.lock().unwrap_or_else(|e| e.into_inner()).0 = true;
        self.poll();
        if self.pending.is_some() {
            return Ok(());
        }
        if !self.incoming_ids.is_empty() || self.incoming_playlist.is_some() {
            return self.refresh();
        }
        if self.view_loaded {
            return Ok(());
        }
        if self.catalog.profiles.is_empty() {
            return self.refresh();
        }
        let previous = self.status.clone();
        let catalog = self.catalog.clone();
        self.launch("loading", move |_, library, cancel| {
            let options = selection::options(&library)?;
            let labels = library::labels(&library, &catalog, &cancel)?;
            cancel.check().map_err(UiError::from)?;
            let (destinations, error) = work::discover(&catalog, &cancel);
            Ok(Outcome::Reopened(options, labels, destinations, error, previous))
        })
    }
    pub fn refresh(&mut self) -> Result<(), UiError> {
        self.idle()?;
        self.invalidate();
        self.launch("discovering", |store, library, cancel| rediscover(&store, &library, &cancel))
    }
    /// I ask the desktop service that holds the player to let it go, wait for its USB node and look again.
    pub fn release_player(&mut self) -> Result<(), UiError> {
        let Some(held) = self.status.error.as_ref().and_then(|error| error.release.clone()) else { return Ok(()) };
        self.idle()?;
        self.invalidate();
        self.launch("releasing", move |store, library, cancel| {
            let started = std::time::Instant::now();
            let holders = chilpa_devices::holder::find(&held.node);
            if still_held(&held, &holders) {
                eprintln!("devices: releasing {:?} from {}", held.holder, held.node.display());
                chilpa_devices::holder::release(&held.holder)
                    .map_err(|error| failure(chilpa_i18n::mark("Chilpa could not release the player."), error))?;
                chilpa_devices::holder::wait_free(&held.node, std::time::Duration::from_secs(10), &cancel).map_err(release_timeout)?;
                eprintln!("devices: {:?} let {} go in {} ms", held.holder, held.node.display(), started.elapsed().as_millis());
            } else {
                eprintln!("devices: {} has no {:?} holder any more, looking again", held.node.display(), held.holder);
            }
            rediscover(&store, &library, &cancel)
        })
    }
    /// I refresh connection metadata only; Library rows and the current selection stay resident.
    pub fn connections_changed(&mut self) -> Result<(), UiError> {
        self.idle()?;
        let previous = self.status.clone();
        let catalog = self.catalog.clone();
        self.launch("reconnecting", move |_, _, cancel| {
            let (destinations, error) = work::discover(&catalog, &cancel);
            Ok(Outcome::Connections(destinations, error, previous))
        })
    }
    /// I load saved profiles and selections without claiming a USB interface.
    pub fn load(&mut self) -> Result<(), UiError> {
        self.idle()?;
        self.invalidate();
        self.launch("loading", |store, library, cancel| {
            let catalog = store.read()?;
            let options = if library.is_file() {
                selection::options(&library)?
            } else {
                Vec::new()
            };
            let labels = library::labels(&library, &catalog, &cancel)?;
            let destination = work::mounted_for(&catalog);
            Ok(Outcome::Refreshed(
                catalog,
                vec![destination],
                options,
                labels,
                None,
            ))
        })
    }
    pub fn select_profile(&mut self, id: &str) -> Result<(), UiError> {
        self.idle()?;
        if id == self.status.profile {
            return Ok(());
        }
        if !self.catalog.profiles.iter().any(|p| p.id == id) {
            return Err(failure(
                chilpa_i18n::mark("Choose a saved device profile."),
                "",
            ));
        }
        self.store.remember_profile(id)?;
        self.invalidate();
        self.forget_device();
        self.status.profile = id.into();
        self.align_options();
        self.revision += 1;
        Ok(())
    }
    pub fn select_destination(&mut self, id: &str) -> Result<(), UiError> {
        self.idle()?;
        if id == self.status.destination {
            return Ok(());
        }
        if !self.destinations.iter().any(|d| d.id == id && d.writable) {
            return Err(failure(
                chilpa_i18n::mark("Choose an available writable storage."),
                "",
            ));
        }
        // A held player is not one of the storages to choose from: its Release stays offered.
        let held = self.status.error.take().filter(|error| error.release.is_some());
        self.invalidate();
        self.status.error = held;
        self.status.destination = id.into();
        self.revision += 1;
        Ok(())
    }
    pub fn add_profile(&mut self, name: &str, folder: &str) -> Result<(), UiError> {
        let (destination, name, folder) = (
            self.status.destination.clone(),
            name.to_owned(),
            folder.to_owned(),
        );
        if destination.is_empty() {
            return Err(failure(
                chilpa_i18n::mark("Choose the connected player and its storage first."),
                "",
            ));
        }
        self.idle()?;
        self.invalidate();
        self.launch("pairing", move |store, _, cancel| {
            Ok(Outcome::Added(work::add(
                &store,
                &destination,
                &name,
                &folder,
                &cancel,
            )?))
        })
    }
    pub fn forget_profile(&mut self, id: &str) -> Result<(), UiError> {
        self.idle()?;
        if !self.catalog.profiles.iter().any(|profile| profile.id == id) {
            return Err(failure(chilpa_i18n::mark("Choose a saved device profile."), ""));
        }
        self.invalidate();
        let id = id.to_owned();
        self.launch("forgetting", move |store, _, _| {
            let (catalog, notice) = store.forget(&id)?;
            chilpa_device_sources::forget(&super::servers::folder(&id));
            Ok(Outcome::Forgotten(id, catalog, notice))
        })
    }
    pub fn toggle(&mut self, id: &str) -> Result<(), UiError> {
        self.idle()?;
        self.invalidate();
        let row = self
            .options
            .iter_mut()
            .find(|o| o.id == id)
            .ok_or_else(|| {
                failure(
                    chilpa_i18n::mark("This Library selection is no longer available."),
                    "",
                )
            })?;
        let mut edited = row.clone();
        edited.checked = !edited.checked;
        self.drafts.put(&self.status.profile, edited.clone())?;
        *row = edited;
        self.revision += 1;
        Ok(())
    }
    pub fn set_removals(&mut self, remove_unselected: bool) -> Result<(), UiError> {
        self.idle()?;
        if remove_unselected == self.status.remove_unselected {
            return Ok(());
        }
        self.invalidate();
        self.drafts.removals(&self.status.profile, remove_unselected);
        self.status.remove_unselected = remove_unselected;
        self.revision += 1;
        Ok(())
    }
    pub fn save_selection(&mut self) -> Result<(), UiError> {
        self.idle()?;
        let id = self.status.profile.clone();
        let picks = self.selected();
        let remove = self.status.remove_unselected;
        self.invalidate();
        self.launch("saving", move |store, _, _| {
            Ok(Outcome::Saved(work::save_selection(
                &store, &id, picks, remove,
            )?))
        })
    }
    fn selected(&self) -> Vec<Pick> {
        self.options
            .iter()
            .filter(|o| o.checked)
            .map(|o| o.pick.clone())
            .collect()
    }
    /// What lets this service read from my servers.
    pub fn grant(&mut self, access: super::Access) { self.access = access; }
    /// I stage a menu request until its acknowledged device surface opens.
    pub fn stage_library_tracks(&mut self, raw: &str) -> Result<(), UiError> {
        self.poll();
        if raw.len() > 1024 * 1024 {
            return Err(failure(
                chilpa_i18n::mark("Choose between 1 and 50,000 Library tracks."),
                "",
            ));
        }
        let ids: Vec<i64> = serde_json::from_str(raw).map_err(|e| {
            failure(
                chilpa_i18n::mark("I could not read the selected Library tracks."),
                e,
            )
        })?;
        if ids.is_empty() || ids.len() > chilpa_sync::MAX_ASSETS || ids.iter().any(|id| *id <= 0) {
            return Err(failure(
                chilpa_i18n::mark("Choose between 1 and 50,000 Library tracks."),
                "",
            ));
        }
        let queued = self.incoming_ids.iter().map(Vec::len).sum::<usize>();
        if queued.saturating_add(ids.len()) > chilpa_sync::MAX_ASSETS || self.incoming_ids.len() >= 512 {
            return Err(failure(chilpa_i18n::mark("Choose between 1 and 50,000 Library tracks."), ""));
        }
        self.incoming_ids.push_back(ids);
        Ok(())
    }
    /// I stage a playlist from its menu: one kept in Chilpa or on a server of
    /// mine. A streaming service's has no files to copy.
    pub fn stage_playlist(&mut self, playlist_id: i64) -> Result<(), UiError> {
        self.poll();
        let key = chilpa_library::Library::open_read_only(&self.library)
            .ok()
            .and_then(|library| library.playlist_sync_key(playlist_id).ok().flatten())
            .ok_or_else(|| failure(chilpa_i18n::mark("Playlists from streaming services do not go to a device."), ""))?;
        self.incoming_playlist = Some(key);
        Ok(())
    }
    /// A staged playlist is checked as if chosen by hand, and kept in the draft.
    fn check_playlist(&mut self, key: &str) {
        let id = format!("playlist:{key}");
        let Some(row) = self.options.iter_mut().find(|row| row.id == id) else {
            return self.show_error(failure(chilpa_i18n::mark("This Library selection is no longer available."), ""));
        };
        if row.checked {
            return;
        }
        let mut edited = row.clone();
        edited.checked = true;
        if let Err(error) = self.drafts.put(&self.status.profile, edited.clone()) {
            return self.show_error(error);
        }
        *row = edited;
        self.revision += 1;
    }
    pub fn add_library_tracks(&mut self, ids: &[i64]) -> Result<(), UiError> {
        self.idle()?;
        self.start_library_tracks(ids)
    }
    fn start_library_tracks(&mut self, ids: &[i64]) -> Result<(), UiError> {
        if ids.is_empty() || ids.len() > chilpa_sync::MAX_ASSETS {
            return Err(failure(
                chilpa_i18n::mark("Choose between 1 and 50,000 Library tracks."),
                "",
            ));
        }
        let ids = ids.to_vec();
        self.invalidate();
        self.launch("selecting", move |_, path, cancel| {
            cancel.check().map_err(UiError::from)?;
            let library = chilpa_library::Library::open_read_only(&path).map_err(|e| {
                failure(
                    chilpa_i18n::mark("I could not read the selected Library tracks."),
                    e,
                )
            })?;
            let tracks = library.export_tracks(&ids).map_err(|e| {
                failure(
                    chilpa_i18n::mark(
                        "Some selected Library tracks are missing. I kept the device unchanged.",
                    ),
                    e,
                )
            })?;
            Ok(Outcome::Selected(library::batches(tracks)))
        })
    }
    /// A card from the Library takes the place of the one with the same tracks.
    fn take_selected(&mut self, mut row: OptionRow) -> Result<(), UiError> {
        let same = |saved: &OptionRow| matches!((&saved.pick, &row.pick), (Pick::Tracks { keys: a, .. }, Pick::Tracks { keys: b, .. }) if a == b);
        if let Some(existing) = self.options.iter().find(|saved| same(saved)) {
            row.id = existing.id.clone();
            if let Pick::Tracks { id, .. } = &mut row.pick { *id = row.id.clone(); }
        }
        self.drafts.put(&self.status.profile, row.clone())?;
        if self.view_loaded {
            self.options.retain(|o| o.id != row.id);
            self.options.insert(0, row);
        }
        Ok(())
    }
    pub fn stage_episode(&mut self, episode: super::Episode) -> Result<(), UiError> {
        self.idle()?;
        if !episode.valid() { return Err(failure(chilpa_i18n::mark("This episode does not have a supported public audio file."), "")); }
        self.invalidate();
        let row = super::episodes::row(episode);
        self.drafts.put(&self.status.profile, row.clone())?;
        if self.view_loaded { self.options.retain(|r| r.id != row.id); self.options.insert(0, row); }
        self.revision += 1;
        Ok(())
    }
    /// Protect my library refuses a device folder that is part of the library. When removals
    /// chosen in Device reach past that folder (`outside`), it also refuses a card that holds or
    /// sits in a library folder.
    fn protected(&self, profile: &Profile, destination: &str, outside: bool) -> Result<(), UiError> {
        if !crate::library_protection::Protection::kept().on { return Ok(()); }
        let card = destination.starts_with("volume:");
        let volume = if card { chilpa_devices::volumes::Volume::resolve(destination).ok() } else { None };
        if outside && card && volume.is_none() { return Err(failure(chilpa_i18n::mark("Connect the storage paired with this profile."), "")); }
        let Some(path) = work::local_target(&profile.root, destination, volume.as_ref()) else { return Ok(()) };
        guard_library(&self.library, &path, volume.as_ref().filter(|_| outside).map(|volume| volume.path.as_path()))
    }
    pub fn preview(&mut self, recover: bool) -> Result<(), UiError> {
        self.idle()?;
        let profile = self
            .profile()
            .cloned()
            .ok_or_else(|| failure(chilpa_i18n::mark("Choose a saved device profile."), ""))?;
        self.protected(&profile, &self.status.destination, self.staged.iter().any(|staged| staged.removal.storage))?;
        let destination = self.status.destination.clone();
        let picks = self.selected();
        let remove = self.status.remove_unselected;
        self.invalidate();
        let removals = self.staged_removals();
        let phase = if picks.iter().any(|pick| matches!(pick, Pick::Episode { .. })) { "downloading" } else { "preparing" };
        let result = self.review_result.clone();
        let progress = self.review_progress.clone();
        let access = self.access.clone();
        result.lock().unwrap_or_else(|e| e.into_inner()).0 = true;
        self.launch(phase, move |store, library, cancel| {
            let profile = work::save_selection(&store, &profile.id, picks, remove)?;
            let ready = work::prepare(&store, &library, &access, &super::servers::folder(&profile.id), profile, destination, recover, removals, &cancel, &progress)?;
            let profile = ready.profile.clone();
            let mut slot = result.lock().unwrap_or_else(|e| e.into_inner());
            if slot.0 { slot.1 = Some(ready); }
            Ok(Outcome::Prepared(profile))
        })?;
        // A recovery finishes the interrupted sync before it reviews: stopped, it is a sync that stopped.
        if recover { self.status.job = "recovering".into(); }
        Ok(())
    }
    pub fn apply(&mut self, token: &str, approve_removals: bool) -> Result<(), UiError> {
        self.apply_with_verification(token, approve_removals, false)
    }
    pub fn apply_with_verification(&mut self, token: &str, approve_removals: bool, verify_copies: bool) -> Result<(), UiError> {
        self.apply_with_approvals(token, approve_removals, false, false, verify_copies)
    }
    /// Each removal group needs its own approval: files this computer manages, files another
    /// Chilpa placed, files Chilpa did not place.
    pub fn apply_with_approvals(&mut self, token: &str, managed: bool, other: bool, foreign: bool, verify_copies: bool) -> Result<(), UiError> {
        self.idle()?;
        let ready = self.ready.as_ref().ok_or_else(|| failure(chilpa_i18n::mark("Review the device changes before syncing."), ""))?;
        let counts = ready.plan.removals();
        if ready.plan.id() != token || (counts.managed > 0 && !managed) || (counts.other > 0 && !other) || (counts.foreign > 0 && !foreign) {
            return Err(failure(chilpa_i18n::mark("Confirm this preview and its removals before syncing."), ""));
        }
        let outside = ready.plan.actions().iter().any(|action| matches!(action, chilpa_sync::Action::Remove { info, .. } if info.storage));
        self.protected(&ready.profile, &ready.destination, outside)?;
        self.close_browser();
        let ready = self.ready.take().unwrap();
        self.shown = None;
        let total = ready.plan.actions().len();
        let (progress, fetching, access) = (self.progress.clone(), self.review_progress.clone(), self.access.clone());
        let approvals = chilpa_sync::Approvals { managed, other, foreign };
        self.launch("transferring", move |store, library, cancel| {
            let _awake = chilpa_keep_awake::Awake::hold(&chilpa_i18n::t("Copying music to a player"));
            let folder = super::servers::folder(&ready.profile.id);
            work::apply(&store, &library, &access, &folder, ready, approvals, verify_copies, &cancel, &progress, &fetching).map(Outcome::Applied)
        })?;
        self.status.total = total;
        self.status.current = self.rows.first().map(|row| row.title.clone()).unwrap_or_default();
        Ok(())
    }
    /// Drops a ready, failed or cancelled review and its token, so the removals staged in Device
    /// can change before the next review; they and their checks stay.
    pub fn discard_review(&mut self) -> Result<(), UiError> {
        self.idle()?;
        self.invalidate();
        self.revision += 1;
        Ok(())
    }
    pub fn cancel(&mut self) {
        self.incoming_ids.clear();
        self.incoming_playlist = None;
        self.cancel.cancel();
        if self.pending.is_some() {
            self.status.phase = "cancelling".into();
        }
    }
    pub fn show_error(&mut self, error: UiError) {
        self.status.error = Some(error);
        self.revision += 1;
    }
    /// I release table/browser payloads; bounded profile drafts and the active task survive navigation.
    pub fn release_view(&mut self) {
        *self.review_result.lock().unwrap_or_else(|e| e.into_inner()) = (false, None);
        self.close_browser();
        self.release_device();
        self.labels = library::Labels::new();
        self.rows = Vec::new();
        self.options = Vec::new();
        self.available_options = Vec::new();
        self.view_loaded = false;
        // A read the view started is cancelled with it, so the review it would restore goes too.
        if self.pending.is_none() || self.reading_playlist || self.device_previous.is_some() {
            self.ready = None;
            self.status.plan.clear();
            for previous in [&mut self.browse_previous, &mut self.device_previous].into_iter().flatten() {
                previous.plan.clear();
                if previous.phase == "review" { previous.phase = "idle".into(); }
            }
            if self.status.phase == "review" {
                self.status.phase = "idle".into();
            }
        }
        self.revision += 1;
    }
    fn align_options(&mut self) {
        self.align_destination();
        if !self.status.profile.is_empty() { self.drafts.attach(&self.status.profile); }
        let picks = self.profile().map(|p| p.picks.clone()).unwrap_or_default();
        self.status.remove_unselected = self.profile().is_some_and(|p| p.remove_unselected);
        self.options = self.available_options.clone();
        let ids: HashSet<_> = picks.iter().map(Pick::id).collect();
        for row in &mut self.options {
            row.checked = ids.contains(row.id.as_str());
        }
        for pick in picks {
            if let Some(row) = self.options.iter_mut().find(|r| r.id == pick.id()) {
                row.name = pick.name().into();
                if let Pick::Query { expression, .. } = &pick {
                    row.description = expression.clone();
                }
                row.pick = pick;
            } else {
                self.options.push(OptionRow {
                    id: pick.id().into(),
                    name: pick.name().into(),
                    description: if let Pick::Episode { episode, .. } = &pick { episode.show.clone() } else { chilpa_i18n::t("Saved device selection") },
                    checked: true,
                    art: String::new(),
                    pick,
                });
            }
        }
        for row in &mut self.options {
            if let Some((name, description, art)) = self
                .labels
                .get(&(self.status.profile.clone(), row.id.clone()))
            {
                row.name = name.clone();
                row.description = description.clone();
                row.art = art.clone();
            }
        }
        self.drafts.apply(&self.status.profile, &mut self.options, &mut self.status.remove_unselected);
    }
    fn replace_profile(&mut self, profile: Profile) {
        if let Some(saved) = self
            .catalog
            .profiles
            .iter_mut()
            .find(|p| p.id == profile.id)
        {
            *saved = profile;
        }
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Ok(mut slot) = self.review_progress.lock() {
            if let Some(p) = slot.take() {
                self.status.review_stage = p.stage.into();
                self.status.completed = p.completed;
                self.status.total = p.total;
                self.status.current = p.current_path;
                self.status.selected_bytes = super::bytes(p.selected_bytes);
                if p.stage == "fetching" { self.status.transferred = self.status.selected_bytes.clone(); }
                changed = true;
            }
        }
        let reported = self.progress.lock().ok().and_then(|mut slot| slot.take());
        if let Some(p) = reported {
            self.status.review_stage.clear();
            self.status.completed = p.completed_files;
            self.status.total = p.total_files;
            self.status.transferred = super::bytes(p.transferred_bytes);
            self.status.verifying = p.verifying;
            self.measure_transfer(p.done_bytes, p.total_bytes);
            self.status.current = self
                .rows
                .get(p.completed_files)
                .filter(|r| r.path == p.current_path)
                .or_else(|| {
                    self.rows
                        .get(p.completed_files.saturating_sub(1))
                        .filter(|r| r.path == p.current_path)
                })
                .map(|r| r.title.clone())
                .unwrap_or_default();
            changed = true;
        }
        let result = self.pending.as_ref().map(Receiver::try_recv);
        let outcome = match result {
            Some(Ok(value)) => Some(value),
            Some(Err(TryRecvError::Disconnected)) => Some(Err(failure(
                chilpa_i18n::mark("The device task stopped. Its progress is saved for recovery."),
                "",
            ))),
            _ => None,
        };
        if let Some(outcome) = outcome {
            let mut catalog_changed = true;
            let profile = self.status.profile.clone();
            self.pending = None;
            self.status.busy = false;
            self.status.error = None;
            match outcome {
                Ok(Outcome::Refreshed(catalog, destinations, options, labels, error)) => {
                    self.view_loaded = true;
                    self.catalog = catalog;
                    self.destinations = destinations;
                    self.available_options = options;
                    self.labels = labels;
                    if !self
                        .catalog
                        .profiles
                        .iter()
                        .any(|p| p.id == self.status.profile)
                    {
                        self.status.profile = self.store.active_profile().filter(|id| self.catalog.profiles.iter().any(|p| p.id == *id))
                            .or_else(|| self.catalog.profiles.first().map(|p| p.id.clone())).unwrap_or_default();
                    }
                    if !self
                        .destinations
                        .iter()
                        .any(|d| d.id == self.status.destination)
                    {
                        self.status.destination = self
                            .destinations
                            .first()
                            .map(|d| d.id.clone())
                            .unwrap_or_default();
                    }
                    self.align_options();
                    self.status.phase = "idle".into();
                    self.status.error = error;
                }
                Ok(Outcome::Connections(destinations, error, previous)) => {
                    let before = self.status.destination.clone();
                    catalog_changed = self.destinations.len() != destinations.len()
                        || self.destinations.iter().any(|row| !destinations.contains(row));
                    self.status = previous;
                    self.status.busy = false;
                    if catalog_changed {
                        self.destinations = destinations;
                        self.align_destination();
                        if self.status.destination != before { self.invalidate(); }
                    }
                    if error.is_some() { self.status.error = error; }
                }
                Ok(Outcome::Reopened(options, labels, destinations, error, previous)) => {
                    self.view_loaded = true;
                    self.available_options = options;
                    self.labels = labels;
                    self.destinations = destinations;
                    self.status = previous;
                    self.status.busy = false;
                    let before = self.status.destination.clone();
                    self.align_options();
                    if self.status.destination != before { self.invalidate(); }
                    if error.is_some() { self.status.error = error; }
                }
                Ok(Outcome::Added(profile)) => {
                    self.drafts.attach(&profile.id);
                    self.status.profile = profile.id.clone();
                    if let Some(destination) = self.destinations.iter_mut().find(|d| d.id == self.status.destination) {
                        destination.profiles.push(profile.id.clone());
                    }
                    self.catalog.profiles.push(profile);
                    self.align_options();
                    self.status.phase = "idle".into();
                }
                Ok(Outcome::Forgotten(id, catalog, notice)) => {
                    self.catalog = catalog;
                    self.drafts.clear(&id);
                    self.labels.retain(|(profile, _), _| *profile != id);
                    for destination in &mut self.destinations { destination.profiles.retain(|profile| *profile != id); }
                    if self.status.profile == id {
                        self.status.profile = self.catalog.profiles.first().map(|profile| profile.id.clone()).unwrap_or_default();
                    }
                    self.invalidate();
                    self.align_options();
                    self.status.error = notice;
                }
                Ok(Outcome::Saved(profile)) => {
                    self.drafts.clear(&profile.id);
                    self.replace_profile(profile);
                    self.status.phase = "idle".into();
                }
                Ok(Outcome::Selected(rows)) => {
                    // The last card goes in first, so the selection reads in its own order on top.
                    match rows.into_iter().rev().try_for_each(|row| self.take_selected(row)) {
                        Err(error) => { self.status.phase = "error".into(); self.status.error = Some(error); }
                        Ok(()) => self.status.phase = "idle".into(),
                    }
                }
                Ok(Outcome::PlaylistRead(error)) => {
                    self.reading_playlist = false;
                    if let Some(previous) = self.browse_previous.take() {
                        self.status = previous;
                    }
                    let view = self.playlist_result.lock().unwrap_or_else(|e| e.into_inner()).take();
                    if self.view_loaded && !self.browse_source.is_empty() { self.browser = view; self.browser_error = error; }
                }
                Ok(Outcome::Browsed(result)) => {
                    if let Some(previous) = self.browse_previous.take() {
                        self.status = previous;
                    }
                    match result {
                        Ok(view) if self.view_loaded => self.browser = Some(view),
                        Err(_) if self.cancel.check().is_err() => {
                            self.browser_error = Some(failure(
                                chilpa_i18n::mark("Loading music was cancelled."),
                                "",
                            ))
                        }
                        Err(error) => self.browser_error = Some(error),
                        _ => (),
                    }
                }
                Ok(Outcome::Inventory(result)) => self.finish_reading(result),
                Ok(Outcome::Prepared(profile)) => {
                    self.drafts.clear(&profile.id);
                    self.replace_profile(profile);
                    let ready = self.review_result.lock().unwrap_or_else(|e| e.into_inner()).1.take();
                    let Some(ready) = ready else {
                        self.status.phase = "idle".into();
                        self.status.plan.clear();
                        self.revision += 1;
                        return true;
                    };
                    self.forget_removed(ready.plan.already_removed());
                    self.rows = work::rows(&ready.plan);
                    self.shown = None;
                    self.status.plan = ready.plan.id().into();
                    self.status.copies = ready
                        .plan
                        .actions()
                        .iter()
                        .filter(|a| {
                            matches!(
                                a,
                                chilpa_sync::Action::Copy {
                                    replaces: false,
                                    ..
                                }
                            )
                        })
                        .count();
                    self.status.updates = ready
                        .plan
                        .actions()
                        .iter()
                        .filter(|a| matches!(a, chilpa_sync::Action::Copy { replaces: true, .. }))
                        .count();
                    self.status.removals = ready.plan.deletion_count();
                    self.status.unchanged = ready.plan.unchanged_files();
                    self.status.required = super::bytes(ready.plan.required_bytes());
                    self.status.tracks = ready.tracks;
                    self.status.metadata_review = ready.plan.is_metadata_review();
                    self.summarize(&ready);
                    if self.view_loaded {
                        self.ready = Some(ready);
                        self.status.phase = "review".into();
                    } else {
                        self.rows = Vec::new();
                        self.status.plan.clear();
                        self.status.phase = "idle".into();
                    }
                }
                Ok(Outcome::Pictured(previous, error)) => {
                    self.status = previous;
                    self.status.busy = false;
                    self.picture_error = error;
                    catalog_changed = true;
                }
                Ok(Outcome::Applied(synced)) => {
                    self.finish_sync(synced);
                    self.forget_device();
                }
                Ok(Outcome::Ejected(previous, storage, error)) => self.finish_eject(previous, &storage, error),
                Err(error) => {
                    self.reading_playlist = false;
                    self.browse_previous = None;
                    self.device_previous = None;
                    self.playlist_result.lock().unwrap_or_else(|e| e.into_inner()).take();
                    self.status.plan.clear();
                    let cancelled = self.cancel.check().is_err();
                    self.status.phase = if cancelled { "cancelled" } else { "error" }.into();
                    // Only a sync has progress saved for recovery: any other job says only that it stopped.
                    self.status.error = Some(if cancelled && !error.recovery && !self.status.syncing() {
                        failure(chilpa_i18n::mark("The device task was cancelled."), "")
                    } else { error });
                }
            }
            // Forgetting the selected profile, adding one or a reload that loses it selects
            // another storage; what was read and staged belongs to the old one.
            if self.status.profile != profile { self.forget_device(); }
            if catalog_changed { self.revision += 1; }
            changed = true;
        }
        if self.pending.is_none() && self.view_loaded && self.status.error.is_none() {
            if let Some(ids) = self.incoming_ids.pop_front() {
                if let Err(error) = self.start_library_tracks(&ids) {
                    self.show_error(error);
                }
            } else if let Some(key) = self.incoming_playlist.take() {
                self.check_playlist(&key);
                changed = true;
            }
        }
        changed
    }
}

/// Whether `target` is inside one of the library's folders or holds one: a
/// sync copies and removes files there. A library that cannot be read counts
/// as one the folder is in.
fn inside_library(library: &Path, target: &Path) -> bool {
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let target = real(target);
    let Some(roots) = chilpa_library::Library::open_read_only(library).ok().and_then(|lib| lib.roots().ok()) else {
        return true;
    };
    roots.iter().map(|root| real(&root.path)).any(|root| target.starts_with(&root) || root.starts_with(&target))
}

/// The device folder, and the whole card when a removal reaches past that folder, stay out of
/// the library's folders.
fn guard_library(library: &Path, folder: &Path, card: Option<&Path>) -> Result<(), UiError> {
    if inside_library(library, folder) || card.is_some_and(|card| inside_library(library, card)) {
        return Err(failure(chilpa_i18n::mark("Protect my library is on, and this device folder is part of your library."), ""));
    }
    Ok(())
}

/// The release runs only while the holder the notice named is still there.
fn still_held(held: &chilpa_devices::holder::Held, holders: &[chilpa_devices::holder::Holder]) -> bool {
    holders.contains(&held.holder)
}
/// A node that stays busy after the release means something holds it again.
fn release_timeout(error: chilpa_sync::Error) -> UiError {
    if matches!(error, chilpa_sync::Error::Cancelled) { return UiError::from(error); }
    failure(chilpa_i18n::mark("The player is still held by another program. Close it and refresh."), error)
}
fn rediscover(store: &Store, library: &Path, cancel: &Cancellation) -> Result<Outcome, UiError> {
    let catalog = store.read()?;
    let options = if library.is_file() { selection::options(library)? } else { Vec::new() };
    let (destinations, error) = work::discover(&catalog, cancel);
    let labels = library::labels(library, &catalog, cancel)?;
    Ok(Outcome::Refreshed(catalog, destinations, options, labels, error))
}

#[cfg(test)]
mod release_tests {
    use chilpa_devices::holder::{Held, Holder};
    #[test]
    fn the_release_runs_only_while_the_holder_is_still_there() {
        let held = Held { holder: Holder::Kde, node: "/dev/bus/usb/003/025".into() };
        assert!(super::still_held(&held, &[Holder::Program { name: "x".into() }, Holder::Kde]));
        assert!(!super::still_held(&held, &[Holder::Gnome]));
        assert!(!super::still_held(&held, &[]));
    }
    #[test]
    fn a_release_that_times_out_says_another_program_holds_the_player() {
        let error = super::release_timeout(chilpa_sync::Error::Conflict("still open".into()));
        assert!(error.message.contains("still held by another program"));
        assert!(error.release.is_none());
        let cancelled = super::release_timeout(chilpa_sync::Error::Cancelled);
        assert!(!cancelled.message.contains("still held"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_folder_inside_or_around_a_library_folder_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("library.db");
        let music = dir.path().join("music");
        std::fs::create_dir_all(music.join("player")).unwrap();
        std::fs::create_dir_all(dir.path().join("elsewhere")).unwrap();
        let lib = chilpa_library::Library::open(&db).unwrap();
        let local = lib.source_id("local", "default").unwrap();
        lib.root_id(local, &music).unwrap();
        drop(lib);
        assert!(inside_library(&db, &music.join("player")), "inside a library folder");
        assert!(inside_library(&db, dir.path()), "around one");
        assert!(!inside_library(&db, &dir.path().join("elsewhere")));
    }

    #[test]
    fn protect_my_library_covers_the_card_when_removals_reach_past_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("library.db");
        let (card, other) = (dir.path().join("card"), dir.path().join("other"));
        for folder in [card.join("Music"), card.join("Chilpa"), other.join("Chilpa")] { std::fs::create_dir_all(folder).unwrap(); }
        let lib = chilpa_library::Library::open(&db).unwrap();
        let local = lib.source_id("local", "default").unwrap();
        lib.root_id(local, &card.join("Music")).unwrap();
        drop(lib);
        assert!(guard_library(&db, &card.join("Chilpa"), None).is_ok(), "the sync folder alone is outside the library");
        assert!(guard_library(&db, &card.join("Chilpa"), Some(&card)).is_err(), "a removal past the folder can reach the library on this card");
        assert!(guard_library(&db, &other.join("Chilpa"), Some(&other)).is_ok(), "a card without library folders");
    }

    #[test]
    fn a_library_that_cannot_be_read_counts_as_inside() {
        let dir = tempfile::tempdir().unwrap();
        assert!(inside_library(&dir.path().join("missing.db"), &dir.path().join("device")));
    }

    #[test]
    fn review_progress_reports_the_latest_real_stage_without_retaining_a_history() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = Service::new(directory.path().join("library"), directory.path().join("profiles"));
        service.status.phase = "preparing".into();
        for completed in 0..20 {
            *service.review_progress.lock().unwrap() = Some(chilpa_sync::ReviewProgress {
                stage:"sources", completed, total:20, current_path:format!("track-{completed}.dff"), selected_bytes:11 * 1024 * 1024 * 1024,
            });
        }
        assert!(service.poll());
        assert_eq!(service.status.completed, 19);
        assert_eq!(service.status.total, 20);
        assert_eq!(service.status.current, "track-19.dff");
        assert_eq!(service.status.review_stage, "sources");
        assert!(service.status.transferred.is_empty());
        assert!(service.review_progress.lock().unwrap().is_none());
        let view: serde_json::Value = serde_json::from_str(&service.status_json()).unwrap();
        assert!(!view["review_stage_label"].as_str().unwrap().is_empty());
        assert_eq!(view["review_progress_text"], chilpa_i18n::t_args("{} of {}", &["19", "20"]));
    }

    /// A stopped job is named by what stopped: only a sync, or the recovery of one, says it was a
    /// sync and that its progress is saved.
    #[test]
    fn a_stopped_job_is_named_by_what_stopped() {
        let directory = tempfile::tempdir().unwrap();
        let sync_cancelled = "Device sync was cancelled. Its progress is saved for recovery.";
        let task_cancelled = "The device task was cancelled.";
        let conflict = "The device review needs attention before continuing.";
        for (job, cancelled, label, message) in [
            ("transferring", true, "Sync cancelled", sync_cancelled), ("recovering", true, "Sync cancelled", sync_cancelled),
            ("preparing", true, "Operation cancelled", task_cancelled), ("downloading", true, "Operation cancelled", task_cancelled),
            ("discovering", true, "Operation cancelled", task_cancelled), ("loading", true, "Operation cancelled", task_cancelled),
            ("transferring", false, "Sync needs attention", conflict), ("preparing", false, "Operation stopped with errors", conflict),
            ("discovering", false, "Operation stopped with errors", conflict),
        ] {
            let mut service = Service::new(directory.path().join("library"), directory.path().join("profiles"));
            let (sender, receiver) = sync_channel(1);
            service.pending = Some(receiver);
            (service.status.phase, service.status.busy, service.status.job) = (job.into(), true, job.into());
            if cancelled { service.cancel(); }
            let error = if cancelled { chilpa_sync::Error::Cancelled } else { chilpa_sync::Error::Conflict("Old/a.mp3 changed after it was listed".into()) };
            sender.send(Err(UiError::from(error))).unwrap();
            service.poll();
            let view: serde_json::Value = serde_json::from_str(&service.status_json()).unwrap();
            assert_eq!(view["phase"], if cancelled { "cancelled" } else { "error" }, "{job}");
            assert_eq!((view["label"].as_str(), view["error"]["message"].as_str()), (Some(label), Some(message)), "{job}, cancelled: {cancelled}");
        }
        let mut service = Service::new(directory.path().join("library"), directory.path().join("profiles"));
        service.launch("preparing", |_, _, _| Ok(Outcome::Applied(Default::default()))).unwrap();
        assert_eq!(service.status.job, "preparing", "a job is named when it begins");
        while service.idle().is_err() { std::thread::sleep(std::time::Duration::from_millis(5)); }
    }

    /// A review that finds an interrupted sync stops on that sync: failed or cancelled, it reads as a
    /// sync and keeps its recovery.
    #[test]
    fn a_review_stopped_by_an_interrupted_sync_reads_as_a_sync() {
        let directory = tempfile::tempdir().unwrap();
        let interrupted = "An interrupted sync needs recovery before reviewing new changes.";
        for (cancelled, label) in [(false, "Sync needs attention"), (true, "Sync cancelled")] {
            let mut service = Service::new(directory.path().join("library"), directory.path().join("profiles"));
            let (sender, receiver) = sync_channel(1);
            service.pending = Some(receiver);
            (service.status.phase, service.status.busy, service.status.job) = ("preparing".into(), true, "preparing".into());
            if cancelled { service.cancel(); }
            let mut error = failure(interrupted, "");
            error.recovery = true;
            sender.send(Err(error)).unwrap();
            service.poll();
            let view: serde_json::Value = serde_json::from_str(&service.status_json()).unwrap();
            assert_eq!((view["label"].as_str(), view["error"]["message"].as_str()), (Some(label), Some(interrupted)), "cancelled: {cancelled}");
            assert_eq!(view["error"]["recovery"], true, "cancelled: {cancelled}");
        }
    }

    #[test]
    fn a_stopped_playlist_worker_cannot_restore_a_busy_session_on_close() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = Service::new(directory.path().join("library"), directory.path().join("profiles"));
        let (sender, receiver) = sync_channel(1);
        drop(sender);
        service.pending = Some(receiver);
        service.status.busy = true;
        service.status.phase = "browsing".into();
        service.browse_previous = Some(Status::default());
        service.reading_playlist = true;
        service.poll();
        assert!(service.status.error.is_some());
        service.close_browser();
        assert!(!service.status.busy, "a stopped metadata worker must release the session slot");
        assert!(service.idle().is_ok());
    }
}
