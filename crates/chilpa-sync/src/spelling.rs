//! Paths as the storage spells them. A FAT or exFAT card, and a player over USB, compare names
//! without case, accented letters too: a copy planned as `Music/THE BEATLES/...` lands in an
//! existing `Music/The Beatles/`, and the next walk lists it there. A name that two listed entries
//! share without case stays exact, so two real files are never taken for one.
use crate::{paths::fold_case as fold, transport::Transport, walk::MAX_FOLDERS, RelativePath, Result, MAX_ASSETS, MAX_METADATA_BYTES};
use std::borrow::{Borrow, Cow};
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

/// Each entry at the file a storage that lists `present` holds for it: its own path, else the one
/// listed file whose path is the same without case. Exact paths are placed first, a listed file
/// takes one entry, and `fits` checks the listed size. The engine re-keys its registry and history
/// this way, and the Device view classifies the same way.
pub fn place<'a, K: Borrow<RelativePath>, V>(entries: impl IntoIterator<Item = (K, V)>, present: &'a BTreeMap<RelativePath, u64>,
    fits: impl Fn(&V, u64) -> bool) -> BTreeMap<&'a RelativePath, V> {
    place_with(&Spelling::new(present.keys(), std::iter::empty()), entries, present, fits)
}

/// `place` with an index already built over `present`.
pub(crate) fn place_with<'a, K: Borrow<RelativePath>, V>(disk: &Spelling<'a>, entries: impl IntoIterator<Item = (K, V)>,
    present: &'a BTreeMap<RelativePath, u64>, fits: impl Fn(&V, u64) -> bool) -> BTreeMap<&'a RelativePath, V> {
    let (exact, moved): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(path, _)| present.contains_key(path.borrow()));
    let mut placed = BTreeMap::new();
    for (path, value) in exact.into_iter().chain(moved) {
        let found = match present.get_key_value(path.borrow()) { Some((found, _)) => Some(found), None => disk.file(path.borrow()) };
        let Some(found) = found else { continue };
        if !placed.contains_key(found) && fits(&value, present[found]) { placed.insert(found, value); }
    }
    placed
}

/// Names one folder lists, by their folded form; each with whether it is a folder.
type Names = BTreeMap<String, Vec<(String, bool)>>;

/// One folder's listing, or `None` when this storage cannot list.
fn names(transport: &mut dyn Transport, folder: &str) -> Result<Option<Names>> {
    let at = if folder.is_empty() { None } else { Some(RelativePath::new(folder)?) };
    let listed = match transport.list(at.as_ref()) {
        Ok(listed) => listed,
        Err(crate::Error::Transport { problem: crate::TransportProblem::Unsupported, .. }) => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut names = Names::new();
    for item in listed.into_iter().filter(|item| !item.unreadable) { names.entry(fold(&item.name)).or_default().push((item.name, item.directory)); }
    Ok(Some(names))
}

/// The listed name that is `part`, else the one listed name equal to it without case.
fn pick<'n>(names: &'n Names, part: &str) -> Option<&'n (String, bool)> {
    let same = names.get(&fold(part))?;
    same.iter().find(|(name, _)| name == part).or_else(|| (same.len() == 1).then(|| &same[0]))
}

/// Paths as the storage holds them now, for recovery: another computer may have created a
/// folder of a journal path in other case since its review, and a player over USB refuses a name
/// that matches another only without case. Folders above a path's own are listed once and kept
/// while recovery runs, within 16 MiB of names (ADR-018); a path's own folder is listed each
/// time, since recovery moves files there. Recovery drops it when it ends.
#[derive(Default)]
pub(crate) struct Resolver { kept: BTreeMap<String, (Names, usize)>, bytes: usize }

