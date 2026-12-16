//! The entries the blacklist puts in other menus: an album's and a
//! genre's, and the album entry of search results.

use super::change::Change;
use super::manager::{ALBUM_ORIGIN, SOURCE_ORIGIN};
use chilpa_library::store::blacklist::{BlacklistEntry, BlacklistKind};
use chilpa_library::store::versions::album_group;
use serde_json::{json, Value};

/// The acts an album's menu entry sends back.
pub(crate) const BLOCK: &str = "blacklist:block";
pub(crate) const UNBLOCK: &str = "blacklist:unblock";

/// How many subgenres the confirmation names before "and N more".
const NAMED_SUBGENRES: usize = 3;

/// The album entry a search result offers: a record shown is never blocked.
pub(crate) fn block_entry() -> Value {
    json!({"act": BLOCK, "text": chilpa_i18n::t("Block this album")})
}

/// What a record says of itself to be blocked: its title, its artist, a
/// cover to show in the manager and the copy it was blocked on.
struct AlbumFacts {
    title: String,
    artist: String,
    artwork: String,
    origin: String,
}

/// The genre a page or a tile names: Discovery's route key (a selection,
/// maybe followed by its sheet) or a plain name; with the key to open it
/// again. `None` for a selection that is not a genre.
pub(super) fn genre_of(input: &str) -> Option<(String, String)> {
    let key = input
        .split(crate::discovery::SHEET)
        .next()
        .unwrap_or_default()
        .trim();
    if key.is_empty() {
        return None;
    }
    match crate::discovery::Selection::parse(key) {
        Some(selected) if selected.kind == "genre" && !selected.name.trim().is_empty() => {
            Some((selected.name.trim().to_string(), key.to_string()))
        }
        Some(_) => None,
        None => Some((key.to_string(), genre_route(key))),
    }
}

/// Discovery's route key of a genre by its name.
pub(super) fn genre_route(name: &str) -> String {
    let selected = crate::discovery::Selection {
        kind: "genre".into(),
        name: name.to_string(),
        ..Default::default()
    };
    serde_json::to_string(&selected).unwrap_or_default()
}

impl crate::Chilpa {
    fn blacklist_album(&mut self, album_id: i64) -> Option<AlbumFacts> {
        let facts = if album_id < 0 {
            let card = self
                .catalog
                .card(album_id)
                .filter(|card| card.kind == crate::source_catalog::store::CardKind::Album)?;
            let (artist, _) = crate::source_catalog::store::split_year(&card.artist);
            let origin = if card.identity.is_empty() {
                String::new()
            } else {
                format!("{SOURCE_ORIGIN}{} native:{}", card.plugin, card.identity)
            };
            AlbumFacts {
                title: card.title.trim().to_string(),
                artist,
                artwork: card.image.clone(),
                origin,
            }
        } else {
            let album = self.album(album_id)?;
            AlbumFacts {
                title: album.title.trim().to_string(),
                artist: album.artist,
                artwork: album.artwork_path,
                origin: format!("{ALBUM_ORIGIN}{album_id}"),
            }
        };
        (!facts.title.is_empty()).then_some(facts)
    }

    /// The entry an album's menu ends with: `[]` for a record without a
    /// title, otherwise a separator and "Block this album" or, when the list
    /// holds it, "Unblock album".
    pub fn blacklist_album_menu_json(&mut self, album_id: i64) -> String {
        let Some(album) = self.blacklist_album(album_id) else {
            return "[]".into();
        };
        let key = album_group(&album.title, &album.artist);
        let listed = self
            .blacklist_photo()
            .is_some_and(|list| list.lists(BlacklistKind::Album, &key));
        let entry = if listed {
            json!({"act": UNBLOCK, "text": chilpa_i18n::t("Unblock album")})
        } else {
            block_entry()
        };
        json!([{"separator": true}, entry]).to_string()
    }

    /// Does what the entry says: blocks or unblocks every copy of the album.
    /// `None` when the act is not the blacklist's or the list could not be
    /// changed.
    pub fn blacklist_album_call(&mut self, act: &str, album_id: i64) -> Option<bool> {
        let block = match act {
            BLOCK => true,
            UNBLOCK => false,
            _ => return None,
        };
        let album = self.blacklist_album(album_id)?;
        let key = album_group(&album.title, &album.artist);
        let failed = if block {
            chilpa_i18n::t("Failed to block album")
        } else {
            chilpa_i18n::t("Failed to unblock album")
        };
        let change = if block {
            Change::add(BlacklistEntry {
                kind: BlacklistKind::Album,
                key,
                name: album.title.clone(),
                artist: album.artist.clone(),
                artwork: album.artwork.clone(),
                origin: album.origin.clone(),
                added_at: crate::now_unix(),
            })
        } else {
            Change::remove(BlacklistKind::Album, &key)
        };
        match self.change_blacklist(change, failed.clone()) {
            None => {
                self.now.error = failed;
                return None;
            }
            // Listed already, or not listed: nothing changed, so nothing is
            // said. With the list off a blocked record still shows and offers
            // to be blocked, and "blocked" would not be true.
            Some(false) => return Some(block),
            Some(true) => {}
        }
        self.now.error = if block {
            chilpa_i18n::t_args("Album \"{}\" blocked", &[&album.title])
        } else {
            chilpa_i18n::t_args("Album \"{}\" unblocked", &[&album.title])
        };
        Some(block)
    }

    /// What the genre menu and its confirmation need:
    /// `{"blocked","name","identity","subgenres","more"}`, with up to three
    /// subgenre names and how many more there are. `{}` for what is not a
    /// genre.
    pub fn blacklist_genre_json(&mut self, genre: &str) -> String {
        let Some((name, _)) = genre_of(genre) else {
            return "{}".into();
        };
        let identity = crate::discovery::genre_identity(&name);
        let blocked = self
            .blacklist_photo()
            .is_some_and(|list| list.lists(BlacklistKind::Genre, &identity));
        let subgenres = crate::discovery::genre_subgenres(&identity);
        json!({
            "blocked": blocked,
            "name": name,
            "identity": identity,
            "subgenres": subgenres.iter().take(NAMED_SUBGENRES).collect::<Vec<_>>(),
            "more": subgenres.len().saturating_sub(NAMED_SUBGENRES),
        })
        .to_string()
    }

    /// Blocks a genre with its subgenres, or shows it again. `None` when it
    /// is not a genre or the list could not be changed.
    pub fn blacklist_toggle_genre(&mut self, genre: &str) -> Option<bool> {
        let (name, origin) = genre_of(genre)?;
        let identity = crate::discovery::genre_identity(&name);
        let failed = chilpa_i18n::t("Failed to update genre visibility");
        let Some(list) = self.blacklist_photo() else {
            self.now.error = failed;
            return None;
        };
        let blocked = list.lists(BlacklistKind::Genre, &identity);
        let change = if blocked {
            Change::remove(BlacklistKind::Genre, &identity)
        } else {
            Change::add(BlacklistEntry {
                kind: BlacklistKind::Genre,
                key: identity,
                name: name.clone(),
                artist: String::new(),
                artwork: String::new(),
                origin,
                added_at: crate::now_unix(),
            })
        };
        if self.change_blacklist(change, failed.clone()).is_none() {
            self.now.error = failed;
            return None;
        }
        self.now.error = if blocked {
            chilpa_i18n::t_args("{} is now visible", &[&name])
        } else {
            chilpa_i18n::t_args("{} is now hidden", &[&name])
        };
        Some(!blocked)
    }
}
