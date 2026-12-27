//! What a mixtape is made of.

use crate::local;
use serde::{Deserialize, Serialize};

/// What an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Track,
    Album,
    Playlist,
    /// A smart playlist: its rules, not the tracks they choose.
    Smart,
}

impl Kind {
    /// The name the library keeps.
    pub fn name(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Playlist => "playlist",
            Self::Smart => "smart",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Track, Self::Album, Self::Playlist, Self::Smart].into_iter().find(|kind| kind.name() == name)
    }
}

/// Who answers for an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Files on this computer.
    Local,
    /// A server of the listener's, synced to the library.
    Server,
    Plugin,
    /// A playlist or a smart playlist kept by Chilpa.
    Chilpa,
}

impl Origin {
    /// The name the library keeps.
    pub fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Server => "server",
            Self::Plugin => "plugin",
            Self::Chilpa => "chilpa",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Local, Self::Server, Self::Plugin, Self::Chilpa].into_iter().find(|origin| origin.name() == name)
    }
}

/// How an item is found again.
///
/// | Item | origin | provider, instance | reference |
/// | --- | --- | --- | --- |
/// | Local track | `Local` | empty | its path; found by its `members` |
/// | Local record | `Local` | empty | empty; found by its `members` |
/// | From a server | `Server` | those of `sources` | its id on the server |
/// | From a plugin | `Plugin` | `plugin`, the plugin's id | the plugin's own reference |
/// | Playlist of Chilpa | `Chilpa` | empty | its key in `playlist_sync_keys` |
/// | Smart playlist | `Chilpa` | empty | its id, as text |
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemRef {
    pub kind: Kind,
    pub origin: Origin,
    pub provider: String,
    pub instance: String,
    pub reference: String,
    /// The tracks a local record had when it was added, in the order its page
    /// plays them; for a local track, itself. Empty for everything else.
    #[serde(with = "local::as_text")]
    pub members: Vec<Member>,
}

/// A track of this computer as it was when its item was added: the row it
/// has in the library, and what tells its file from another at that path.
///
/// The length of a track cut by a CUE sheet comes from the sheet; only the
/// last one ends where the audio does. So it does not prove such a track: with
/// other audio under the same sheet, it still passes for the one added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Member {
    pub id: i64,
    /// 0 when it is not known.
    pub duration_ms: i64,
    /// What the scan recorded as its file's size, only for a track whose
    /// length is not known; otherwise 0.
    pub size: i64,
}

impl Member {
    /// Whether it can tell its file from another one.
    pub(crate) fn is_proof(&self) -> bool { self.duration_ms > 0 || self.size != 0 }
}

/// An item with what a row draws while its source does not answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewItem {
    pub target: ItemRef,
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub year: Option<i32>,
    /// How many tracks it had, when that is known.
    pub tracks: Option<u32>,
    pub source_name: String,
}

/// An item in its mixtape.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: i64,
    /// From 0, with no gaps.
    pub position: i64,
    pub added_at: i64,
    pub item: NewItem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mixtape {
    pub id: i64,
    pub name: String,
    pub description: String,
    /// The listener's own cover, or empty for one made of its items'.
    pub cover: String,
    pub visible_sidebar: bool,
    pub play_count: i64,
    pub last_played_at: Option<i64>,
    pub created_at: i64,
    /// When its name, description, cover or items last changed. Playing it or
    /// hiding it from the sidebar does not count.
    pub updated_at: i64,
    /// How many items it has.
    pub items: usize,
}

/// What came of adding items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Added {
    pub added: usize,
    /// Left out because they were there.
    pub already: usize,
}
