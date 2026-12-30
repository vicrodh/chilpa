//! Pages one device snapshot by view and origin, 200 rows at a time, and holds the person's
//! removal checks. Rows are built only for the page shown.
use super::{art::parent, sets::{records, Group}, Class, Item, Kind, Snapshot, Space};
use crate::{failure, UiError};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const PAGE: usize = 200;
enum Entry { File(usize), Album(usize), Artist(usize), Folder(String) }

pub(crate) struct Inventory {
    items: Vec<Item>,
    albums: Vec<Group>,
    artists: Vec<(String, Vec<usize>)>,
    covers: BTreeMap<String, (&'static str, String)>,
    space: Space,
    kind: &'static str,
    view: &'static str,
    origin: Option<Class>,
    query: String,
    search: String,
    page: usize,
    artist: Option<usize>,
    album: Option<usize>,
    folder: String,
    back: Vec<(String, usize)>,
    checked: BTreeSet<usize>,
}

pub(super) fn leaf(path: &str) -> String { path.rsplit('/').next().unwrap_or(path).to_owned() }
fn unavailable() -> UiError { failure(chilpa_i18n::mark("This album is no longer in the current view."), "") }

impl Inventory {
    pub(crate) fn new(snapshot: Snapshot, kind: &'static str) -> Self {
        let mut grouped: BTreeMap<(String, Class), Vec<usize>> = BTreeMap::new();
        for (index, item) in snapshot.items.iter().enumerate() {
            if item.kind == Kind::Media { grouped.entry((parent(&item.full), item.class)).or_default().push(index); }
        }
        let albums = records(&snapshot.items, grouped);
        let mut artists: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, album) in albums.iter().enumerate() { artists.entry(album.artist.clone()).or_default().push(index); }
        Self { items: snapshot.items, albums, artists: artists.into_iter().collect(), covers: snapshot.covers, space: snapshot.space, kind,
            view: "albums", origin: None, query: String::new(), search: String::new(), page: 0, artist: None, album: None,
            folder: String::new(), back: Vec::new(), checked: BTreeSet::new() }
    }
    pub(crate) fn set_view(&mut self, view: &str) -> Result<(), UiError> {
        self.view = match view { "albums" => "albums", "artists" => "artists", "songs" => "songs", "playlists" => "playlists", "folders" => "folders", _ => return Err(unavailable()) };
        (self.artist, self.album, self.folder, self.back) = (None, None, String::new(), Vec::new());
        self.filter("");
        Ok(())
    }
    pub(crate) fn set_origin(&mut self, origin: &str) -> Result<(), UiError> {
        self.origin = match origin { "all" => None, "this" => Some(Class::This), "other" => Some(Class::Other), "foreign" => Some(Class::Foreign), _ => return Err(unavailable()) };
        self.page = 0;
        Ok(())
    }
    pub(crate) fn filter(&mut self, text: &str) {
        self.query = text.chars().take(256).collect();
        self.search = self.query.to_lowercase();
        self.page = 0;
    }
    pub(crate) fn change_page(&mut self, page: usize) { self.page = page; }
    pub(crate) fn open(&mut self, id: &str) -> Result<(), UiError> {
        match self.entry(id) {
            Some(Entry::Album(album)) if self.album.is_none() => self.album = Some(album),
            Some(Entry::Artist(artist)) if self.artist.is_none() && self.album.is_none() => self.artist = Some(artist),
            Some(Entry::Folder(folder)) if self.view == "folders" && self.items.iter().any(|item| item.full.starts_with(&format!("{folder}/"))) => self.folder = folder,
            _ => return Err(unavailable()),
        }
        self.back.push((std::mem::take(&mut self.query), self.page));
        self.search.clear();
        self.page = 0;
        Ok(())
    }
    /// False at the top of a view, so its owner knows there is nowhere to go back to.
    pub(crate) fn back(&mut self) -> bool {
        if self.album.take().is_none() && self.artist.take().is_none() {
            if self.folder.is_empty() { return false; }
            self.folder = self.folder.rsplit_once('/').map_or(String::new(), |(parent, _)| parent.to_owned());
        }
        let (query, page) = self.back.pop().unwrap_or_default();
        self.search = query.to_lowercase();
        self.query = query;
        self.page = page;
        true
    }
    pub(crate) fn toggle(&mut self, id: &str) -> Result<(), UiError> {
        let entry = self.entry(id).ok_or_else(unavailable)?;
        let stageable: Vec<usize> = self.indices(&entry).into_iter().filter(|index| self.matches(*index) && self.items[*index].class != Class::This).collect();
        if stageable.is_empty() { return Err(failure(chilpa_i18n::mark("Music this computer synced leaves by unchecking it in Sync."), "")); }
        if stageable.iter().all(|index| self.checked.contains(index)) { for index in stageable { self.checked.remove(&index); } }
        else { self.checked.extend(stageable); }
        Ok(())
    }
    /// The checked files as removals in their own scope, with what the window shows of each. The checks
    /// stay until a sync lands, the profile changes or `clear_checked` is called; a file of this
    /// computer is never returned, whatever was checked.
    pub(crate) fn checked(&self) -> Vec<(chilpa_sync::Removal, String, Class, String)> {
        self.checked.iter().filter(|index| self.items[**index].class != Class::This).map(|index| {
            let item = &self.items[*index];
            (chilpa_sync::Removal { path: item.path.clone(), storage: item.storage, size: item.size, from_chilpa: item.class == Class::Other },
                item.title.clone(), item.class, item.instance.clone())
        }).collect()
    }
    pub(crate) fn clear_checked(&mut self) { self.checked.clear(); }
    /// Checks the files staged for removal, matched by scope and path: staged means checked. A file
    /// of this computer is never checked.
    pub(crate) fn check_staged(&mut self, staged: &BTreeSet<(bool, &chilpa_sync::RelativePath)>) {
        let items = &self.items;
        self.checked.extend((0..items.len()).filter(|index| items[*index].class != Class::This && staged.contains(&(items[*index].storage, &items[*index].path))));
    }
    /// Drops the checks whose file is not staged for removal; a staged file stays checked.
    pub(crate) fn clear_unstaged(&mut self, staged: &BTreeSet<(bool, &chilpa_sync::RelativePath)>) {
        let items = &self.items;
        self.checked.retain(|index| staged.contains(&(items[*index].storage, &items[*index].path)));
    }
    /// How many checks are not yet staged for removal.
    pub(crate) fn unstaged_count(&self, staged: &BTreeSet<(bool, &chilpa_sync::RelativePath)>) -> usize {
        self.checked.iter().filter(|index| !staged.contains(&(self.items[**index].storage, &self.items[**index].path))).count()
    }
    /// The bytes of what the view lists with its filter, each file once.
    fn scope_bytes(&self) -> u64 {
        let total = |indices: Vec<usize>| indices.into_iter().filter(|index| self.matches(*index))
            .map(|index| self.items[index].size).fold(0u64, u64::saturating_add);
        if let Some(album) = self.album { return total(self.albums[album].items.clone()); }
        if let Some(artist) = self.artist {
            return total(self.artists[artist].1.iter().flat_map(|album| self.albums[*album].items.iter().copied()).collect());
        }
        let prefix = if self.folder.is_empty() { String::new() } else { format!("{}/", self.folder) };
        total((0..self.items.len()).filter(|index| {
            let item = &self.items[*index];
            match self.view { "playlists" => item.kind == Kind::Playlist, "folders" => item.full.starts_with(&prefix), _ => item.kind == Kind::Media }
        }).collect())
    }
    /// The cover the player shows for a record: none when a disc of it has none, else its first known one.
    fn cover(&self, album: usize) -> (&'static str, String) {
        let known = || self.albums[album].folders.iter().filter_map(|(folder, _)| self.covers.get(folder));
        known().find(|(cover, _)| *cover == "none").or_else(|| known().find(|(_, art)| !art.is_empty())).or_else(|| known().next())
            .cloned().unwrap_or(("unknown", String::new()))
    }
    /// Albums in the list the player shows without a cover, on any of their discs.
    fn without_cover(&self, entries: &[Entry]) -> usize {
        entries.iter().filter(|entry| matches!(entry, Entry::Album(album) if self.cover(*album).0 == "none")).count()
    }
    /// Unchecks the file a removal names by scope and path, so a removal taken back from Changes
    /// does not return the next time the checks are staged.
    pub(crate) fn uncheck(&mut self, storage: bool, path: &str) {
        let items = &self.items;
        self.checked.retain(|index| (items[*index].storage, items[*index].path.as_str()) != (storage, path));
    }
    /// Unchecks the files a sync already removed, matched by scope and path.
    pub(crate) fn uncheck_removed(&mut self, removed: &BTreeSet<(bool, &chilpa_sync::RelativePath)>) {
        let items = &self.items;
        self.checked.retain(|index| !removed.contains(&(items[*index].storage, &items[*index].path)));
    }
    fn entry(&self, id: &str) -> Option<Entry> {
        let number = |prefix: &str| id.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok());
        if let Some(index) = number("file:").filter(|i| *i < self.items.len()) { return Some(Entry::File(index)); }
        if let Some(index) = number("album:").filter(|i| *i < self.albums.len()) { return Some(Entry::Album(index)); }
        if let Some(index) = number("artist:").filter(|i| *i < self.artists.len()) { return Some(Entry::Artist(index)); }
        id.strip_prefix("folder:").filter(|folder| !folder.is_empty()).map(|folder| Entry::Folder(folder.to_owned()))
    }
    fn indices(&self, entry: &Entry) -> Vec<usize> {
        match entry {
            Entry::File(index) => vec![*index],
            Entry::Album(album) => self.albums[*album].items.clone(),
            Entry::Artist(artist) => self.artists[*artist].1.iter().flat_map(|album| self.albums[*album].items.iter().copied()).collect(),
            Entry::Folder(folder) => { let prefix = format!("{folder}/"); (0..self.items.len()).filter(|i| self.items[*i].full.starts_with(&prefix)).collect() }
        }
    }
    fn matches(&self, index: usize) -> bool {
        let item = &self.items[index];
        self.origin.is_none_or(|class| item.class == class)
            && (self.search.is_empty() || [&item.title, &item.artist, &item.album, &item.full].iter().any(|text| text.to_lowercase().contains(&self.search)))
    }
    fn shown(&self, entry: &Entry) -> bool { self.indices(entry).into_iter().any(|index| self.matches(index)) }
    fn entries(&self) -> Vec<Entry> {
        if let Some(album) = self.album { return self.albums[album].items.iter().copied().filter(|i| self.matches(*i)).map(Entry::File).collect(); }
        if let Some(artist) = self.artist { return self.artists[artist].1.iter().map(|album| Entry::Album(*album)).filter(|entry| self.shown(entry)).collect(); }
        match self.view {
            "artists" => (0..self.artists.len()).map(Entry::Artist).filter(|entry| self.shown(entry)).collect(),
            "songs" => (0..self.items.len()).filter(|i| self.items[*i].kind == Kind::Media && self.matches(*i)).map(Entry::File).collect(),
            "playlists" => (0..self.items.len()).filter(|i| self.items[*i].kind == Kind::Playlist && self.matches(*i)).map(Entry::File).collect(),
            "folders" => {
                let prefix = if self.folder.is_empty() { String::new() } else { format!("{}/", self.folder) };
                let (mut folders, mut files) = (BTreeSet::new(), Vec::new());
                for (index, item) in self.items.iter().enumerate() {
                    let Some(rest) = item.full.strip_prefix(&prefix) else { continue };
                    if !self.matches(index) { continue; }
                    match rest.split_once('/') { Some((child, _)) => { folders.insert(format!("{prefix}{child}")); } None => files.push(Entry::File(index)) }
                }
                folders.into_iter().map(Entry::Folder).chain(files).collect()
            }
            _ => (0..self.albums.len()).map(Entry::Album).filter(|entry| self.shown(entry)).collect(),
        }
    }
    fn render(&self, entry: &Entry) -> Value {
        let indices: Vec<usize> = self.indices(entry).into_iter().filter(|index| self.matches(*index)).collect();
        let size = indices.iter().map(|index| self.items[*index].size).fold(0u64, u64::saturating_add);
        let stageable: Vec<usize> = indices.iter().copied().filter(|index| self.items[*index].class != Class::This).collect();
        let classes: BTreeSet<Class> = indices.iter().map(|index| self.items[*index].class).collect();
        let origin = if classes.len() == 1 { classes.first().copied().map_or("mixed", Class::key) } else { "mixed" };
        let instance = indices.iter().map(|index| self.items[*index].instance.as_str()).find(|name| !name.is_empty()).unwrap_or("");
        let count = |one: &str, many: &str, n: usize| chilpa_i18n::tf(one, many, n as i64, &[&n.to_string()]);
        let joined = |parts: Vec<String>| parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
        let (id, kind, title, detail, cover, art, open, path) = match entry {
            Entry::File(index) => {
                let item = &self.items[*index];
                let kind = match item.kind { Kind::Media => "song", Kind::Playlist => "playlist", Kind::Cover => "picture", Kind::Other => "file" };
                // Inside a record of several discs, a song says its disc and not the record again.
                let disc = self.album.map(|album| &self.albums[album].folders).filter(|folders| folders.len() > 1)
                    .and_then(|folders| { let folder = parent(&item.full); folders.iter().find(|(name, _)| *name == folder) })
                    .map(|(_, disc)| chilpa_i18n::t_args("Disc {}", &[&disc.to_string()]));
                (format!("file:{index}"), kind, item.title.clone(), joined(vec![item.artist.clone(), disc.unwrap_or_else(|| item.album.clone())]), "", String::new(), false, item.full.clone())
            }
            Entry::Album(album) => {
                let group = &self.albums[*album];
                let (cover, art) = self.cover(*album);
                let mut parts = vec![group.artist.clone(), count("{} track", "{} tracks", group.items.len())];
                if group.folders.len() > 1 { parts.push(count("{} disc", "{} discs", group.folders.len())); }
                (format!("album:{album}"), "album", group.title.clone(), joined(parts), cover, art, true, String::new())
            }
            Entry::Artist(artist) => {
                let (name, albums) = &self.artists[*artist];
                let title = if name.is_empty() { chilpa_i18n::t("Unknown artist") } else { name.clone() };
                (format!("artist:{artist}"), "artist", title, count("{} album", "{} albums", albums.len()), "", String::new(), true, String::new())
            }
            Entry::Folder(folder) => (format!("folder:{folder}"), "folder", leaf(folder), count("{} file", "{} files", indices.len()), "", String::new(), true, String::new()),
        };
        json!({"id":id,"kind":kind,"title":title,"detail":detail,"origin":origin,
            "origin_label":crate::origin_label(origin, instance),"origin_tag":crate::origin_tag(origin),
            "cover":cover,"art":art,"size":crate::bytes(size),"size_bytes":size,
            "checked":!stageable.is_empty() && stageable.iter().all(|index| self.checked.contains(index)),
            "stageable":!stageable.is_empty(),"duplicate":indices.iter().any(|index| self.items[*index].duplicate),"open":open,"path":path})
    }
    pub(crate) fn document(&self) -> Value {
        let entries = self.entries();
        let pages = entries.len().div_ceil(PAGE).max(1);
        let page = self.page.min(pages - 1);
        let rows: Vec<Value> = entries.iter().skip(page * PAGE).take(PAGE).map(|entry| self.render(entry)).collect();
        let (bytes, no_cover) = (self.scope_bytes(), self.without_cover(&entries));
        let checked_bytes = self.checked.iter().map(|index| self.items[*index].size).fold(0u64, u64::saturating_add);
        let location = [self.artist.map(|a| self.artists[a].0.clone()), self.album.map(|a| self.albums[a].title.clone()), (!self.folder.is_empty()).then(|| self.folder.clone())]
            .into_iter().flatten().collect::<Vec<_>>().join(" › ");
        json!({"loaded":true,"kind":self.kind,"view":self.view,"origin":self.origin.map_or("all", Class::key),"query":self.query,
            "page":page,"pages":pages,"total":entries.len(),"rows":rows,"bytes":bytes,"bytes_text":crate::bytes(bytes),"no_cover":no_cover,"location":location,
            "can_back":self.album.is_some() || self.artist.is_some() || !self.folder.is_empty(),
            "complete":self.space.complete,"space":super::space_json(&self.space),
            "checked_count":self.checked.len(),"checked_bytes":crate::bytes(checked_bytes)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(full: &str, class: Class, kind: Kind, album: &str) -> Item {
        Item { full: full.into(), path: chilpa_sync::RelativePath::new(full).unwrap(), storage: false, size: 10, class,
            instance: if class == Class::Other { "mini".into() } else { String::new() }, kind, title: full.rsplit('/').next().unwrap().into(),
            artist: "Artist".into(), album: album.into(), duplicate: false, key: None }
    }
    fn inventory() -> Inventory {
        let items = vec![item("Music/Artist/Kind/01.flac", Class::This, Kind::Media, "Kind"), item("Music/Artist/Kind/02.flac", Class::This, Kind::Media, "Kind"),
            item("Music/Artist/Blue/01.flac", Class::Other, Kind::Media, "Blue"), item("Old/song.mp3", Class::Foreign, Kind::Media, "Old"),
            item("Old/notes.txt", Class::Foreign, Kind::Other, "Old")];
        Inventory::new(Snapshot { items, space: Space::default(), covers: BTreeMap::from([("Music/Artist/Kind".into(), ("embedded", "file:///art.jpg".into()))]) }, "card")
    }

    #[test]
    fn albums_filter_by_origin_and_report_their_cover() {
        let mut view = inventory();
        let all = view.document();
        assert_eq!(all["total"], 3);
        let kind = all["rows"].as_array().unwrap().iter().find(|row| row["title"] == "Kind").unwrap().clone();
        assert_eq!((kind["cover"].as_str(), kind["origin"].as_str(), kind["stageable"].as_bool()), (Some("embedded"), Some("this"), Some(false)));
        assert!(view.toggle(kind["id"].as_str().unwrap()).is_err(), "this computer's music leaves by deselecting it");
        view.set_origin("other").unwrap();
        let other = view.document();
        assert_eq!(other["total"], 1);
        assert_eq!(other["rows"][0]["origin_label"], crate::origin_label("other", "mini"));
    }

    #[test]
    fn a_folder_checks_every_file_inside_and_hands_them_over_once() {
        let mut view = inventory();
        view.set_view("folders").unwrap();
        view.toggle("folder:Old").unwrap();
        assert_eq!(view.document()["checked_count"], 2);
        let checked = view.checked();
        assert_eq!(checked.len(), 2);
        assert!(checked.iter().all(|(removal, _, class, _)| *class == Class::Foreign && !removal.from_chilpa && !removal.storage));
        assert_eq!(view.checked().len(), 2, "reading the checks leaves them in place");
        view.clear_checked();
        assert!(view.checked().is_empty());
        assert_eq!(view.document()["checked_count"], 0);
    }

    /// Two artists, each with one Other and one Foreign file, so a filter can hide half of a row.
    fn mixed() -> Inventory {
        let mut items = vec![item("Music/Ann/A/01.flac", Class::Other, Kind::Media, "A"), item("Dump/Ann/B/02.mp3", Class::Foreign, Kind::Media, "B")];
        items[0].artist = "Ann".into();
        items[1].artist = "Ann".into();
        Inventory::new(Snapshot { items, space: Space::default(), covers: BTreeMap::new() }, "card")
    }
    fn artist_id(view: &Inventory) -> String { view.document()["rows"][0]["id"].as_str().unwrap().to_owned() }

    #[test]
    fn checking_a_row_under_an_origin_filter_checks_only_the_visible_files() {
        let mut view = mixed();
        view.set_view("artists").unwrap();
        view.set_origin("foreign").unwrap();
        view.toggle(&artist_id(&view)).unwrap();
        let checked = view.checked();
        assert_eq!(checked.len(), 1);
        assert_eq!(checked[0].2, Class::Foreign);
        assert!(!checked[0].0.from_chilpa);
    }

    #[test]
    fn checking_a_row_under_a_text_filter_checks_only_the_visible_files() {
        let mut view = mixed();
        view.set_view("artists").unwrap();
        view.filter("02.mp3");
        view.toggle(&artist_id(&view)).unwrap();
        assert_eq!(view.checked().len(), 1);
        assert_eq!(view.document()["rows"][0]["checked"], true);
        view.filter("");
        assert_eq!(view.document()["rows"][0]["checked"], false, "the row shows a file that is still unchecked");
        view.toggle(&artist_id(&view)).unwrap();
        assert_eq!(view.checked().len(), 2);
    }

    #[test]
    fn a_file_of_this_computer_never_comes_back_as_a_removal() {
        let mut view = inventory();
        view.checked.insert(0);
        view.checked.insert(3);
        let checked = view.checked();
        assert_eq!(checked.len(), 1);
        assert!(checked.iter().all(|(_, _, class, _)| *class != Class::This));
    }

    #[test]
    fn folders_open_and_go_back_and_pages_hold_200_rows() {
        let items: Vec<Item> = (0..450).map(|i| item(&format!("Dump/{i:03}.mp3"), Class::Foreign, Kind::Media, "Dump")).collect();
        let mut view = Inventory::new(Snapshot { items, space: Space::default(), covers: BTreeMap::new() }, "folder");
        view.set_view("folders").unwrap();
        assert_eq!(view.document()["rows"][0]["id"], "folder:Dump");
        view.open("folder:Dump").unwrap();
        assert_eq!(view.document()["rows"].as_array().unwrap().len(), 200);
        view.change_page(9);
        assert_eq!(view.document()["rows"].as_array().unwrap().len(), 50);
        assert!(view.back());
        assert!(!view.back());
    }

    #[test]
    fn a_view_counts_its_bytes_and_the_albums_the_player_shows_without_a_cover() {
        let items = vec![item("Music/A/Kind/01.flac", Class::This, Kind::Media, "Kind"), item("Music/A/Blue/01.flac", Class::Other, Kind::Media, "Blue"),
            item("Old/notes.txt", Class::Foreign, Kind::Other, "Old")];
        let covers = BTreeMap::from([("Music/A/Kind".to_string(), ("embedded", String::new())), ("Music/A/Blue".to_string(), ("none", String::new()))]);
        let mut view = Inventory::new(Snapshot { items, space: Space::default(), covers }, "card");
        let albums = view.document();
        assert_eq!((albums["bytes"].as_u64(), albums["no_cover"].as_u64()), (Some(20), Some(1)));
        assert_eq!(albums["bytes_text"], crate::bytes(20));
        view.set_origin("this").unwrap();
        let mine = view.document();
        assert_eq!((mine["bytes"].as_u64(), mine["no_cover"].as_u64()), (Some(10), Some(0)), "the filter counts too");
        view.set_origin("all").unwrap();
        view.set_view("folders").unwrap();
        let folders = view.document();
        assert_eq!((folders["bytes"].as_u64(), folders["no_cover"].as_u64()), (Some(30), Some(0)), "a folder view counts every file under it");
    }

    #[test]
    fn a_record_of_several_discs_is_one_album_and_its_songs_say_their_disc() {
        let items = vec![item("Music/Artist/Box - Disc 2/01.flac", Class::Other, Kind::Media, "Box - Disc 2"), item("Music/Artist/Box/01.flac", Class::Other, Kind::Media, "Box"),
            item("Music/Artist/Box/02.flac", Class::Other, Kind::Media, "Box")];
        let covers = BTreeMap::from([("Music/Artist/Box".to_string(), ("embedded", "file:///art.jpg".to_string())), ("Music/Artist/Box - Disc 2".to_string(), ("none", String::new()))]);
        let mut view = Inventory::new(Snapshot { items, space: Space::default(), covers }, "card");
        let albums = view.document();
        assert_eq!((albums["total"].as_u64(), albums["rows"][0]["title"].as_str(), albums["rows"][0]["detail"].as_str()), (Some(1), Some("Box"), Some("Artist · 3 tracks · 2 discs")));
        assert_eq!((albums["no_cover"].as_u64(), albums["rows"][0]["cover"].as_str()), (Some(1), Some("none")), "a disc without a cover is still said");
        let id = albums["rows"][0]["id"].as_str().unwrap().to_owned();
        view.toggle(&id).unwrap();
        assert_eq!(view.checked().len(), 3, "checking the record checks every disc");
        view.open(&id).unwrap();
        let songs: Vec<_> = view.document()["rows"].as_array().unwrap().iter().map(|row| (row["path"].as_str().unwrap().to_owned(), row["detail"].as_str().unwrap().to_owned())).collect();
        assert_eq!(songs, [("Music/Artist/Box/01.flac".to_owned(), "Artist · Disc 1".to_owned()), ("Music/Artist/Box/02.flac".into(), "Artist · Disc 1".into()),
            ("Music/Artist/Box - Disc 2/01.flac".into(), "Artist · Disc 2".into())]);
        view.back();
        view.set_view("artists").unwrap();
        assert_eq!(view.document()["rows"][0]["detail"], "1 album");
    }

    #[test]
    fn clearing_unstaged_checks_keeps_the_staged_ones_and_the_view() {
        let mut view = inventory();
        view.set_view("folders").unwrap();
        view.toggle("folder:Old").unwrap();
        let staged_path = chilpa_sync::RelativePath::new("Old/song.mp3").unwrap();
        let staged = BTreeSet::from([(false, &staged_path)]);
        assert_eq!(view.unstaged_count(&staged), 1);
        view.clear_unstaged(&staged);
        let document = view.document();
        assert_eq!((document["checked_count"].as_u64(), document["view"].as_str()), (Some(1), Some("folders")));
        assert_eq!(view.checked()[0].0.path.as_str(), "Old/song.mp3");
        assert_eq!(view.unstaged_count(&staged), 0);
    }
}
