//! What a blocked artist, album or genre hides, judged from the names an
//! item carries. A track's own credits and genres hide only that track; an
//! album goes for its own artist, its own credits and its own genres.

use super::change::Change;
use chilpa_library::store::blacklist::{name_key, BlacklistEntry, BlacklistKind};
use chilpa_library::store::versions::album_group;
use chilpa_library::Library;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

/// How many genre names a photo remembers having judged.
const JUDGED: usize = 4096;

/// The list as the window knows it: the switch, every entry, and the keys
/// the judging reads. Empty, off and not loaded until the library is open.
#[derive(Default)]
pub struct Blacklist {
    enabled: bool,
    /// Read from the library (or made by a test). Until then the window has
    /// no list of its own, and a reader asks the library.
    loaded: bool,
    entries: Vec<BlacklistEntry>,
    artists: HashSet<String>,
    albums: HashSet<String>,
    genres: HashSet<String>,
    /// Genre names already judged, folded, with the verdict.
    judged: Mutex<HashMap<String, bool>>,
    /// What it hides, as a number: two photos that hide the same carry the
    /// same one, and one that hides nothing carries 0. The integrated index
    /// is built again only when it moves.
    pub(crate) revision: u64,
}

/// What a track says of itself and of its album.
pub struct TrackFacts<'a> {
    pub artist: &'a str,
    pub composers: &'a [&'a str],
    pub album_title: &'a str,
    pub album_artist: &'a str,
    pub genres: &'a [&'a str],
}

impl Blacklist {
    /// The list as the library holds it now.
    pub(crate) fn read(lib: &Library) -> rusqlite::Result<Self> {
        Ok(Self::from_list(
            lib.blacklist_enabled()?,
            lib.blacklist_entries()?,
        ))
    }

    /// A photo of that switch and those entries, their keys as the library
    /// keeps them.
    pub(crate) fn from_list(enabled: bool, entries: Vec<BlacklistEntry>) -> Self {
        let mut photo = Self {
            enabled,
            loaded: true,
            ..Self::default()
        };
        for entry in &entries {
            let keys = match entry.kind {
                BlacklistKind::Artist => &mut photo.artists,
                BlacklistKind::Album => &mut photo.albums,
                BlacklistKind::Genre => &mut photo.genres,
            };
            keys.insert(entry.key.clone());
        }
        photo.entries = entries;
        photo.revision = photo.hiding();
        photo
    }

    /// A photo with those artists, albums (title and artist) and genres,
    /// switched on.
    #[cfg(test)]
    pub(crate) fn of(artists: &[&str], albums: &[(&str, &str)], genres: &[&str]) -> Self {
        let entry = |kind: BlacklistKind, key: String, name: &str| BlacklistEntry {
            kind,
            key,
            name: name.to_string(),
            artist: String::new(),
            artwork: String::new(),
            origin: String::new(),
            added_at: 0,
        };
        let entries = artists
            .iter()
            .map(|name| entry(BlacklistKind::Artist, name_key(name), name))
            .chain(albums.iter().map(|(title, artist)| {
                entry(BlacklistKind::Album, album_group(title, artist), title)
            }))
            .chain(genres.iter().map(|name| {
                entry(
                    BlacklistKind::Genre,
                    crate::discovery::genre_identity(name),
                    name,
                )
            }))
            .collect();
        Self::from_list(true, entries)
    }

    /// What it hides, as one number; 0 when it hides nothing.
    fn hiding(&self) -> u64 {
        if !self.active() {
            return 0;
        }
        let mut digest = DefaultHasher::new();
        for keys in [&self.artists, &self.albums, &self.genres] {
            let mut sorted: Vec<&String> = keys.iter().collect();
            sorted.sort_unstable();
            sorted.hash(&mut digest);
        }
        digest.finish().max(1)
    }

    /// Switched on and holding something: only then is anything hidden.
    pub fn active(&self) -> bool {
        self.enabled
            && !(self.artists.is_empty() && self.albums.is_empty() && self.genres.is_empty())
    }

