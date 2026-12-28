//! The graphics rows in Settings. What they choose, and how the next start
//! applies it, is `chilpa-graphics-boot`'s.

pub use chilpa_graphics_boot::*;

use crate::{Chilpa, SettingsRow};

impl Chilpa {
    /// A new value for one of the graphics rows. Each applies at the next
    /// start, which its description says.
    pub(crate) fn graphics_setting(&mut self, key: &str, value: &str) -> bool {
        match key {
            RENDERER if RENDERER_CHOICES.iter().any(|(v, _)| *v == value) => {
                self.remember_preference(RENDERER, value);
                eprintln!("renderer: -> {value} (applies at the next start)");
                true
            }
            INTERFACE_SIZE if SIZE_CHOICES.iter().any(|(v, _)| *v == value) => {
                let mut settings = chilpa_core::settings::load();
                if rebase_window_size(&mut settings.window, value) {
                    let _ = chilpa_core::settings::save(&settings);
                }
                true
            }
            gpu::GPU => {
                let chosen = gpu::gpus().iter().find(|g| g.identity == value);
                gpu::save_preference(chosen);
                true
            }
            _ => false,
        }
    }

    /// Fills one of the graphics rows; `false` for a key that is not one.
    pub(crate) fn graphics_row(&self, row: &mut SettingsRow) -> bool {
        match row.key.as_str() {
            RENDERER => {
                for (value, label) in RENDERER_CHOICES {
                    row.values.push(value.to_string());
                    row.options.push(chilpa_i18n::t(label));
                }
                row.value = pref(RENDERER, "auto");
            }
            INTERFACE_SIZE => {
                for (value, label) in SIZE_CHOICES {
                    row.values.push(value.to_string());
                    row.options.push(chilpa_i18n::t(label));
                }
                row.value = pref(INTERFACE_SIZE, "default");
            }
            gpu::GPU => {
                // Only the GPUs actually present, and only when there are two
                // to choose between: a row with one real answer is not shown.
                if !gpu::selectable() {
                    row.control = String::new();
                    return true;
                }
                row.values.push("auto".to_string());
                row.options.push(chilpa_i18n::t("Auto (recommended)"));
                for gpu in gpu::gpus() {
                    row.values.push(gpu.identity.clone());
                    row.options.push(gpu.label());
                }
                row.value = gpu::resolve_saved().map_or_else(|| "auto".to_string(), |g| g.identity.clone());
            }
            _ => return false,
        }
        true
    }
}
