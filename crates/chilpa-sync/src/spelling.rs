//! Paths as the storage spells them. A FAT or exFAT card, and a player over USB, compare names
//! without case, accented letters too: a copy planned as `Music/THE BEATLES/...` lands in an
//! existing `Music/The Beatles/`, and the next walk lists it there. A name that two listed entries
//! share without case stays exact, so two real files are never taken for one.
use crate::{paths::fold_case as fold, walk::MAX_FOLDERS, RelativePath, MAX_ASSETS, MAX_METADATA_BYTES};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Room on one side of the index, counted as the walk counts its listing: each entry's bytes and
/// 64 more, at most 50,000 files, 16,384 folders and 16 MiB in all (ADR-018).
#[derive(Default)]
struct Budget { files: usize, folders: usize, bytes: usize }
impl Budget {
    /// Takes room for one more entry; false, and nothing taken, once a limit would pass.
    fn take(&mut self, folder: bool, bytes: usize) -> bool {
        let total = self.bytes.saturating_add(bytes + 64);
        let (count, limit) = if folder { (&mut self.folders, MAX_FOLDERS) } else { (&mut self.files, MAX_ASSETS) };
        if *count >= limit || total > MAX_METADATA_BYTES { return false; }
        *count += 1;
        self.bytes = total;
        true
    }
}

/// One review's paths without case. It holds what the walk listed within the walk's own budget
/// (50,000 files, 16,384 folders, 16 MiB of names, each folded once) and the paths one plan
/// writes within the same limits again; an entry past them is left out and its path stays as
/// written. Merge builds one and the plan another, and each is dropped with its review.
pub(crate) struct Spelling<'a> {
    /// Listed files by their path without case; `None` when two share it.
    files: BTreeMap<String, Option<&'a RelativePath>>,
    /// Listed folders and the folders a plan creates, the same way.
    folders: BTreeMap<String, Option<Cow<'a, str>>>,
    /// Files a plan creates, so a later one that differs only in case is the same file.
    planned: BTreeMap<String, RelativePath>,
    listed: Budget,
    written: Budget,
}

impl<'a> Spelling<'a> {
    pub fn new(files: impl IntoIterator<Item = &'a RelativePath>, folders: impl IntoIterator<Item = &'a RelativePath>) -> Self {
        let mut spelling = Self { files: BTreeMap::new(), folders: BTreeMap::new(), planned: BTreeMap::new(),
            listed: Budget::default(), written: Budget::default() };
        // A shared name is marked without taking room, so a budget cut never leaves one of two
        // entries looking unique.
        for folder in folders {
            let key = fold(folder.as_str());
            match spelling.folders.get_mut(&key) {
                Some(found) => *found = None,
                None => if spelling.listed.take(true, key.len()) { spelling.folders.insert(key, Some(Cow::Borrowed(folder.as_str()))); },
            }
        }
        for path in files {
            let key = fold(path.as_str());
            match spelling.files.get_mut(&key) {
                Some(found) => *found = None,
                None => if spelling.listed.take(false, key.len()) { spelling.files.insert(key, Some(path)); },
            }
        }
        spelling
    }

