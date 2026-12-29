//! The themes imported: one file each in a directory of their own, read
//! once and kept in the order of their names.

use crate::file::ThemeFile;
use crate::names;
use chilpa_theme::CustomThemeBase;
use std::path::{Path, PathBuf};

/// What the slug of an imported theme starts with, so that it never is the
/// slug of a theme of Chilpa, of today or of a later version.
const PREFIX: &str = "user:";
/// As many as a list is still read with.
const MAX_THEMES: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// What Settings remembers: `user:` and the name of its file.
    pub slug: String,
    pub name: String,
    pub base: CustomThemeBase,
}

pub struct Library {
    dir: PathBuf,
    themes: Vec<Kept>,
}

/// Whether a choice is an imported theme's.
pub fn is_imported(slug: &str) -> bool {
    slug.starts_with(PREFIX)
}

/// A file's name that is one: letters, digits and dashes.
fn plain(stem: &str) -> bool {
    !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Library {
    /// The themes in `dir`; none when it is not there yet. A file that does
    /// not read as a theme is left where it is and not listed.
    pub fn open(dir: impl Into<PathBuf>) -> Library {
        let dir = dir.into();
        let mut paths: Vec<PathBuf> =
            std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|e| e == "json")).collect();
        paths.sort();
        let themes = paths
            .iter()
            .filter_map(|path| {
                let stem = path.file_stem()?.to_str().filter(|stem| plain(stem))?;
                match ThemeFile::read(path) {
                    Ok(file) => Some(Kept { slug: format!("{PREFIX}{stem}"), name: file.name, base: file.base }),
                    Err(error) => {
                        eprintln!("chilpa-theme-library: {}: {error}", path.display());
                        None
                    }
                }
            })
            .take(MAX_THEMES)
            .collect();
        let mut library = Library { dir, themes };
        library.sort();
        library
    }

    fn sort(&mut self) {
        self.themes.sort_by(|a, b| chilpa_collate::natural_folded(&a.name, &b.name).then_with(|| a.slug.cmp(&b.slug)));
    }

    pub fn themes(&self) -> &[Kept] {
        &self.themes
    }

    pub fn get(&self, slug: &str) -> Option<&Kept> {
        self.themes.iter().find(|kept| kept.slug == slug)
    }

    fn path(&self, slug: &str) -> Option<PathBuf> {
        slug.strip_prefix(PREFIX).filter(|stem| plain(stem)).map(|stem| self.dir.join(format!("{stem}.json")))
    }

    /// A file's name for a theme's, one no file has.
    fn stem_for(&self, name: &str) -> String {
        let words: Vec<String> =
            name.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect();
        let stem = if words.is_empty() { "theme".to_string() } else { words.join("-") };
        let there = |stem: &str| self.dir.join(format!("{stem}.json")).exists();
        if !there(&stem) {
            return stem;
        }
        (2u32..).map(|n| format!("{stem}-{n}")).find(|stem| !there(stem)).unwrap_or(stem)
    }

    /// Brings a theme in. `reserved` says which names are Chilpa's: a file
    /// that carries one of those, or one an imported theme has, is numbered.
    /// The same file brought twice is the theme already there.
    pub fn import(&mut self, path: &Path, reserved: impl Fn(&str) -> bool) -> Result<Kept, String> {
        let file = ThemeFile::read(path)?;
        let asked = names::key(&file.name);
        if let Some(there) = self.themes.iter().find(|kept| kept.base == file.base && names::key(&kept.name).strip_prefix(&asked).is_some_and(|number| number.chars().all(|c| c.is_ascii_digit()))) {
            return Ok(there.clone());
        }
        if self.themes.len() >= MAX_THEMES {
            return Err(chilpa_i18n::t("There is no room for more themes. Delete one first."));
        }
        let name = names::free(&file.name, |name| reserved(name) || self.themes.iter().any(|kept| names::key(&kept.name) == names::key(name)));
        let stem = self.stem_for(&name);
        std::fs::create_dir_all(&self.dir).map_err(|_| chilpa_i18n::t("The theme file could not be written."))?;
        ThemeFile { name: name.clone(), base: file.base.clone() }.write(&self.dir.join(format!("{stem}.json")))?;
        let kept = Kept { slug: format!("{PREFIX}{stem}"), name, base: file.base };
        self.themes.push(kept.clone());
        self.sort();
        Ok(kept)
    }

    /// Deletes an imported theme and its file. False when it is still there.
    pub fn remove(&mut self, slug: &str) -> bool {
        let Some(path) = self.path(slug).filter(|_| self.get(slug).is_some()) else { return false };
        if let Err(error) = std::fs::remove_file(&path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("chilpa-theme-library: {}: {error}", path.display());
                return false;
            }
        }
        self.themes.retain(|kept| kept.slug != slug);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(dir: &Path, name: &str, accent: &str) -> PathBuf {
        let mut base = CustomThemeBase::default_oled();
        base.accent = accent.into();
        let path = dir.join("incoming.json");
        ThemeFile { name: name.into(), base }.write(&path).unwrap();
        path
    }
    fn own(name: &str) -> bool {
        names::key(name) == "nord"
    }

    #[test]
    fn an_imported_theme_is_there_the_next_time() {
        let (from, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut library = Library::open(dir.path().join("themes"));
        let kept = library.import(&file(from.path(), "Sea Glass", "#112233"), own).unwrap();
        assert_eq!((kept.slug.as_str(), kept.name.as_str()), ("user:sea-glass", "Sea Glass"));
        let again = Library::open(dir.path().join("themes"));
        assert_eq!(again.themes(), [kept]);
    }

    #[test]
    fn a_name_of_chilpa_s_is_never_taken() {
        let (from, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut library = Library::open(dir.path());
        let first = library.import(&file(from.path(), "nord", "#112233"), own).unwrap();
        assert_eq!(first.name, "nord 2");
        let same = library.import(&file(from.path(), "nord", "#112233"), own).unwrap();
        assert_eq!(same, first, "the same file twice is one theme");
        assert_eq!(library.import(&file(from.path(), "Nord", "#445566"), own).unwrap().name, "Nord 3");
        assert_eq!(library.themes().len(), 2);
    }

    #[test]
    fn names_without_latin_letters_and_equal_file_names_do_not_collide() {
        let (from, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut library = Library::open(dir.path());
        assert_eq!(library.import(&file(from.path(), "海", "#112233"), own).unwrap().slug, "user:theme");
        assert_eq!(library.import(&file(from.path(), "空", "#112233"), own).unwrap().slug, "user:theme-2");
        assert_eq!(library.themes().len(), 2);
    }

    #[test]
    fn only_an_imported_theme_is_deleted() {
        let (from, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut library = Library::open(dir.path());
        let kept = library.import(&file(from.path(), "Mine", "#112233"), own).unwrap();
        for wrong in ["nord", "user:gone", "user:../incoming"] {
            assert!(!library.remove(wrong), "{wrong}");
        }
        assert!(library.remove(&kept.slug));
        assert!(library.themes().is_empty() && Library::open(dir.path()).themes().is_empty());
        assert!(from.path().join("incoming.json").exists(), "the file it came from stays");
    }

    #[test]
    fn a_file_that_is_no_theme_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("broken.json"), "{").unwrap();
        assert!(Library::open(dir.path()).themes().is_empty());
        assert!(dir.path().join("broken.json").exists());
    }
}
