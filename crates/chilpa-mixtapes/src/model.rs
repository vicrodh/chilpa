//! What a mixtape is made of.

/// What an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
/// | Local track | `Local` | empty | its path |
/// | Local record | `Local` | empty | empty: `album_id` and an anchor track |
/// | From a server | `Server` | those of `sources` | its id on the server |
/// | From a plugin | `Plugin` | `plugin`, the plugin's id | the plugin's own reference |
/// | Playlist of Chilpa | `Chilpa` | empty | its key in `playlist_sync_keys` |
/// | Smart playlist | `Chilpa` | empty | its id, as text |
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemRef {
    pub kind: Kind,
    pub origin: Origin,
    pub provider: String,
    pub instance: String,
    pub reference: String,
    /// The track, or the anchor track of a local record: whichever record
    /// has it is still that one after two are joined or one is split.
    /// `None` once the row is deleted.
    pub track_id: Option<i64>,
    /// `None` once the row is deleted, or when it came back from an undo and
    /// the record under this id could not be told from another.
    pub album_id: Option<i64>,
}

/// An item with what a row draws while its source does not answer.
#[derive(Clone, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
