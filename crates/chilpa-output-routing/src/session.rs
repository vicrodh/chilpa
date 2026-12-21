//! What the facade keeps between polls to follow the machine's outputs: the
//! router, read from disk the first time it is needed; which device the
//! options in force belong to; when to ask for a listing; and the writer
//! that saves the profiles off the window's thread.
//!
//! What it costs (ADR-018): the profiles file is read once and written only
//! when a profile changes, by a thread that lives while a write is pending
//! and writes only the latest. The poll compares a few numbers when nothing
//! happened. The watcher's one thread sleeps until a device event.

use crate::identity::{pure_key, Inventory};
use crate::{options_for_route, Decision, Profile, ProfileStore, RouteContext, Router, Watcher, DEFAULT_DEBOUNCE_MS, FILE_NAME};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long the refresh button waits, after the play lets go of the device,
/// before the outputs are listed: a sound server takes that long to publish
/// a card it gets back (QBZ, `settings_qt.rs`, `refresh_devices`).
pub const REFRESH_DELAY_MS: u64 = 300;

/// Milliseconds since the first call: the router's clock.
pub fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// The routing state of one facade.
pub struct Session {
    router: Option<Router>,
    /// Where the profiles are kept; the configuration folder unless set.
    path: Option<PathBuf>,
    debounce_ms: u64,
    /// Whether outputs coming and going are followed.
    follows: bool,
    /// Whether the machine's device events are listened to.
    watches: bool,
    watcher: Option<Watcher>,
    /// The watcher's count of settled bursts, as last seen.
    bursts: u64,
    /// The listings published so far, as last judged.
    observed: u64,
    /// The time of the confirmation a listing was last asked for.
    confirming: Option<u64>,
    /// When the refresh button's listing is due.
    refresh_at: Option<u64>,
    started: bool,
    /// The device the options in force belong to, and the output it was
    /// reached by.
    owner: Option<(String, String)>,
    /// The device a play failed on, until a play starts or stops.
    failed_on: Option<String>,
    writer: Writer,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            router: None,
            path: None,
            debounce_ms: DEFAULT_DEBOUNCE_MS,
            follows: false,
            watches: false,
            watcher: None,
            bursts: 0,
            observed: 0,
            confirming: None,
            refresh_at: None,
            started: false,
            owner: None,
            failed_on: None,
            writer: Writer::default(),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.writer.flush(Duration::from_secs(2));
    }
}

impl Session {
    /// Outputs coming and going are followed, and the machine's devices
    /// watched: what the application asks.
    pub fn follow_the_machine(&mut self) {
        self.follows = true;
        self.watches = true;
    }

    /// Profiles kept at `path` (a test's folder).
    pub fn with_path(mut self, path: PathBuf) -> Self {
        self.path = Some(path);
        self
    }

    /// Outputs followed with that debounce, and no device watched (a test).
    pub fn following(mut self, debounce_ms: u64) -> Self {
        self.follows = true;
        self.debounce_ms = debounce_ms;
        self
    }

    pub fn follows(&self) -> bool {
        self.follows
    }

    fn path(&self) -> PathBuf {
        self.path.clone().unwrap_or_else(|| chilpa_dirs::config().join(FILE_NAME))
    }

    /// The router, read from disk the first time.
    pub fn router(&mut self) -> &mut Router {
        if self.router.is_none() {
            self.router = Some(Router::new(ProfileStore::load(&self.path())).with_debounce(self.debounce_ms));
        }
        self.router.as_mut().expect("the router was just made")
    }

    /// Runs `change` on the router, and has the profiles written if they
    /// changed.
    pub fn change<T>(&mut self, change: impl FnOnce(&mut Router) -> T) -> T {
        let path = self.path();
        let router = self.router();
        let before = router.store().clone();
        let result = change(router);
        let changed = (*router.store() != before).then(|| router.store().clone());
        if let Some(store) = changed {
            self.writer.submit(path, store);
        }
        result
    }

    /// Waits until the profiles are on disk, `patience` at most.
    pub fn flush(&self, patience: Duration) -> bool {
        self.writer.flush(patience)
    }

