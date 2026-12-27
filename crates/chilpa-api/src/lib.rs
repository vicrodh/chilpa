//! Chilpa's facade: the only thing a frontend may use (ADR-001).
//!
//! A shell sends [`Command`]s and receives [`Event`]s. It sees neither the
//! core, nor the library, nor the player. If a view needs something that is
//! not here, this API is widened first.
pub use chilpa_core::queue_playback::Repeat;
pub use chilpa_library::{store::catalog_facts::CatalogFacts, AlbumSort, Stats};
pub use plugins::{NativeCaller, PluginInfo};
pub use search::{Hit, KEYSTROKE_DEBOUNCE, SOURCE_COOLDOWN};
mod ab_loop;
pub mod about;
pub mod developer;
mod accounts;
mod casting;
mod dsp;
pub use chilpa_cast::{Device as CastDevice, Kind as CastKind};
mod approvals;
mod browse;
mod credits;
mod desktop;
#[cfg(target_os = "windows")]
mod desktop_relay;
mod discord;
mod discogs_account;
pub use discogs_account::DiscogsStatus;
pub use desktop::WindowRequest;
mod tracks_view;
mod track_sheet;
mod albums_view;
mod artwork_hint;
mod library_sources;
pub use albums_view::{artist_cards, artist_cards_ordered, grid_rows, mixes_sources, AlbumsFound, GridRow, ListedArtist};
mod portraits;
pub use portraits::{request_artist_portrait, request_backdrop, request_label_logo, BackdropRequest, PortraitImage, PortraitOutcome, PortraitReach, PortraitRequest};
mod genre_art;
pub use genre_art::{request_genre_art, GenreArtRequest};
pub use tracks_view::{group_of, reload_withdraws_ready, section_at, FoundTracks, TrackGroups, TracksQuery};
mod queries;
pub use queries::QueryWorker;
mod chosen_artwork;
pub use chosen_artwork::{cover_maker, cover_palettes, finish_cover, CoverOf, CoverSubject};
pub use chosen_artwork::moving::{Frame as MovingFrame, MovingCover, Reel as MovingReel};
mod covers;
mod folders;
mod hotkeys;
mod commands;
mod vi_keys;
mod home;
pub use home::HomeRows;
pub use hotkeys::{Pressed, Scope};
pub mod format;
pub mod paths;
mod library;
mod scan_state;
mod scan_actions;
mod scan_policy;
pub use scan_state::{LibraryFolder, ScanPhase, ScanPolicy, ScanStatus, ScanSummary};
mod listening_export;
mod listening_period;
mod listening_ranking;
mod listening_mosaic;
mod listening_recap;
mod listening_stats;
mod listening_tops;
pub mod listening;
pub mod list_changes;
mod list_duration;
pub use list_duration::{entries_duration_ms, timed_entries, timed_keyed};
mod metadata;
mod metadata_batch;
pub use metadata_batch::{MetadataBatchPhase, MetadataBatchProgress};
mod native_collections;
pub use native_collections::{COPY_UNREAD, NativeArticleWindow, NativeCollectionCopy, NativeCollectionWindow};
mod beets_runtime;
pub mod navigation;
pub mod discover_genres;
pub mod queue_origin;
pub mod playback_view;
mod queue_activity;
pub use queue_activity::{QueueWork, AlbumQueueWork, CollectionQueueAction};
mod outputs;
mod playlists;
mod playlist_export;
pub use playlist_export::{name_is_unusual as playlist_name_is_unusual, Exported as PlaylistExport};
pub use playlists::PlaylistTarget;
pub use playlists::{smart_list_editor_json, Post};
mod preferences;
pub use preferences::settle_preferences;
pub mod saved_queries;
pub mod device_sync;
mod privacy;
mod service_signature;
pub use privacy::network_allowed;
mod play_indicator;
mod title_ticker;
mod tags;
mod rating_switch;
mod sidebar_entries;
mod library_protection;
mod playlist_sources;
mod plugin_broker;
mod plugin_display;
mod playlist_import;
mod slop_lists;
mod pictures;
mod storage_cache;
mod plugins;
mod plugin_startup;
mod worker_services;
pub use worker_services::WorkerContext;
mod worker_install;
mod plugin_repositories;
mod appimage_updates;
mod sandbox;
mod bundle_updates;
pub mod appimage_desktop;
pub use plugin_repositories::{PluginRepositories, PluginRepository};
use chilpa_plugin::package as plugin_package;
pub use chilpa_plugin::package::StagedPackage;
pub use chilpa_plugin::inspection::PluginInspection;
mod plugin_installation;
mod plugin_icons;
mod plugin_sidebar;
mod plugin_access;
mod svg_icon;
mod plugin_library;
mod plugin_center;
mod plugin_runtimes;
mod web_sign_in;
use chilpa_plugin::replacement as plugin_replacement;
mod plugin_updates;
mod plugin_notifications;
mod source_integration;
mod plugin_evidence;
mod plugin_domains;
mod natives;
mod native_navigation;
mod native_page_request;
mod lyrics_client;
mod lyrics_service;
mod lyrics_view;
pub use lyrics_view::lyric_dimming;
mod native_reporting;
mod native_install;
pub mod stall;
pub use plugin_installation::PreparedPlugin;
pub use chilpa_plugin::bridge::WorkerLauncher;
mod quality;
mod audio_output;
mod marks;
pub use marks::Marks;
mod ratings;
pub use ratings::{RatingTarget, Ratings};
mod player_events;
mod plays;
mod queue;
mod removed_albums;
mod blacklist;
mod listen;
mod mood;
pub mod discs;
pub mod tray;
pub mod ambient;
pub mod immersive;
pub mod mini;
pub mod seek_waveform;
pub mod visualizer;
pub mod wallpaper;
pub mod open_media;
mod open_link;
pub mod window_place;
pub mod player_layout;
mod found;
mod found_selection;
mod source_search;
mod source_layout;
mod source_catalog;
pub use found::{found_menu, found_rows, found_sections, FoundRecord, FoundRow, Leads};
pub use found_selection::{FoundSelection, SelectionState};
pub use source_catalog::SelectionHold;
pub use source_catalog::view::SourceShelfSnapshot;
mod track_menu;
pub use track_menu::{track_can_go, track_menu, TrackMenuContext};
mod scrobble;
mod infinite;
mod search;
mod source_opener;
mod stream_relay;
mod source_favorites;
mod sources;
mod servers;
pub mod settings_rows;
pub mod graphics_boot;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub mod heap_arenas;
pub mod startup_chain;
mod library_upgrade;
pub mod settings_schema;
mod artist_page;
pub use artist_page::{BiographyAnswer, BiographyRequest};
mod now_about;
mod artist_library;
pub use artist_library::ShelfRecords;
pub mod discovery;
mod artist_scene;
mod scene_catalog;
mod scene_results;
pub use servers::{on_a_server, OfflineMarks, ServerRemoval, ServerRow, ServerSetup};
pub use source_opener::on_a_source;
pub use settings_rows::{RowNotes, SettingsRow};
pub mod sidebar;
pub mod theme;
pub mod window;
mod volume;
pub use volume::VolumeView;
pub use metadata::view::MetadataView;
pub use browse::{filter_facets, select_facets, select_tracks, Album, AlbumDetail, FacetEntry, Facets, Filter, FolderItem, FolderView, Found, GroupHeader, LibraryCounts, Reader, Snapshot, Totals, TrackEntry, TrackOrder, TrackRow};
pub use browse::PageCache;
mod album_versions;
mod album_copies;
pub mod library_query;
mod album_page;
mod album_roles;
pub use album_page::action_targets as album_action_targets;
pub use chilpa_metadata_form::joined::join_key as album_join_key;
mod album_shelves;
pub use album_page::{entries_matching, ordered_entries, AlbumPage};
mod album_information;
pub use album_versions::{AlbumSource, AlbumVersion};
pub use covers::{contained_cover, cover_derivative, header_atmosphere};
pub use folders::audio_files_in;
pub use quality::{Quality, Tier};
pub use scrobble::ScrobbleStatus;
use chilpa_models::{AudioQuality, SourceId, TrackRef};
use std::path::PathBuf;

