//! A plugin system, a plugin and a preferences file that are none.
//!
//! The plugin system is as the real one where it matters: what it has loaded
//! is not always what is on disk, loading a plugin again starts it if it is
//! approved, and an approval is kept as what was asked for then. The plugin
//! answers as version 0.1.4 of the real one does: a form of another revision
//! comes back with nothing done, turning it on goes for the models by itself,
//! and a download that fails shows only in its status.
//!
//! It also keeps the listener's side of the story, on its own, and notes in
//! `wrong` whatever was done without a word from them.

use crate::host::{Fault, Host, Installed, Word};
use crate::prefs::{cancels_models, flag, Store, MODELS_CANCELLED, ON};
use crate::will::Will;
use chilpa_plugin::catalog::CatalogEntry;
use chilpa_plugin::manifest::Asked;
use chilpa_plugin::{Capability, Kind, Manifest, Runtime};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

pub(crate) const PACKAGE: u64 = 45_000_000;
pub(crate) const MODELS: u64 = 21_112_394;
/// Calls after which an order is taken for one that never ends.
const ENDLESS: usize = 6_000;

/// What closing Chilpa looks like from inside: nothing after it runs.
pub(crate) struct Closed;

/// A moment around a call to the host, or to the store.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment {
    pub(crate) call: &'static str,
    /// Counted from the last time `calls` was set to zero, from one.
    pub(crate) number: usize,
    /// It was called and did nothing yet; if not, it did and did not return.
    pub(crate) before: bool,
}

type Hook = Box<dyn FnMut(Moment) + Send>;

/// A yes as the listener gave it.
#[derive(Clone)]
struct Given {
    asks: Asked,
    installed: bool,
    approved: bool,
}

#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) kept: BTreeMap<String, String>,
    pub(crate) offline: bool,
    /// The catalog as kept, and as the network has it.
    pub(crate) offer: Option<CatalogEntry>,
    pub(crate) published: Option<CatalogEntry>,
    /// The manifest inside the package the catalog names. Without one, the
    /// package comes and nothing is put in place.
    pub(crate) package: Option<Manifest>,

    /// The bytes of the manifest in the plugin's folder.
    pub(crate) disk: Option<String>,
    /// The manifest the plugin system read when it last loaded the plugin.
    loaded: Option<Manifest>,
    pub(crate) granted: Option<Asked>,
    pub(crate) running: bool,
    /// `stop` was called and `start` was not since.
    held: bool,
    pub(crate) no_runtime: bool,

    /// The plugin's own files: they outlive its process.
    pub(crate) enabled: bool,
    pub(crate) models: bool,
    revision: u64,
    /// Looks left until its download ends. It goes with the process.
    pub(crate) download: Option<u32>,
    problem: String,

    pub(crate) refreshed: u32,
    pub(crate) packages: u32,
    pub(crate) fetched: u32,
    pub(crate) starts: u32,
    pub(crate) approvals: u32,
    pub(crate) stops: u32,
    pub(crate) fail_package: bool,
    pub(crate) fail_approval: bool,
    pub(crate) fail_models: bool,
    pub(crate) fail_saving: bool,
    /// Forms somebody else sends between this one's opening and its sending.
    pub(crate) others: u32,
    /// It ends as soon as it starts.
    pub(crate) broken: bool,
    /// It runs and answers nothing.
    pub(crate) hung: bool,
    /// Its download never moves.
    pub(crate) stuck: bool,
    /// Its download goes on for as long as the test wants it: no time
    /// passes, so it neither ends nor stalls.
    pub(crate) fetching: bool,
    /// It says nothing of a download that was cancelled, as after a restart.
    pub(crate) mute: bool,
    pub(crate) clock: Duration,

    /// What was done to the world, in order.
    pub(crate) done: Vec<&'static str>,
    pub(crate) calls: usize,
    /// Somebody waits for the disk.
    writing: bool,

    /// Times Moods was turned off.
    times_off: usize,
    given: Option<Given>,
    /// The listener asked for Moods and did not turn the plugin off since.
    may_enable: bool,
    /// Moods knows the plugin was on.
    seen_on: bool,
    pub(crate) wrong: Vec<String>,
}

