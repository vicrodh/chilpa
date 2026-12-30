//! Read a file's tags, without reading more into them than they say.
//!
//! Two rules that come from the QBZ audit, where the tag editor lost
//! data:
//!
//! 1. **Multi-value fields are kept.** A record with three genres has three
//!    genres, not one with commas in it. QBZ collapsed them on save.
//! 2. **The date is kept whole.** If the file says `2019-03-15`, that is what
//!    there is; QBZ truncated it to the year even when nothing had changed.
//!
//! The scan reads through `read`. What the metadata editor reads and writes
//! is in `edit`.

use chilpa_models::{ArtworkRef, Track, TrackRef};
use lofty::prelude::ItemKey;
use lofty::tag::Accessor;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod cue;
mod dff;
mod dsf;
pub mod edit;
mod id3_bytes;
pub use id3_bytes::id3v2_bytes;
pub(crate) mod native;
mod position;
pub use position::{position, Position};
mod roles;
pub use roles::{role_of, RoleCredit};

#[derive(Debug)]
pub enum TagError {
    Open(std::io::Error),
    Unreadable(String),
}

impl TagError {
    /// Whether the file could not be read at all -- a disk, a share or a
    /// permission said no -- rather than read and found wanting. A file cut
    /// short (`UnexpectedEof`) or malformed (`InvalidData`) was read: that is
    /// a format error, like a tag lofty cannot parse.
    pub fn is_io(&self) -> bool {
        matches!(self, TagError::Open(error) if !matches!(error.kind(), std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::InvalidData))
    }
}

impl std::fmt::Display for TagError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TagError::Open(e) => {
                write!(f, "{}", chilpa_i18n::t_args("could not open: {}", &[&e.to_string()]))
            }
            TagError::Unreadable(s) => {
                write!(f, "{}", chilpa_i18n::t_args("the tags could not be read: {}", &[s]))
            }
        }
    }
}

/// What a file says about itself.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Tags {
    pub title: Option<String>,
    /// Every artist it declares, in order.
    pub artists: Vec<String>,
    /// The artists its credit names, given apart from it (`ARTISTS`): a
    /// file credited "A feat. B" says here that it is by A and by B.
    pub artist_names: Vec<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    /// Explicit track artist sort order (`ARTISTSORT`, `TSOP`, `soar`).
    pub artist_sort: Option<String>,
    /// Explicit album artist sort order (`ALBUMARTISTSORT`, `TSO2`, `soaa`).
    pub album_artist_sort: Option<String>,
    /// Every genre, without joining them into one string.
    pub genres: Vec<String>,
    /// Who wrote the music, each value as the file keeps it.
    pub composers: Vec<String>,
    /// The conductor, orchestra, ensemble, choir and soloists it credits.
    pub roles: Vec<RoleCredit>,
    /// The record label, or the publisher where the file names no label.
    pub label: Option<String>,
    /// What the file's parental advisory says: explicit, clean, or nothing.
    pub explicit: Option<bool>,
    /// The date as it comes: it may be `2019` or `2019-03-15`.
    pub date: Option<String>,
    pub track_number: Option<u16>,
    /// A side and a place on it, "A1", when the track field says that and
    /// not a number (`position`). `track_number` is then empty.
    pub position: Option<String>,
    pub disc_number: Option<u16>,
    pub disc_total: Option<u16>,
    pub disc_subtitle: Option<String>,
    pub work: Option<String>,
    pub section: Option<String>,
    pub movement: Option<String>,
    pub movement_number: Option<u16>,
    pub movement_total: Option<u16>,
    pub work_type: Option<String>,
    pub opus: Option<String>,
    pub musicbrainz_work_id: Option<String>,
    pub musicbrainz_recording_work_id: Option<String>,
    pub composer_sort: Vec<String>,
    pub musicbrainz_composer_ids: Vec<String>,
    pub album_composers: Vec<String>,
    pub lyricists: Vec<String>,
    pub arrangers: Vec<String>,
    pub performers: Vec<String>,
    pub isrc: Option<String>,
    pub musicbrainz_recording_id: Option<String>,
    /// How many covers it carries inside.
    pub pictures: usize,
    /// The track's ReplayGain (`REPLAYGAIN_TRACK_GAIN`), in hundredths of a
    /// dB: what brings it to the reference loudness. Whole numbers, so tags
    /// stay comparable with `==`.
    pub replaygain_track_gain: Option<i32>,
    /// The track's peak (`REPLAYGAIN_TRACK_PEAK`), in millionths of full
    /// scale.
    pub replaygain_track_peak: Option<u32>,
    /// The album's ReplayGain (`REPLAYGAIN_ALBUM_GAIN`), in hundredths of a
    /// dB, and its peak in millionths of full scale.
    pub replaygain_album_gain: Option<i32>,
    pub replaygain_album_peak: Option<u32>,
    /// Opus's own gains (`R128_TRACK_GAIN`, `R128_ALBUM_GAIN`): dB in 1/256
    /// steps, to -23 LUFS, over the output gain the decoder already applies.
    pub r128_track_gain: Option<i32>,
    pub r128_album_gain: Option<i32>,
}

