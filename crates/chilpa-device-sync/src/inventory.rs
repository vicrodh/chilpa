//! Lists what the paired storage holds by origin, within the sync budgets, for the Device view.
//! One snapshot lives while the view is open; nothing refreshes it while nobody asks.
pub(crate) mod art;
pub(crate) mod sets;
mod views;
pub(crate) use views::Inventory;

use super::{catalog::{Profile, Store}, UiError};
use chilpa_sync::{transport::Transport, AssetKind, Cancellation, Instance, RecordedFile, Registry, RelativePath, Walk};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Class { This, Other, Foreign }
impl Class {
    pub(crate) fn key(self) -> &'static str { match self { Self::This => "this", Self::Other => "other", Self::Foreign => "foreign" } }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind { Media, Playlist, Cover, Other }

#[derive(Clone, Debug)]
pub(crate) struct Item {
    /// The path as the walk saw it: from the storage root when the whole storage was walked.
    pub full: String,
    /// The path a removal names, in its scope.
    pub path: RelativePath,
    pub storage: bool,
    pub size: u64,
    pub class: Class,
    pub instance: String,
    pub kind: Kind,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duplicate: bool,
    /// This computer's private library key, for its covers; never sent to a frontend.
    pub key: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Space { pub capacity: u64, pub available: u64, pub this: u64, pub other: u64, pub foreign: u64, pub complete: bool }

pub(crate) struct Snapshot { pub items: Vec<Item>, pub space: Space, pub covers: BTreeMap<String, (&'static str, String)> }

const AUDIO: &[&str] = &["flac", "mp3", "m4a", "aac", "alac", "ogg", "oga", "opus", "wav", "aif", "aiff", "dsf", "dff", "ape", "wv", "wma", "mka", "mpc", "tak"];
const LISTS: &[&str] = &["m3u", "m3u8", "pls", "cue"];

fn kind_of(name: &str) -> Kind {
    let extension = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    if AUDIO.contains(&extension.as_str()) { Kind::Media }
    else if LISTS.contains(&extension.as_str()) { Kind::Playlist }
    else if art::picture(name) { Kind::Cover }
    else { Kind::Other }
}

fn asset(kind: AssetKind) -> Kind {
    match kind { AssetKind::Media => Kind::Media, AssetKind::Playlist => Kind::Playlist, AssetKind::Cover => Kind::Cover }
}

/// A walked path inside the sync root, as the root names it; `None` outside it.
fn inside_root<'p>(prefix: Option<&str>, full: &'p RelativePath) -> Option<&'p str> {
    match prefix { Some(prefix) => full.as_str().strip_prefix(prefix), None => Some(full.as_str()) }
}

/// Registered files take their origin from their claims. A file this computer's history placed is
/// its own while the storage's registry does not list it yet: before the first review, or after a
/// sync cut before its end, which writes the registry. Other Chilpa names without a row are another
/// computer's that has not reviewed yet; files under another Chilpa root are that root's. A row
/// whose path the card spells otherwise follows the one listed file the engine would give it.
pub(crate) fn classify(walk: &Walk, registry: Option<&Registry>, recorded: &[RecordedFile], me: &Instance) -> Vec<Item> {
    let prefix = walk.prefix.as_ref().map(|prefix| format!("{prefix}/"));
    let own = walk.prefix.as_ref().map(ToString::to_string).unwrap_or_default();
    let others: Vec<String> = walk.roots.iter().filter(|root| **root != own).map(|root| format!("{root}/")).collect();
    let local: BTreeMap<&str, &RecordedFile> = recorded.iter().map(|file| (file.path.as_str(), file)).collect();
    // The sync folder's files by the path a row names, for rows a card filed under another spelling.
    let listed: BTreeMap<RelativePath, u64> = walk.files.iter()
        .filter_map(|(full, size)| inside_root(prefix.as_deref(), full).and_then(|inside| RelativePath::new(inside).ok()).map(|path| (path, *size))).collect();
    let records = registry.map(|registry| chilpa_sync::place(registry.files.iter().map(|(key, record)| (key, (key, record))), &listed,
        |&(_, record), size| record.size == size)).unwrap_or_default();
    let rows = if recorded.is_empty() { BTreeMap::new() } else { chilpa_sync::place(recorded.iter().map(|file| (&file.path, file)), &listed, |file, size| file.size == size) };
    let duplicates = registry.map(chilpa_sync::duplicate_paths).unwrap_or_default();
    let (mut items, mut text) = (Vec::new(), 0usize);
    for (full, size) in &walk.files {
        let inside = inside_root(prefix.as_deref(), full);
        let storage = inside.is_none();
        let Ok(path) = RelativePath::new(inside.unwrap_or(full.as_str()).to_owned()) else { continue };
        let parts: Vec<&str> = path.as_str().split('/').collect();
        let folder = |back: usize| parts.len().checked_sub(back + 1).map_or(String::new(), |at| parts[at].to_owned());
        let name = path.filename();
        let mut item = Item { full: full.to_string(), path: path.clone(), storage, size: *size, class: Class::Foreign, instance: String::new(),
            kind: kind_of(name), title: name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_owned(), artist: folder(2), album: folder(1),
            duplicate: false, key: None };
        let area = path.under("Music") || path.under("Playlists");
        let stored = if storage { None } else { registry.and_then(|registry| registry.files.get_key_value(&path)).or_else(|| records.get(&path).copied()) };
        let row = if storage { None } else { local.get(path.as_str()).copied().or_else(|| rows.get(&path).copied()) };
        match (storage, registry, stored, row) {
            (false, Some(registry), Some((key, record)), _) => {
                item.class = if record.claims.contains(&me.id) { Class::This } else { Class::Other };
                if item.class == Class::Other {
                    let owner = record.claims.iter().next().unwrap_or(&record.origin);
                    item.instance = registry.instances.get(owner).cloned().unwrap_or_default();
                }
                item.kind = asset(record.kind);
                if !record.title.is_empty() { item.title = record.title.clone(); }
                (item.artist, item.album) = (record.artist.clone(), record.album.clone());
                item.duplicate = duplicates.contains(key);
                item.key = row.filter(|_| item.class == Class::This).map(|file| file.key.clone());
            }
            (false, registry, None, Some(file)) if registry.is_none() || file.size == *size => {
                item.class = Class::This;
                item.kind = asset(file.kind);
                if !file.title.is_empty() { item.title = file.title.clone(); }
                (item.artist, item.album, item.key) = (file.artist.clone(), file.album.clone(), Some(file.key.clone()));
            }
            (false, _, None, _) if area && chilpa_sync::chilpa_named(name) => item.class = Class::Other,
            (true, ..) if others.iter().any(|root| full.as_str().starts_with(root.as_str())) => item.class = Class::Other,
            _ => (),
        }
        text = text.saturating_add(item.full.len() + item.title.len() + item.artist.len() + item.album.len());
        if text > chilpa_sync::MAX_METADATA_BYTES { break; }
        items.push(item);
    }
    items
}

/// Listed bytes for what Chilpa placed; the rest of the used space is not from Chilpa, which also
/// counts files past a listing budget and the file system's own overhead.
pub(crate) fn space(items: &[Item], capacity: u64, available: u64, complete: bool) -> Space {
    let sum = |class: Class| items.iter().filter(|item| item.class == class).map(|item| item.size).fold(0u64, u64::saturating_add);
    let (this, other) = (sum(Class::This), sum(Class::Other));
    Space { capacity, available, this, other, foreign: capacity.saturating_sub(available).saturating_sub(this).saturating_sub(other), complete }
}

pub(crate) fn space_json(space: &Space) -> serde_json::Value {
    let bytes = super::bytes;
    serde_json::json!({"capacity":space.capacity,"available":space.available,"this":space.this,"other":space.other,"foreign":space.foreign,"complete":space.complete,
        "capacity_text":bytes(space.capacity),"available_text":bytes(space.available),"this_text":bytes(space.this),"other_text":bytes(space.other),"foreign_text":bytes(space.foreign),
        "labels":{"this":chilpa_i18n::t("This Chilpa"),"other":chilpa_i18n::t("Other Chilpa"),"foreign":chilpa_i18n::t("Not from Chilpa"),"free":chilpa_i18n::t("Free")}})
}

/// What this computer recorded for the storage. No history yet is empty; a cancellation or a damaged
/// history is an error, since an empty answer would misclassify this computer's files.
pub(crate) fn history(path: &Path, target_id: &str, cancel: &Cancellation) -> Result<Vec<RecordedFile>, UiError> {
    cancel.check().map_err(UiError::from)?;
    if !path.exists() { return Ok(Vec::new()); }
    chilpa_sync::State::recorded(path, target_id, cancel).map_err(UiError::from)
}

/// What one read-only session finds on the storage.
struct Listing { registry: Option<Registry>, recorded: Vec<RecordedFile>, walk: Walk, available: u64, capacity: u64 }

/// One read-only session: identity, registry, the whole storage and its space; then the library.
pub(crate) fn read(store: &Store, library: &Path, profile: &Profile, destination: &str, cancel: &Cancellation) -> Result<Snapshot, UiError> {
    let instance = super::instance::load(&store.directory)?;
    let mut device = super::work::transport(&profile.root, destination, false, cancel)?;
    let listed = listing(device.as_mut(), store, profile, cancel);
    drop(device);
    let Listing { registry, recorded, walk, available, capacity } = listed?;
    let items = classify(&walk, registry.as_ref(), &recorded, &instance);
    let complete = walk.complete && items.len() == walk.files.len();
    let covers = art::states(library, &items, cancel)?;
    Ok(Snapshot { space: space(&items, capacity, available, complete), items, covers })
}

/// The session's reads run inside one review: over USB a review lists each folder once, while
/// outside one reaching a folder lists its parent again for every child. It ends on every way out.
fn listing(device: &mut dyn Transport, store: &Store, profile: &Profile, cancel: &Cancellation) -> Result<Listing, UiError> {
    device.set_cancellation(cancel);
    device.begin_review();
    let listed = (|| -> Result<Listing, UiError> {
        super::work::matching(&mut *device, profile, cancel)?;
        let registry = chilpa_sync::read_registry(&mut *device, cancel).map_err(UiError::from)?;
        let recorded = history(&store.state_path(&profile.id)?, &profile.target_id, cancel)?;
        let walk = chilpa_sync::walk_storage(&mut *device, cancel).map_err(UiError::from)?;
        let available = device.available_bytes().map_err(UiError::from)?;
        let capacity = device.capacity_bytes().map_err(UiError::from)?.unwrap_or(available);
        Ok(Listing { registry, recorded, walk, available, capacity })
    })();
    device.end_review();
    listed
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(text: &str) -> RelativePath { RelativePath::new(text).unwrap() }
    fn me() -> Instance { Instance::new(&"a".repeat(32), "desk").unwrap() }

    #[test]
    fn a_cancelled_or_damaged_history_is_an_error_and_a_missing_one_is_empty() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("none.sqlite3");
        assert!(history(&missing, "t", &Cancellation::default()).unwrap().is_empty());
        let cancel = Cancellation::default();
        cancel.cancel();
        assert!(history(&missing, "t", &cancel).is_err(), "a cancelled read must not look like an empty history");
        let damaged = directory.path().join("damaged.sqlite3");
        std::fs::write(&damaged, b"this is not a database").unwrap();
        assert!(history(&damaged, "t", &Cancellation::default()).is_err(), "a damaged history must not look empty");
    }