#[derive(Default)]
pub(crate) struct World {
    facts: Mutex<Facts>,
    hook: Mutex<Option<Hook>>,
    /// Chilpa's, which hears what is taken back in Plugins.
    will: Mutex<Weak<Will>>,
}

pub(crate) fn network(domain: &str) -> Capability {
    Capability::Network { domains: vec![domain.into()] }
}

pub(crate) fn manifest(version: &str, capabilities: Vec<Capability>) -> Manifest {
    let value = json!({"id": "app.example.analyzer", "name": "Analyzer", "version": version, "api_version": 1, "kind": "analyzer",
        "runtime": "process", "description": format!("Notice of {version}"), "capabilities": capabilities});
    read(&value.to_string()).unwrap()
}

/// What the plugin really asks for.
pub(crate) fn usual() -> Vec<Capability> {
    vec![network("models.example.org"), Capability::Storage]
}

/// More than `usual`: what the catalog does not say.
pub(crate) fn greedy() -> Vec<Capability> {
    vec![network("models.example.org"), Capability::Storage, Capability::LibraryRead]
}

pub(crate) fn entry() -> CatalogEntry {
    CatalogEntry {
        id: "app.example.analyzer".into(),
        version: "0.1.4".into(),
        description: "Notice of the catalog".into(),
        platform_build: true,
        kind: Some(Kind::Analyzer),
        permissions: Some(usual()),
        package_bytes: Some(PACKAGE),
        extra_bytes: Some(MODELS),
        ..CatalogEntry::default()
    }
}

fn read(bytes: &str) -> Option<Manifest> {
    Manifest::parse_for_runtime(bytes, Runtime::Process).ok()
}

fn bytes(manifest: &Manifest) -> String {
    serde_json::to_string(manifest).unwrap()
}

/// What happens around Moods, and never through it.
impl World {
    /// Nothing installed, and a catalog that offers the plugin.
    pub(crate) fn new() -> Arc<Self> {
        let world = Self::default();
        {
            let mut facts = world.facts();
            facts.offer = Some(entry());
            facts.published = Some(entry());
            facts.package = Some(manifest("0.1.4", usual()));
            facts.revision = 1;
        }
        Arc::new(world)
    }

    pub(crate) fn facts(&self) -> MutexGuard<'_, Facts> {
        self.facts.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn kept(&self, key: &str) -> Option<String> {
        self.facts().kept.get(key).cloned()
    }

    /// Packages and sets of models that came whole.
    pub(crate) fn downloads(&self) -> (u32, u32) {
        let facts = self.facts();
        (facts.packages, facts.fetched)
    }

    pub(crate) fn approvals(&self) -> u32 {
        self.facts().approvals
    }

    /// Whether the plugin is on in its own settings, and whether it runs.
    pub(crate) fn alive(&self) -> (bool, bool) {
        let facts = self.facts();
        (facts.enabled, facts.running)
    }

    /// How many times that was done.
    pub(crate) fn times(&self, what: &str) -> usize {
        self.facts().done.iter().filter(|done| **done == what).count()
    }