/// What a frontend asks Chilpa for.
#[derive(Clone, PartialEq, Debug)]
pub enum Command {
    /// Play a track from any source.
    Play(TrackRef),
    Pause,
    Resume,
    /// List the registered sources.
    ListSources,
    /// Play a local file on a device, with the given output policy. It is
    /// the minimal path while the library does not exist.
    PlayFile {
        path: PathBuf,
        device: String,
        bit_perfect: bool,
    },
}

/// What Chilpa tells the frontend.
#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    Sources(Vec<SourceId>),
    /// Something started playing, with the output's real quality.
    Playing {
        track: TrackRef,
        quality: AudioQuality,
    },
    Paused,
    /// A file finished playing: how many frames went out, what format the
    /// device was opened with and whether it was bit-perfect.
    Played {
        frames: u64,
        quality: AudioQuality,
        bit_perfect: bool,
    },
    /// Something went wrong, in text the UI can show.
    Failed {
        message: String,
    },
}

/// An audio output the user can choose.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Output {
    pub id: String,
    /// What a person recognises: "Fosi Audio ZH3".
    pub label: String,
    /// The second line: how it is attached and what it says it can do.
    pub detail: String,
    /// Whether samples reach it with nothing in between.
    pub bit_perfect: bool,
}

/// One audio stack, as the window's first picker needs it.
///
/// It comes before the outputs because it decides them: which exist, what
/// they are called, and whether bit-perfect is on the table at all.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OutputStack {
    /// What it is called on disk. Not translated, does not change.
    pub key: String,
    /// What it is called on screen, with who is answering for it when that
    /// is not itself: "JACK (through PipeWire)".
    pub label: String,
    /// Whether it can be used on this machine.
    pub present: bool,
    /// When it cannot: what is missing, in words somebody can act on.
    pub missing: String,
    /// "exact", "depends" or "never". A word and not a flag, because the
    /// middle one is the true answer for a sound server and rounding it
    /// either way is a lie.
    pub fidelity: String,
    /// When the fidelity is not exact: why, and what to use instead.
    pub caveat: String,
}

/// What is playing, as a view needs it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct NowPlaying {
    pub path: String,
    /// The title the file states; if it states none, its name.
    pub title: String,
    pub ai_generated: Option<bool>,
    pub artist: String,
    pub album: String,
    /// The local library album, or zero when this track has no local context.
    pub album_id: i64,
    /// The cover already on disk, ready to show. Empty if there is none.
    pub artwork_path: String,
    pub covers: Vec<String>,
    pub playing: bool,
    pub paused: bool,
    /// A track the listener asked for has not sounded yet.
    pub loading: bool,
    /// Frames delivered and their equivalent in seconds.
    pub frames: u64,
    pub seconds: f64,
    /// Total duration, when it is known.
    pub total_seconds: f64,
    /// What the device was opened with, ready to show.
    pub format: String,
    /// What the music is: the file's format, and the bits that carry the
    /// signal as the engine reports them. Not the device's word width.
    pub quality: Quality,
    pub bit_perfect: bool,
    /// Its place in the queue and how many tracks it has.
    pub index: usize,
    pub queue_len: usize,
    /// The queue played to its end: nothing is in front of the window, and
    /// `index` is the track heard last. Every other state leaves it false.
    pub ended: bool,
    /// What the analysis says about what is playing: "128 BPM - 8B". Empty
    /// if it has not been analysed yet.
    pub analysis: String,
    /// The lyrics of what is playing, one line per entry. Empty if none.
    pub lyrics: Vec<String>,
    /// Which line is current, or -1 when the lyrics carry no timings or
    /// none has come in yet.
    pub lyrics_line: i32,
    /// True if the lyrics carry timings and can be followed.
    pub lyrics_synced: bool,
    /// Where it came from: "file", "tags", the name of the plugin that
    /// gave them, or empty.
    pub lyrics_source: String,
    /// The music server a track comes from, by its label, named once as it
    /// starts: who said its loudness when its source did. Empty otherwise.
    pub server_label: String,
    /// Grows when other lyrics arrive; then read [`Chilpa::lyrics_json`].
    pub lyrics_revision: u64,
    /// The last problem, empty if there is none.
    pub error: String,
    /// True when what plays has no end and cannot be sought, like a radio
    /// station: the window shows no seek bar and no time left.
    pub live: bool,
}

/// The walk that keeps the tempo most even, starting at `from`.
///
/// It is a nearest neighbour, on purpose: a mix does not need the optimal
/// order, it needs not to jump forty BPM between two tracks. Whatever
/// carries no tempo goes to the end, in its own order.
fn order_by_tempo(bpms: &[Option<f32>], from: usize) -> Vec<usize> {
    let mut missing: Vec<usize> = (0..bpms.len()).filter(|i| *i != from).collect();
    let mut order = vec![from];
    let mut previous = bpms.get(from).copied().flatten();

    while !missing.is_empty() {
        // Of those with a tempo, the closest to the previous one.
        let chosen = match previous {
            Some(t) => missing
                .iter()
                .enumerate()
                .filter(|(_, i)| bpms[**i].is_some())
                .min_by(|a, b| {
                    let da = (bpms[*a.1].unwrap() - t).abs();
                    let db = (bpms[*b.1].unwrap() - t).abs();
                    da.total_cmp(&db)
                })
                .map(|(pos, _)| pos),
            None => None,
        };
        // If none with a tempo are left, the rest is emptied out as is.
        let pos = chosen.unwrap_or(0);
        let i = missing.remove(pos);
        previous = bpms[i].or(previous);
        order.push(i);
    }
    order
}