/// ReplayGain 2.0's reference loudness, in LUFS.
pub const REPLAYGAIN_REFERENCE: f32 = -18.0;
/// EBU R128's, which Opus's own gain tags are written to.
pub const R128_REFERENCE: f32 = -23.0;

/// A loudness figure a file carries: the gain that brings it to
/// `reference` LUFS, and its peak as a fraction of full scale when known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gain {
    pub db: f32,
    pub reference: f32,
    pub peak: Option<f32>,
}

impl Gain {
    /// How loud the music is, in LUFS: what the gain was worked out from.
    pub fn lufs(&self) -> f32 {
        self.reference - self.db
    }
}

impl Tags {
    /// The track's gain: Opus's own tag when there is one, else ReplayGain.
    pub fn track_gain(&self) -> Option<Gain> {
        gain(self.r128_track_gain, self.replaygain_track_gain, self.replaygain_track_peak)
    }

    /// The album's gain, the same way.
    pub fn album_gain(&self) -> Option<Gain> {
        gain(self.r128_album_gain, self.replaygain_album_gain, self.replaygain_album_peak)
    }
}

/// Opus's gain is the one its decoder is written for, and a ReplayGain tag
/// in the same file may have been worked out without its output gain. Opus
/// has no peak tag of its own, and a ReplayGain peak in the same file may
/// have been read before that output gain: it is not lent to the Opus gain.
fn gain(r128: Option<i32>, replaygain: Option<i32>, peak: Option<u32>) -> Option<Gain> {
    match (r128, replaygain) {
        (Some(steps), _) => Some(Gain { db: steps as f32 / 256.0, reference: R128_REFERENCE, peak: None }),
        (None, Some(hundredths)) => Some(Gain {
            db: hundredths as f32 / 100.0,
            reference: REPLAYGAIN_REFERENCE,
            peak: peak.map(|p| p as f32 / 1_000_000.0).filter(|p| *p > 0.0),
        }),
        (None, None) => None,
    }
}

impl Tags {
    /// The year, when the date carries one. Does not touch the stored date.
    pub fn year(&self) -> Option<u32> {
        self.date.as_ref()?.get(..4)?.parse().ok()
    }

    /// The artists on one line, for views that show a single one.
    pub fn artist_line(&self) -> String {
        self.artists.join(", ")
    }
}

/// What is known about a file: its tags and how long it runs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FileInfo {
    pub tags: Tags,
    pub duration: Duration,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
}

/// A file opened for its tags: read by lofty, or by this crate for the
/// formats lofty does not know.
pub(crate) struct Opened {
    pub(crate) tag: Option<lofty::tag::Tag>,
    pub(crate) duration: Duration,
    pub(crate) sample_rate_hz: Option<u32>,
    pub(crate) bit_depth: Option<u8>,
    pub(crate) channels: Option<u8>,
}

fn open(path: &Path) -> Result<Opened, TagError> {
    if dsf::is_dsf(path) {
        return dsf::open(path);
    }
    if dff::is_dff(path) {
        return dff::open(path);
    }
    // A tag lofty cannot parse takes the whole file down with it in its
    // default mode -- a year of four blanks, as KORG AudioGate writes, is
    // enough -- and the file came in under its name. Read again, relaxed,
    // the frame that is wrong is left out and the rest is kept.
    let opened = native::read_once(path, true, true)?;
    Ok(Opened {
        tag: opened.tag,
        duration: opened.duration,
        sample_rate_hz: opened.sample_rate_hz,
        bit_depth: opened.bit_depth,
        channels: opened.channels,
    })
}

/// Reads a file's tags and properties.
pub fn read(path: &Path) -> Result<FileInfo, TagError> {
    read_with_bitrate(path).map(|(info, _)| info)
}