    /// The one listed file whose path is `path` without case.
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
        // Folding can change a name's length, so the path is cut by parts, never by bytes.
        let (parts, keys): (Vec<&str>, Vec<&str>) = (path.as_str().split('/').collect(), folded.split('/').collect());
        for depth in (1..parts.len()).rev() {
            match self.folders.get(&keys[..depth].join("/")) {
                Some(Some(folder)) => return RelativePath::new(format!("{folder}/{}", parts[depth..].join("/"))).unwrap_or_else(|_| path.clone()),
                Some(None) => break,
                None => (),
            }
        }
        path.clone()
    }

    /// Spells a path the plan writes and remembers it with its folders, so a later path of the same
    /// plan that differs only in case lands in the same place.
    pub fn plan(&mut self, path: &RelativePath) -> RelativePath {
        let spelled = self.spell(path);
        let folded = fold(spelled.as_str());
        let (parts, keys): (Vec<&str>, Vec<&str>) = (spelled.as_str().split('/').collect(), folded.split('/').collect());
        for depth in 1..parts.len() {
            let key = keys[..depth].join("/");
            if self.folders.contains_key(&key) { continue; }
            let folder = parts[..depth].join("/");
            if self.written.take(true, key.len() + folder.len()) { self.folders.insert(key, Some(Cow::Owned(folder))); }
        }
        if !self.files.contains_key(&folded) && !self.planned.contains_key(&folded) && self.written.take(false, folded.len() + spelled.as_str().len()) {
            self.planned.insert(folded, spelled.clone());
        }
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
    fn accented_letters_fold_as_the_card_folds_them() {
        let files = [path("Music/Ñá Ö/Éx Ü/01 - Él.flac")];
        let folders = [path("Music"), path("Music/Ñá Ö"), path("Music/Ñá Ö/Éx Ü")];
        let mut spelling = Spelling::new(&files, &folders);
        assert_eq!(spelling.file(&path("MUSIC/ÑÁ Ö/ÉX Ü/01 - ÉL.flac")), Some(&files[0]));
        assert_eq!(spelling.spell(&path("Music/ÑÁ ö/ÉX ü/02 - Ów.flac")), path("Music/Ñá Ö/Éx Ü/02 - Ów.flac"));
        assert_eq!(spelling.plan(&path("Music/ÁÉ/Ñ Ü/01 - a.flac")), path("Music/ÁÉ/Ñ Ü/01 - a.flac"));
        assert_eq!(spelling.plan(&path("Music/áé/ñ ü/02 - b.flac")), path("Music/ÁÉ/Ñ Ü/02 - b.flac"));
        let twins = [path("Music/Á/x.flac"), path("Music/á/x.flac")];
        let shared = Spelling::new(&twins, std::iter::empty());
        assert_eq!(shared.file(&path("Music/Á/X.flac")), None, "two names one accented case apart stay exact");
    }

    /// The index holds no more than the walk it indexes may list: 50,000 files and 16 MiB of names
    /// counted as the walk counts them. Past that a name is left out and stays as written.
    #[test]
    fn the_index_stays_within_the_walk_budget() {
        let files: Vec<RelativePath> = (0..=crate::MAX_ASSETS).map(|index| path(&format!("Music/A/{index}.flac"))).collect();
        let spelling = Spelling::new(&files, std::iter::empty());
        assert_eq!(spelling.file(&path("music/a/0.flac")), Some(&files[0]));
        assert_eq!(spelling.file(&path(&format!("music/a/{}.flac", crate::MAX_ASSETS))), None, "the 50,001st file is left out");
        // Five parts of 200 bytes: about 1 KiB a name, so 16 MiB is reached before 16,384 folders.
        let long = vec!["x".repeat(200); 5].join("/");
        let names: Vec<RelativePath> = (0..17_000).map(|index| path(&format!("{index}/{long}"))).collect();
        let spelling = Spelling::new(std::iter::empty(), &names);
        let fits = crate::MAX_METADATA_BYTES / (names[0].as_str().len() + 64);
        assert!(spelling.spell(&path(&format!("{}/NEW.flac", names[100].as_str().to_uppercase()))).as_str().starts_with("100/x"));
        assert_eq!(spelling.spell(&path(&format!("{}/new.flac", names[fits + 10].as_str().to_uppercase()))).as_str(),
            format!("{}/new.flac", names[fits + 10].as_str().to_uppercase()), "a folder past 16 MiB of names is left out");
    }

    #[test]
    fn paths_a_plan_writes_share_one_spelling() {
        let mut spelling = Spelling::new(std::iter::empty(), std::iter::empty());
        assert_eq!(spelling.plan(&path("Music/Artist/Abbey Road/01 - a.flac")), path("Music/Artist/Abbey Road/01 - a.flac"));
        assert_eq!(spelling.plan(&path("Music/Artist/Abbey road/02 - b.flac")), path("Music/Artist/Abbey Road/02 - b.flac"));
        assert_eq!(spelling.plan(&path("music/artist/abbey road/01 - A.flac")), path("Music/Artist/Abbey Road/01 - a.flac"));
    }
}