/// What the analysis found, in one line.
///
/// Loudness is stated, not applied: correcting it would change the samples,
/// and there goes bit-perfect.
pub(crate) fn describe_analysis(bpm: Option<f32>, tone: Option<&str>, lufs: Option<f32>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(b) = bpm {
        parts.push(format!("{b:.0} BPM"));
    }
    if let Some(t) = tone {
        parts.push(t.to_string());
    }
    if let Some(l) = lufs {
        parts.push(format!("{l:.1} LUFS"));
    }
    parts.join(" · ")
}

/// Translates a library track into what a view needs.
fn track_of(t: chilpa_library::StoredTrack) -> LibraryTrack {
    LibraryTrack { id: t.id, path: t.external_id, title: t.title, artist: t.artist, album: t.album, track_number: t.track_number, duration_ms: t.duration_ms, present: t.playable, analysis: String::new() }
}

/// The title a queue shows: the tag's, or the file's name.
fn title_of(path: &std::path::Path) -> String {
    if let Some(title) = chilpa_core::sacd_tracks::title(path).or_else(|| chilpa_core::cue_tracks::title(path)) {
        return title;
    }
    // A server's track has no file here to read a title from.
    if chilpa_models::RemoteEntry::is_remote(&path.to_string_lossy()) {
        return chilpa_core::remote::title(path).unwrap_or_default();
    }
    chilpa_tags::read(path).ok().and_then(|info| info.tags.title).unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
}

/// Now, in seconds since the epoch.
fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// How a channel count is named, already plural where it should be.
fn channels(n: u16) -> String {
    match n {
        1 => chilpa_i18n::t("mono"),
        2 => chilpa_i18n::t("stereo"),
        others => chilpa_i18n::tf("{} channel", "{} channels", i64::from(others), &[&others.to_string()]),
    }
}

/// What is known about the playing track, to log it when it ends.
#[derive(Clone, Debug)]
struct InProgress {
    context: listening::ListenContext,
    path: PathBuf,
    /// What was heard of it on the outputs it played at before this one.
    carried_ms: u64,
    started_at: i64,
    sample_rate_hz: u32,
    bit_depth: Option<u8>,
    bit_perfect: bool,
    duration_ms: u64,
    /// Frames of it that went out, which is what was heard. The position is
    /// not: it was logged as the time listened, and a seek to the last
    /// second logged the whole track.
    played_frames: u64,
    /// What ListenBrainz is sent once enough of it has been heard; none for
    /// what the file's tags cannot name.
    listen: Option<scrobble::Listen>,
    /// It was already sent: a seek back past the mark does not send it twice.
    scrobbled: bool,
    /// The percent of it at which its server counts the play; none when the
    /// track is not on a server, or its server is not told to count.
    server_mark: Option<u8>,
    /// It was counted on its server already.
    server_counted: bool,
}

/// A playlist, ready to show.
///
/// `provider` says where it came from. The view can filter on it: that is
/// what lets a plugin bring its own lists without them being confused with
/// the ones from here.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize)]
pub struct Playlist {
    /// The library's stable cached row id.
    pub id: i64,
    /// The cached source row that owns it.
    pub source_id: i64,
    pub name: String,
    pub description: String,
    pub artwork_path: String,
    /// Up to four cached track covers used by the optional sidebar collage.
    pub covers: Vec<String>,
    pub tags: Vec<String>,
    pub provider: String,
    pub instance: String,
    pub track_count: usize,
    pub play_count: u64, pub last_played_at: Option<i64>,
    pub folder_id: Option<i64>,
    pub custom_position: i64,
    pub visible_sidebar: bool,
    pub updated_at: i64,
    /// Only our own playlists are mixed-source. A source-owned list is
    /// writable only when its source declares that capability.
    pub writable: bool,
    pub mixed: bool,
    /// The plugin or server it came from, empty when it is one of ours.
    pub source: String,
    /// The id that source gives it, empty when it is one of ours.
    pub external_id: String,
    /// A server's playlist made here and not on the server yet: it is sent
    /// with its first tracks.
    pub unsent: bool,
}

/// One folder in the playlist manager.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize)]
pub struct PlaylistFolder {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub position: i64,
    pub playlist_count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize)]
pub struct PlaylistAddResult {
    pub added: usize,
    pub exact: usize,
    pub similar: usize,
    pub rejected: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum PlaylistManagerKind {
    Folder,
    Playlist,
}

#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize)]
pub struct PlaylistManagerEntry {
    pub kind: PlaylistManagerKind,
    pub id: i64,
    pub name: String,
    pub detail: String,
    pub source: String,
    pub source_name: String,
    pub artwork_path: String,
    pub covers: Vec<String>,
    pub color: String,
    pub track_count: usize,
    pub play_count: u64,
    pub folder_id: Option<i64>,
    pub local: bool,
    /// The listener may change it: the library's own, or a source's that
    /// is theirs at a source that edits playlists.
    pub writable: bool,
    pub visible_sidebar: bool,
    /// A server's playlist made here and not sent yet (`Playlist::unsent`).
    pub unsent: bool,
}

/// What the wizard found about an output.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct WizardReport {
    pub device: String,
    /// True if it was measured by opening the device.
    pub probed: bool,
    pub summary: String,
    pub rates: Vec<u32>,
    pub formats: Vec<String>,
    pub rows: Vec<WizardRow>,
}

/// A format and what happens to it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WizardRow {
    pub name: String,
    pub format: String,
    /// "bit-perfect", "converted to ..." or "cannot be done".
    pub verdict: String,
}

/// An artist from the library, ready to show.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Artist {
    pub name: String,
    pub album_count: usize,
    pub track_count: usize,
    pub artwork_path: String,
    /// Where the artist sorts: the library's key for them
    /// (`chilpa_library::ArtistKeys`), never shown.
    pub sort_key: String,
}

/// A track from the library.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LibraryTrack {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_number: Option<u16>,
    pub duration_ms: u64,
    pub present: bool,
    /// What the analysis found, empty if it has not been analysed yet.
    pub analysis: String,
}

/// A named batch added with "Play later". Its positions stay stable because
/// removing queue entries marks them instead of shifting the array.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct QueueGroup {
    pub key: u64,
    pub label: String,
    pub tracks: Vec<usize>,
    pub collapsed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
enum QueuePlacement {
    #[default]
    Original,
    Next,
    Later,
}

