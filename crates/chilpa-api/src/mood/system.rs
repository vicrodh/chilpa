//! The plugin system as `chilpa-moods` needs it: what goes for the analyzer
//! and no other plugin, over the parts that serve them all.

use crate::natives::Natives;
use crate::plugins::Plugins;
use crate::PluginRepositories;
use chilpa_library::store::sonic::ANALYZER;
use chilpa_moods::{Fault, Installed, Prefs, Store, Word, ON};
use chilpa_plugin::catalog::CatalogEntry;
use chilpa_plugin::download::Halt;
use chilpa_plugin::manifest::Asked;
use chilpa_plugin::native::NativeError;
use chilpa_plugin::{Manifest, Runtime};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Where its plugin comes from.
const CATALOG: &str = "native";

/// The window's preferences. The switch is told apart: whoever saves it is on
/// a thread that may wait, and has to know whether it is on the disk.
pub(crate) struct Kept;

impl Store for Kept {
    fn read(&self, key: &str) -> Option<String> {
        chilpa_core::settings::load().window.remove(key)
    }

    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        if key != ON {
            return chilpa_core::settings::keep_value(key, value);
        }
        chilpa_core::settings::update_value(key, |_| Ok((value.to_owned(), ())))
    }
}

/// The listener turned Moods off, and its plugin does not start until it is
/// on again. Where they never chose, the plugin is one like any other.
pub(crate) fn turned_off() -> bool {
    Kept.read(ON).as_deref() == Some("false")
}

/// The listener pressed `action` in the settings of the plugin `id`, which
/// took it.
pub(crate) fn pressed(id: &str, action: &Value) {
    if id != ANALYZER {
        return;
    }
    if let Err(error) = Prefs::new(Arc::new(Kept)).pressed(action.as_str().unwrap_or("")) {
        eprintln!("moods: what was pressed in its plugin could not be kept: {error}");
    }
}

pub(crate) struct System {
    /// `None` until the plugins are loaded.
    plugins: Mutex<Option<Arc<Mutex<Plugins>>>>,
    root: PathBuf,
    began: Instant,
}

impl System {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { plugins: Mutex::default(), root, began: Instant::now() }
    }

    pub(crate) fn attach(&self, plugins: Arc<Mutex<Plugins>>) {
        *self.plugins.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(plugins);
    }

    fn loaded(&self) -> Result<Arc<Mutex<Plugins>>, Fault> {
        let plugins = self.plugins.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        plugins.ok_or_else(|| Fault::Said(chilpa_i18n::t("the plugin sandbox is not started")))
    }

    fn natives(&self) -> Result<Arc<Natives>, Fault> {
        Ok(locked(&*self.loaded()?).natives.clone())
    }

    fn folder(&self) -> PathBuf {
        self.root.join(ANALYZER)
    }

    fn repositories(&self) -> Result<PluginRepositories, Fault> {
        crate::plugins::catalogs(&self.root).map_err(Fault::Said)
    }

    fn manifest(&self) -> Result<Option<(Manifest, String)>, Fault> {
        let found = chilpa_plugin::manifest::installed(&self.folder(), Runtime::Process).map_err(Fault::Said)?;
        if found.as_ref().is_some_and(|(manifest, _)| manifest.id != ANALYZER) { Err(Fault::Changed) } else { Ok(found) }
    }
}