    #[test]
    fn files_are_classified_by_the_registry_their_names_and_their_place() {
        let mut registry = Registry::default();
        registry.instances.insert("b".repeat(32), "mini".into());
        let record = |claims: &[&str]| chilpa_sync::Record { kind: AssetKind::Media, sha256: "c".repeat(64), size: 5, title: "Song".into(),
            artist: "Artist".into(), album: "Album".into(), origin: "b".repeat(32), claims: claims.iter().map(|c| c.repeat(32)).collect(), added: 1 };
        registry.files.insert(path("Music/Artist/Album/mine.flac"), record(&["a"]));
        registry.files.insert(path("Music/Artist/Album/theirs.flac"), record(&["b"]));
        let walk = Walk { files: BTreeMap::from([
            (path("Chilpa/Music/Artist/Album/mine.flac"), 5), (path("Chilpa/Music/Artist/Album/theirs.flac"), 5),
            (path("Chilpa/Music/X/Y/01 - t--m123456789abcdef.flac"), 7), (path("Chilpa/notes.txt"), 2),
            (path("Podcasts/Show/ep.mp3"), 9), (path("Mac/Music/Z/W/01 - z--0123456789abcdef.flac"), 4)]),
            roots: vec!["Chilpa".into(), "Mac".into()], prefix: Some(path("Chilpa")), complete: true, skipped: 0, folders: Default::default(), unreadable: Vec::new() };
        let items = classify(&walk, Some(&registry), &[], &me());
        let class = |full: &str| items.iter().find(|item| item.full == full).map(|item| (item.class, item.storage, item.instance.clone()));
        assert_eq!(class("Chilpa/Music/Artist/Album/mine.flac"), Some((Class::This, false, String::new())));
        assert_eq!(class("Chilpa/Music/Artist/Album/theirs.flac"), Some((Class::Other, false, "mini".into())));
        assert_eq!(class("Chilpa/Music/X/Y/01 - t--m123456789abcdef.flac"), Some((Class::Other, false, String::new())));
        assert_eq!(class("Chilpa/notes.txt"), Some((Class::Foreign, false, String::new())));
        assert_eq!(class("Podcasts/Show/ep.mp3"), Some((Class::Foreign, true, String::new())));
        assert_eq!(class("Mac/Music/Z/W/01 - z--0123456789abcdef.flac"), Some((Class::Other, true, String::new())));
        let theirs = items.iter().find(|item| item.full.ends_with("theirs.flac")).unwrap();
        assert_eq!((theirs.title.as_str(), theirs.path.as_str(), theirs.duplicate), ("Song", "Music/Artist/Album/theirs.flac", true));
        let episode = items.iter().find(|item| item.full == "Podcasts/Show/ep.mp3").unwrap();
        assert_eq!((episode.title.as_str(), episode.album.as_str(), episode.artist.as_str(), episode.kind), ("ep", "Show", "Podcasts", Kind::Media));
    }

