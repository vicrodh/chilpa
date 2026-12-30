//! Protect my library, for the window (`chilpa_library_protection`).
use crate::settings_rows::SettingsRow;
use crate::Chilpa;
pub(crate) use chilpa_library_protection::Protection;
pub use chilpa_library_protection::{ENABLED, IGNORE, SIDECARS};

impl Chilpa {
    pub fn library_protected(&self) -> bool {
        Protection::kept().on
    }

    /// Sidecars are allowed while the library is protected.
    pub fn protected_sidecars(&self) -> bool {
        Protection::kept().sidecars
    }

    pub(crate) fn library_protection_setting(&mut self, key: &str, value: &str) -> bool {
        if !matches!(key, ENABLED | SIDECARS | IGNORE) || !matches!(value, "true" | "false") {
            return false;
        }
        let kept = self.remember_preference_checked(key, value).is_ok();
        // The library reads its sidecars again, or leaves them, once what
        // the switches say together changed: the scan rereads only the
        // folders whose sidecar it no longer sees, or sees anew.
        let ignore = Protection::kept().ignores_sidecars();
        if kept && ignore != chilpa_library::sidecar::ignored() {
            chilpa_library::sidecar::set_ignored(ignore);
            self.rescan();
        }
        kept
    }

    pub(crate) fn library_protection_row(&self, row: &mut SettingsRow) -> bool {
        let protection = Protection::kept();
        match row.key.as_str() {
            ENABLED => row.value = protection.on.to_string(),
            SIDECARS => {
                row.value = protection.sidecars.to_string();
                if !protection.on {
                    row.control = "fixed".into();
                }
            }
            // Only while sidecars are not allowed: otherwise they are read.
            IGNORE => {
                row.value = protection.ignore.to_string();
                if !protection.on || protection.sidecars {
                    row.control = String::new();
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests;
