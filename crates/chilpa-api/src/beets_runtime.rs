//! Settings own the optional metadata engine and its private installation.
mod managed;
mod packages;
pub(crate) use managed::Managed;
use crate::{Chilpa, SettingsRow};

pub(crate) const ENGINE: &str = "metadata.engine";
pub(crate) const PYTHON: &str = "metadata.beetsPython";
const INSTALL: &str = "metadata.beets.install";
const CHECK: &str = "metadata.beets.check";
const STATUS: &str = "metadata.beets.status";

/// Whether a lookup with this environment accepts only the beets the bridge
/// was tested with: Chilpa's own copy does, one the listener chose does not.
pub(crate) fn tested_only(python: &str) -> bool {
    packages::is_managed(python)
}

impl Chilpa {
    pub(crate) fn metadata_batch_beets_runtime(&self) -> Option<String> {
        self.beets_runtime.as_ref().and_then(Managed::verified_runtime)
    }
    pub(crate) fn metadata_batch_probe_beets(&mut self) {
        if !self.beets_runtime_busy() && !self.beets_runtime.as_ref().is_some_and(Managed::ready) {
            self.beets_runtime.get_or_insert_with(Managed::uninitialized).check_configured();
        }
    }
    pub(crate) fn metadata_batch_beets_status(&self) -> serde_json::Value {
        match &self.beets_runtime {
            Some(manager) => serde_json::json!({"ready":manager.ready(),"busy":manager.busy(),
                "reason":if manager.ready() || manager.busy() { manager.view().message } else { chilpa_i18n::t("Check or install beets in Settings.") }}),
            None => serde_json::json!({"ready":false,"busy":false,"reason":chilpa_i18n::t("Check or install beets in Settings.")}),
        }
    }
    pub(crate) fn invalidate_beets_check(&mut self, runtime: &str) {
        if let Some(manager) = &mut self.beets_runtime { manager.forget_other(runtime); }
    }

    pub(crate) fn beets_python(&self) -> String {
        self.preference(PYTHON).filter(|value| !value.is_empty())
            .or_else(|| packages::installed().map(|installation| installation.python().to_string_lossy().into_owned()))
            .unwrap_or_default()
    }
    pub(crate) fn beets_runtime_busy(&self) -> bool {
        self.beets_runtime.as_ref().is_some_and(Managed::busy)
    }
    pub fn settings_working(&self, section: &str) -> bool {
        section == "moods" && self.moods.unsettled() || section == "library" && self.beets_runtime_busy() || section == "integrations" && self.scrobble_working()
    }
    pub(crate) fn advance_beets_runtime(&mut self) {
        let Some(result) = self.beets_runtime.as_mut().and_then(Managed::poll) else { return };
        if result {
            // A completed private installation becomes the default. A failed
            // or cancelled attempt leaves the previous preference intact.
            if let Err(error) = self.remember_preference_checked(PYTHON, "") {
                self.now.error = error;
            }
        }
    }
    fn beets_manager(&mut self) -> &mut Managed {
        self.beets_runtime.get_or_insert_with(Managed::new)
    }
    pub(crate) fn beets_setting(&mut self, key: &str, value: &str) -> bool {
        let accepted = match key {
            ENGINE => self.metadata_set_engine(value),
            PYTHON => self.metadata_set_beets_runtime(value),
            _ => return false,
        };
        if !accepted { self.now.error = chilpa_i18n::t("The beets setting could not be changed while a task is running."); }
        true
    }
    pub(crate) fn beets_maintenance(&mut self, key: &str) -> Option<String> {
        match key {
            INSTALL => {
                if self.beets_runtime_busy() {
                    self.beets_manager().cancel();
                } else if self.offline() {
                    return Some(chilpa_core::network::blocked());
                } else {
                    self.metadata_cancel_lookup();
                    let lease = self.metadata_beets_lease();
                    let previous = self.beets_python();
                    self.beets_manager().install(previous, lease);
                }
            }
            CHECK => {
                if self.beets_runtime_busy() { self.beets_manager().cancel(); }
                else {
                    let python = self.beets_python();
                    self.beets_manager().check(python);
                }
            }
            _ => return None,
        }
        Some(String::new())
    }
    pub(crate) fn beets_settings_row(&mut self, row: &mut SettingsRow) -> bool {
        if !matches!(row.key.as_str(), ENGINE | PYTHON | INSTALL | CHECK | STATUS) { return false; }
        let busy = self.beets_runtime_busy();
        match row.key.as_str() {
            ENGINE => {
                row.value = self.preference(ENGINE).unwrap_or_else(|| "native".into());
                row.options = vec!["Chilpa".into(), "beets".into()];
                row.values = vec!["native".into(), "beets".into()];
                if busy { row.control = "fixed".into(); }
            }
            PYTHON => {
                row.value = self.preference(PYTHON).unwrap_or_default();
                row.options = vec![chilpa_i18n::t("All files") + " (*)"];
                if !row.value.is_empty() { row.description = row.value.clone(); }
                if busy { row.control = "fileBusy".into(); }
            }
            STATUS => {
                let python = self.beets_python();
                row.kind = 2;
                row.control = "none".into();
                row.value = self.beets_manager().description(&python);
                row.description = python;
            }
            CHECK => {
                if busy && !self.beets_manager().view().installing { row.action = chilpa_i18n::t("Cancel check"); }
                else if busy || self.beets_python().is_empty() { row.control = "buttonBusy".into(); }
            }
            INSTALL => {
                let offline = self.offline();
                let view = self.beets_manager().view();
                row.description = view.message;
                if !packages::supported() || offline && !busy || busy && !view.installing {
                    row.control = "buttonBusy".into();
                    if offline { row.description = chilpa_core::network::blocked(); }
                } else {
                    row.action = if busy { chilpa_i18n::t("Cancel") }
                        else if packages::installed().is_some() { chilpa_i18n::t("Reinstall") }
                        // A copy Chilpa installed for another version is replaced by this one's.
                        else if let Some(old) = packages::outdated() {
                            row.description = chilpa_i18n::t_args("Chilpa installed beets {}; this version of Chilpa works with beets {}. Update it.", &[&old, packages::BEETS]);
                            chilpa_i18n::t("Update beets")
                        }
                        else { chilpa_i18n::t("Download and install") };
                    row.value = if busy { view.progress.to_string() } else { String::new() };
                }
            }
            _ => (),
        }
        true
    }
}

#[cfg(test)]
mod tests;
