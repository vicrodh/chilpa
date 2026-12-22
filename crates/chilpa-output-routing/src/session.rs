//! What the facade keeps between polls to follow the machine's outputs, and
//! the one place the routing state is read from: the wanted output, the
//! stand-in, the lock and the options in force live here in memory, and
//! the files are written behind them, off the caller's thread.
//!
//! What it costs (ADR-018): the profiles file is read once, on a thread
//! started with the facade, and written only when it changes, by a thread
//! that lives while a write is pending and writes only the latest. The
//! settings keys this state used to live in are written behind it by the
//! same thread, through the hook the facade gives. The poll compares a few
//! numbers when nothing happened. The watcher is started on a thread of its
//! own and sleeps until a device event.

use crate::identity::{pure_key, routable, Inventory};
use crate::router::stand_in_for;
use crate::{
    options_for_route, Decision, Profile, ProfileStore, Route, RouteContext, Router, Watcher, DEFAULT_DEBOUNCE_MS, FILE_NAME,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long the refresh button waits, after the play lets go of the device,
/// before the outputs are listed: a sound server takes that long to publish
/// a card it gets back (QBZ, `settings_qt.rs`, `refresh_devices`).
pub const REFRESH_DELAY_MS: u64 = 300;

/// The settings key the wanted output is written behind to.
pub const OUTPUT_KEY: &str = "output";

/// The settings key of the lock.
pub const LOCK_KEY: &str = "audio.lockDevice";

/// Milliseconds since the first call: the router's clock.
pub fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// What the settings held before profiles existed, read once: the output
/// remembered, the options as they played, and the lock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Legacy {
    pub output: String,
    pub options: BTreeMap<String, String>,
    pub locked: bool,
    /// Whether an option was set by hand: with nothing remembered, the
    /// first device listed keeps them.
    pub explicit: bool,
}

/// Writes one settings key behind the routing state: `(key, value)`.
pub type Mirror = Arc<dyn Fn(&str, &str) + Send + Sync>;

enum Load {
    /// Nobody began it: read on first use, on the caller.
    NotBegun,
    Reading(mpsc::Receiver<ProfileStore>),
    Ready(Router),
}

/// The state readers ask for, behind one short lock.
struct State {
    load: Load,
    legacy: Legacy,
    /// The output remembered with no device to want it by: a card nobody
    /// can name yet, or one remembered before profiles while it waits to
    /// be listed.
    loose: Option<String>,
    /// The output the user chose that no listing named yet: plays go to it,
    /// and the next listing that names it makes it the wanted one, with
    /// the options set while it waited.
    pending: Option<String>,
    /// The lock, as the settings held it, until the profiles keep it.
    locked: bool,
    /// Options set for an output in use whose device nobody can name: those
    /// of a choice waiting to be named.
    unkeyed: BTreeMap<String, String>,
    /// The output a play opened before the profiles were read, and its
    /// device as the listing named it: in use once they are.
    opened_unread: Option<(String, Option<String>)>,
    /// The profiles arrived after the first play gave up waiting for them.
    late: bool,
    gave_up: bool,
}

/// A play whose output did not open while the last listing still showed
/// it: it waits for a listing to say whether the output is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Awaiting {
    /// Where the play was launched from.
    pub from: usize,
    /// The output that did not open.
    pub output: String,
    /// The device it reaches, when anybody could name it.
    pub device: Option<String>,
    /// How many listings were published when it failed.
    pub published: u64,
    /// The number of the first listing begun after it failed.
    pub ticket: u64,
    /// The user's intent it belongs to (`Session::intent`).
    pub epoch: u64,
}

/// The routing state of one facade.
pub struct Session {
    state: Mutex<State>,
    /// Where the profiles are kept; the configuration folder unless set.
    path: Option<PathBuf>,
    debounce_ms: u64,
    /// Whether outputs coming and going are followed.
    follows: bool,
    /// Whether the machine's device events are listened to.
    watches: bool,
    watcher: Watching,
    /// The watcher's count of settled bursts, as last seen.
    bursts: u64,
    /// The listings published so far, as last judged.
    observed: u64,
    /// The time of the confirmation a listing was last asked for.
    confirming: Option<u64>,
    /// When the refresh button's listing, or a confirmation asked again, is due.
    refresh_at: Option<u64>,
    started: bool,
    /// The device a play failed on, until a play starts or stops.
    failed_on: Option<String>,
    /// The output the last play was opened on.
    launched: Option<String>,
    /// A play that did not open, waiting for a listing to say whether its
    /// output is gone.
    awaiting: Option<Awaiting>,
    /// Counts the user's actions that say where or what plays.
    intent: u64,
    /// How long the profiles' reader waits before it reads (a test).
    read_delay: Duration,
    writer: Writer,
}