/// How the background analysis is going.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AnalysisStatus {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// The last track looked at, so progress is visible.
    pub last: String,
    /// How many ended up analysed, without a pulse, and unreadable.
    pub analyzed: usize,
    pub without_pulse: usize,
    pub failed: usize,
    /// The background analyzer changed generated playlists.
    pub playlists_updated: bool,
    /// Mood analysis is running or supplied the latest analysis result.
    pub mood_requested: bool,
    /// Asked for while a scan runs, for that folder: it starts when the scan
    /// ends.
    pub waiting: Option<String>,
    /// How many people were looked at for a picture, of how many, while the
    /// search that goes with an analysis runs. It can outlive the analysis.
    pub pictures: Option<(usize, usize)>,
}

/// The Chilpa instance a frontend talks to.
pub struct Chilpa {
    core: chilpa_core::Core,
    pub(crate) pending_volume: Option<u8>,
    /// Grows when the volume, its mute or its lock may have changed, from
    /// the window or from the desktop.
    pub(crate) volume_revision: u64,
    library: Option<chilpa_library::Library>,
    /// A library older than this Chilpa, brought up before anything reads it.
    upgrade: library_upgrade::LibraryUpgrade,
    /// The plays asked of the player and not yet seen end, each with the
    /// listens it opened.
    plays: plays::Plays,
    /// Which rows, and which queue, stand now.
    rows: queue::rows::Identity,
    /// A long shuffle still being weighed (`queue/shuffle/later.rs`).
    shuffle_later: Option<queue::shuffle::later::Pending>,
    /// Sends listens to ListenBrainz; started by the window, never by a test.
    scrobbler: Option<scrobble::Scrobbler>,
    /// The current queue's paths, whole and in the order they were queued.
    /// Going back does not trim it.
    queue: Vec<String>,
    queue_work: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    queue_origins: Vec<Option<queue_origin::QueueOrigin>>,
    browse_origin: Option<queue_origin::QueueOrigin>,
    /// Each album's and playlist's place, read when first needed.
    resume_places: Option<queue::resume::Places>,
    /// Play on a list with a place, waiting for the window's answer.
    resume_offer: Option<queue::resume::Offer>,
    /// Settings > Library asked for the list of removed albums.
    removed_albums_requested: bool,
    /// What the blacklist's last refresh left.
    blacklist: blacklist::State,
    /// A page a Settings button asked for, until the window takes it.
    route_request: Option<&'static str>,
    /// The page shown, to tell a change of page from a redraw.
    browse_route: Option<navigation::Route>,
    listen: listen::Workspace,
    media: Option<open_media::Session>,
    /// Which position of `queue` was the first one handed to the player.
    /// Going back restarts from there, and the position the view sees is
    /// counted over the whole queue.
    base: usize,
    shuffle: bool,
    repeat: Repeat,
    /// The random mix of a collection the window has open.
    collection_mix: playlists::OpenMix,
    /// The queue is walked in the mix's order.
    mix: bool,
    /// The queue goes on by itself when it runs out (`infinite`).
    infinite: infinite::Infinite,
    album_sort: AlbumSort,
    /// The artist the grid is filtered to, empty if there is no filter.
    artist: String,
    /// Which positions of `queue` were removed, so the view greys them out.
    removed: Vec<bool>,
    queue_placement: Vec<QueuePlacement>,
    queue_groups: Vec<QueueGroup>,
    next_queue_group: u64,
    /// Position within the first restored track. A restored queue is shown
    /// paused and only opens an output when the listener resumes it.
    restored_at: Option<f64>,
    /// A position in the whole queue after which playback ends.
    stop_after: Option<usize>,
    /// A wall-clock deadline that asks the player to stop from `poll`.
    sleep_until: Option<std::time::Instant>,
    /// The lyrics of what is playing, and the thread that finds them.
    lyrics: lyrics_service::Lyrics,
    desktop: desktop::Desktop,
    discord: discord::Discord,
    discogs_account: Option<discogs_account::Account>,
    ab_loop: Option<ab_loop::AbLoop>,
    keys: Option<hotkeys::Keys>,
    source_favorites: source_favorites::SourceFavorites,
    /// The plugin sandbox, built the first time it is asked for. It is
    /// shared because search queries it from its own thread: a slow source
    /// must not leave the window waiting.
    plugins: Option<std::sync::Arc<std::sync::Mutex<plugins::Plugins>>>,
    plugin_center: Option<plugin_center::PluginCenter>,
    dsp: dsp::Dsp,
    appimage_updates: Option<appimage_updates::Updates>,
    plugin_startup: plugin_startup::Startup,
    /// Process plugins, reached without the sandbox lock.
    natives: std::sync::Arc<natives::Natives>,
    /// The music link being opened, resolved on a thread of its own.
    open_link: open_link::Shared,
    /// What actually goes out the device, for the visualizers.
    tap: chilpa_core::tap::Tap,
    visualizer: visualizer::Visualizer,
    seek_waveform: seek_waveform::SeekWaveform,
    /// The background scan, while it runs.
    scan: Option<chilpa_library::ScanJob>,
    scan_status: ScanStatus,
    scan_runtime: scan_state::Runtime,
    analysis: Option<chilpa_core::analysis_job::AnalysisJob>,
    mood_analysis: Option<mood::Job>,
    analysis_folder: Option<String>,
    analysis_status: AnalysisStatus,
    picture_sweep: Option<portraits::Sweep>,
    player: Option<chilpa_core::player::Player>,
    /// The search in progress: what is local, what the sources contributed
    /// and what the view draws.
    search: search::SearchState,
    /// Where the window stands in a source that is browsed.
    sources: sources::SourcesState,
    playlist_import: playlist_import::State,
    slop_lists: slop_lists::State,
    /// The records, lists and tracks of sources, as the library's own.
    catalog: std::sync::Arc<source_catalog::Catalog>,
    /// What MusicBrainz and Last.fm know of the artists whose pages opened.
    artist_network: artist_page::Network,
    artist_library: artist_library::ArtistLibrary,
    artist_scene: artist_scene::Scene,
    /// The account being connected, between the browser opening and the
    /// user coming back.
    connecting: Option<plugins::Connecting>,
    now: NowPlaying,
    audio_output: audio_output::AudioOutput,
    home: home::Home,
    sample_rate: u32,
    /// The stacks and outputs as last listed, on a thread of their own. The
    /// window reads what was found and never asks the stacks itself: on
    /// PipeWire asking starts a process, and it froze the window.
    outputs_listing: outputs::Listing,
    /// The output profiles per device, and the switch when one comes or goes.
    routing: chilpa_output_routing::Session,
    /// The metadata editor, and the record open in it if there is one.
    metadata: metadata::Editor,
    metadata_batch: metadata_batch::BatchEditor,
    native_collections: Option<std::sync::Arc<native_collections::Broker>>,
    /// The copies of plugin collections that column filters read (ADR-018).
    native_copies: Option<std::sync::Arc<native_collections::copy::CopyBroker>>,
    beets_runtime: Option<beets_runtime::Managed>,
    /// My servers: adding, syncing, watching and removing them (ADR-017).
    servers: servers::Servers,
    casting: casting::Casting,
    /// The artists of the credits the window asked about, and the state of
    /// the library they were read at.
    credits: std::collections::HashMap<String, Vec<String>>,
    credits_read_at: (i64, u64),
    /// The covers and pictures the listener chose, and the one over what plays.
    artwork: chosen_artwork::State,
    /// Every copy of a record the library and the sources keep, as cards.
    copies: album_copies::Held,
    grouping: album_versions::Writes,
    /// Queue entries this run found it cannot play (`queue/unavailable.rs`).
    unavailable: queue::unavailable::State,
}

