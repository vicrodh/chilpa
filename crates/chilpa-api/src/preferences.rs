//! What the window remembers between runs: its layout, its own
//! preferences by dotted key, and the last folder opened.

pub(crate) const COMMANDS: &[crate::commands::Command] = &[
    crate::commands::command("set", "settings.set", "key value"),
];

use crate::Chilpa;

/// Waits for the preferences kept to reach the disk: the process is about to
/// end.
pub fn settle_preferences(patience: std::time::Duration) {
    if !chilpa_core::settings::flush(patience) { eprintln!("preferences: the last ones did not reach the disk"); }
}

impl Chilpa {
    /// What Chilpa remembers: the last output and the last folder opened.
    pub fn settings(&self) -> chilpa_core::settings::Settings {
        chilpa_core::settings::load()
    }

    /// Remembers the chosen window layout.
    pub fn remember_layout(&mut self, layout: &str) {
        let mut s = chilpa_core::settings::load();
        s.layout = layout.to_string();
        let _ = chilpa_core::settings::keep(&s);
    }

    /// A preference the window keeps for itself, by its dotted key
    /// (`appearance.density`). `None` when it was never chosen, so the
    /// window's own default applies.
    pub fn preference(&self, key: &str) -> Option<String> {
        chilpa_core::settings::load().window.get(key).cloned()
    }

    /// Remembers one of the window's preferences. The key has to be dotted:
    /// a plain word is one of the engine's own and is not the window's to
    /// write.
    pub fn remember_preference(&mut self, key: &str, value: &str) {
        if let Err(error) = self.put_preference(key, value, chilpa_core::settings::keep_value) {
            eprintln!("preference save failed: {error}");
        }
    }

    /// I report persistence failures before applying preference side effects.
    pub fn remember_preference_checked(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.put_preference(key, value, |key, value| chilpa_core::settings::update_value(key, |_| Ok((value.to_owned(), ()))))
    }

    pub(crate) fn put_preference(&mut self, key: &str, value: &str, put: impl FnOnce(&str, &str) -> Result<(), String>) -> Result<(), String> {
        if !key.contains('.') || key == chilpa_core::settings::SAVED_QUERIES_KEY {
            return Err("reserved preference key".into());
        }
        let previous = chilpa_core::network::current();
        put(key, value)?;
        let saved = chilpa_core::settings::load();
        self.privacy_changed(previous, &saved);
        self.metadata_preference_changed(key);
        self.lyrics_preference_changed(key);
        Ok(())
    }

    /// Remembers the last folder opened.
    pub fn remember_folder(&mut self, folder: &str) {
        let mut s = chilpa_core::settings::load();
        s.last_folder = folder.to_string();
        let _ = chilpa_core::settings::keep(&s);
    }
}
