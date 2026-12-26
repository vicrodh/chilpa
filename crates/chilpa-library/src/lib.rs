//! The local library: what music there is and where.
//!
//! The scan is incremental and conservative. The first part comes from the
//! QBZ audit: a rescan with no changes did three passes and rewrote every
//! row, around a million writes on a mid-sized library. So does the second:
//! a root whose mountpoint was not mounted looked empty and the prune
//! deleted all its tracks.

pub mod album_folder;
pub mod artist_sort;
pub mod classical;
pub mod metadata_manifest;
pub mod genre_index;
pub mod from_path;
pub mod playlist;
pub mod quality;
pub mod release_kind;
pub mod scan;
mod scan_sidecar;
pub mod scan_claims;
pub mod scan_job;
pub mod scan_walk;
pub mod schema;
pub mod sidecar;
mod sort_keys;
pub mod store;
pub mod work_order;
pub mod work_titles;

pub use album_folder::VARIOUS_ARTISTS;
pub use artist_sort::{default_key, key_of, letter_of_key, strip_leading_article, ArtistKeys};
pub use artist_sort::{RootProbe, SortTagPass, SORT_TAG_ROUND};
pub use sort_keys::title_key;
pub use playlist::Playlist;
pub use scan::{scan_root, scan_root_with_cache, ScanReport};
pub use scan_job::{ScanJob, ScanProgress};
pub use store::{MirroredPlaylist, NewServer, KnownServerTracks, Removal, ServerCredits, ServerLoudness, ServerPlaylist, ServerTrack, StoredServer};
pub use store::{ExportTrack, TrackFacts};
pub use store::is_busy;
pub use store::{is_various, split_genres, letter_of, AlbumDisc, AlbumEdit, ArtistRole, EditTrack, Edited, Hosted, Put, TrackEdit, AlbumSort, BrowseTrack, FacetEntry, Filter, FolderEntry, Library, PlaylistEdit, PlaylistEntry, PlaylistFolder, PlaylistMembership, PlaylistTrackMetadata, Snapshot, Stats, StoredAlbum, StoredArtist, StoredPlaylist, StoredRoot, StoredTrack, Totals, TrackOrder, TrackStat, RecentRelease};
pub use store::overlay::StoredOverlay;
pub use store::removed::RemovedAlbum;
pub use sidecar::{Home, Override, Scope, Sidecar, SidecarError};
pub use store::order_keys::{first_name, nocase, AlbumKey, OrderKey};
pub use store::albums::release_date_parts;
pub use store::releases::folded as release_folded;
pub use store::blacklist::{name_key, BlacklistEntry, BlacklistKind, HiddenCounts};