    /// Whether a listing is wanted now: device events settled, a change
    /// waits to be confirmed, or the refresh button's wait is over. Each
    /// is answered once.
    pub fn wants_listing(&mut self, now_ms: u64) -> bool {
        let mut wanted = false;
        if let Some(watcher) = &self.watcher {
            let bursts = watcher.settled();
            wanted |= std::mem::replace(&mut self.bursts, bursts) != bursts;
        }
        if let Some(due) = self.router.as_ref().and_then(Router::recheck_at) {
            if now_ms >= due && self.confirming != Some(due) {
                self.confirming = Some(due);
                wanted = true;
            }
        }
        if self.refresh_at.is_some_and(|due| now_ms >= due) {
            self.refresh_at = None;
            wanted = true;
        }
        wanted
    }

    /// The outputs are listed again `delay_ms` from now.
    pub fn list_after(&mut self, now_ms: u64, delay_ms: u64) {
        self.refresh_at = Some(now_ms.saturating_add(delay_ms));
    }

    /// Whether a listing was published since the last one judged.
    pub fn take_publication(&mut self, published: u64) -> bool {
        std::mem::replace(&mut self.observed, published) != published
    }

    pub fn started(&self) -> bool {
        self.started
    }

    /// The first listing is in: the machine's devices are watched from now.
    pub fn start(&mut self) {
        self.started = true;
        if self.watches && self.watcher.is_none() {
            match Watcher::start() {
                Ok(watcher) => self.watcher = Some(watcher),
                Err(error) => eprintln!("output devices are not watched, only listed when asked: {error}"),
            }
        }
    }

    /// Judges one listing.
    pub fn observe(&mut self, inventory: &Inventory, ctx: RouteContext, now_ms: u64) -> Option<Decision> {
        self.change(|router| router.observe(inventory, ctx, now_ms))
    }

    /// The device `output` reaches now: as listed, else as when it was
    /// chosen, else a provisional key.
    pub fn device_now(&mut self, output: &str, inventory: &Inventory) -> Option<String> {
        if let Some(device) = inventory.key_of(output) {
            return Some(device.to_string());
        }
        self.device_chosen_for(output).or_else(|| pure_key(output))
    }

    /// The device `output` was chosen for: what it reached when chosen, else
    /// what it reaches now. A remembered card number another card took
    /// still names the card that was chosen.
    pub fn device_chosen(&mut self, output: &str, inventory: &Inventory) -> Option<String> {
        self.device_chosen_for(output).or_else(|| inventory.key_of(output).map(str::to_string)).or_else(|| pure_key(output))
    }

    fn device_chosen_for(&mut self, output: &str) -> Option<String> {
        self.router().store().profiles().iter().find(|profile| profile.output_id == output).map(|profile| profile.device_key.clone())
    }

    /// The options a device plays with: its own, or the safe value of each
    /// option it has none for.
    pub fn options_for(&mut self, device: Option<&str>) -> BTreeMap<String, String> {
        let router = self.router();
        options_for_route(device.and_then(|device| router.store().get(device)).map(|profile| &profile.options))
    }

    /// A device's options as they are in force: its profile follows without
    /// becoming a more recent choice.
    pub fn keep_options(&mut self, device: &str, output: &str, options: BTreeMap<String, String>) {
        self.change(|router| router.store_mut().keep_options(Profile::new(device, output, options)));
    }

    /// A device the options in force belong to, with no profile: they are
    /// kept as its own. Safe options are not kept, since they are what the
    /// device gets anyway; so an output only fallen back to keeps none.
    pub fn seed(&mut self, device: &str, output: &str, in_force: BTreeMap<String, String>) {
        if in_force == options_for_route(None) || self.router().store().contains(device) {
            return;
        }
        self.keep_options(device, output, in_force);
    }

    /// The user chose `output`, reaching `device`, with these options.
    pub fn chose(&mut self, device: &str, output: &str, options: BTreeMap<String, String>) {
        self.change(|router| router.chose(Profile::new(device, output, options)));
    }

    /// The remembered output changed without a choice.
    pub fn set_active(&mut self, output: &str, device: Option<String>) {
        self.change(|router| router.set_active(output, device));
    }

    /// The device the remembered output was chosen for, and that output.
    pub fn active(&self) -> Option<(&str, &str)> {
        self.router.as_ref()?.active()
    }

    /// The device the options in force belong to.
    pub fn owner(&self) -> Option<(&str, &str)> {
        self.owner.as_ref().map(|(device, output)| (device.as_str(), output.as_str()))
    }