    /// A card that compares names without case files a copy planned under `THE BEATLES/` in the
    /// `The Beatles/` folder it has; until a review renames the registry key, Device still knows it.
    #[test]
    fn a_chilpa_file_under_a_folder_the_card_spells_in_other_case_keeps_its_origin() {
        let mut registry = Registry::default();
        registry.instances.insert("b".repeat(32), "mini".into());
        let record = |claims: &[&str], size: u64| chilpa_sync::Record { kind: AssetKind::Media, sha256: "c".repeat(64), size, title: "Song".into(),
            artist: "Artist".into(), album: "Album".into(), origin: "b".repeat(32), claims: claims.iter().map(|c| c.repeat(32)).collect(), added: 1 };
        registry.files.insert(path("Music/THE BEATLES/Help!/01 - mine.flac"), record(&["a"], 5));
        registry.files.insert(path("Music/ÑÁ Ö/Éx/01 - theirs.flac"), record(&["b"], 6));
        registry.files.insert(path("Music/Twins/A/x.flac"), record(&["a"], 7));
        registry.files.insert(path("Music/Other/size.flac"), record(&["a"], 8));
        let walk = Walk { files: BTreeMap::from([
            (path("Chilpa/Music/The Beatles/Help!/01 - mine.flac"), 5), (path("Chilpa/Music/Ñá ö/éx/01 - theirs.flac"), 6),
            (path("Chilpa/Music/twins/a/X.flac"), 7), (path("Chilpa/Music/TWINS/A/X.FLAC"), 7), (path("Chilpa/Music/OTHER/size.flac"), 9)]),
            roots: vec!["Chilpa".into()], prefix: Some(path("Chilpa")), complete: true, skipped: 0, folders: Default::default(), unreadable: Vec::new() };
        let class = |items: &[Item], full: &str| items.iter().find(|item| item.full == full).map(|item| (item.class, item.instance.clone(), item.key.clone()));
        let items = classify(&walk, Some(&registry), &[], &me());
        assert_eq!(class(&items, "Chilpa/Music/The Beatles/Help!/01 - mine.flac"), Some((Class::This, String::new(), None)));
        assert_eq!(class(&items, "Chilpa/Music/Ñá ö/éx/01 - theirs.flac"), Some((Class::Other, "mini".into(), None)), "accented letters fold too");
        assert_eq!(class(&items, "Chilpa/Music/twins/a/X.flac").map(|found| found.0), Some(Class::Foreign), "a name two files share matches nothing");
        assert_eq!(class(&items, "Chilpa/Music/TWINS/A/X.FLAC").map(|found| found.0), Some(Class::Foreign));
        assert_eq!(class(&items, "Chilpa/Music/OTHER/size.flac").map(|found| found.0), Some(Class::Foreign), "another size is another file");
        // Before the first review, this computer's history names the file under its own spelling.
        let recorded = [chilpa_sync::RecordedFile { path: path("Music/THE BEATLES/Help!/01 - mine.flac"), kind: AssetKind::Media,
            size: 5, title: "mine".into(), artist: "THE BEATLES".into(), album: "Help!".into(), key: "private".into() }];
        let items = classify(&walk, None, &recorded, &me());
        assert_eq!(class(&items, "Chilpa/Music/The Beatles/Help!/01 - mine.flac"), Some((Class::This, String::new(), Some("private".into()))));
        let items = classify(&walk, Some(&registry), &recorded, &me());
        assert_eq!(class(&items, "Chilpa/Music/The Beatles/Help!/01 - mine.flac"), Some((Class::This, String::new(), Some("private".into()))));
    }