/// Why the player was told to stop, when it was us who told it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Relaunch {
    /// Another track of the same queue: going back is the case. The one that
    /// was interrupted is a skip, because somebody chose to leave it.
    Track,
    /// The same track, on another output. Nobody skipped anything: the music
    /// is where it was and it is coming out somewhere else, so the
    /// interrupted stretch is dropped rather than logged as its own listen.
    Output,
}

impl Default for Chilpa {
    fn default() -> Self {
        Self::new()
    }
}

impl Chilpa {
    pub fn new() -> Self {
        let mut api = Self::with_listing(outputs::Listing::new());
        api.routing.follow_the_machine();
        api
    }
    /// `new`, reading the outputs from that listing instead of one of the machine's (tests).
    pub(crate) fn with_listing(outputs_listing: outputs::Listing) -> Self {
        #[cfg(test)]
        test_support::assert_isolated_profile();
        // The language is set before anything can speak: a message built
        // during startup has to come out in the same language as the rest.
        let saved = chilpa_core::settings::load();
        chilpa_core::network::configure(privacy::policy(&saved));
        service_signature::install();
        servers::net::hold_back_streams();
        storage_cache::start(saved.window.get("storage.remoteLimitMb").map(String::as_str));
        #[cfg(not(test))]
        chilpa_i18n::set_language(if saved.language.is_empty() { chilpa_i18n::from_environment() } else { &saved.language });
        #[cfg(test)]
        chilpa_i18n::set_language("en");
        chilpa_library::sidecar::set_ignored(library_protection::Protection::kept().ignores_sidecars());
        let catalog = source_catalog::Catalog::new();
        library_query::refine::access::attach(&catalog);
        let tap = chilpa_core::tap::Tap::new();
        let mut chilpa = Self {
            core: chilpa_core::Core::new(),
            pending_volume: None,
            volume_revision: 0,
            library: None,
            upgrade: library_upgrade::LibraryUpgrade::detect(chilpa_library::Library::default_path()),
            plays: Default::default(),
            rows: Default::default(),
            shuffle_later: None,
            scrobbler: None,
            queue: Vec::new(),
            queue_work: Default::default(),
            queue_origins: Vec::new(),
            resume_places: None,
            resume_offer: None,
            removed_albums_requested: false,
            blacklist: Default::default(),
            route_request: None,
            browse_origin: None,
            browse_route: None,
            listen: listen::Workspace::default(),
            media: None,
            base: 0,
            shuffle: false,
            repeat: Repeat::Off,
            collection_mix: Default::default(),
            mix: false,
            infinite: infinite::Infinite::kept(saved.window.get(infinite::KEY).is_some_and(|on| on == "true")),
            album_sort: AlbumSort::from_name(albums_view::turned_order(&saved.album_sort).0),
            artist: String::new(),
            removed: Vec::new(),
            queue_placement: Vec::new(),
            queue_groups: Vec::new(),
            next_queue_group: 1,
            restored_at: None,
            stop_after: None,
            sleep_until: None,
            lyrics: Default::default(),
            desktop: Default::default(),
            discord: Default::default(),
            discogs_account: None,
            ab_loop: None,
            keys: None,
            source_favorites: Default::default(),
            plugins: None,
            plugin_center: None,
            dsp: Default::default(),
            appimage_updates: None,
            plugin_startup: plugin_startup::Startup::default(),
            natives: Default::default(),
            open_link: Default::default(),
            visualizer: visualizer::Visualizer::new(tap.clone()),
            seek_waveform: seek_waveform::SeekWaveform::default(),
            tap,
            scan: None,
            scan_status: ScanStatus::default(),
            scan_runtime: Default::default(),
            analysis: None,
            mood_analysis: None,
            analysis_folder: None,
            analysis_status: AnalysisStatus::default(),
            picture_sweep: None,
            player: None,
            search: search::SearchState::default(),
            sources: sources::SourcesState::default(),
            playlist_import: playlist_import::State::default(),
            slop_lists: slop_lists::State::default(),
            artist_network: artist_page::Network::new(catalog.clone()),
            artist_library: Default::default(),
            artist_scene: artist_scene::Scene::new(),
            catalog,
            connecting: None,
            now: NowPlaying::default(),
            audio_output: audio_output::AudioOutput::default(),
            home: home::Home::default(),
            sample_rate: 0,
            outputs_listing,
            routing: Default::default(),
            metadata: metadata::Editor::default(),
            metadata_batch: metadata_batch::BatchEditor::default(),
            native_collections: None,
            native_copies: None,
            beets_runtime: None,
            servers: servers::Servers::default(),
            casting: casting::Casting::default(),
            credits: Default::default(),
            credits_read_at: (0, 0),
            artwork: Default::default(),
            copies: Default::default(),
            grouping: Default::default(),
            unavailable: Default::default(),
        };
        chilpa.migrate_output_identity();
        // The output, the lock and the options in force are read from the
        // routing session from here on; its profiles are read on a thread of
        // their own, and the first reader waits 50 ms at most.
        chilpa.begin_routing(chilpa_output_routing::Session::default());
        chilpa_core::backends::set_reserving(chilpa.reserving());
        chilpa_core::backends::set_forcing_rate(chilpa.forcing_rate());
        chilpa_core::backends::set_output_locked(chilpa.device_locked());
        if let Some(tabs) = chilpa.restored_tabs() {
            chilpa.protect_tabs(&tabs);
        }
        // Two starts in a row died before the window was shown: the kept
        // queue is left on disk for a start that reaches the window.
        if crate::startup_chain::level() >= 3 {
            eprintln!("startup: the queue restore is bypassed this start (crash chain); the queue stays on disk");
        } else if !chilpa.restore_buffers() {
            chilpa.restore_queue_session();
        }
        chilpa
    }

    /// The library, opened the first time it is used.
    pub(crate) fn library(&mut self) -> Option<&chilpa_library::Library> {
        if self.library.is_none() {
            // Refused without an error: the startup cover says what happens.
            if self.upgrade.holds() { return None; }
            match chilpa_core::open_library() {
                Ok(lib) => {
                    self.library = Some(lib);
                    self.load_chosen_remote_art();
                    self.refresh_blacklist();
                }
                Err(e) => {
                    // Said even when it is older: an upgrade under way never
                    // gets here, and one this start did not see (the file
                    // swapped, or unreadable when it was looked at) would
                    // otherwise show an empty library with no reason.
                    self.now.error = chilpa_i18n::t_args("the library could not be opened: {}", &[&e.to_string()]);
                    return None;
                }
            }
        }
        self.library.as_ref()
    }