/// The same with the average bitrate of its audio in kbps, for a file whose
/// format keeps no bit depth: a lossy one.
pub fn read_with_bitrate(path: &Path) -> Result<(FileInfo, Option<u32>), TagError> {
    let opened = if dsf::is_dsf(path) {
        let base = dsf::open(path)?;
        native::OpenedOnce {
            tag: base.tag,
            extras: native::Extras::default(),
            duration: base.duration,
            sample_rate_hz: base.sample_rate_hz,
            bit_depth: base.bit_depth,
            channels: base.channels,
            bitrate_kbps: None,
        }
    } else if dff::is_dff(path) {
        let base = dff::open(path)?;
        native::OpenedOnce {
            tag: base.tag,
            extras: native::Extras::default(),
            duration: base.duration,
            sample_rate_hz: base.sample_rate_hz,
            bit_depth: base.bit_depth,
            channels: base.channels,
            bitrate_kbps: None,
        }
    } else {
        native::read_once(path, true, true)?
    };
    let bitrate = opened.bitrate_kbps.filter(|kbps| *kbps > 0 && opened.bit_depth.is_none());
    let mut info = FileInfo {
        tags: Tags::default(),
        duration: opened.duration,
        sample_rate_hz: opened.sample_rate_hz,
        bit_depth: opened.bit_depth,
        channels: opened.channels,
    };

    let Some(tag) = opened.tag.as_ref() else {
        return Ok((info, bitrate));
    };

    let explicit = if tag.tag_type() == lofty::tag::TagType::VorbisComments {
        opened.extras.explicit
    } else {
        tag.get_string(ItemKey::ParentalAdvisory).and_then(advisory)
    };
    info.tags = tags_of_with_extras(tag, explicit, &opened.extras);
    Ok((info, bitrate))
}

/// Only what a file's tag says, read without its audio properties or its
/// pictures: a few small reads, cheap enough for a window to ask for one
/// file. The parental advisory is not read.
pub fn tags_only(path: &Path) -> Result<Tags, TagError> {
    if dsf::is_dsf(path) || dff::is_dff(path) {
        return Ok(open(path)?.tag.as_ref().map(|tag| tags_of_with_extras(tag, None, &native::Extras::default())).unwrap_or_default());
    }
    let opened = native::read_once(path, false, false)?;
    Ok(opened.tag.as_ref().map(|tag| tags_of_with_extras(tag, None, &opened.extras)).unwrap_or_default())
}

/// What a tag says, as `read` keeps it. `explicit` is its parental advisory,
/// read apart: Vorbis comments keep it where lofty does not look.
#[cfg(test)]
fn tags_of(tag: &lofty::tag::Tag, explicit: Option<bool>) -> Tags {
    tags_of_with_extras(tag, explicit, &native::Extras::default())
}

fn tags_of_with_extras(tag: &lofty::tag::Tag, explicit: Option<bool>, extras: &native::Extras) -> Tags {
    let several = |key: ItemKey| -> Vec<String> {
        tag.get_strings(key).map(str::to_string).collect()
    };
    let text = |key: ItemKey| tag.get_string(key).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let work_levels = native::resolve_work(tag, extras);

    let track_number = tag.track().map(|n| n as u16);
    Tags {
        title: tag.title().map(|t| t.to_string()),
        artists: {
            let all = several(ItemKey::TrackArtist);
            if all.is_empty() {
                tag.artist().map(|a| vec![a.to_string()]).unwrap_or_default()
            } else {
                all
            }
        },
        artist_names: several(ItemKey::TrackArtists)
            .into_iter()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect(),
        album: tag.album().map(|a| a.to_string()),
        album_artist: tag.get_string(ItemKey::AlbumArtist).map(str::to_string),
        // lofty maps ARTISTSORT/ALBUMARTISTSORT (Vorbis, APE), TSOP/TSO2
        // (ID3v2) and soar/soaa (MP4) to these keys.
        artist_sort: text(ItemKey::TrackArtistSortOrder),
        album_artist_sort: text(ItemKey::AlbumArtistSortOrder),
        genres: {
            let all = several(ItemKey::Genre);
            if all.is_empty() {
                tag.genre().map(|g| vec![g.to_string()]).unwrap_or_default()
            } else {
                all
            }
        },
        composers: several(ItemKey::Composer),
        roles: roles::read_with_extras(tag, extras),
        label: tag
            .get_string(ItemKey::Label)
            .or_else(|| tag.get_string(ItemKey::Publisher))
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_string),
        explicit,
        date: tag
            .get_string(ItemKey::RecordingDate)
            .or_else(|| tag.get_string(ItemKey::ReleaseDate))
            .map(str::to_string)
            .or_else(|| tag.get_string(ItemKey::Year).map(str::to_string)),
        track_number,
        position: if track_number.is_none() { sided(tag) } else { None },
        disc_number: tag.disk().and_then(disc_index),
        disc_total: tag.disk_total().and_then(disc_index),
        disc_subtitle: tag.get_string(ItemKey::SetSubtitle).map(str::trim).filter(|value| !value.is_empty()).map(str::to_string),
        work: work_levels.work,
        section: work_levels.section,
        movement: work_levels.movement,
        movement_number: work_levels.movement_number,
        movement_total: work_levels.movement_total,
        work_type: extras.work_type.clone(),
        opus: extras.opus.clone(),
        musicbrainz_work_id: extras
            .musicbrainz_work_id
            .clone()
            .or_else(|| tag.get_string(ItemKey::MusicBrainzWorkId).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)),
        musicbrainz_recording_work_id: extras.musicbrainz_recording_work_id.clone(),
        composer_sort: native::merge_strings(tag, ItemKey::ComposerSortOrder, &extras.composer_sort),
        musicbrainz_composer_ids: extras.musicbrainz_composer_ids.clone(),
        album_composers: extras.album_composers.clone(),
        lyricists: native::merge_strings(tag, ItemKey::Lyricist, &extras.lyricists),
        arrangers: native::merge_strings(tag, ItemKey::Arranger, &extras.arrangers),
        performers: native::merge_strings(tag, ItemKey::Performer, &extras.performers),
        isrc: tag.get_string(ItemKey::Isrc).map(str::to_string),
        musicbrainz_recording_id: tag
            .get_string(ItemKey::MusicBrainzRecordingId)
            .map(str::to_string),
        pictures: tag.picture_count() as usize,
        replaygain_track_gain: tag.get_string(ItemKey::ReplayGainTrackGain).and_then(hundredths),
        replaygain_track_peak: tag.get_string(ItemKey::ReplayGainTrackPeak).and_then(peak),
        replaygain_album_gain: tag.get_string(ItemKey::ReplayGainAlbumGain).and_then(hundredths),
        replaygain_album_peak: tag.get_string(ItemKey::ReplayGainAlbumPeak).and_then(peak),
        r128_track_gain: tag.get_string(ItemKey::R128TrackGain).and_then(steps),
        r128_album_gain: tag.get_string(ItemKey::R128AlbumGain).and_then(steps),
    }
}