impl Resolver {
    /// Each part takes the name its folder lists for it, the exact one first; a missing or shared
    /// name, a file where a folder belongs, or a storage that cannot list leaves the rest as written.
    pub fn resolve(&mut self, transport: &mut dyn Transport, path: &RelativePath) -> Result<RelativePath> {
        let parts: Vec<&str> = path.as_str().split('/').collect();
        let mut found: Vec<String> = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let folder = found.join("/");
            let own = index + 1 == parts.len();
            let kept = if own { None } else { self.kept.remove(&folder) };
            let listed = match kept {
                Some((listed, bytes)) => { self.bytes -= bytes; Some(listed) }
                None => names(transport, &folder)?,
            };
            let Some(listed) = listed else { break };
            let name = pick(&listed, part).filter(|(_, directory)| own || *directory).map(|(name, _)| name.clone());
            if !own { self.keep(folder, listed); }
            let Some(name) = name else { break };
            found.push(name);
        }
        let rest = &parts[found.len()..];
        Ok(RelativePath::new(found.iter().map(String::as_str).chain(rest.iter().copied()).collect::<Vec<_>>().join("/")).unwrap_or_else(|_| path.clone()))
    }

    fn keep(&mut self, folder: String, listed: Names) {
        let bytes = folder.len() + listed.iter().map(|(key, same)| key.len() + same.iter().map(|(name, _)| name.len() + 64).sum::<usize>()).sum::<usize>();
        if self.bytes + bytes > MAX_METADATA_BYTES { self.kept.clear(); self.bytes = 0; }
        if bytes <= MAX_METADATA_BYTES { self.bytes += bytes; self.kept.insert(folder, (listed, bytes)); }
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

    /// A name Chilpa plans is never one the walk takes for a Mac's metadata.
    #[test]
    fn planned_names_never_look_like_a_macs_metadata() {
        for name in ["._Chill", ".DS_Store", ".Trashes", ".fseventsd", ".Spotlight-V100", ".TemporaryItems"] {
            let planned = crate::component(name);
            assert!(!crate::walk::is_platform_metadata(&planned), "{name} -> {planned}");
        }
        assert_eq!(crate::component(".hidden"), ".hidden");
        assert_eq!(crate::compose("E\u{301}x"), "\u{c9}x");
    }

    /// Planned names are composed, whatever form the library's text has.
    #[test]
    fn planned_names_are_composed() {
        assert_eq!(crate::component("Mana\u{301} / E\u{301}l"), "Man\u{e1} _ \u{c9}l");
    }

    /// macOS lists a name on a FAT or exFAT card decomposed, though Chilpa wrote it composed.
    #[test]
    fn a_decomposed_listing_is_the_composed_name_it_was_written_as() {
        let files = [path("Music/N\u{303}a\u{301} O\u{308}/E\u{301}x U\u{308}/01 - E\u{301}l.flac")];
        let folders = [path("Music"), path("Music/N\u{303}a\u{301} O\u{308}"), path("Music/N\u{303}a\u{301} O\u{308}/E\u{301}x U\u{308}")];
        let spelling = Spelling::new(&files, &folders);
        assert_eq!(spelling.file(&path("Music/\u{d1}\u{e1} \u{d6}/\u{c9}x \u{dc}/01 - \u{c9}l.flac")), Some(&files[0]));
        assert_eq!(spelling.spell(&path("Music/\u{d1}\u{c1} \u{d6}/\u{c9}X \u{dc}/02 - b.flac")),
            path("Music/N\u{303}a\u{301} O\u{308}/E\u{301}x U\u{308}/02 - b.flac"), "a new file lands in the folder the card lists");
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
    fn recovery_finds_each_part_where_the_storage_spells_it() {
        let mut card = crate::transport::memory::Memory::new("Chilpa");
        card.put("Chilpa/Music/The Beatles/Help!/a.flac", b"a");
        card.put("Chilpa/Music/Ñá Ö/x.flac", b"x");
        card.put("Chilpa/Music/Twins/x.flac", b"t");
        card.put("Chilpa/Music/TWINS/x.flac", b"T");
        card.put("Chilpa/Music/File", b"f");
        let mut resolver = Resolver::default();
        let mut resolve = |text: &str| resolver.resolve(&mut card, &path(text)).unwrap();
        assert_eq!(resolve("Music/THE BEATLES/HELP!/A.flac"), path("Music/The Beatles/Help!/a.flac"));
        assert_eq!(resolve("music/the beatles/Rubber Soul/b.flac"), path("Music/The Beatles/Rubber Soul/b.flac"), "past a missing part the rest stays as written");
        assert_eq!(resolve("Music/ÑÁ ö/new.flac"), path("Music/Ñá Ö/new.flac"));
        assert_eq!(resolve("Music/TWINS/x.flac"), path("Music/TWINS/x.flac"), "the exact name wins");
        assert_eq!(resolve("Music/twins/x.flac"), path("Music/twins/x.flac"), "a name two folders share stays as written");
        assert_eq!(resolve("Music/FILE/x.flac"), path("Music/FILE/x.flac"), "a file is no folder");
        struct Unlisted;
        impl Transport for Unlisted {
            fn available_bytes(&mut self) -> Result<u64> { unreachable!() }
            fn stat(&mut self, _: &RelativePath) -> Result<Option<crate::transport::Entry>> { unreachable!() }
            fn create_dir_all(&mut self, _: &RelativePath) -> Result<()> { unreachable!() }
            fn read(&mut self, _: &RelativePath, _: &mut dyn std::io::Write, _: &crate::Cancellation) -> Result<()> { unreachable!() }
            fn write_new(&mut self, _: &RelativePath, _: &mut (dyn std::io::Read + Send), _: u64, _: &crate::Cancellation,
                _: &mut (dyn FnMut(u64) + Send)) -> Result<()> { unreachable!() }
            fn rename_new(&mut self, _: &RelativePath, _: &RelativePath) -> Result<()> { unreachable!() }
            fn remove_file(&mut self, _: &RelativePath) -> Result<()> { unreachable!() }
        }
        assert_eq!(Resolver::default().resolve(&mut Unlisted, &path("Music/X/y.flac")).unwrap(), path("Music/X/y.flac"), "a storage that cannot list");
    }

    #[test]
    fn paths_a_plan_writes_share_one_spelling() {
        let mut spelling = Spelling::new(std::iter::empty(), std::iter::empty());
        assert_eq!(spelling.plan(&path("Music/Artist/Abbey Road/01 - a.flac")), path("Music/Artist/Abbey Road/01 - a.flac"));
        assert_eq!(spelling.plan(&path("Music/Artist/Abbey road/02 - b.flac")), path("Music/Artist/Abbey Road/02 - b.flac"));
        assert_eq!(spelling.plan(&path("music/artist/abbey road/01 - A.flac")), path("Music/Artist/Abbey Road/01 - a.flac"));
    }
}