    pub fn set_owner(&mut self, device: String, output: &str) {
        self.owner = Some((device, output.to_string()));
    }

    /// A play failed on the device whose options are in force.
    pub fn play_failed(&mut self) {
        self.failed_on = self.owner.as_ref().map(|(device, _)| device.clone());
    }

    /// A play started or stopped: no failure stands.
    pub fn play_cleared(&mut self) {
        self.failed_on = None;
    }

    /// The device a play failed on, while that failure stands.
    pub fn failed_on(&self) -> Option<&str> {
        self.failed_on.as_deref()
    }
}

/// Saves the profiles on a thread of its own, the latest only.
#[derive(Default)]
struct Writer {
    state: Arc<(Mutex<Pending>, Condvar)>,
}

#[derive(Default)]
struct Pending {
    next: Option<(PathBuf, ProfileStore)>,
    /// A thread is writing, or about to.
    busy: bool,
}

fn lock(state: &(Mutex<Pending>, Condvar)) -> std::sync::MutexGuard<'_, Pending> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

impl Writer {
    fn submit(&self, path: PathBuf, store: ProfileStore) {
        let mut pending = lock(&self.state);
        pending.next = Some((path, store));
        if pending.busy {
            return;
        }
        pending.busy = true;
        drop(pending);
        let state = Arc::clone(&self.state);
        if let Err(error) = std::thread::Builder::new().name("chilpa-profiles".into()).spawn(move || write_all(&state)) {
            eprintln!("output profiles are written on this thread: {error}");
            write_all(&self.state);
        }
    }

    fn flush(&self, patience: Duration) -> bool {
        let deadline = Instant::now() + patience;
        let mut pending = lock(&self.state);
        while pending.busy {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            pending = self.state.1.wait_timeout(pending, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }
}

fn write_all(state: &(Mutex<Pending>, Condvar)) {
    loop {
        let job = {
            let mut pending = lock(state);
            match pending.next.take() {
                Some(job) => job,
                None => {
                    pending.busy = false;
                    state.1.notify_all();
                    return;
                }
            }
        };
        if let Err(error) = job.1.save(&job.0) {
            eprintln!("output profiles could not be saved: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OPTION_EXCLUSIVE;

    #[test]
    fn profiles_are_written_off_the_caller_and_the_latest_wins() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE_NAME);
        let mut session = Session::default().with_path(path.clone());
        for value in ["true", "false", "true"] {
            let options = [(OPTION_EXCLUSIVE.to_string(), value.to_string())].into();
            session.keep_options("coreaudio:dac", "coreaudio:dac", options);
        }
        assert!(session.flush(Duration::from_secs(5)), "the writer did not finish");
        let store = ProfileStore::load(&path);
        assert_eq!(store.get("coreaudio:dac").and_then(|p| p.options.get(OPTION_EXCLUSIVE)).map(String::as_str), Some("true"));
    }

    #[test]
    fn safe_options_are_not_kept_for_a_device_with_none() {
        let folder = tempfile::tempdir().unwrap();
        let mut session = Session::default().with_path(folder.path().join(FILE_NAME));
        session.seed("coreaudio:speakers", "coreaudio:speakers", options_for_route(None));
        assert!(!session.router().store().contains("coreaudio:speakers"));
        let mut dop = options_for_route(None);
        dop.insert(crate::OPTION_DSD_MODE.into(), "dop".into());
        session.seed("alsa-dac", "alsa:hw:1,0", dop);
        assert!(session.router().store().contains("alsa-dac"), "an implicit DoP was not kept");
    }

    #[test]
    fn a_listing_is_asked_once_per_confirmation_and_once_after_a_refresh() {
        let folder = tempfile::tempdir().unwrap();
        let mut session = Session::default().with_path(folder.path().join(FILE_NAME)).following(100);
        let one = Inventory::of_ids(["coreaudio:a"]);
        assert_eq!(session.observe(&one, RouteContext::default(), 0), None);
        assert!(!session.wants_listing(50));
        assert!(session.wants_listing(100), "the confirmation was not asked for");
        assert!(!session.wants_listing(120), "asked twice for one confirmation");
        session.list_after(200, REFRESH_DELAY_MS);
        assert!(!session.wants_listing(400));
        assert!(session.wants_listing(500));
        assert!(!session.wants_listing(600));
        assert!(session.take_publication(1) && !session.take_publication(1));
    }
}