/// An ID3v2 tag read on its own, apart from its file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LooseTag {
    pub tags: Tags,
    /// Its first picture, and the extension it is kept with.
    pub cover: Option<(Vec<u8>, &'static str)>,
}

/// Reads an ID3v2 tag given as bytes, as `read` reads the one in a DSF or a
/// DSDIFF file: for a file whose tag is fetched alone, as a media server's
/// DSD file is, from its end. `None` when the bytes are not a tag.
pub fn read_id3(bytes: Vec<u8>) -> Option<LooseTag> {
    let (tag, extras) = native::open_id3_once(&bytes)?;
    let explicit = tag.get_string(ItemKey::ParentalAdvisory).and_then(advisory);
    let cover = tag.pictures().first().map(|picture| {
        let extension = match picture.mime_type().map(|m| m.as_str()) {
            Some("image/png") => "png",
            _ => "jpg",
        };
        (picture.data().to_vec(), extension)
    });
    Some(LooseTag { tags: tags_of_with_extras(&tag, explicit, &extras), cover })
}

/// The track field's side and place, "A1", read from its text.
pub(crate) fn sided(tag: &lofty::tag::Tag) -> Option<String> {
    track_text(tag).and_then(position).map(|place| place.label)
}

/// The track field's text as the file has it. Vorbis's TRACKNUMBER is kept
/// as written. An ID3 TRCK that is not "n" or "n/total" lofty 0.25 files
/// under the track total: its key map names TRCK twice and the later name,
/// the total, wins.
pub(crate) fn track_text(tag: &lofty::tag::Tag) -> Option<&str> {
    tag.get_string(ItemKey::TrackNumber).or_else(|| {
        (tag.tag_type() == lofty::tag::TagType::Id3v2).then(|| tag.get_string(ItemKey::TrackTotal)).flatten()
    })
}

fn disc_index(value: u32) -> Option<u16> {
    u16::try_from(value).ok().filter(|value| *value > 0)
}

/// A ReplayGain gain in hundredths of a dB.
fn hundredths(text: &str) -> Option<i32> {
    number(text).map(|db| (db * 100.0).round() as i32)
}

/// A ReplayGain peak in millionths of full scale.
fn peak(text: &str) -> Option<u32> {
    number(text).filter(|p| *p >= 0.0).map(|p| (p * 1_000_000.0).round() as u32)
}

/// An Opus gain as its specification writes it: a whole number of 1/256
/// dB steps that fits in 16 bits, "-2283". Anything else is not that tag.
fn steps(text: &str) -> Option<i32> {
    text.trim().parse::<i16>().ok().map(i32::from)
}

/// A ReplayGain value as tags write it: "-7.23 dB", "+1.5 dB", "0.987654".
fn number(text: &str) -> Option<f32> {
    let text = text.trim();
    let text = text.strip_suffix("dB").or_else(|| text.strip_suffix("db")).unwrap_or(text).trim();
    text.trim_start_matches('+').parse().ok().filter(|v: &f32| v.is_finite())
}