    /// What the analysis already knew about the track that is starting.
    fn load_analysis(&mut self, path: &std::path::Path) {
        self.now.analysis = String::new();
        let Some(lib) = self.library() else { return };
        let Ok(source) = lib.source_id("local", "default") else {
            return;
        };
        let Some(id) = lib.track_by_path(source, path).ok().flatten() else {
            return;
        };
        let Some((bpm, tone, loudness)) = lib.track_features(id, chilpa_core::analysis_job::ANALYZER).ok().flatten() else {
            return;
        };
        self.now.analysis = describe_analysis(bpm, tone.as_deref(), loudness);
    }

    /// Finds the stable album route for the playing file. A source URL or an
    /// unscanned file has no local record page and deliberately returns zero.
    fn load_album_context(&mut self) {
        let path = self.now.path.clone();
        if crate::source_opener::of_plugin(&path).is_some() {
            self.now.album_id = self.source_album_of_path(&path);
            return;
        }
        self.now.album_id = self.library().and_then(|library| library.tracks_by_paths(&[path]).ok()).and_then(|mut rows| rows.pop().flatten()).and_then(|track| track.album_id).unwrap_or_default();
    }

    /// Which line of the lyrics belongs to that second.
    fn line_at(&self, seconds: f64) -> i32 {
        let Some(lyrics) = &self.lyrics.document else {
            return -1;
        };
        let ms = (seconds.max(0.0) * 1000.0).min(u32::MAX as f64) as u32;
        chilpa_lyrics::timeline::current(lyrics, ms).map(|i| i as i32).unwrap_or(-1)
    }

    /// The CD drives on the machine.
    ///
    /// The usual nodes are checked; a drive that is not there is not an
    /// error, it simply does not show up on the list.
    pub fn cd_drives(&self) -> Vec<String> {
        let mut units = Vec::new();
        for name in ["/dev/sr0", "/dev/sr1", "/dev/cdrom", "/dev/dvd"] {
            let p = std::path::Path::new(name);
            if p.exists() && !units.iter().any(|u: &String| u == name) {
                units.push(name.to_string());
            }
        }
        units
    }

    /// Starts playing whatever CD is in that drive, from start to finish.
    pub fn play_cd(&mut self, drive: &str, device: &str, bit_perfect: bool) -> bool {
        let unit = if drive.is_empty() {
            match self.cd_drives().first() {
                Some(u) => u.clone(),
                None => {
                    self.now.error = chilpa_i18n::t("I did not find a CD drive");
                    return false;
                }
            }
        } else {
            drive.to_string()
        };
        self.replace_queue(vec![format!("cdda:{unit}")]);
        self.spawn(0, device, bit_perfect);
        true
    }

    /// Starts playing a radio, or any stream over HTTP.
    pub fn play_url(&mut self, url: &str, device: &str, bit_perfect: bool) {
        let url = url.trim().to_string();
        if !url.starts_with("http://") && !url.starts_with("https://") {
            self.now.error = chilpa_i18n::t("that does not look like a stream address");
            return;
        }
        self.replace_queue(vec![url.clone()]);
        self.spawn(0, device, bit_perfect);
    }

    /// Chooses the output, remembers it and moves what is playing there at
    /// the same place. The retired boolean is ignored for source compatibility.
    pub fn use_output(&mut self, output: &str, _legacy_bit_perfect: bool) {
        // A play waiting for a listing is the one moved, by the choice.
        if self.choose_output(output) {
            return;
        }
        self.apply_playback_options(false);
        self.move_output(output, false);
    }

    /// Remembers the chosen output: the wanted one from now on, with its
    /// own profile or the safe options. The settings are written behind
    /// it. The retired boolean is ignored for source compatibility with
    /// callers that have not migrated yet.
    pub fn remember(&mut self, output: &str, _legacy_bit_perfect: bool) {
        self.choose_output(output);
    }

    /// Remembers which visualizer is being drawn.
    pub fn remember_visualizer(&mut self, visualizer: &str) {
        let mut s = chilpa_core::settings::load();
        s.visualizer = visualizer.to_string();
        let _ = chilpa_core::settings::keep(&s);
    }

    /// Sets the language and remembers it.
    ///
    /// An empty code means whatever the environment asks for, which is what
    /// a fresh install has and what someone gets back by clearing the choice.
    pub fn choose_language(&mut self, language: &str) {
        if !language.is_empty() && !self.languages().contains(&language) { return; }
        let code = if language.is_empty() { chilpa_i18n::from_environment() } else { language };
        chilpa_i18n::set_language(code);
        let mut s = chilpa_core::settings::load();
        s.language = language.to_string();
        let _ = chilpa_core::settings::keep(&s);
    }