fn locked(plugins: &Mutex<Plugins>) -> MutexGuard<'_, Plugins> {
    plugins.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl chilpa_moods::Host for System {
    fn runs_here(&self) -> Result<(), String> {
        self.natives().map_err(|_| chilpa_i18n::t("the plugin sandbox is not started"))?.availability()
    }

    fn offline(&self) -> bool {
        chilpa_core::network::current().offline
    }

    fn offer(&self) -> Option<CatalogEntry> {
        self.repositories().ok()?.cached(CATALOG).ok()?.into_iter().find(|entry| entry.id == ANALYZER && entry.adapter == "native")
    }

    fn refresh(&self) -> Result<(), Fault> {
        self.repositories()?.refresh(CATALOG, "EN").map(drop).map_err(Fault::Said)
    }

    fn installed(&self) -> Result<Option<Installed>, Fault> {
        let Some((manifest, revision)) = self.manifest()? else { return Ok(None) };
        let approved = locked(&*self.loaded()?).covers(&manifest);
        Ok(Some(Installed { manifest, revision, approved }))
    }

    fn install(&self, offer: &CatalogEntry, word: &Word, told: &mut dyn FnMut(Option<u64>) -> bool) -> Result<String, Fault> {
        let plugins = self.loaded()?;
        let package = self.repositories()?.stage_entry(offer, told).map_err(|halt| match halt {
            Halt::Left => Fault::Left,
            Halt::Failed(reason) => Fault::Said(reason),
        })?;
        let mut plugins = locked(&plugins);
        // Whoever changes a plugin has the same lock, so this holds to the end.
        if !(word.stands)() {
            return Err(Fault::Left);
        }
        if self.offline() {
            return Err(Fault::Said(chilpa_core::network::blocked()));
        }
        if self.manifest()?.map(|(_, revision)| revision).as_deref() != word.replaces {
            return Err(Fault::Changed);
        }
        let asks = crate::native_install::check(&package, offer).map_err(Fault::Said)?.1.asks_for();
        if word.replaces.is_some() && !asks.same_as(word.shown) {
            return Err(Fault::Asks(Box::new(asks)));
        }
        // An approval may be left from before, and it is not this one's yes.
        let held = plugins.natives.hold(ANALYZER);
        plugins.stop_for_update(ANALYZER);
        let replaced = crate::native_install::replace(&self.root, &package, offer, CATALOG).and_then(|swap| swap.commit());
        match &replaced {
            Ok(()) => plugins.reload_one(ANALYZER),
            Err(_) => {
                if !held { plugins.natives.release(ANALYZER); }
                plugins.restore_update(ANALYZER);
            }
        }
        if !held { plugins.natives.release(ANALYZER); }
        replaced.map_err(Fault::Said)?;
        self.manifest()?.map(|(_, revision)| revision).ok_or(Fault::Gone)
    }

    fn approve(&self, revision: &str, asks: &Asked) -> Result<(), Fault> {
        let plugins = self.loaded()?;
        let mut plugins = locked(&plugins);
        match self.manifest()? {
            Some((manifest, found)) if found == revision && manifest.asks_for().same_as(asks) => plugins.approve_update(&manifest).map_err(Fault::Said),
            _ => Err(Fault::Changed),
        }
    }

    fn start(&self) -> Result<(), Fault> {
        let plugins = self.loaded()?;
        let mut plugins = locked(&plugins);
        let covered = self.manifest()?.is_some_and(|(manifest, _)| plugins.covers(&manifest));
        if !covered {
            return Err(Fault::Changed);
        }
        let held = plugins.natives.release(ANALYZER);
        if !held && plugins.natives.is_native(ANALYZER) {
            // One that ended is on its way back once it is asked for.
            let _ = plugins.natives.client(ANALYZER);
            return Ok(());
        }
        // Whatever kept it from starting before is tried again.
        plugins.start_again(ANALYZER);
        if plugins.natives.is_native(ANALYZER) {
            return Ok(());
        }
        let problem = plugins.list().into_iter().find(|plugin| plugin.id == ANALYZER).map(|plugin| plugin.problem).unwrap_or_default();
        Err(if problem.is_empty() { Fault::Gone } else { Fault::Said(problem) })
    }

    fn stop(&self) {
        let Ok(plugins) = self.loaded() else { return };
        let mut plugins = locked(&plugins);
        plugins.natives.hold(ANALYZER);
        // Listed again, with why it does not run.
        if self.folder().exists() {
            plugins.reload_one(ANALYZER);
        } else {
            plugins.natives.stop(ANALYZER);
        }
    }

    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault> {
        self.natives()?.call_raw(ANALYZER, method, params, timeout).map_err(|error| match error {
            NativeError::Closed | NativeError::Timeout | NativeError::Busy => Fault::Gone,
            error => Fault::Said(error.to_string()),
        })
    }

    fn space(&self) -> u64 {
        chilpa_moods::bytes_under(&chilpa_dirs::cache().join("plugins").join(ANALYZER))
    }

    fn wait(&self, time: Duration) {
        std::thread::sleep(time);
    }

    fn now(&self) -> Duration {
        self.began.elapsed()
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