    /// A sync cut before its end placed files the storage's registry does not list yet: this
    /// computer's history still names them its own, at the size it copied.
    #[test]
    fn files_a_cut_sync_placed_stay_this_computer_s_before_the_registry_lists_them() {
        let mut registry = Registry::default();
        registry.instances.insert("a".repeat(32), "desk".into());
        let (placed, replaced) = ("Music/A/B/01 - a--m123456789abcdef.flac", "Music/A/B/02 - b--m223456789abcdef.flac");
        let walk = Walk { files: BTreeMap::from([(path(placed), 5), (path(replaced), 9)]), roots: vec![String::new()], prefix: None,
            complete: true, skipped: 0, folders: Default::default(), unreadable: Vec::new() };
        let recorded = [placed, replaced].map(|file| chilpa_sync::RecordedFile { path: path(file), kind: AssetKind::Media, size: 5,
            title: "a".into(), artist: "A".into(), album: "B".into(), key: format!("key {file}") });
        let items = classify(&walk, Some(&registry), &recorded, &me());
        let class = |full: &str| items.iter().find(|item| item.full == full).map(|item| (item.class, item.key.clone()));
        assert_eq!(class(placed), Some((Class::This, Some(format!("key {placed}")))));
        assert_eq!(class(replaced), Some((Class::Other, None)), "another size at that path is not the copy this computer made");
    }

