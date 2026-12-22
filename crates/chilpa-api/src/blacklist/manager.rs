//! The manager: the list as a document for its three tabs, and what its rows
//! do (remove one, clear a tab, open where it was blocked).

use super::change::Change;
use super::{kind_of, Blacklist};
use chilpa_library::store::blacklist::{BlacklistEntry, BlacklistKind};
use chilpa_library::store::query::fold;
use chilpa_library::store::versions::album_group;
use serde_json::{json, Value};
use std::sync::Arc;

/// How the origin of a blocked album names the copy it was blocked on.
pub(super) const ALBUM_ORIGIN: &str = "album:";
pub(super) const SOURCE_ORIGIN: &str = "source:";

/// A cover a row can draw: the library's own path, or a source's picture
/// once it is on disk.
fn shown_art(artwork: &str) -> String {
    if artwork.starts_with("http://") || artwork.starts_with("https://") {
        crate::pictures::kept(artwork).unwrap_or_default()
    } else {
        artwork.to_string()
    }
}

/// The manager's document: every tab's total, and the rows of each that
/// match the search, without case or accents, ordered by name.
fn document(list: &Blacklist, tab: u8, query: &str) -> Value {
    let needle = fold(query.trim());
    let tab_of = |kind: BlacklistKind| {
        let all: Vec<&BlacklistEntry> = list
            .entries()
            .iter()
            .filter(|entry| entry.kind == kind)
            .collect();
        let mut shown: Vec<&BlacklistEntry> = all
            .iter()
            .copied()
            .filter(|entry| {
                needle.is_empty()
                    || fold(&entry.name).contains(&needle)
                    || (kind == BlacklistKind::Album && fold(&entry.artist).contains(&needle))
            })
            .collect();
        shown.sort_by(|a, b| chilpa_collate::natural(&fold(&a.name), &fold(&b.name)).then_with(|| a.key.cmp(&b.key)));
        let rows: Vec<Value> = shown
            .into_iter()
            .map(|entry| match kind {
                BlacklistKind::Artist => json!({"key": entry.key, "name": entry.name, "added_at": entry.added_at, "origin": entry.origin}),
                BlacklistKind::Album => json!({"key": entry.key, "name": entry.name, "artist": entry.artist,
                    "artwork": shown_art(&entry.artwork), "added_at": entry.added_at}),
                BlacklistKind::Genre => json!({"key": entry.key, "name": entry.name, "added_at": entry.added_at,
                    "subgenres": crate::discovery::genre_subgenres(&entry.key).len()}),
            })
            .collect();
        json!({"count": all.len(), "rows": rows})
    };
    json!({
        "tab": tab.min(2),
        "enabled": list.enabled(),
        "query": query,
        "artists": tab_of(BlacklistKind::Artist),
        "albums": tab_of(BlacklistKind::Album),
        "genres": tab_of(BlacklistKind::Genre),
    })
}

/// The document before the library opens: nothing listed.
fn empty(tab: u8, query: &str) -> Value {
    let none = json!({"count": 0, "rows": []});
    json!({"tab": tab.min(2), "enabled": true, "query": query, "artists": none, "albums": none, "genres": none})
}

impl crate::Reader {
    /// The manager's document, on the queries thread: from the window's copy
    /// of the list when the catalog holds it, so a change not written yet
    /// shows at once; from the library before the window has read it.
    pub fn blacklist_json(&self, tab: u8, query: &str) -> String {
        let copy = self
            .catalog
            .as_ref()
            .map(|catalog| catalog.blacklist())
            .filter(|list| list.loaded());
        let list = match copy {
            Some(list) => list,
            None => match Blacklist::read(&self.lib) {
                Ok(list) => Arc::new(list),
                Err(_) => return empty(tab, query).to_string(),
            },
        };
        document(&list, tab, query).to_string()
    }
}

impl crate::Chilpa {
    /// The manager's document, on the window's thread, from its copy.
    pub fn blacklist_json(&mut self, tab: u8, query: &str) -> String {
        match self.blacklist_photo() {
            Some(list) => document(&list, tab, query).to_string(),
            None => empty(tab, query).to_string(),
        }
    }

    fn blacklist_entry(&mut self, kind: BlacklistKind, key: &str) -> Option<BlacklistEntry> {
        let list = self.blacklist_photo()?;
        list.entry(kind, key).cloned()
    }

