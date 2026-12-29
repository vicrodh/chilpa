//! A theme as a JSON file: its name, its polarity and the eleven base
//! colours of the custom theme's editor. Everything else is derived when it
//! is shown, so the file stays short enough to edit by hand.

use crate::names;
use chilpa_theme::{CustomThemeBase, Rgba};
use serde_json::{json, Map, Value};
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// What says the JSON is a theme, and how it is written.
const FORMAT: &str = "chilpa-theme";
const VERSION: u64 = 1;
/// More than any theme takes: a file chosen by mistake is not read whole.
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFile {
    pub name: String,
    pub base: CustomThemeBase,
}

impl ThemeFile {
    /// Reads a theme out of its text. Every colour has to be there and be
    /// one: a theme with a hole would fill it with another theme's.
    pub fn parse(text: &str) -> Result<ThemeFile, String> {
        let not_a_theme = || chilpa_i18n::t("That file is not a Chilpa theme.");
        // An editor on Windows may start the file with a byte order mark.
        let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| not_a_theme())?;
        if root["format"].as_str() != Some(FORMAT) {
            return Err(not_a_theme());
        }
        match root["version"].as_u64() {
            Some(VERSION) => {}
            Some(newer) if newer > VERSION => return Err(chilpa_i18n::t("That theme was made by a newer version of Chilpa.")),
            _ => return Err(not_a_theme()),
        }
        let name = names::clean(root["name"].as_str().unwrap_or_default()).ok_or_else(|| chilpa_i18n::t("A theme needs a name."))?;
        let mut base = CustomThemeBase::default_oled();
        base.is_dark = root["dark"].as_bool().ok_or_else(not_a_theme)?;
        for key in CustomThemeBase::KEYS {
            let color = root["colors"][key].as_str().and_then(Rgba::from_hex).ok_or_else(|| chilpa_i18n::t_args("The theme has no valid color for {}.", &[key]))?;
            if let Some(slot) = base.color_mut(key) {
                *slot = color.to_hex();
            }
        }
        Ok(ThemeFile { name, base })
    }

    pub fn to_json(&self) -> String {
        let mut base = self.base.clone();
        let colors: Map<String, Value> =
            CustomThemeBase::KEYS.iter().filter_map(|key| base.color_mut(key).map(|color| (key.to_string(), Value::String(color.clone())))).collect();
        let root = json!({ "format": FORMAT, "version": VERSION, "name": self.name, "dark": self.base.is_dark, "colors": colors });
        format!("{root:#}\n")
    }

    pub fn read(path: &Path) -> Result<ThemeFile, String> {
        let unreadable = |_| chilpa_i18n::t("The theme file could not be read.");
        let mut bytes = Vec::new();
        // A pipe or a device would never end, or never start.
        if !std::fs::metadata(path).map_err(unreadable)?.is_file() {
            return Err(chilpa_i18n::t("The theme file could not be read."));
        }
        std::fs::File::open(path).and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes)).map_err(unreadable)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(chilpa_i18n::t("That file is not a Chilpa theme."));
        }
        ThemeFile::parse(&String::from_utf8(bytes).map_err(|_| chilpa_i18n::t("That file is not a Chilpa theme."))?)
    }

    /// Writes the theme whole or not at all.
    pub fn write(&self, path: &Path) -> Result<(), String> {
        use std::io::Write as _;
        let dir = path.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let put = || -> std::io::Result<()> {
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(self.to_json().as_bytes())?;
            file.as_file().sync_all()?;
            file.persist(path).map(|_| ()).map_err(|error| error.error)
        };
        put().map_err(|error| {
            eprintln!("chilpa-theme-library: {}: {error}", path.display());
            chilpa_i18n::t("The theme file could not be written.")
        })
    }
}

/// A file's name for a theme's: what a system reads in a path, or refuses in
/// a name, becomes a dash.
pub fn suggested_name(name: &str) -> String {
    format!("{}.json", name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-"))
}

/// The place chosen, with `.json` when the name came without it.
pub fn with_extension(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        return path.to_path_buf();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".json");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_theme::{base_from_theme, palette, ThemeId};

    fn nord() -> ThemeFile {
        ThemeFile { name: "Nord".into(), base: base_from_theme(&palette(ThemeId::Nord), true) }
    }

    fn with(change: impl FnOnce(&mut Value)) -> Result<ThemeFile, String> {
        let mut root: Value = serde_json::from_str(&nord().to_json()).unwrap();
        change(&mut root);
        ThemeFile::parse(&root.to_string())
    }

    #[test]
    fn a_theme_comes_back_as_it_was_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nord.json");
        nord().write(&path).unwrap();
        assert_eq!(ThemeFile::read(&path).unwrap(), nord());
        assert_eq!(ThemeFile::parse(&format!("\u{feff}{}", nord().to_json())).unwrap(), nord());
    }

    #[test]
    fn every_registry_theme_survives_the_file() {
        for id in chilpa_theme::ALL {
            let file = ThemeFile { name: id.display_name().into(), base: base_from_theme(&palette(*id), !chilpa_theme::is_light(*id)) };
            assert_eq!(ThemeFile::parse(&file.to_json()).unwrap(), file, "{}", id.slug());
        }
    }

    #[test]
    fn what_is_not_a_whole_theme_is_refused_and_says_why() {
        assert!(ThemeFile::parse("not json").is_err());
        assert!(ThemeFile::parse("{}").is_err());
        assert!(with(|r| r["format"] = "other".into()).is_err());
        assert!(with(|r| r["version"] = 2.into()).unwrap_err().contains("newer"));
        assert!(with(|r| r["name"] = " \n ".into()).unwrap_err().contains("name"));
        assert!(with(|r| r["dark"] = Value::Null).is_err());
        assert!(with(|r| r["colors"]["accent"] = "blue".into()).unwrap_err().contains("accent"));
        assert!(with(|r| { r["colors"].as_object_mut().unwrap().remove("border"); }).unwrap_err().contains("border"));
    }

    #[test]
    fn a_file_too_large_or_that_is_no_file_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.json");
        std::fs::write(&path, format!("{}{}", nord().to_json(), " ".repeat(MAX_BYTES as usize))).unwrap();
        assert!(ThemeFile::read(&path).is_err());
        assert!(ThemeFile::read(dir.path()).is_err());
        assert!(ThemeFile::read(&dir.path().join("gone.json")).is_err());
    }

    #[test]
    fn the_extension_is_added_only_when_it_is_missing() {
        assert_eq!(with_extension(Path::new("a/My v1.2")), Path::new("a/My v1.2.json"));
        assert_eq!(with_extension(Path::new("a/b.JSON")), Path::new("a/b.JSON"));
    }

    #[test]
    fn a_name_with_a_slash_suggests_one_file() {
        assert_eq!(suggested_name("Day/Night: 2"), "Day-Night- 2.json");
        assert_eq!(suggested_name("Sea Glass"), "Sea Glass.json");
    }
}