/// The watcher, started on a thread of its own and taken when it is there.
#[derive(Default)]
struct Watching {
    starting: Option<mpsc::Receiver<std::io::Result<Watcher>>>,
    running: Option<Watcher>,
    /// Why there is no watcher any more, until somebody takes it.
    notice: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                load: Load::NotBegun,
                legacy: Legacy::default(),
                loose: None,
                pending: None,
                locked: false,
                unkeyed: BTreeMap::new(),
                opened_unread: None,
                late: false,
                gave_up: false,
            }),
            path: None,
            debounce_ms: DEFAULT_DEBOUNCE_MS,
            follows: false,
            watches: false,
            watcher: Watching::default(),
            bursts: 0,
            observed: 0,
            confirming: None,
            refresh_at: None,
            started: false,
            failed_on: None,
            launched: None,
            awaiting: None,
            intent: 0,
            read_delay: Duration::ZERO,
            writer: Writer::default(),
        }
    }
}

fn lock_state(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// How long a play waits for the profiles the first time; past it, it plays
/// on the safe options and says so in the log.
const FIRST_READ: Duration = Duration::from_millis(50);

impl State {
    /// The router once the profiles are read, waiting `patience` at most;
    /// `None` waits as long as the read takes, for a change.
    fn router(&mut self, path: &std::path::Path, debounce_ms: u64, patience: Option<Duration>) -> Option<&mut Router> {
        if matches!(self.load, Load::NotBegun) {
            self.load = Load::Ready(Router::new(ProfileStore::load(path)).with_debounce(debounce_ms));
        }
        if let Load::Reading(read) = &self.load {
            let store = match patience {
                None => read.recv().unwrap_or_default(),
                Some(patience) => match read.recv_timeout(patience) {
                    Ok(store) => store,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if !self.gave_up {
                            self.gave_up = true;
                            eprintln!("output profiles are not read yet: playing on the safe options until they are");
                        }
                        return None;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => ProfileStore::default(),
                },
            };
            self.late |= self.gave_up;
            let mut router = Router::new(store).with_debounce(debounce_ms);
            // A play opened while they were read: its device is in use, named
            // as listed, else by the profile kept for its output, else by its id.
            if let Some((output, listed)) = self.opened_unread.take() {
                let kept = || router.store().profiles().iter().find(|profile| profile.output_id == output).map(|profile| profile.device_key.clone());
                let device = listed.or_else(kept).or_else(|| pure_key(&output)).unwrap_or_default();
                router.set_in_use(Some(Route::new(device, output)));
            }
            self.load = Load::Ready(router);
        }
        match &mut self.load {
            Load::Ready(router) => Some(router),
            _ => None,
        }
    }

    /// The options in force: those of the device in use, else of the one
    /// chosen; the settings' own until they were moved to profiles.
    fn options(router: &Router, legacy: &Legacy, unkeyed: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        if !router.store().migrated() {
            return options_for_route(Some(&legacy.options));
        }
        match router.in_use().or(router.chosen()).filter(|route| !route.device.is_empty()) {
            Some(route) => options_for_route(router.store().get(&route.device).map(|profile| &profile.options)),
            None => options_for_route(Some(unkeyed)),
        }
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

    /// Profiles read only after `delay`, later than a play waits for them
    /// (a test).
    pub fn reading_after(mut self, delay: Duration) -> Self {
        self.read_delay = delay;
        self
    }

    pub fn follows(&self) -> bool {
        self.follows
    }

    /// Whether the machine's device events are listened to.
    pub fn watches(&self) -> bool {
        self.watches
    }

    fn path(&self) -> PathBuf {
        self.path.clone().unwrap_or_else(|| chilpa_dirs::config().join(FILE_NAME))
    }

    /// Starts reading the profiles on a thread of their own, with what the
    /// settings held before profiles existed and the hook that writes the
    /// settings keys behind this state.
    pub fn begin(&mut self, legacy: Legacy, mirror: Option<Mirror>) {
        let (path, delay) = (self.path(), self.read_delay);
        let (send, read) = mpsc::channel();
        let reader = std::thread::Builder::new().name("chilpa-profiles-read".into()).spawn(move || {
            std::thread::sleep(delay);
            let _ = send.send(ProfileStore::load(&path));
        });
        let state = self.state.get_mut().unwrap_or_else(|e| e.into_inner());
        state.load = match reader {
            Ok(_) => Load::Reading(read),
            Err(_) => Load::NotBegun,
        };
        state.locked = legacy.locked;
        state.loose = Some(legacy.output.clone()).filter(|output| !output.is_empty());
        state.legacy = legacy;
        self.writer.mirror = mirror;
    }

    /// Waits for the profiles `patience` at most. Says whether they are in.
    pub fn await_load(&self, patience: Duration) -> bool {
        let (path, debounce) = (self.path(), self.debounce_ms);
        lock_state(&self.state).router(&path, debounce, Some(patience)).is_some()
    }

    /// The profiles arrived after a play stopped waiting for them: the
    /// options in force changed under it. Told once.
    pub fn take_late_load(&mut self) -> bool {
        let state = self.state.get_mut().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut state.late)
    }

    /// Reads the state, the profiles waited for as a play waits for them.
    fn read<T>(&self, unread: T, read: impl FnOnce(&Router, &State) -> T) -> T {
        let (path, debounce) = (self.path(), self.debounce_ms);
        let mut state = lock_state(&self.state);
        let patience = if state.gave_up { Duration::ZERO } else { FIRST_READ };
        if state.router(&path, debounce, Some(patience)).is_none() {
            return unread;
        }
        let state = &*state;
        match &state.load {
            Load::Ready(router) => read(router, state),
            _ => unread,
        }
    }

    /// Changes the state, waiting for the profiles; writes what changed
    /// behind it.
    fn change<T>(&mut self, change: impl FnOnce(&mut Router, &mut Shared) -> T) -> T {
        let (path, debounce) = (self.path(), self.debounce_ms);
        let state = self.state.get_mut().unwrap_or_else(|e| e.into_inner());
        state.router(&path, debounce, None);
        let State { load, legacy, loose, pending, locked, unkeyed, .. } = state;
        let Load::Ready(router) = load else { unreachable!("the profiles were just read") };
        let before = router.store().clone();
        let chosen_before = pending.clone().or_else(|| router.wanted().map(|wanted| wanted.output.clone())).or_else(|| loose.clone());
        let mut shared = Shared { legacy, loose, pending, locked, unkeyed, mirrored: Vec::new() };
        let result = change(router, &mut shared);
        let mut mirrored = std::mem::take(&mut shared.mirrored);
        let chosen_after = shared.pending.clone().or_else(|| router.wanted().map(|wanted| wanted.output.clone())).or_else(|| shared.loose.clone());
        if chosen_after != chosen_before {
            mirrored.push((OUTPUT_KEY.to_string(), chosen_after.unwrap_or_default()));
        }
        let store = (*router.store() != before).then(|| router.store().clone());
        if store.is_some() || !mirrored.is_empty() {
            self.writer.submit(path, store, mirrored);
        }
        result
    }

    /// Waits until the profiles and the settings behind them are written,
    /// `patience` at most.
    pub fn flush(&self, patience: Duration) -> bool {
        self.writer.flush(patience)
    }

    /// Holds the writer before it writes anything, or lets it go (a test).
    pub fn hold_writes(&self, held: bool) {
        self.writer.hold(held);
    }

    /// The router, the profiles waited for.
    pub fn router(&mut self) -> &mut Router {
        let (path, debounce) = (self.path(), self.debounce_ms);
        let state = self.state.get_mut().unwrap_or_else(|e| e.into_inner());
        state.router(&path, debounce, None).expect("the profiles were just read")
    }

    /// The output plays go to: a choice waiting to be named, else the
    /// stand-in, else the wanted one, else the one remembered without a
    /// device. `None` when nothing is.
    pub fn chosen_output(&self) -> Option<String> {
        let unread = Self::unnamed(&lock_state(&self.state));
        self.read(unread, |router, state| {
            state.pending.clone().or_else(|| router.chosen().map(|route| route.output.clone())).or_else(|| state.loose.clone())
        })
    }

    /// The output chosen or remembered with no device to want it by.
    fn unnamed(state: &State) -> Option<String> {
        state.pending.clone().or_else(|| state.loose.clone())
    }

    /// The output the user wants, and its device.
    pub fn wanted(&self) -> Option<Route> {
        self.read(None, |router, _| router.wanted().cloned())
    }

    /// The output the user wants, with or without a device.
    pub fn wanted_output(&self) -> Option<String> {
        let unread = Self::unnamed(&lock_state(&self.state));
        self.read(unread, |router, state| {
            state.pending.clone().or_else(|| router.wanted().map(|route| route.output.clone())).or_else(|| state.loose.clone())
        })
    }

    /// The output the last play opened, or the one followed to.
    pub fn in_use_output(&self) -> Option<String> {
        self.read(None, |router, _| router.in_use().map(|route| route.output.clone()))
    }

    /// What stands in while the wanted device is away.
    pub fn effective(&self) -> Option<Route> {
        self.read(None, |router, _| router.effective().cloned())
    }

    /// Whether the output is locked: as the profiles keep it once the
    /// settings moved to them, so a late write of an old copy of the
    /// settings cannot turn it off.
    pub fn locked(&self) -> bool {
        let unread = lock_state(&self.state).locked;
        self.read(unread, |router, state| match router.store().locked() {
            Some(locked) if router.store().migrated() => locked,
            _ => state.locked,
        })
    }

    /// The lock, put in force now, kept with the profiles and written
    /// behind to the settings.
    pub fn set_locked(&mut self, on: bool) {
        self.change(|router, shared| {
            *shared.locked = on;
            router.store_mut().set_locked(on);
            shared.mirrored.push((LOCK_KEY.to_string(), on.to_string()));
        });
    }

    /// The options in force, each whole: the safe ones while the profiles
    /// are not read.
    pub fn options(&self) -> BTreeMap<String, String> {
        self.read(options_for_route(None), |router, state| State::options(router, &state.legacy, &state.unkeyed))
    }

    /// One option in force.
    pub fn option(&self, key: &str) -> String {
        self.options().remove(key).unwrap_or_default()
    }

    /// The device `output` reaches: as listed, else as a profile was kept
    /// for it, else its id where the id names it. `None` for a card or a
    /// server's node nobody can name now.
    pub fn device_now(&mut self, output: &str, inventory: &Inventory) -> Option<String> {
        if let Some(device) = inventory.key_of(output) {
            return Some(device.to_string());
        }
        let kept = self.router().store().profiles().iter().find(|profile| profile.output_id == output).map(|profile| profile.device_key.clone());
        kept.or_else(|| pure_key(output))
    }

    /// A play opens `output`, or the output moves there: its device is the
    /// one in use, and its options go in force. Says which options changed.
    /// The file capture changes nothing.
    pub fn use_output(&mut self, output: &str, inventory: &Inventory) -> Vec<String> {
        if !routable(output) {
            return Vec::new();
        }
        let before = self.options();
        if !self.await_load(Duration::ZERO) {
            // The profiles are late: the play goes on the safe options, and
            // its device is in use once they are read, so the router does not
            // take the device it sounds on for one that left.
            lock_state(&self.state).opened_unread = Some((output.to_string(), inventory.key_of(output).map(str::to_string)));
            return Vec::new();
        }
        let device = self.device_now(output, inventory).unwrap_or_default();
        self.change(|router, _| router.set_in_use(Some(Route::new(device, output))));
        changed(&before, &self.options())
    }

    /// The user chose `output`, or the lock pinned it: it is the wanted one,
    /// with its own profile, or a new one on the safe options. One no
    /// listing names yet waits for the listing that names it, and the
    /// wanted one stays until then. One no profile is kept for (the file
    /// capture) is remembered without a device. Says which options changed.
    pub fn choose(&mut self, output: &str, inventory: &Inventory) -> Vec<String> {
        let before = self.options();
        let device = if routable(output) { self.device_now(output, inventory) } else { None };
        self.change(|router, shared| {
            let migrated = router.store().migrated();
            settle_migration(router, *shared.locked);
            // Chosen before its migration, the remembered output keeps what
            // the settings held for it.
            let kept = (!migrated && output == shared.legacy.output).then(|| shared.legacy.options.clone());
            *shared.pending = None;
            match device {
                Some(device) => {
                    router.chose(Profile::new(device, output, kept.unwrap_or_else(|| options_for_route(None))));
                    *shared.loose = None;
                }
                None if routable(output) => {
                    router.drop_stand_in();
                    router.set_in_use(Some(Route::new("", output)));
                    *shared.pending = Some(output.to_string());
                    *shared.unkeyed = kept.unwrap_or_default();
                }
                None => {
                    router.forget_wanted();
                    router.set_in_use(None);
                    *shared.loose = Some(output.to_string()).filter(|output| !output.is_empty());
                }
            }
        });
        changed(&before, &self.options())
    }

    /// A choice no listing named before is named by `inventory`: it is the
    /// wanted output from now on, a chosen profile with the options set
    /// while it waited. Says which options changed.
    pub fn resolve_choice(&mut self, inventory: &Inventory) -> Vec<String> {
        let state = self.state.get_mut().unwrap_or_else(|e| e.into_inner());
        let named = state.pending.as_deref().and_then(|output| inventory.key_of(output).map(|device| (output.to_string(), device.to_string())));
        let Some((output, device)) = named else {
            return Vec::new();
        };
        let before = self.options();
        self.change(|router, shared| {
            let set = std::mem::take(shared.unkeyed);
            router.chose(Profile::new(device.clone(), output.clone(), options_for_route(Some(&set))));
            let mut options = options_for_route(router.store().get(&device).map(|profile| &profile.options));
            options.extend(set);
            router.store_mut().keep_options(Profile::new(device, output, options));
            *shared.pending = None;
        });
        changed(&before, &self.options())
    }

    /// The user changed an option of the device in use: its profile keeps
    /// it, without becoming a more recent choice. Before the migration the
    /// settings keep it, as they did.
    pub fn set_option(&mut self, key: &str, value: &str) {
        if !crate::is_allowed_option_key(key) {
            return;
        }
        self.change(|router, shared| {
            // Nothing remembered to wait for: the device in use takes over
            // from the settings now.
            if !router.store().migrated() && shared.legacy.output.is_empty() && router.in_use().is_some_and(|route| !route.device.is_empty()) {
                migrate(router, shared, &Inventory::default());
            }
            if !router.store().migrated() {
                shared.legacy.options.insert(key.to_string(), value.to_string());
                shared.mirrored.push((key.to_string(), value.to_string()));
                return;
            }
            let route = router.in_use().or(router.chosen()).filter(|route| !route.device.is_empty()).cloned();
            let Some(route) = route else {
                shared.unkeyed.insert(key.to_string(), value.to_string());
                return;
            };
            let mut options = options_for_route(router.store().get(&route.device).map(|profile| &profile.options));
            options.insert(key.to_string(), value.to_string());
            router.store_mut().keep_options(Profile::new(route.device, route.output, options));
        });
    }

    /// Whether a listing is wanted now: device events settled, a change
    /// waits to be confirmed, or the refresh button's wait is over. Each
    /// is answered once.
    pub fn wants_listing(&mut self, now_ms: u64) -> bool {
        let mut wanted = false;
        if let Some(bursts) = self.watcher_settled() {
            wanted |= std::mem::replace(&mut self.bursts, bursts) != bursts;
        }
        let due = match &self.state.get_mut().unwrap_or_else(|e| e.into_inner()).load {
            Load::Ready(router) => router.recheck_at(),
            _ => None,
        };
        if let Some(due) = due {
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

    /// The first listing is in: the machine's devices are watched from
    /// now, by a watcher started on a thread of its own and never waited
    /// for.
    pub fn start(&mut self) {
        self.started = true;
        if !self.watches || self.watcher.running.is_some() || self.watcher.starting.is_some() {
            return;
        }
        let (send, starting) = mpsc::channel();
        match std::thread::Builder::new().name("chilpa-hotplug-start".into()).spawn(move || {
            let _ = send.send(Watcher::start());
        }) {
            Ok(_) => self.watcher.starting = Some(starting),
            Err(error) => eprintln!("output devices are not watched, only listed when asked: {error}"),
        }
    }

    /// Watches with `watcher` (a test's stand-in).
    pub fn watch_with(&mut self, watcher: Watcher) {
        self.watcher.running = Some(watcher);
    }

    /// The watcher's count of settled bursts; `None` with no watcher. A
    /// watcher that stopped on its own is let go and said once.
    fn watcher_settled(&mut self) -> Option<u64> {
        if let Some(starting) = &self.watcher.starting {
            match starting.try_recv() {
                Ok(Ok(watcher)) => {
                    self.watcher.starting = None;
                    self.watcher.running = Some(watcher);
                }
                Ok(Err(error)) => {
                    self.watcher.starting = None;
                    self.watcher.notice = Some(format!("output devices are not watched, only listed when asked: {error}"));
                }
                Err(mpsc::TryRecvError::Disconnected) => self.watcher.starting = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let watcher = self.watcher.running.as_ref()?;
        if watcher.ended() {
            self.watcher.running = None;
            self.watcher.notice = Some("output devices are no longer watched, only listed when asked".into());
            return None;
        }
        Some(watcher.settled())
    }

    /// Whether the machine's device events are being listened to now.
    pub fn watching(&self) -> bool {
        self.watcher.running.as_ref().is_some_and(|watcher| !watcher.ended())
    }

    /// Why the devices stopped being watched, once.
    pub fn take_watch_notice(&mut self) -> Option<String> {
        self.watcher.notice.take()
    }

    /// Judges one listing. Before the profiles take over from the settings,
    /// the remembered output is moved to them once it is listed. A listing
    /// that could not tell every device is not judged; when a change waits
    /// on it, another is asked for a debounce later.
    pub fn observe(&mut self, inventory: &Inventory, ctx: RouteContext, now_ms: u64) -> Option<Decision> {
        if !inventory.is_complete() {
            if self.router().recheck_at().is_some() {
                self.refresh_at = Some(now_ms.saturating_add(self.debounce_ms));
            }
            return None;
        }
        self.change(|router, shared| {
            migrate(router, shared, inventory);
            router.observe(inventory, ctx, now_ms)
        })
    }

    /// A play is opened on `output`.
    pub fn launching(&mut self, output: &str) {
        self.launched = Some(output.to_string());
    }

    /// The output the last play was opened on.
    pub fn launched(&self) -> Option<&str> {
        self.launched.as_deref()
    }

    /// A play failed on the device in use.
    pub fn play_failed(&mut self) {
        self.failed_on = self.router().in_use().map(|route| route.device.clone()).filter(|device| !device.is_empty());
    }

    /// A play started or stopped: no failure stands, and a new intent
    /// begins.
    pub fn play_cleared(&mut self) {
        self.failed_on = None;
        self.new_intent();
    }

    /// A play that did not open waits for a listing, until one judges it or
    /// a play starts or stops.
    pub fn await_listing(&mut self, awaiting: Awaiting) {
        self.awaiting = Some(awaiting);
    }

    /// The user's intent now: a mark from an earlier one starts nothing.
    pub fn intent(&self) -> u64 {
        self.intent
    }

    /// The user did something that says where or what plays: the play
    /// waiting for a listing waits no more.
    pub fn new_intent(&mut self) {
        self.intent += 1;
        self.awaiting = None;
    }

    /// The play waiting for a listing, taken by a choice of output that
    /// moves it, if it belongs to the intent standing; a new intent begins.
    pub fn take_awaiting(&mut self) -> Option<Awaiting> {
        let awaiting = self.awaiting.take().filter(|awaiting| awaiting.epoch == self.intent);
        self.new_intent();
        awaiting
    }

    /// Where a play goes when the device `leaving` cannot be used, as the
    /// router chooses on that listing.
    pub fn stand_in(&self, inventory: &Inventory, leaving: &str) -> Option<String> {
        let unread = stand_in_for(inventory, leaving, None).map(str::to_string);
        self.read(unread, |router, _| stand_in_for(inventory, leaving, router.wanted()).map(str::to_string))
    }

    /// The play waiting for a listing, if one is.
    pub fn awaiting(&self) -> Option<&Awaiting> {
        self.awaiting.as_ref()
    }

    /// The play waiting for a listing, which waits no more.
    pub fn stop_awaiting(&mut self) -> Option<Awaiting> {
        self.awaiting.take()
    }

    /// The device a play failed on, while that failure stands.
    pub fn failed_on(&self) -> Option<&str> {
        self.failed_on.as_deref()
    }
}

/// What a change reaches besides the router.
struct Shared<'a> {
    legacy: &'a mut Legacy,
    loose: &'a mut Option<String>,
    pending: &'a mut Option<String>,
    locked: &'a mut bool,
    unkeyed: &'a mut BTreeMap<String, String>,
    /// Settings keys to write behind the change.
    mirrored: Vec<(String, String)>,
}

/// The keys whose value differs.
fn changed(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> Vec<String> {
    after.iter().filter(|(key, value)| before.get(*key) != Some(*value)).map(|(key, _)| key.clone()).collect()
}

/// Moves what the settings held to profiles, once: the remembered output
/// becomes the wanted one, a chosen profile with the options it played
/// with. A card or a server's node waits until a listing names it, so no
/// other device that took its number gets them. With nothing remembered,
/// options set by hand go to the device in use, else the first one listed.
fn migrate(router: &mut Router, shared: &mut Shared<'_>, inventory: &Inventory) {
    if router.store().migrated() {
        // Profiles kept before the lock moved to them take the settings' one.
        settle_migration(router, *shared.locked);
        return;
    }
    let legacy = &*shared.legacy;
    if legacy.output.is_empty() {
        if legacy.explicit {
            let in_use = router.in_use().filter(|route| !route.device.is_empty()).map(|route| (route.output.clone(), route.device.clone()));
            let owner = in_use.or_else(|| inventory.first().map(|(output, device)| (output.to_string(), device.to_string())));
            if let Some((output, device)) = owner {
                router.store_mut().keep_options(Profile::new(device, output, legacy.options.clone()));
            }
        }
        settle_migration(router, *shared.locked);
        return;
    }
    if !routable(&legacy.output) {
        settle_migration(router, *shared.locked);
        return;
    }
    let Some(device) = inventory.key_of(&legacy.output).map(str::to_string).or_else(|| pure_key(&legacy.output)) else {
        return;
    };
    let route = Route::new(device.clone(), legacy.output.clone());
    let mut profile = Profile::new(device, legacy.output.clone(), legacy.options.clone());
    profile.chosen = true;
    let store = router.store_mut();
    store.remember(profile);
    store.set_wanted(Some(route.clone()));
    settle_migration(router, *shared.locked);
    if router.in_use().is_none_or(|in_use| in_use.output == route.output) {
        router.set_in_use(Some(route));
    }
    *shared.loose = None;
}

/// The settings are moved to profiles from now on, the lock with them.
fn settle_migration(router: &mut Router, locked: bool) {
    let store = router.store_mut();
    store.set_migrated(true);
    if store.locked().is_none() {
        store.set_locked(locked);
    }
}

/// Saves the profiles, and the settings keys written behind them, on a
/// thread of its own: the latest of each.
#[derive(Default)]
struct Writer {
    state: Arc<(Mutex<Pending>, Condvar)>,
    mirror: Option<Mirror>,
}

#[derive(Default)]
struct Pending {
    store: Option<(PathBuf, ProfileStore)>,
    mirrored: BTreeMap<String, String>,
    /// A thread is writing, or about to.
    busy: bool,
    /// Nothing is written until let go (a test).
    held: bool,
}

fn lock(state: &(Mutex<Pending>, Condvar)) -> MutexGuard<'_, Pending> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

impl Writer {
    fn submit(&self, path: PathBuf, store: Option<ProfileStore>, mirrored: Vec<(String, String)>) {
        let mut pending = lock(&self.state);
        if let Some(store) = store {
            pending.store = Some((path, store));
        }
        if self.mirror.is_some() {
            pending.mirrored.extend(mirrored);
        }
        if pending.busy {
            return;
        }
        pending.busy = true;
        drop(pending);
        let (state, mirror) = (Arc::clone(&self.state), self.mirror.clone());
        if let Err(error) = std::thread::Builder::new().name("chilpa-profiles".into()).spawn(move || write_all(&state, mirror.as_ref())) {
            eprintln!("output profiles are written on this thread: {error}");
            write_all(&self.state, self.mirror.as_ref());
        }
    }

    fn hold(&self, held: bool) {
        lock(&self.state).held = held;
        self.state.1.notify_all();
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

fn write_all(state: &(Mutex<Pending>, Condvar), mirror: Option<&Mirror>) {
    loop {
        let (store, mirrored) = {
            let mut pending = lock(state);
            while pending.held {
                pending = state.1.wait(pending).unwrap_or_else(|e| e.into_inner());
            }
            if pending.store.is_none() && pending.mirrored.is_empty() {
                pending.busy = false;
                state.1.notify_all();
                return;
            }
            (pending.store.take(), std::mem::take(&mut pending.mirrored))
        };
        if let Some((path, store)) = store {
            if let Err(error) = store.save(&path) {
                eprintln!("output profiles could not be saved: {error}");
            }
        }
        if let Some(mirror) = mirror {
            for (key, value) in &mirrored {
                mirror(key, value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OPTION_EXCLUSIVE;

    #[test]
    fn a_device_opened_before_the_profiles_are_read_is_in_use_once_they_are() {
        // 4a M-2: a play opened while the profiles were late left nothing in
        // use, and the router took the device it sounds on for gone.
        const SPEAKERS: &str = "coreaudio:uid:fixture-speakers";
        let mut session = Session::default();
        let (send, read) = mpsc::channel();
        session.state.get_mut().unwrap().load = Load::Reading(read);
        session.use_output(SPEAKERS, &Inventory::of_ids([SPEAKERS]));
        send.send(ProfileStore::default()).unwrap();
        assert_eq!(session.in_use_output().as_deref(), Some(SPEAKERS), "the device the play opened is not in use");
    }

    #[test]
    fn profiles_are_written_off_the_caller_and_the_latest_wins() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE_NAME);
        let mut session = Session::default().with_path(path.clone());
        session.choose("coreaudio:dac", &Inventory::of_ids(["coreaudio:dac"]));
        for value in ["true", "false", "true"] {
            session.set_option(OPTION_EXCLUSIVE, value);
        }
        assert!(session.flush(Duration::from_secs(5)), "the writer did not finish");
        let store = ProfileStore::load(&path);
        assert_eq!(store.get("coreaudio:dac").and_then(|p| p.options.get(OPTION_EXCLUSIVE)).map(String::as_str), Some("true"));
    }

    #[test]
    fn the_remembered_output_moves_to_a_chosen_profile_with_its_options_once_listed() {
        let folder = tempfile::tempdir().unwrap();
        let mut session = Session::default().with_path(folder.path().join(FILE_NAME)).following(0);
        let mut options = options_for_route(None);
        options.insert(crate::OPTION_DSD_MODE.into(), "dop".into());
        session.begin(Legacy { output: "coreaudio:dac".into(), options, ..Legacy::default() }, None);
        assert_eq!(session.chosen_output().as_deref(), Some("coreaudio:dac"), "the remembered output before a listing");
        assert_eq!(session.option(crate::OPTION_DSD_MODE), "dop", "the settings' options before the migration");
        session.observe(&Inventory::of_ids(["coreaudio:speakers", "coreaudio:dac"]), RouteContext::default(), 0);
        let profile = session.router().store().get("coreaudio:dac").cloned().expect("no profile for the remembered output");
        assert!(profile.chosen);
        assert_eq!(profile.options.get(crate::OPTION_DSD_MODE).map(String::as_str), Some("dop"));
        assert_eq!(session.wanted(), Some(Route::new("coreaudio:dac", "coreaudio:dac")));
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
    // The routing test matrix, session layer.

    fn ctx() -> RouteContext {
        RouteContext::default()
    }

    #[test]
    fn matrix_11_a_choice_on_safe_options_keeps_a_chosen_profile_and_wants_it() {
        let folder = tempfile::tempdir().unwrap();
        let mut session = Session::default().with_path(folder.path().join(FILE_NAME)).following(0);
        session.begin(Legacy::default(), None);
        let both = Inventory::of_ids(["coreaudio:a", "coreaudio:b"]);
        session.choose("coreaudio:b", &both);
        assert_eq!(session.wanted(), Some(Route::new("coreaudio:b", "coreaudio:b")));
        assert_eq!(session.effective(), None);
        assert!(session.router().store().get("coreaudio:b").is_some_and(|profile| profile.chosen));
        assert_eq!(session.options(), options_for_route(None));
    }

    #[test]
    fn matrix_20_an_incomplete_confirmation_is_asked_again_and_the_change_judged() {
        let folder = tempfile::tempdir().unwrap();
        let mut session = Session::default().with_path(folder.path().join(FILE_NAME)).following(100);
        session.begin(Legacy { output: "coreaudio:dac".into(), ..Legacy::default() }, None);
        let both = Inventory::of_ids(["coreaudio:speakers", "coreaudio:dac"]);
        assert_eq!(session.observe(&both, ctx(), 0), None);
        assert!(session.wants_listing(100));
        assert_eq!(session.observe(&both, ctx(), 100), None);
        let without = Inventory::of_ids(["coreaudio:speakers"]);
        assert_eq!(session.observe(&without, ctx(), 1_000), None);
        assert!(session.wants_listing(1_100), "the confirmation was not asked for");
        let broken = Inventory::from_paths(Vec::new(), false);
        assert_eq!(session.observe(&broken, ctx(), 1_100), None);
        assert!(session.wants_listing(1_300), "an incomplete confirmation was not asked again");
        assert!(matches!(session.observe(&without, ctx(), 1_300), Some(Decision::FallBack { .. })), "the change was never judged");
    }

    #[test]
    fn matrix_22_a_watcher_that_dies_is_known_said_once_and_hangs_no_listing() {
        let folder = tempfile::tempdir().unwrap();
        let mut session = Session::default().with_path(folder.path().join(FILE_NAME)).following(100);
        let (watcher, machine) = Watcher::stand_in();
        session.watch_with(watcher);
        machine.burst();
        assert!(session.wants_listing(0), "a settled burst asked for no listing");
        assert!(session.watching());
        machine.end();
        assert!(!session.wants_listing(10));
        assert!(!session.watching(), "the session did not learn its watcher stopped");
        assert!(session.take_watch_notice().is_some(), "the stop was not said");
        assert!(session.take_watch_notice().is_none(), "the stop was said twice");
        session.list_after(20, REFRESH_DELAY_MS);
        assert!(session.wants_listing(20 + REFRESH_DELAY_MS), "the refresh button stopped listing");
    }
}
