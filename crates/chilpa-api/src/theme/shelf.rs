//! Themes in and out of files, and the ones marked as favorites. The file,
//! the rule on names and the imported themes are `chilpa-theme-library`'s;
//! here is which names are Chilpa's and what the theme on screen exports.

use super::choice::{self, custom, AUTO, CUSTOM};
use crate::Chilpa;
use chilpa_theme::{CustomThemeBase, ThemeId};
use chilpa_theme_library::{favorites, file, library, names, Kept, Library, ThemeFile};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The slugs of the favorites, with commas between them.
pub const FAVORITES: &str = "appearance.themeFavorites";
/// The name the custom theme is exported under.
const CUSTOM_NAME: &str = "appearance.customThemeName";
/// The name it has until it is given one; a file's, so not translated.
const UNNAMED: &str = "My theme";

fn shelf() -> MutexGuard<'static, Library> {
    static SHELF: OnceLock<Mutex<Library>> = OnceLock::new();
    SHELF.get_or_init(|| Mutex::new(Library::open(chilpa_dirs::data().join("themes")))).lock().unwrap_or_else(|e| e.into_inner())
}

/// The imported themes, in the order of their names.
pub fn imported() -> Vec<Kept> {
    shelf().themes().to_vec()
}

/// The colours of an imported theme, while it is there.
pub fn colors(slug: &str) -> Option<CustomThemeBase> {
    shelf().get(slug).map(|kept| kept.base.clone())
}

/// Whether a name is one of Chilpa's themes', as it is written in English,
/// as this language shows it, or as Settings keeps it.
fn reserved(name: &str) -> bool {
    let key = names::key(name);
    let is = |other: &str| names::key(other) == key;
    chilpa_theme::ALL.iter().any(|id| is(id.slug()) || is(id.display_name()) || choice::own_name(id.slug()).is_some_and(is))
        || choice::own_entries().iter().any(|entry| is(&entry.slug) || is(&entry.label))
}

impl Chilpa {
    pub(super) fn favorite_themes(&self) -> Vec<String> {
        favorites::parse(&self.preference(FAVORITES).unwrap_or_default())
    }

    pub fn mark_theme(&mut self, slug: &str, on: bool) {
        let line = favorites::set(&self.preference(FAVORITES).unwrap_or_default(), slug, on);
        self.remember_preference(FAVORITES, &line);
    }

    pub(super) fn custom_theme_name(&self) -> String {
        self.preference(CUSTOM_NAME).unwrap_or_default()
    }

    /// Names the custom theme for its export; empty takes the name away.
    /// The names of Chilpa's themes are refused.
    pub fn name_custom_theme(&mut self, name: &str) -> Result<(), String> {
        let name = names::clean(name).unwrap_or_default();
        if !name.is_empty() && reserved(&name) {
            return Err(chilpa_i18n::t_args("{} is the name of one of Chilpa's themes. Choose another.", &[&name]));
        }
        self.remember_preference(CUSTOM_NAME, &name);
        Ok(())
    }

    /// The theme chosen as a file. The accent chosen over it is not part of
    /// it; "system" is whichever of the two themes it shows.
    fn theme_file(&self, system_dark: bool) -> ThemeFile {
        let chosen = self.chosen_theme();
        let slug = match chosen.as_str() {
            "system" if system_dark => "dark",
            "system" => "light",
            other => other,
        };
        if slug == CUSTOM {
            let name = Some(self.custom_theme_name()).filter(|name| !name.is_empty()).unwrap_or_else(|| UNNAMED.into());
            return ThemeFile { name, base: custom::base() };
        }
        if let Some(kept) = shelf().get(slug) {
            return ThemeFile { name: kept.name.clone(), base: kept.base.clone() };
        }
        let name = match ThemeId::from_slug(slug) {
            Some(id) => choice::own_name(slug).unwrap_or(id.display_name()),
            None if slug == AUTO => "Auto theme",
            None => UNNAMED,
        };
        ThemeFile { name: name.to_string(), base: choice::resolve(slug, system_dark, None).seed_base() }
    }

    /// The name the save dialog suggests for the theme chosen.
    pub(super) fn theme_file_name(&self) -> String {
        file::suggested_name(&self.theme_file(false).name)
    }

    /// Writes the theme chosen to a file. What it answers is said as it is.
    pub fn export_theme(&self, path: &str, system_dark: bool) -> Result<String, String> {
        let path = file::with_extension(Path::new(path));
        self.theme_file(system_dark).write(&path)?;
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(chilpa_i18n::t_args("Theme exported as {}.", &[&name]))
    }

    /// Brings a theme in from a file: its slug, and what to say of it.
    pub fn import_theme(&mut self, path: &str) -> Result<(String, String), String> {
        let kept = shelf().import(Path::new(path), reserved)?;
        Ok((kept.slug, chilpa_i18n::t_args("Theme imported as {}.", &[&kept.name])))
    }

    /// Deletes an imported theme. The desktop's takes its place if it was on.
    pub fn delete_theme(&mut self, slug: &str) -> bool {
        if !shelf().remove(slug) {
            return false;
        }
        self.mark_theme(slug, false);
        true
    }

    pub(super) fn chose_imported(&self) -> bool {
        library::is_imported(&self.chosen_theme())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chilpa_s_names_are_reserved_however_they_are_written() {
        for name in ["Nord", "tokyo night", "OLED Black", "Dark OLED", "system", "Custom", "auto", "Redmond 98", "CUPERTINO"] {
            assert!(reserved(name), "{name}");
        }
        for name in [UNNAMED, "Auto theme", "Nord 2", "Sea Glass"] {
            assert!(!reserved(name), "{name}");
        }
    }

    #[test]
    fn a_theme_exported_and_imported_shows_the_same_base_colors() {
        for slug in ["nord", "redmond-98", "cupertino", "light", "oled"] {
            let theme = choice::resolve(slug, false, None);
            let file = ThemeFile { name: "Copy".into(), base: theme.seed_base() };
            let back = ThemeFile::parse(&file.to_json()).unwrap();
            assert_eq!(back, file, "{slug}");
            let shown = super::super::Theme::from_palette("user:copy", &chilpa_theme::theme_from_base(&back.base));
            for token in ["surface.window", "text.primary", "accent", "favorite"] {
                assert_eq!(shown.color(token), theme.color(token), "{slug}: {token}");
            }
        }
    }
}
