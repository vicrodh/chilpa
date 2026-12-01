//! Paths as the storage spells them. A FAT or exFAT card, and a player over USB, compare names
//! without ASCII case: a copy planned as `Music/THE BEATLES/...` lands in an existing
//! `Music/The Beatles/`, and the next walk lists it there. A name that two listed entries share
//! without case stays exact, so two real files are never taken for one.
use crate::RelativePath;
use std::collections::BTreeMap;

fn fold(text: &str) -> String { text.to_ascii_lowercase() }

pub(crate) struct Spelling<'a> {
    /// Listed files by their path without ASCII case; `None` when two share it.
    files: BTreeMap<String, Option<&'a RelativePath>>,
    /// Listed folders and the folders a plan creates, the same way.
    folders: BTreeMap<String, Option<String>>,
    /// Files a plan creates, so a later one that differs only in case is the same file.
    planned: BTreeMap<String, RelativePath>,
}

impl<'a> Spelling<'a> {
    pub fn new(files: impl IntoIterator<Item = &'a RelativePath>, folders: impl IntoIterator<Item = &'a RelativePath>) -> Self {
        let mut spelling = Self { files: BTreeMap::new(), folders: BTreeMap::new(), planned: BTreeMap::new() };
        for path in files {
            spelling.files.entry(fold(path.as_str())).and_modify(|found| *found = None).or_insert(Some(path));
        }
        for folder in folders {
            spelling.folders.entry(fold(folder.as_str())).and_modify(|found| *found = None).or_insert_with(|| Some(folder.to_string()));
        }
        spelling
    }

    /// The one listed file whose path is `path` without ASCII case.
    pub fn file(&self, path: &RelativePath) -> Option<&'a RelativePath> {
        self.files.get(&fold(path.as_str())).copied().flatten()
    }

    /// `path` in the storage's spelling: a listed or planned file's own, else that of the deepest
    /// folder it lies in. A shared name stops the search and the path stays as it is.
    pub fn spell(&self, path: &RelativePath) -> RelativePath {
        let folded = fold(path.as_str());
        match self.files.get(&folded) {
            Some(Some(found)) => return (*found).clone(),
            Some(None) => return path.clone(),
            None => (),
        }
        if let Some(found) = self.planned.get(&folded) { return found.clone(); }
        let mut end = folded.len();
        // ASCII folding keeps every byte offset, so a cut in `folded` is a cut in `path`.
        while let Some(cut) = folded[..end].rfind('/') {
            match self.folders.get(&folded[..cut]) {
                Some(Some(folder)) => return RelativePath::new(format!("{folder}{}", &path.as_str()[cut..])).unwrap_or_else(|_| path.clone()),
                Some(None) => break,
                None => end = cut,
            }
        }
        path.clone()
    }

    /// Spells a path the plan writes and remembers it with its folders, so a later path of the same
    /// plan that differs only in case lands in the same place.
    pub fn plan(&mut self, path: &RelativePath) -> RelativePath {
        let spelled = self.spell(path);
        let text = spelled.as_str();
        let folded = fold(text);
        for (cut, _) in text.match_indices('/') {
            self.folders.entry(folded[..cut].to_owned()).or_insert_with(|| Some(text[..cut].to_owned()));
        }
        if !self.files.contains_key(&folded) { self.planned.entry(folded).or_insert_with(|| spelled.clone()); }
        spelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(text: &str) -> RelativePath { RelativePath::new(text).unwrap() }

    #[test]
    fn a_path_takes_the_spelling_of_its_file_or_deepest_folder_on_the_storage() {
        let files = [path("Music/The Beatles/Help!/01 - Help!.flac")];
        let folders = [path("Music"), path("Music/The Beatles"), path("Music/The Beatles/Help!"), path("PLAYLISTS")];
        let spelling = Spelling::new(&files, &folders);
        assert_eq!(spelling.spell(&path("music/THE BEATLES/help!/01 - HELP!.flac")), files[0]);
        assert_eq!(spelling.spell(&path("Music/THE BEATLES/Rubber Soul/01 - Drive.flac")), path("Music/The Beatles/Rubber Soul/01 - Drive.flac"));
        assert_eq!(spelling.spell(&path("Playlists/List.m3u8")), path("PLAYLISTS/List.m3u8"));
        assert_eq!(spelling.spell(&path("Other/a.flac")), path("Other/a.flac"));
        assert_eq!(spelling.file(&path("MUSIC/the beatles/HELP!/01 - help!.flac")), Some(&files[0]));
    }

    #[test]
    fn names_two_entries_share_without_case_stay_exact() {
        let files = [path("Music/A/x.flac"), path("Music/a/x.flac")];
        let folders = [path("Music"), path("Music/A"), path("Music/a")];
        let spelling = Spelling::new(&files, &folders);
        assert_eq!(spelling.file(&path("Music/A/X.flac")), None);
        assert_eq!(spelling.spell(&path("Music/A/X.flac")), path("Music/A/X.flac"));
        assert_eq!(spelling.spell(&path("music/a/new.flac")), path("music/a/new.flac"), "a shared folder name is not resolved");
        assert_eq!(spelling.spell(&path("music/b.flac")), path("Music/b.flac"));
    }

    #[test]
    fn paths_a_plan_writes_share_one_spelling() {
        let mut spelling = Spelling::new(std::iter::empty(), std::iter::empty());
        assert_eq!(spelling.plan(&path("Music/Artist/Abbey Road/01 - a.flac")), path("Music/Artist/Abbey Road/01 - a.flac"));
        assert_eq!(spelling.plan(&path("Music/Artist/Abbey road/02 - b.flac")), path("Music/Artist/Abbey Road/02 - b.flac"));
        assert_eq!(spelling.plan(&path("music/artist/abbey road/01 - A.flac")), path("Music/Artist/Abbey Road/01 - a.flac"));
    }
}
