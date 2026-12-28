//! Updates as Settings and the window ask for them. How Chilpa updates itself
//! is `chilpa-app-updates`.
use crate::{settings_rows::SettingsRow, Chilpa};
use chilpa_app_updates::Updates;

impl Chilpa {
    pub(crate) fn updates_setting(&mut self, key: &str, value: &str) -> bool {
        if key != "updates.automatic" || !matches!(value, "true" | "false") { return false; }
        if self.remember_preference_checked(key, value).is_err() { return false; }
        self.updates().view()["automatic"] = (value == "true").into();
        true
    }

    pub(crate) fn updates_maintenance(&mut self, key: &str) -> Option<String> {
        match key {
            "updates.check" => { self.appimage_updates_check(false); Some(String::new()) }
            "updates.changelog" => { self.onboarding_command("whatsNew"); Some(String::new()) }
            _ => None,
        }
    }

    pub(crate) fn updates_settings_row(&mut self, row: &mut SettingsRow) -> bool {
        if !row.key.starts_with("updates.") { return false; }
        let offline = self.offline();
        let state = self.updates().view();
        match row.key.as_str() {
            // The store checks; there is nothing here to turn on or press.
            "updates.automatic" | "updates.check" if state["can_check"] == false => row.control.clear(),
            "updates.automatic" => row.value = (state["automatic"] == true).to_string(),
            "updates.current" | "updates.installation" => {
                row.kind = 2;
                row.control = "none".into();
                let value = state[if row.key == "updates.current" { "current_version" } else { "installation" }].as_str().unwrap_or_default();
                row.value = if value == "System / manual" { chilpa_i18n::t("System / manual") } else { value.into() };
            }
            "updates.check" => {
                if offline || state["busy"] == true || state["phase"] == "ready" { row.control = "buttonBusy".into(); }
                row.action = match state["phase"].as_str().unwrap_or_default() {
                    "checking" => chilpa_i18n::t("Checking…"),
                    "downloading" => chilpa_i18n::t("Downloading update…"),
                    "installing" => chilpa_i18n::t("Preparing the updated AppImage…"),
                    "cancelling" => chilpa_i18n::t("Cancelling update…"),
                    "ready" => chilpa_i18n::t("Update ready"),
                    _ => chilpa_i18n::t("Check"),
                };
                row.description = if offline { chilpa_i18n::t("Offline") }
                    else { match state["phase"].as_str().unwrap_or_default() {
                        "current" => chilpa_i18n::t("Chilpa is up to date."),
                        "available" => chilpa_i18n::t_args("Version {} is available.", &[state["version"].as_str().unwrap_or_default()]),
                        "error" => chilpa_i18n::t("The update check failed. Try again."),
                        _ => String::new(),
                    } };
            }
            _ => (),
        }
        true
    }

    fn updates(&mut self) -> &Updates {
        if self.appimage_updates.is_none() {
            self.appimage_updates = Some(Updates::new(self.preference("updates.automatic").as_deref() != Some("false")));
        }
        self.appimage_updates.as_ref().unwrap()
    }
    pub fn appimage_updates_json(&mut self) -> String {
        let offline = self.offline();
        let mut state = self.updates().view();
        state["offline"] = offline.into();
        state.to_string()
    }
    pub fn appimage_updates_check(&mut self, automatic: bool) {
        // The start's own check waits for the library, and runs after it.
        if automatic && self.library_upgrading() {
            self.upgrade.update_check_waits = true;
            return;
        }
        if automatic && !self.updates().claim_launch_check() { return; }
        self.updates().start(false);
    }
    pub fn appimage_updates_download(&mut self) { self.updates().start(true); }
    pub fn appimage_updates_cancel(&mut self) { self.updates().cancel(); }
    pub fn appimage_updates_automatic(&mut self, on: bool) {
        self.updates_setting("updates.automatic", if on { "true" } else { "false" });
    }
    pub fn appimage_updates_restart(&mut self) -> bool { self.updates().restart() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sandboxed() -> Chilpa {
        let mut app = Chilpa::new();
        app.appimage_updates = Some(Updates::sandboxed(true, chilpa_dirs::Sandbox::Flatpak));
        app
    }

    fn row(app: &mut Chilpa, key: &str) -> SettingsRow {
        let mut row = SettingsRow { key: key.into(), control: "button".into(), ..Default::default() };
        app.updates_settings_row(&mut row);
        row
    }

    #[test]
    fn settings_show_the_actual_operation_and_disable_checks_after_publication() {
        let mut app = sandboxed();
        for (state, said) in [(json!({"phase":"downloading","busy":true}), "Downloading update…"), (json!({"phase":"ready","busy":false}), "Update ready")] {
            *app.updates().view() = state;
            let row = row(&mut app, "updates.check");
            assert_eq!((row.control, row.action), ("buttonBusy".to_string(), chilpa_i18n::t(said)));
        }
    }

    #[test]
    fn a_sandboxed_copy_offers_no_check_and_keeps_its_changelog() {
        let mut app = sandboxed();
        assert!(row(&mut app, "updates.automatic").control.is_empty(), "the toggle is left out");
        assert!(row(&mut app, "updates.check").control.is_empty(), "the button is left out");
        assert_eq!(row(&mut app, "updates.installation").value, "Flatpak");
        assert_eq!(row(&mut app, "updates.changelog").control, "button", "the changelog stays");
        assert_eq!(app.updates_maintenance("updates.check"), Some(String::new()));
        assert_eq!(app.updates().view()["phase"], "idle", "a stale check press asks nothing");
    }
}