    #[test]
    fn before_the_first_review_this_computer_knows_its_files_from_its_history() {
        let walk = Walk { files: BTreeMap::from([(path("Music/A/B/01 - a--1111111111111111-2222222222222222.flac"), 5)]), roots: vec![String::new()], prefix: None, complete: true, skipped: 0, folders: Default::default(), unreadable: Vec::new() };
        let recorded = [chilpa_sync::RecordedFile { path: path("Music/A/B/01 - a--1111111111111111-2222222222222222.flac"), kind: AssetKind::Media,
            size: 5, title: "a".into(), artist: "A".into(), album: "B".into(), key: "private".into() }];
        let items = classify(&walk, None, &recorded, &me());
        assert_eq!((items[0].class, items[0].key.as_deref()), (Class::This, Some("private")));
    }

    /// A folder on disk that remembers whether each listing ran inside a review.
    struct Watched { inner: chilpa_devices::transport::Mounted, reviewing: bool, inside: usize, outside: usize }
    impl Transport for Watched {
        fn begin_review(&mut self) { self.reviewing = true; }
        fn end_review(&mut self) { self.reviewing = false; }
        fn available_bytes(&mut self) -> chilpa_sync::Result<u64> { self.inner.available_bytes() }
        fn stat(&mut self, path: &RelativePath) -> chilpa_sync::Result<Option<chilpa_sync::transport::Entry>> { self.inner.stat(path) }
        fn create_dir_all(&mut self, path: &RelativePath) -> chilpa_sync::Result<()> { self.inner.create_dir_all(path) }
        fn read(&mut self, path: &RelativePath, output: &mut dyn std::io::Write, cancel: &Cancellation) -> chilpa_sync::Result<()> { self.inner.read(path, output, cancel) }
        fn write_new(&mut self, path: &RelativePath, input: &mut (dyn std::io::Read + Send), size: u64, cancel: &Cancellation,
            progress: &mut (dyn FnMut(u64) + Send)) -> chilpa_sync::Result<()> { self.inner.write_new(path, input, size, cancel, progress) }
        fn rename_new(&mut self, from: &RelativePath, to: &RelativePath) -> chilpa_sync::Result<()> { self.inner.rename_new(from, to) }
        fn remove_file(&mut self, path: &RelativePath) -> chilpa_sync::Result<()> { self.inner.remove_file(path) }
        fn list(&mut self, folder: Option<&RelativePath>) -> chilpa_sync::Result<Vec<chilpa_sync::transport::Listed>> {
            if self.reviewing { self.inside += 1 } else { self.outside += 1 }
            self.inner.list(folder)
        }
        fn capacity_bytes(&mut self) -> chilpa_sync::Result<Option<u64>> { self.inner.capacity_bytes() }
    }