    /// Has `hook` called around every call from the next one on.
    pub(crate) fn around(&self, hook: impl FnMut(Moment) + Send + 'static) {
        self.facts().calls = 0;
        *self.hook.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Box::new(hook));
    }

    pub(crate) fn writing(&self) -> bool {
        self.facts().writing
    }

    /// Whether anything can happen during a call.
    pub(crate) fn disturbed(&self) -> bool {
        self.hook.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).is_some()
    }

    /// Nobody hooks in any more.
    pub(crate) fn undisturbed(&self) {
        *self.hook.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    fn at(&self, call: &'static str, before: bool) {
        let number = {
            let mut facts = self.facts();
            facts.calls += usize::from(before);
            if facts.calls > ENDLESS {
                drop(facts);
                panic!("it never ends");
            }
            facts.calls
        };
        self.moment(Moment { call, number, before });
    }

    fn moment(&self, moment: Moment) {
        let hook = self.hook.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        if let Some(mut hook) = hook {
            hook(moment);
            *self.hook.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(hook);
        }
    }

    /// Chilpa opens again: its plugins are loaded, and whatever is approved
    /// starts. No word of the listener's is left from before.
    pub(crate) fn reopen(&self) {
        self.undisturbed();
        let mut facts = self.facts();
        facts.writing = false;
        // Before any plugin is loaded.
        facts.held = facts.kept.get(ON).is_some_and(|on| on == "false");
        facts.given = None;
        facts.may_enable = false;
        facts.seen_on = false;
        facts.calls = 0;
        facts.load();
    }

    pub(crate) fn hears(&self, will: &Arc<Will>) {
        *self.will.lock().unwrap() = Arc::downgrade(will);
    }

    fn taken_back(&self) {
        if let Some(will) = self.will.lock().unwrap().upgrade() {
            will.take_back();
        }
        self.facts().given = None;
    }

    /// In Plugins: a package from a ZIP, or an update.
    pub(crate) fn plugins_install(&self, manifest: &Manifest) {
        let mut facts = self.facts();
        facts.disk = Some(bytes(manifest));
        facts.load();
    }

    pub(crate) fn plugins_approve(&self) {
        let mut facts = self.facts();
        facts.granted = facts.loaded.as_ref().map(Manifest::asks_for);
        facts.load();
    }

    pub(crate) fn plugins_revoke(&self) {
        self.taken_back();
        let mut facts = self.facts();
        facts.granted = None;
        facts.load();
    }

    /// Its approval, its files and its models go too.
    pub(crate) fn plugins_remove(&self) {
        self.taken_back();
        let mut facts = self.facts();
        facts.granted = None;
        facts.disk = None;
        facts.enabled = false;
        facts.models = false;
        facts.load();
    }

    /// Nothing fails any more, and the catalog says what its package asks for.
    pub(crate) fn mend(&self) {
        let mut facts = self.facts();
        (facts.offline, facts.no_runtime) = (false, false);
        (facts.fail_package, facts.fail_approval, facts.fail_models, facts.fail_saving) = (false, false, false, false);
        (facts.broken, facts.hung, facts.stuck, facts.fetching, facts.mute, facts.others) = (false, false, false, false, false, 0);
        facts.offer = Some(entry());
        facts.published = Some(entry());
        facts.package = Some(manifest("0.1.4", usual()));
        facts.load();
    }

    /// Any of the reasons the plugin system has to load a plugin again.
    pub(crate) fn plugins_reload(&self) {
        self.facts().load();
    }

    /// The folder changes under the plugin system, which knows nothing of it.
    pub(crate) fn swap(&self, manifest: &Manifest) {
        self.facts().disk = Some(bytes(manifest));
    }

    /// The listener presses a button in the plugin's own settings.
    pub(crate) fn own_form(&self, action: &str) {
        let mut facts = self.facts();
        if !facts.running || facts.hung {
            return;
        }
        let revision = facts.revision;
        let was_on = facts.enabled;
        if facts.submit(&json!({"revision": revision, "action": action})).is_ok() {
            if let Some(cancelled) = cancels_models(action) {
                facts.kept.insert(MODELS_CANCELLED.into(), flag(cancelled).into());
            }
        }
        if was_on && !facts.enabled && facts.seen_on {
            facts.may_enable = false;
        }
    }

    /// The listener turned Moods off.
    pub(crate) fn heard_off(&self) {
        let mut facts = self.facts();
        facts.times_off += 1;
        facts.given = None;
        facts.may_enable = false;
    }

    pub(crate) fn times_off(&self) -> usize {
        self.facts().times_off
    }

    /// The question on screen is not one any more: no yes to it counts.
    pub(crate) fn unasked(&self) {
        self.facts().given = None;
    }

    /// An order for Moods to be on begins, with the yes it brings.
    pub(crate) fn heard_on(&self, asks: Option<Asked>) {
        let mut facts = self.facts();
        facts.may_enable = true;
        if let Some(asks) = asks {
            facts.given = Some(Given { asks, installed: false, approved: false });
        }
    }

    pub(crate) fn order_begins(&self) {
        let mut facts = self.facts();
        facts.calls = 0;
        facts.seen_on = false;
    }
}