/// Writes the embedded cover out to a file, so the interface can show it.
///
/// Written once per source file: the name comes from the path and its
/// modification time, so changing the tags produces a different name and the
/// view is never left holding the old cover.
pub fn extract_artwork(path: &Path, cache_dir: &Path) -> Result<Option<PathBuf>, TagError> {
    let opened = open(path)?;
    let Some(tag) = opened.tag.as_ref() else {
        return Ok(None);
    };
    let Some(cover) = tag.pictures().first() else {
        return Ok(None);
    };
    let extension = match cover.mime_type().map(|m| m.as_str()) {
        Some("image/png") => "png",
        _ => "jpg",
    };
    let label = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = format!("{:x}-{label}.{extension}", path_hash(path));
    std::fs::create_dir_all(cache_dir).map_err(TagError::Open)?;
    let target = cache_dir.join(name);
    if !target.exists() {
        std::fs::write(&target, cover.data()).map_err(TagError::Open)?;
    }
    Ok(Some(target))
}

/// The names a cover goes by when it sits beside the music.
const COVERS: &[&str] = &[
    "cover.jpg", "cover.jpeg", "cover.png", "folder.jpg", "folder.jpeg", "folder.png",
    "front.jpg", "front.png", "album.jpg", "album.png", "Cover.jpg", "Folder.jpg",
];

/// The cover sitting next to the file, if there is one.
pub fn cover_beside(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    for name in COVERS {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    // Any loose image, when there is none with a known name.
    let mut loose: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| matches!(e.to_lowercase().as_str(), "jpg" | "jpeg" | "png"))
                    .unwrap_or(false)
        })
        .collect();
    loose.sort();
    loose.into_iter().next().or_else(|| cover_in_subfolder(dir))
}

/// The folders an album keeps its pictures in, by name, in any case.
const COVER_FOLDERS: &[&str] = &["covers", "cover", "artwork", "art", "scans", "scan", "images"];

/// The cover in a child folder named for pictures, when the album's own
/// folder has none: judged by the same naming rule as a folder's own
/// ([`cover_in`]), so `front.jpg` wins there and a back, a disc or a booklet
/// page never does.
fn cover_in_subfolder(dir: &Path) -> Option<PathBuf> {
    let mut folders: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir() && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| COVER_FOLDERS.contains(&n.to_lowercase().as_str()))
        })
        .collect();
    folders.sort();
    folders.iter().find_map(|folder| cover_in_own(folder))
}

/// The cover in this folder and no other, as QBZ's `folder_artwork_in_dir`
/// finds it: a picture with a cover's name ("cover", "folder", "front",
/// "album", "artwork", "art"), else one whose name holds one of those, else
/// the folder's only picture. It does not look up to the record's folder: a
/// box set whose discs each have a cover of their own showed the box's, or
/// the first disc's, on every one.
pub fn cover_in(dir: &Path) -> Option<PathBuf> {
    cover_in_own(dir).or_else(|| cover_in_subfolder(dir))
}

/// [`cover_in`] without looking into child folders.
fn cover_in_own(dir: &Path) -> Option<PathBuf> {
    const NAMES: &[&str] = &["cover", "folder", "front", "album", "artwork", "art"];
    let mut pictures: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(e.to_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
                })
        })
        .collect();
    pictures.sort();
    let named = |path: &PathBuf| -> u8 {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_lowercase();
        if NAMES.contains(&stem.as_str()) {
            2
        } else if NAMES.iter().any(|name| stem.contains(name)) {
            1
        } else {
            0
        }
    };
    let mut best: Option<(u8, &PathBuf)> = None;
    for picture in &pictures {
        let score = named(picture);
        if score > 0 && best.is_none_or(|(kept, _)| score > kept) {
            best = Some((score, picture));
        }
    }
    best.map(|(_, path)| path.clone()).or_else(|| (pictures.len() == 1).then(|| pictures[0].clone()))
}

/// The cover for a track: the one inside the file, or the one beside it.
///
/// Both, because a library has both kinds and somebody looking at the window
/// does not care which. The scan knew this rule and the player did not, so an
/// album whose cover is a `cover.jpg` in its folder -- which is most of
/// them -- showed its cover in the grid and "no cover" while it played.
pub fn artwork_for(path: &Path, cache_dir: &Path) -> Option<PathBuf> {
    extract_artwork(path, cache_dir).ok().flatten().or_else(|| cover_beside(path))
}

/// A short, stable hash of the path, to name the cache file.
fn path_hash(path: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    h.finish()
}