    /// A row's "x": takes it off the list.
    pub fn blacklist_remove(&mut self, kind: &str, key: &str) -> bool {
        let Some(kind) = kind_of(kind) else {
            return false;
        };
        let name = self
            .blacklist_entry(kind, key)
            .map(|entry| entry.name)
            .filter(|name| !name.is_empty());
        let failed = match kind {
            BlacklistKind::Artist => chilpa_i18n::t("Failed to remove artist"),
            BlacklistKind::Album => chilpa_i18n::t("Failed to unblock album"),
            BlacklistKind::Genre => chilpa_i18n::t("Failed to update genre visibility"),
        };
        match self.change_blacklist(Change::remove(kind, key), failed.clone()) {
            Some(true) => {
                self.now.error = match kind {
                    BlacklistKind::Artist => {
                        let name = name.unwrap_or_else(|| chilpa_i18n::t("Artist"));
                        chilpa_i18n::t_args("{} removed from blacklist", &[&name])
                    }
                    BlacklistKind::Album => {
                        let name = name.unwrap_or_else(|| chilpa_i18n::t("Album"));
                        chilpa_i18n::t_args("Album \"{}\" unblocked", &[&name])
                    }
                    BlacklistKind::Genre => {
                        let name = name.unwrap_or_else(|| chilpa_i18n::t("Genre"));
                        chilpa_i18n::t_args("{} is now visible", &[&name])
                    }
                };
                true
            }
            Some(false) => false,
            None => {
                self.now.error = failed;
                false
            }
        }
    }

    /// "Clear All" of a tab: how many it took off.
    pub fn blacklist_clear(&mut self, kind: &str) -> usize {
        let Some(kind) = kind_of(kind) else { return 0 };
        let failed = match kind {
            BlacklistKind::Artist => chilpa_i18n::t("Failed to clear blacklist"),
            BlacklistKind::Album => chilpa_i18n::t("Failed to clear album blacklist"),
            BlacklistKind::Genre => chilpa_i18n::t("Failed to clear genre blacklist"),
        };
        let Some(list) = self.blacklist_photo() else {
            self.now.error = failed;
            return 0;
        };
        let taken = list
            .entries()
            .iter()
            .filter(|entry| entry.kind == kind)
            .count();
        if taken == 0 {
            return 0;
        }
        if self.change_blacklist(Change::Clear(kind), failed.clone()) != Some(true) {
            self.now.error = failed;
            return 0;
        }
        let n = taken.to_string();
        self.now.error = match kind {
            BlacklistKind::Artist => chilpa_i18n::tf(
                "Removed {} artist from blacklist",
                "Removed {} artists from blacklist",
                taken as i64,
                &[&n],
            ),
            BlacklistKind::Album => chilpa_i18n::tf(
                "Removed {} album from blacklist",
                "Removed {} albums from blacklist",
                taken as i64,
                &[&n],
            ),
            BlacklistKind::Genre => chilpa_i18n::tf(
                "Removed {} genre from blacklist",
                "Removed {} genres from blacklist",
                taken as i64,
                &[&n],
            ),
        };
        taken
    }

    /// Where a row opens: the copy an album was blocked on, the source page
    /// or the library's page of an artist, a genre's page. `{}` when there
    /// is nowhere to go.
    pub fn blacklist_open_json(&mut self, kind: &str, key: &str) -> String {
        let Some(entry) = kind_of(kind).and_then(|kind| self.blacklist_entry(kind, key)) else {
            return "{}".into();
        };
        let route = match entry.kind {
            BlacklistKind::Artist if !entry.origin.is_empty() => {
                json!({"route": "source", "key": entry.origin})
            }
            BlacklistKind::Artist => json!({"route": "artist", "name": entry.name}),
            BlacklistKind::Album => self.blacklist_album_route(&entry),
            BlacklistKind::Genre => {
                let key = if entry.origin.is_empty() {
                    super::menus::genre_route(&entry.name)
                } else {
                    entry.origin.clone()
                };
                json!({"route": "genres", "key": key})
            }
        };
        route.to_string()
    }

    /// A blocked album opens on the source's copy it was blocked on, or on
    /// the library's record while it is still the same album.
    fn blacklist_album_route(&mut self, entry: &BlacklistEntry) -> Value {
        if let Some(key) = entry.origin.strip_prefix(SOURCE_ORIGIN) {
            return json!({"route": "source", "key": key});
        }
        let id = entry
            .origin
            .strip_prefix(ALBUM_ORIGIN)
            .and_then(|id| id.parse::<i64>().ok())
            .filter(|id| *id > 0);
        match id.and_then(|id| self.album(id)) {
            Some(album) if album_group(&album.title, &album.artist) == entry.key => {
                json!({"route": "album", "id": album.id})
            }
            _ => json!({}),
        }
    }
}