impl Store for World {
    fn read(&self, key: &str) -> Option<String> {
        self.kept(key)
    }

    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        self.facts().writing = true;
        self.at("write", true);
        let done = {
            let mut facts = self.facts();
            if facts.fail_saving {
                Err("the disk is full".into())
            } else {
                facts.kept.insert(key.into(), value.into());
                facts.done.push("write");
                Ok(())
            }
        };
        self.at("write", false);
        self.facts().writing = false;
        done
    }
}

impl Facts {
    fn on_disk(&self) -> Option<Manifest> {
        self.disk.as_deref().and_then(read)
    }

    fn is_old(&self) -> bool {
        self.on_disk().is_some_and(|manifest| manifest.version == "0.1.3")
    }

    fn covers(&self, manifest: &Manifest) -> bool {
        self.granted.as_ref().is_some_and(|granted| manifest.asks_for().beyond(granted).is_empty())
    }

    pub(crate) fn approved(&self) -> bool {
        self.on_disk().is_some_and(|manifest| self.covers(&manifest))
    }

    /// A plugin put there and approved before any of this.
    pub(crate) fn already_approved(&mut self, manifest: &Manifest) {
        self.disk = Some(bytes(manifest));
        self.granted = Some(manifest.asks_for());
        self.load();
    }

    /// Ends its process, reads its folder and starts it if it is approved,
    /// unless it is held.
    fn load(&mut self) {
        self.end();
        self.loaded = self.on_disk();
        if self.approved() && !self.held {
            self.begin();
        }
    }

    fn end(&mut self) {
        self.running = false;
        self.download = None;
        self.problem.clear();
    }

    fn begin(&mut self) {
        self.running = !self.broken;
        self.revision = 1;
    }

    fn status(&self) -> Value {
        let state = if !self.enabled {
            "disabled"
        } else if self.download.is_some() {
            "downloading"
        } else if self.models {
            "ready"
        } else {
            "missing"
        };
        let mut answer = json!({"enabled": self.enabled, "ready": state == "ready", "downloading": state == "downloading", "state": state});
        if let Some(left) = self.download {
            answer["progress"] = json!({"file": "a.onnx", "index": 1, "done": MODELS / u64::from(left + 1), "total": MODELS});
        }
        if state == "missing" && !self.problem.is_empty() {
            answer["error"] = self.problem.clone().into();
        }
        answer
    }

    fn form(&self) -> Value {
        let mut actions = Vec::new();
        if self.download.is_some() {
            actions.push("cancel");
            if self.enabled {
                actions.push("disable");
            }
        } else {
            actions.push(if self.enabled { "disable" } else { "enable" });
            if self.enabled && !self.models {
                actions.push("download");
            }
            if self.models {
                actions.push("delete");
            }
        }
        let actions: Vec<_> = actions.into_iter().map(|key| json!({"key": key, "label": "", "fields": []})).collect();
        json!({"revision": self.revision, "form": {"fields": [], "actions": actions}})
    }

    fn fetch(&mut self) {
        self.problem.clear();
        if self.offline {
            self.problem = "Turn off offline mode to download models.".into();
        } else if !self.models {
            self.download = Some(2);
        }
    }

    fn submit(&mut self, params: &Value) -> Result<Value, Fault> {
        if params["revision"] != self.revision {
            return Ok(self.form());
        }
        let refused = Err(Fault::Said("it was refused".into()));
        match params["action"].as_str().unwrap() {
            "enable" => {
                self.enabled = true;
                self.fetch();
            }
            "disable" => {
                self.enabled = false;
                self.download = None;
                // Until 0.1.4 it took its models with it.
                self.models &= !self.is_old();
            }
            "cancel" => {
                if self.download.take().is_none() {
                    return refused;
                }
                if !self.mute {
                    self.problem = "Download cancelled.".into();
                }
            }
            "download" if self.enabled => self.fetch(),
            "delete" if self.download.is_none() => {
                self.enabled = false;
                self.models = false;
            }
            _ => return refused,
        }
        self.revision += 1;
        Ok(self.form())
    }