    #[test]
    fn the_device_read_lists_inside_one_review_and_ends_it_on_every_way_out() {
        let (profiles, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::create_dir_all(folder.path().join("Music/A/B")).unwrap();
        std::fs::write(folder.path().join("Music/A/B/a.flac"), b"a").unwrap();
        let store = Store { directory: profiles.path().to_path_buf() };
        let cancel = Cancellation::default();
        let mut device = Watched { inner: chilpa_devices::transport::Mounted::open(folder.path()).unwrap(), reviewing: false, inside: 0, outside: 0 };
        let mut state = chilpa_sync::State::open(&store.state_path(&"b".repeat(32)).unwrap()).unwrap();
        let target = chilpa_sync::pair(&mut state, &mut device, "Player", &cancel).unwrap();
        drop(state);
        let profile = Profile { id: "b".repeat(32), target_id: target.id, name: "Player".into(), root: super::super::catalog::Root::Mounted { path: folder.path().into() },
            picks: Vec::new(), remove_unselected: false, revision: 0 };
        let listed = listing(&mut device, &store, &profile, &cancel).unwrap();
        assert_eq!(listed.walk.files.len(), 1);
        assert_eq!((device.inside, device.outside, device.reviewing), (4, 0, false), "the top, Music, A and B, in one review that ended");
        let other = Profile { target_id: "c".repeat(32), ..profile.clone() };
        assert!(listing(&mut device, &store, &other, &cancel).is_err());
        assert!(!device.reviewing, "a storage that no longer matches ends the review");
        let stop = Cancellation::default();
        stop.cancel();
        assert!(listing(&mut device, &store, &profile, &stop).is_err());
        assert!(!device.reviewing, "a cancelled read ends the review");
    }

    #[test]
    fn bytes_per_origin_come_from_listed_sizes_and_the_rest_of_the_used_space_is_not_from_chilpa() {
        let item = |class, size| Item { full: String::new(), path: path("x"), storage: false, size, class, instance: String::new(), kind: Kind::Media,
            title: String::new(), artist: String::new(), album: String::new(), duplicate: false, key: None };
        let measured = space(&[item(Class::This, 100), item(Class::Other, 50), item(Class::Foreign, 7)], 1000, 600, true);
        assert_eq!((measured.this, measured.other, measured.foreign, measured.available, measured.capacity), (100, 50, 250, 600, 1000));
        assert_eq!(space(&[], 10, 20, false).foreign, 0);
    }
}