    /// Read from the library, or made whole by a test.
    pub(crate) fn loaded(&self) -> bool {
        self.loaded
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn blocks_genres(&self) -> bool {
        !self.genres.is_empty()
    }

    /// The counts of the list, whatever the switch says.
    pub(crate) fn counts(&self) -> (usize, usize, usize) {
        (self.artists.len(), self.albums.len(), self.genres.len())
    }

    /// Every entry, in no particular order.
    pub(crate) fn entries(&self) -> &[BlacklistEntry] {
        &self.entries
    }

    /// The entry the list holds for that key, switched on or not.
    pub(crate) fn entry(&self, kind: BlacklistKind, key: &str) -> Option<&BlacklistEntry> {
        let key = kind.stored(key);
        self.entries
            .iter()
            .find(|entry| entry.kind == kind && entry.key == key)
    }

    /// Whether the list holds this artist, this album or this genre,
    /// switched on or not.
    pub(crate) fn lists(&self, kind: BlacklistKind, key: &str) -> bool {
        let key = kind.stored(key);
        match kind {
            BlacklistKind::Artist => self.artists.contains(&key),
            BlacklistKind::Album => self.albums.contains(&key),
            BlacklistKind::Genre => self.genres.contains(&key),
        }
    }

    /// The list after that change, or `None` when it changes nothing: a key
    /// already listed or not listed, a list already empty, the switch
    /// already so. The library answers the same to the same change.
    pub(super) fn changed_by(&self, change: &Change) -> Option<Self> {
        let mut entries = self.entries.clone();
        let mut enabled = self.enabled;
        match change {
            Change::Add(entry) => {
                if entry.key.is_empty() || self.lists(entry.kind, &entry.key) {
                    return None;
                }
                entries.push(entry.clone());
            }
            Change::Remove(kind, key) => {
                let before = entries.len();
                entries.retain(|entry| !(entry.kind == *kind && entry.key == *key));
                if entries.len() == before {
                    return None;
                }
            }
            Change::Clear(kind) => {
                let before = entries.len();
                entries.retain(|entry| entry.kind != *kind);
                if entries.len() == before {
                    return None;
                }
            }
            Change::Enable(on) => {
                if *on == enabled {
                    return None;
                }
                enabled = *on;
            }
        }
        Some(Self::from_list(enabled, entries))
    }

    pub fn hides_artist(&self, name: &str) -> bool {
        if !self.active() || self.artists.is_empty() {
            return false;
        }
        let key = name_key(name);
        !key.is_empty() && self.artists.contains(&key)
    }

    /// An album by its own facts: its title and artist, the artists it
    /// credits and the genres it carries.
    pub fn hides_album(
        &self,
        title: &str,
        artist: &str,
        credited: &[&str],
        genres: &[&str],
    ) -> bool {
        if !self.active() {
            return false;
        }
        (!self.albums.is_empty()
            && !title.trim().is_empty()
            && self.albums.contains(&album_group(title, artist)))
            || self.hides_artist(artist)
            || credited.iter().any(|name| self.hides_artist(name))
            || genres.iter().any(|genre| self.hides_genre(genre))
    }

    /// A track by what it says: its performer and composers, its genres,
    /// and its album's title and artist. A track that names no album artist
    /// is taken to be its performer's.
    pub fn hides_track(&self, facts: &TrackFacts) -> bool {
        if !self.active() {
            return false;
        }
        let owner = if facts.album_artist.trim().is_empty() {
            facts.artist
        } else {
            facts.album_artist
        };
        self.hides_artist(facts.artist)
            || self.hides_artist(facts.album_artist)
            || facts.composers.iter().any(|name| self.hides_artist(name))
            || (!self.albums.is_empty()
                && !facts.album_title.trim().is_empty()
                && self.albums.contains(&album_group(facts.album_title, owner)))
            || facts.genres.iter().any(|genre| self.hides_genre(genre))
    }

    /// A genre blocked, or one of its ancestors in Discovery's tree.
    pub fn hides_genre(&self, name: &str) -> bool {
        if !self.active() || self.genres.is_empty() || name.trim().is_empty() {
            return false;
        }
        let folded = chilpa_library::store::query::fold(name.trim());
        let mut judged = self.judged.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(verdict) = judged.get(&folded) {
            return *verdict;
        }
        let verdict = crate::discovery::genre_lineage(name)
            .iter()
            .any(|identity| self.genres.contains(identity));
        if judged.len() >= JUDGED {
            judged.clear();
        }
        judged.insert(folded, verdict);
        verdict
    }

    /// A JSON item of a source (search, AI Lists) by its kind.
    pub(crate) fn hides_item(&self, item: &serde_json::Value) -> bool {
        if !self.active() {
            return false;
        }
        let text = |key: &str| item[key].as_str().unwrap_or_default();
        let genres: Vec<&str> = item["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|g| g.as_str())
            .chain(item["genre"].as_str())
            .collect();
        match text("kind") {
            "artist" => self.hides_artist(text("title")),
            "album" => self.hides_album(text("title"), text("artist"), &[], &genres),
            "track" => self.hides_track(&TrackFacts {
                artist: text("artist"),
                composers: &[],
                album_title: text("album"),
                album_artist: text("album_artist"),
                genres: &genres,
            }),
            _ => false,
        }
    }
}

/// The Scene's document without the artists the list hides.
pub(crate) fn shown_scene(document: String, photo: &Blacklist) -> String {
    if !photo.active() {
        return document;
    }
    let Ok(mut scene) = serde_json::from_str::<serde_json::Value>(&document) else {
        return document;
    };
    if let Some(artists) = scene["artists"].as_array_mut() {
        artists.retain(|artist| !photo.hides_artist(artist["title"].as_str().unwrap_or_default()));
    }
    scene.to_string()
}