    /// Whether a yes stands for exactly this, now.
    fn given(&self, asks: &Asked) -> Option<&Given> {
        self.given.as_ref().filter(|given| given.asks.same_as(asks))
    }
}

impl Host for World {
    fn runs_here(&self) -> Result<(), String> {
        self.at("runs_here", true);
        let answer = if self.facts().no_runtime { Err("no sandbox".into()) } else { Ok(()) };
        self.at("runs_here", false);
        answer
    }

    fn offline(&self) -> bool {
        self.at("offline", true);
        let answer = self.facts().offline;
        self.at("offline", false);
        answer
    }

    fn offer(&self) -> Option<CatalogEntry> {
        self.at("offer", true);
        let answer = {
            let facts = self.facts();
            let mut offer = facts.offer.clone();
            // Another package has another digest.
            if let (Some(offer), Some(package)) = (&mut offer, &facts.package) {
                offer.digest.value = chilpa_plugin::manifest::revision(bytes(package).as_bytes());
            }
            offer
        };
        self.at("offer", false);
        answer
    }

    fn refresh(&self) -> Result<(), Fault> {
        self.at("refresh", true);
        {
            let mut facts = self.facts();
            facts.refreshed += 1;
            facts.offer = facts.published.clone();
        }
        self.at("refresh", false);
        Ok(())
    }

    fn installed(&self) -> Result<Option<Installed>, Fault> {
        self.at("installed", true);
        let answer = {
            let facts = self.facts();
            match (&facts.disk, facts.on_disk()) {
                (None, _) => Ok(None),
                (Some(_), None) => Err(Fault::Said("the manifest cannot be read".into())),
                (Some(revision), Some(manifest)) => Ok(Some(Installed { approved: facts.covers(&manifest), revision: revision.clone(), manifest })),
            }
        };
        self.at("installed", false);
        answer
    }

    fn install(&self, _: &CatalogEntry, word: &Word, told: &mut dyn FnMut(Option<u64>) -> bool) -> Result<String, Fault> {
        {
            let mut facts = self.facts();
            if !facts.given(word.shown).is_some_and(|given| !given.installed) {
                facts.wrong.push("installed without a yes".into());
            }
        }
        self.at("install", true);
        let number = self.facts().calls;
        for bytes in [PACKAGE / 2, PACKAGE] {
            // Not under the lock: the listener may do anything meanwhile.
            if !told(Some(bytes)) {
                return Err(Fault::Left);
            }
        }
        // Nobody waits any more, and the plugin system is not locked yet.
        self.at("place", true);
        self.at("place", false);
        let stands = (word.stands)();
        {
            let mut facts = self.facts();
            if facts.offline {
                return Err(Fault::Said("there is no network".into()));
            }
            if facts.fail_package {
                return Err(Fault::Said("the package does not match its checksum".into()));
            }
            facts.packages += 1;
            if !stands {
                return Err(Fault::Left);
            }
            if facts.disk.as_deref() != word.replaces {
                return Err(Fault::Changed);
            }
            if let Some(asks) = facts.package.as_ref().map(Manifest::asks_for).filter(|asks| word.replaces.is_some() && !asks.same_as(word.shown)) {
                return Err(Fault::Asks(Box::new(asks)));
            }
            if facts.given.is_none() {
                facts.wrong.push("put in place without a yes".into());
            }
            if let Some(given) = &mut facts.given {
                given.installed = true;
            }
            facts.end();
            facts.disk = facts.package.as_ref().map(bytes);
            facts.loaded = facts.package.clone();
            facts.done.push("install");
        }
        let revision = self.facts().disk.clone().unwrap_or_default();
        self.moment(Moment { call: "install", number, before: false });
        Ok(revision)
    }