/// Builds a local-library [`Track`] from a file.
pub fn track_from_file(path: &Path, id: TrackRef) -> Result<Track, TagError> {
    let info = read(path)?;
    let title = info.tags.title.clone().unwrap_or_else(|| {
        path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    });
    let mut track = Track::new(id, title);
    track.duration = info.duration;
    track.track_number = info.tags.track_number;
    track.isrc = info.tags.isrc.clone();
    track.recording_mbid = info.tags.musicbrainz_recording_id.clone();
    track.artists = info
        .tags
        .artists
        .iter()
        .map(|name| chilpa_models::ArtistRef::named(name))
        .collect();
    track.album = info
        .tags
        .album
        .as_ref()
        .map(|title| chilpa_models::AlbumRef::titled(title));
    track.artwork = if info.tags.pictures > 0 {
        ArtworkRef::Embedded { path: path.to_path_buf(), index: 0 }
    } else {
        ArtworkRef::None
    };
    Ok(track)
}

/// An advisory as the stores write it (`ITUNESADVISORY`, MP4's `rtng`):
/// 1 or 4 is explicit, 2 is clean, and 0 or anything else says nothing.
pub fn advisory(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "4" | "explicit" => Some(true),
        "2" | "clean" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cover_beside_the_file_counts_as_the_track_s_cover() {
        // The scan knew this and the player did not: an album whose cover is
        // a cover.jpg in its folder, which is most of them, showed its cover
        // in the grid and "no cover" while it played.
        let dir = std::env::temp_dir().join("chilpa-tags-cover");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let track = dir.join("01.flac");
        std::fs::write(&track, b"not really a flac").unwrap();
        let cache = dir.join("cache");

        assert_eq!(artwork_for(&track, &cache), None, "nothing to find yet");

        // A name nobody uses, to prove the loose-image fallback works.
        let loose = dir.join("scan0001.png");
        std::fs::write(&loose, b"not really a png").unwrap();
        assert_eq!(artwork_for(&track, &cache), Some(loose), "any image beside it");

        // And a known name wins over a loose one.
        let named = dir.join("cover.jpg");
        std::fs::write(&named, b"not really a jpeg").unwrap();
        assert_eq!(artwork_for(&track, &cache), Some(named));

        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    #[test]
    fn a_folder_s_own_cover_goes_by_its_name_or_is_its_only_picture() {
        let dir = std::env::temp_dir().join("chilpa-tags-cover-in");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(cover_in(&dir), None, "nothing there");
        std::fs::write(dir.join("scan0001.png"), b"x").unwrap();
        assert_eq!(cover_in(&dir), Some(dir.join("scan0001.png")), "the only picture");
        std::fs::write(dir.join("back.jpg"), b"x").unwrap();
        assert_eq!(cover_in(&dir), None, "two pictures and neither named");
        std::fs::write(dir.join("Disc 1 front side.jpg"), b"x").unwrap();
        assert_eq!(cover_in(&dir), Some(dir.join("Disc 1 front side.jpg")), "a name that holds one");
        std::fs::write(dir.join("Cover.JPG"), b"x").unwrap();
        assert_eq!(cover_in(&dir), Some(dir.join("Cover.JPG")), "a cover's own name wins");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cover_in_a_covers_folder_is_found_when_the_folder_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path();
        std::fs::write(album.join("x.flac"), b"x").unwrap();
        std::fs::write(album.join("x.cue"), b"x").unwrap();
        assert_eq!(cover_beside(&album.join("x.flac")), None, "no folder, no cover");
        // His layout: front.jpg wins over the other pictures of the folder.
        let covers = album.join("Covers");
        std::fs::create_dir(&covers).unwrap();
        for name in ["back.png", "disc.png", "front-inside1.png", "front-inside2.png", "front.jpg", "front.png"] {
            std::fs::write(covers.join(name), b"x").unwrap();
        }
        assert_eq!(cover_beside(&album.join("x.flac")), Some(covers.join("front.jpg")));
        assert_eq!(cover_in(album), Some(covers.join("front.jpg")), "the scan finds it too");
        // Only back, disc and inside pictures: none is the cover.
        std::fs::remove_file(covers.join("front.jpg")).unwrap();
        std::fs::remove_file(covers.join("front.png")).unwrap();
        assert_ne!(cover_in(album), Some(covers.join("back.png")));
        assert_ne!(cover_in(album), Some(covers.join("disc.png")));
        // The folder's own picture comes first, and other folder names count.
        std::fs::write(album.join("cover.jpg"), b"x").unwrap();
        assert_eq!(cover_beside(&album.join("x.flac")), Some(album.join("cover.jpg")));
        assert_eq!(cover_in(album), Some(album.join("cover.jpg")));
        std::fs::remove_file(album.join("cover.jpg")).unwrap();
        std::fs::remove_dir_all(&covers).unwrap();
        let scans = album.join("SCANS");
        std::fs::create_dir(&scans).unwrap();
        std::fs::write(scans.join("front.jpg"), b"x").unwrap();
        assert_eq!(cover_in(album), Some(scans.join("front.jpg")), "any case");
        let other = tempfile::tempdir().unwrap();
        std::fs::create_dir(other.path().join("Booklet")).unwrap();
        std::fs::write(other.path().join("Booklet").join("front.jpg"), b"x").unwrap();
        assert_eq!(cover_in(other.path()), None, "a folder with another name is not looked into");
    }

    #[test]
    fn disc_evidence_never_wraps_into_a_different_set() {
        assert_eq!(disc_index(0), None);
        assert_eq!(disc_index(65537), None);
        assert_eq!(disc_index(2), Some(2));
        assert_eq!(disc_index(65535), Some(65535));
    }

    #[test]
    fn replaygain_reads_as_tags_write_it() {
        assert_eq!(number("-7.23 dB"), Some(-7.23));
        assert_eq!(number("+1.5 dB"), Some(1.5));
        assert_eq!(number(" 0.987654 "), Some(0.987654));
        assert_eq!(number("loud"), None);
        assert_eq!(number("inf"), None);
    }

    #[test]
    fn opus_gains_are_whole_steps() {
        assert_eq!(steps("-2283"), Some(-2283));
        assert_eq!(steps(" 512 "), Some(512));
        assert_eq!(steps("-8.9 dB"), None);
        assert_eq!(steps(""), None);
        assert_eq!(steps("-2283000"), None, "a gain written at another scale is not one");
    }

    #[test]
    fn a_gain_is_opus_own_first_then_replaygain() {
        let tags = Tags {
            replaygain_track_gain: Some(-723),
            replaygain_track_peak: Some(987_654),
            r128_album_gain: Some(-2283),
            ..Tags::default()
        };
        let track = tags.track_gain().unwrap();
        assert_eq!((track.db, track.reference, track.peak), (-7.23, REPLAYGAIN_REFERENCE, Some(0.987654)));
        assert!((track.lufs() - -10.77).abs() < 0.001);
        let album = tags.album_gain().unwrap();
        assert_eq!((album.db, album.reference, album.peak), (-2283.0 / 256.0, R128_REFERENCE, None));
        let both = Tags { r128_track_gain: Some(0), ..tags };
        assert_eq!(both.track_gain().map(|gain| (gain.lufs(), gain.peak)), Some((-23.0, None)), "the Opus tag wins in the same file, without the ReplayGain peak");
        assert_eq!(Tags::default().track_gain(), None);
    }

    #[test]
    fn an_advisory_is_explicit_clean_or_silent() {
        assert_eq!(advisory("1"), Some(true));
        assert_eq!(advisory(" 4 "), Some(true));
        assert_eq!(advisory("Explicit"), Some(true));
        assert_eq!(advisory("2"), Some(false));
        assert_eq!(advisory("0"), None);
        assert_eq!(advisory(""), None);
    }

    #[test]
    fn the_year_comes_from_the_date_without_truncating_it() {
        let tags = Tags { date: Some("2019-03-15".into()), ..Tags::default() };
        assert_eq!(tags.year(), Some(2019));
        assert_eq!(tags.date.as_deref(), Some("2019-03-15"), "the date is kept whole");
    }

    #[test]
    fn several_artists_show_on_one_line_without_getting_lost() {
        let tags = Tags { artists: vec!["One".into(), "Two".into()], ..Tags::default() };
        assert_eq!(tags.artist_line(), "One, Two");
        assert_eq!(tags.artists.len(), 2, "they are still two, not one string");
    }

    #[test]
    fn the_names_a_credit_is_made_of_are_read_apart_from_it() {
        let mut tag = lofty::tag::Tag::new(lofty::tag::TagType::VorbisComments);
        let text = |key: ItemKey, value: &str| lofty::tag::TagItem::new(key, lofty::tag::ItemValue::Text(value.into()));
        assert!(tag.push(text(ItemKey::TrackArtist, "One feat. Two")));
        for name in ["One", " Two ", ""] {
            tag.push(text(ItemKey::TrackArtists, name));
        }
        let tags = tags_of(&tag, None);
        assert_eq!(tags.artists, ["One feat. Two"], "the credit is what the artist field says");
        assert_eq!(tags.artist_names, ["One", "Two"]);
    }

    #[test]
    fn the_cover_name_changes_when_the_file_changes() {
        // Two different paths must never share a cache file.
        assert_ne!(path_hash(Path::new("/a.flac")), path_hash(Path::new("/b.flac")));
        assert_eq!(path_hash(Path::new("/a.flac")), path_hash(Path::new("/a.flac")));
    }

    #[test]
    fn a_file_that_does_not_exist_is_reported() {
        assert!(read(Path::new("/does/not/exist.flac")).is_err());
    }

    #[test]
    fn content_group_fills_work_only_when_a_movement_tag_is_present() {
        use lofty::tag::{Tag, TagType};
        let mut without_movement = Tag::new(TagType::Id3v2);
        without_movement.insert_text(ItemKey::ContentGroup, "Workout Mix".into());
        assert_eq!(tags_of(&without_movement, None).work, None);

        let mut with_movement = Tag::new(TagType::Id3v2);
        with_movement.insert_text(ItemKey::ContentGroup, "Symphony No. 5".into());
        with_movement.insert_text(ItemKey::Movement, "Allegro con brio".into());
        assert_eq!(tags_of(&with_movement, None).work.as_deref(), Some("Symphony No. 5"));

        let mut explicit_work = Tag::new(TagType::Id3v2);
        explicit_work.insert_text(ItemKey::Work, "Symphony No. 5, Op. 67".into());
        explicit_work.insert_text(ItemKey::ContentGroup, "Symphony No. 5".into());
        explicit_work.insert_text(ItemKey::MovementNumber, "1".into());
        assert_eq!(tags_of(&explicit_work, None).work.as_deref(), Some("Symphony No. 5, Op. 67"));
    }

    #[test]
    fn artist_sort_tags_are_read_from_each_container_s_own_keys() {
        use lofty::id3::v2::{Frame, FrameId, Id3v2Tag, TextInformationFrame};
        use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst};
        use lofty::ogg::tag::VorbisComments;
        use lofty::tag::Tag;
        use lofty::TextEncoding;

        // Each layer as a file keeps it, turned into the generic tag the way
        // `read` gets it from lofty.
        let mut vorbis = VorbisComments::default();
        vorbis.push("artistsort".into(), " Bowie, David ".into());
        vorbis.push("ALBUMARTISTSORT".into(), "Beatles, The".into());
        let mut id3 = Id3v2Tag::new();
        id3.insert(Frame::Text(TextInformationFrame::new(FrameId::Valid("TSOP".into()), TextEncoding::UTF8, "Bowie, David")));
        id3.insert(Frame::Text(TextInformationFrame::new(FrameId::Valid("TSO2".into()), TextEncoding::UTF8, "Beatles, The")));
        let mut ilst = Ilst::new();
        ilst.insert(Atom::new(AtomIdent::Fourcc(*b"soar"), AtomData::UTF8("Bowie, David".into())));
        ilst.insert(Atom::new(AtomIdent::Fourcc(*b"soaa"), AtomData::UTF8("Beatles, The".into())));
        for (layer, tag) in [("vorbis", Tag::from(vorbis)), ("id3v2", Tag::from(id3)), ("mp4", Tag::from(ilst))] {
            let parsed = tags_of(&tag, None);
            assert_eq!(parsed.artist_sort.as_deref(), Some("Bowie, David"), "{layer}");
            assert_eq!(parsed.album_artist_sort.as_deref(), Some("Beatles, The"), "{layer}");
        }

        let mut blank = VorbisComments::default();
        blank.push("ARTISTSORT".into(), "   ".into());
        let parsed = tags_of(&Tag::from(blank), None);
        assert_eq!((parsed.artist_sort, parsed.album_artist_sort), (None, None), "a blank sort tag is no sort tag");
    }

    /// A file the system will not hand over is not a file that is not audio:
    /// the error keeps the system's word for it. A folder where the file was
    /// is refused on every system (`EISDIR` on Linux and macOS, access
    /// denied on Windows).
    #[test]
    fn an_io_error_keeps_its_kind() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("01.flac");
        std::fs::create_dir(&folder).unwrap();
        for result in [tags_only(&folder).map(|_| ()), read(&folder).map(|_| ())] {
            let error = result.expect_err("a folder has no tags");
            assert!(matches!(error, TagError::Open(_)), "{error:?}");
            assert!(error.is_io(), "{error:?}");
        }
        let cut = dir.path().join("02.flac");
        std::fs::write(&cut, b"fLaC\0\0\0\x22").unwrap();
        let error = tags_only(&cut).expect_err("a file cut short has no tags");
        assert!(!error.is_io(), "a file cut short was read: {error:?}");
        let text = dir.path().join("03.flac");
        std::fs::write(&text, b"not audio at all").unwrap();
        let error = tags_only(&text).expect_err("text has no tags");
        assert!(!error.is_io(), "{error:?}");
    }
}