    /// The language the window is speaking now.
    pub fn language(&self) -> &'static str {
        chilpa_i18n::current_language()
    }

    /// The languages that can be chosen.
    pub fn languages(&self) -> &'static [&'static str] {
        chilpa_i18n::languages()
    }

    /// Marks a literal that is defined here and shown elsewhere, so the
    /// extractor finds it. It translates nothing.
    pub const fn mark(msgid: &'static str) -> &'static str {
        chilpa_i18n::mark(msgid)
    }

    /// Translates a msgid, which is the English string itself.
    ///
    /// The shell only ever talks to the facade (ADR-001), so the catalog is
    /// reached through here and not by depending on `chilpa-i18n`.
    pub fn t(&self, msgid: &str) -> String {
        chilpa_i18n::t(msgid)
    }

    /// The same for a count, choosing singular or plural.
    pub fn tn(&self, singular: &str, plural: &str, n: i64) -> String {
        chilpa_i18n::tn(singular, plural, n)
    }

    /// The same, filling each `{}` with the next argument.
    pub fn t_args(&self, msgid: &str, args: &[&str]) -> String {
        chilpa_i18n::t_args(msgid, args)
    }

    /// Both at once: a count and its holes.
    pub fn tf(&self, singular: &str, plural: &str, n: i64, args: &[&str]) -> String {
        chilpa_i18n::tf(singular, plural, n, args)
    }

    /// Starts a file playing. It returns immediately: whatever happens next
    /// arrives through [`Chilpa::poll`].
    pub fn play_file(&mut self, path: &std::path::Path, device: &str, bit_perfect: bool) {
        // A lone file is a one track queue too: that way it goes down the
        // same path and inherits the tap, the repeat and the order.
        // A disc image goes in as its tracks, one entry each.
        let tracks = chilpa_core::track_containers::expand(&[path.to_path_buf()]);
        self.replace_queue(tracks.iter().map(|p| p.display().to_string()).collect());
        self.spawn(0, device, bit_perfect);
        self.now.path = self.queue[0].clone();
    }

    /// The envelope of what just went out, as `points` values from 0 to 1.
    ///
    /// It is each slice's peak, not its average: a wave drawn from averages
    /// looks flat and does not resemble what is heard.
    pub fn scope_envelope(&self, points: usize) -> Vec<f32> {
        let snapshot = self.tap.snapshot();
        let channels = snapshot.channels.max(1) as usize;
        let frames = snapshot.samples.len() / channels;
        if frames == 0 || points == 0 {
            return Vec::new();
        }
        let per_point = (frames / points).max(1);
        let mut output = Vec::with_capacity(points);
        for i in 0..points {
            let from = i * per_point;
            if from >= frames {
                break;
            }
            let to = (from + per_point).min(frames);
            let mut peak = 0.0f32;
            for f in from..to {
                for c in 0..channels {
                    peak = peak.max(snapshot.samples[f * channels + c].abs());
                }
            }
            output.push(peak);
        }
        output
    }

    /// The spectrum of what is going out, as `bands` values from 0 to 1.
    ///
    /// The channels are mixed to mono: a spectrum per channel looks the same
    /// on almost all music and takes twice the screen.
    pub fn scope_spectrum(&self, bands: usize) -> Vec<f32> {
        let snapshot = self.tap.snapshot();
        let channels = snapshot.channels.max(1) as usize;
        if snapshot.samples.is_empty() {
            return Vec::new();
        }
        let mono: Vec<f32> = snapshot.samples.chunks_exact(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
        chilpa_core::spectrum::bands(&mono, snapshot.sample_rate_hz, bands)
    }

    /// (left, right) pairs of what just went out, for the goniometer. On
    /// mono the same value is returned twice, which draws a line at 45
    /// degrees, as it should.
    pub fn scope_pairs(&self, points: usize) -> Vec<(f32, f32)> {
        let snapshot = self.tap.snapshot();
        let channels = snapshot.channels.max(1) as usize;
        let frames = snapshot.samples.len() / channels;
        if frames == 0 || points == 0 {
            return Vec::new();
        }
        // One in every so many is taken: drawing eight thousand points per
        // frame does not look different but is certainly felt.
        let skip = (frames / points).max(1);
        (0..frames)
            .step_by(skip)
            .take(points)
            .map(|f| {
                let i = snapshot.samples[f * channels];
                let d = if channels > 1 { snapshot.samples[f * channels + 1] } else { i };
                (i, d)
            })
            .collect()
    }

    /// The correlation between the two channels, from -1 to 1.
    ///
    /// One is mono, zero is wide stereo and below zero there is something
    /// out of phase, which cancels in mono. It is the number a phase meter
    /// shows, and the one that says whether a mix will survive a single
    /// speaker.
    pub fn scope_correlation(&self) -> Option<f32> {
        let snapshot = self.tap.snapshot();
        let channels = snapshot.channels.max(1) as usize;
        if channels < 2 || snapshot.samples.is_empty() {
            return None;
        }
        let (mut left_sum, mut right_sum, mut cross_sum) = (0.0f64, 0.0f64, 0.0f64);
        for f in snapshot.samples.chunks_exact(channels) {
            let (i, d) = (f64::from(f[0]), f64::from(f[1]));
            left_sum += i * i;
            right_sum += d * d;
            cross_sum += i * d;
        }
        let den = (left_sum * right_sum).sqrt();
        (den > 0.0).then(|| (cross_sum / den) as f32)
    }

    /// The level per channel, from 0 to 1: peak and rms.
    pub fn scope_levels(&self) -> Vec<(f32, f32)> {
        let snapshot = self.tap.snapshot();
        snapshot.peaks.iter().copied().zip(snapshot.rms.iter().copied()).collect()
    }

    /// What is actually going out the device, for drawing.
    ///
    /// These are the delivered samples, copied after packing: what is seen
    /// is what played, not what was decoded.
    pub fn scope(&self) -> chilpa_core::tap::Snapshot {
        self.tap.snapshot()
    }

    /// Starts a whole folder playing, in alphabetical order.
    ///
    /// It returns the queued titles: the tag's when the file carries one,
    /// and the file's name otherwise.
    pub fn play_folder(&mut self, folder: &std::path::Path, device: &str, bit_perfect: bool) -> Vec<String> {
        let tracks = chilpa_core::track_containers::expand(&audio_files_in(folder));
        if tracks.is_empty() {
            self.now.error = chilpa_i18n::t_args("there is nothing Chilpa can play in {}", &[&folder.display().to_string()]);
            return Vec::new();
        }
        // The folder goes into the queue too: otherwise saving it or going
        // back would have nothing to read from.
        self.replace_queue(tracks.iter().map(|p| p.display().to_string()).collect());
        self.spawn(0, device, bit_perfect);
        tracks.iter().map(|p| title_of(p)).collect()
    }

    /// Pauses or resumes what is playing.
    pub fn set_paused(&mut self, paused: bool) {
        if paused { self.casting.local_start = None; self.persist_progress(true); }
        if !paused && !self.now.playing && !self.queue.is_empty() { self.rows.wishes += 1; }
        if self.casting.active() { self.cast_pause(paused); return; }
        if !paused && (!self.now.playing || self.plays.current().is_none()) && !self.queue.is_empty() {
            let restored = self.restored_at.take();
            let seconds = restored.unwrap_or(self.now.seconds).max(0.0);
            let index = self.now.index.min(self.queue.len() - 1);
            let (device, bit_perfect) = self.chosen_output();
            self.spawn_from(index, &device, bit_perfect, Some(std::time::Duration::from_secs_f64(seconds)), Relaunch::Track);
            return;
        }
        if let Some(p) = &self.player {
            p.set_paused(paused);
            self.now.paused = paused;
        }
    }

    /// Seeks to that second of the playing track.
    pub fn seek(&mut self, seconds: f64) {
        if !seconds.is_finite() { return; }
        self.desktop.seeked = Some(seconds);
        self.ab_jumped(seconds);
        if self.casting.active() { self.cast_seek(seconds); return; }
        if let Some(launch) = self.current_launch() {
            let safe = seconds.max(0.0);
            launch.seek(std::time::Duration::from_secs_f64(safe));
        }
    }

    /// Skips to the next track in the queue.
    pub fn next_track(&mut self) {
        // A play waiting for a listing does not go on after a Next.
        self.wish_to_move(self.track_after());
        if self.casting.active() { self.cast_next(false); return; }
        // Before the player hears of it: what it opens for the skip is
        // what the listener waits for. A stream from an address plays on
        // its own and takes no skip.
        if self.current_launch().is_some() && !self.plays_a_stream() {
            self.skip_awaited();
        }
        if let Some(launch) = self.current_launch() {
            launch.next();
        }
    }

    /// The listener waits for what the player opens for a skip, and a
    /// plugin reading that track ahead is asked to play it now.
    fn skip_awaited(&mut self) {
        self.plays.skipped();
        if let Some(openers) = &self.sources.openers {
            openers.listener_asked(false);
            if let Some(target) = self.skip_target() {
                openers.hurry(target);
            }
        }
    }

    /// Whether the play in front of the window was launched on a stream from
    /// an address, which the player plays on its own, skipping nothing.
    fn plays_a_stream(&self) -> bool {
        self.plays.current().and_then(|play| self.queue.get(play.from))
            .is_some_and(|entry| entry.starts_with("http://") || entry.starts_with("https://"))
    }

    /// The queue entry a Next goes to from the track in front of the
    /// window: the next one in the order it is heard in that stands.
    fn skip_target(&self) -> Option<&str> {
        let order = self.full_queue_order();
        let at = order.iter().position(|&i| i == self.now.index)?;
        let next = order[at + 1..].iter().find(|&&i| !self.removed.get(i).copied().unwrap_or(false))?;
        self.queue.get(*next).map(String::as_str)
    }

    /// Whether the listener waits for a track it asked for to sound: here,
    /// or at the receiver what plays is cast to. Nothing is shown waiting
    /// while paused: a paused player may hold a Next until it resumes.
    pub fn awaiting_audio(&self) -> bool {
        if self.casting.active() { self.casting.loading() } else { self.plays.waiting() && !self.now.paused }
    }

    /// Goes back to the previous track.
    ///
    /// There is no signal for this: the queue is relaunched from the previous
    /// track, which is what the player knows how to do. The queue is not
    /// trimmed, only where it starts changes.
    ///
    /// Relaunching stops what is playing first, and it has to: the player
    /// thread serves one order at a time and a play order blocks in it until
    /// the queue is done, so without the stop this did nothing at all until
    /// the queue ran out -- and with repeat on, nothing ever.
    ///
    /// Previous follows the retained listening order, including shuffle.
    pub fn previous_track(&mut self, device: &str, bit_perfect: bool) {
        let before = self.track_before();
        self.wish_to_move(before);
        if self.casting.active() { self.cast_previous(); return; }
        if let Some(index) = before { self.spawn(index, device, bit_perfect); } else { self.seek(0.0); }
    }

    /// Stops whatever is playing. The listener asking for silence is `stop`.
    pub(crate) fn halt(&mut self) {
        self.reset_channel_consent();
        self.listen.pending = None;
        self.casting.local_start = None;
        if self.casting.active() { self.cast_stop(); return; }
        // A track left on a receiver does not go on here after a stop.
        self.end_cast_listens();
        // An episode stopped halfway is picked up from here.
        self.keep_place(true);
        // Stopped as this returns, whatever the player is in the middle of:
        // what plays leaves the window, and what it says while it unwinds is
        // not about it any more.
        self.plays.retire(plays::Fate::Stopped);
        self.routing.play_cleared();
        self.now.playing = false; self.now.paused = false;
        self.stop_after = None; self.sleep_until = None;
        if let Some(p) = &self.player {
            p.stop();
        }
    }

    /// Collects whatever has happened and updates the state the view sees.
    pub fn poll(&mut self) -> &NowPlaying {
        self.advance_library_upgrade();
        if self.sleep_until.is_some_and(|deadline| std::time::Instant::now() >= deadline) {
            self.sleep_until = None;
            self.stop();
        }
        self.advance_scan();
        self.advance_ab();
        self.advance_desktop();
        self.advance_discord();
        self.advance_source_favorites();
        self.advance_plugins();
        self.advance_dsp();
        self.advance_audio_output();
        self.advance_output_routing();
        self.advance_search();
        self.advance_sources();
        self.advance_catalog();
        self.advance_lyrics();
        self.advance_beets_runtime();
        self.advance_closed_metadata_batch();
        self.resolve_next_ahead();
        if !self.more_to_come() { self.advance_infinite(); }
        self.keep_place(false);
        self.advance_connect();
        self.poll_servers();
        self.poll_grouping();
        self.poll_blacklist();
        self.poll_cast();
        if let Some(player) = &self.player {
            self.now.paused = player.is_paused();
        }
        self.follow_playing_documents();
        let started = self.read_player_events();
        // After the player's news: a weighed shuffle goes on where the
        // window has heard which track plays.
        self.advance_shuffle();
        self.now.loading = self.awaiting_audio();
        if self.plays.settled() {
            if let Some(openers) = &self.sources.openers { openers.listener_heard(); }
        }
        self.follow_what_sounds();
        // A new track's verdict cannot see the volume moved after it. The
        // level the player holds, not the settings: this runs every tick.
        let gain = self.player.as_ref().map_or(1.0, |p| p.volume());
        self.mark_scaled(gain);
        if self.player.as_ref().is_some_and(|p| p.dsp().touched()) { self.now.bit_perfect = false; }
        self.finish_tick(started);
        self.server_tick();
        self.plugin_update_activity(self.plugin_playback_active());
        &self.now
    }

    /// The current state, without collecting events.
    pub fn now_playing(&self) -> &NowPlaying {
        &self.now
    }

    /// Runs a command and returns what the frontend should know.
    pub fn dispatch(&mut self, command: Command) -> Event {
        match command {
            Command::ListSources => Event::Sources(self.core.sources().to_vec()),
            Command::PlayFile { path, device, bit_perfect } => match self.core.play_local(&path, &device, bit_perfect) {
                Ok(played) => Event::Played { frames: played.frames, quality: played.quality, bit_perfect: played.bit_perfect },
                Err(message) => Event::Failed { message },
            },
            Command::Play(_) | Command::Pause | Command::Resume => Event::Failed { message: "the player is not behaving yet".into() },
        }
    }
}

impl Drop for Chilpa {
    fn drop(&mut self) {
        self.interrupt_scan_on_shutdown();
        self.catalog.genre_window(false); self.catalog.composer_window(false);
        // A composer pass in flight would be cut off with the process.
        self.catalog.save_composers();
        self.appimage_updates.take();
        self.persist_queue_session();
        self.retire_player(plays::Leaving::Drained);
        self.settle_plays();
        self.shutdown_cast();
        if let Some(natives) = self.catalog.natives() { natives.flush_playback(); }
        // The routing state is written behind it: what is pending reaches
        // the disk before the process ends.
        self.routing.flush(std::time::Duration::from_secs(2));
    }
}

#[cfg(test)]
mod albumless_tests;
#[cfg(test)]
mod lib_tests;
#[cfg(test)]
mod handoff_tests;
#[cfg(test)]
mod test_support;