    fn approve(&self, revision: &str, asks: &Asked) -> Result<(), Fault> {
        // A word that stood when it was called stands for the call.
        let given = self.facts().given.clone();
        self.at("approve", true);
        {
            let mut facts = self.facts();
            if facts.fail_approval {
                return Err(Fault::Said("the approval could not be saved".into()));
            }
            let Some(manifest) = facts.on_disk().filter(|manifest| facts.disk.as_deref() == Some(revision) && manifest.asks_for().same_as(asks)) else {
                return Err(Fault::Changed);
            };
            if !given.is_some_and(|given| !given.approved && given.asks.same_as(&manifest.asks_for())) {
                facts.wrong.push(format!("approved without a yes: {:?}", manifest.capabilities));
            }
            if let Some(given) = &mut facts.given {
                given.approved = true;
            }
            facts.granted = Some(manifest.asks_for());
            facts.approvals += 1;
            facts.done.push("approve");
        }
        self.at("approve", false);
        Ok(())
    }

    fn start(&self) -> Result<(), Fault> {
        self.at("start", true);
        {
            let mut facts = self.facts();
            if !facts.approved() {
                return Err(Fault::Changed);
            }
            facts.held = false;
            facts.starts += 1;
            if !facts.running {
                facts.load();
            }
            facts.done.push("start");
        }
        self.at("start", false);
        Ok(())
    }

    fn stop(&self) {
        self.at("stop", true);
        {
            let mut facts = self.facts();
            facts.end();
            facts.held = true;
            facts.stops += 1;
        }
        self.at("stop", false);
    }

    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault> {
        let call = match (method, params["action"].as_str()) {
            ("analysis.status", _) => "status",
            ("settings.open", _) => "open",
            ("settings.submit", Some("enable")) => "enable",
            ("settings.submit", Some("disable")) => "disable",
            ("settings.submit", Some("download")) => "fetch",
            ("settings.submit", Some("cancel")) => "cancel",
            ("settings.submit", Some("delete")) => "delete",
            other => panic!("{other:?} is not one of the plugin's methods"),
        };
        let may_enable = self.facts().may_enable;
        self.at(call, true);
        let answer = {
            let mut facts = self.facts();
            if facts.running && facts.hung {
                facts.clock += timeout;
            }
            if !facts.running || facts.hung {
                Err(Fault::Gone)
            } else {
                match call {
                    "status" => {
                        facts.seen_on |= facts.enabled;
                        Ok(facts.status())
                    }
                    "open" => {
                        let form = facts.form();
                        if facts.others > 0 {
                            facts.others -= 1;
                            facts.revision += 1;
                        }
                        Ok(form)
                    }
                    _ => {
                        let was_on = facts.enabled;
                        let answer = facts.submit(&params);
                        if facts.enabled && !was_on && !may_enable {
                            facts.wrong.push("turned on without being asked".into());
                        }
                        facts.seen_on |= facts.enabled;
                        facts.done.push(call);
                        answer
                    }
                }
            }
        };
        self.at(call, false);
        answer
    }

    fn space(&self) -> u64 {
        if self.facts().models { MODELS } else { 0 }
    }

    fn wait(&self, time: Duration) {
        self.at("wait", true);
        let held = self.facts().fetching;
        if held {
            std::thread::sleep(Duration::from_millis(1));
        } else {
            let mut facts = self.facts();
            facts.clock += time;
            match facts.download {
                Some(_) if facts.stuck => {}
                Some(0) if facts.fail_models => {
                    facts.download = None;
                    facts.problem = "A model failed its size or SHA-256 check.".into();
                }
                Some(0) => {
                    facts.download = None;
                    facts.models = true;
                    facts.fetched += 1;
                }
                Some(left) => facts.download = Some(left - 1),
                None => {}
            }
        }
        self.at("wait", false);
    }

    fn now(&self) -> Duration {
        self.facts().clock
    }
}
