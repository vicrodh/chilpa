//! Writing what changed into a copy of each file, and moving the copies in.
//!
//! Nothing is written over an original. Each file is copied beside itself,
//! the copy is written and read back, and only when every copy of the
//! record says what it should are they moved over their originals. A
//! failure before that leaves every original as it was.

use super::inspect::{inspect, Refusal};
use super::native;
use super::read::{of_tag_with_extras, Snapshot};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::id3::v2::{Frame, FrameId, Id3v2Tag, TextInformationFrame};
use lofty::TextEncoding;
use lofty::ogg::OggPictureStorage;
use lofty::picture::{MimeType, Picture, PictureInformation, PictureType};
use lofty::prelude::ItemKey;
use lofty::probe::Probe;
use lofty::tag::items::Timestamp;
use lofty::tag::{Accessor, ItemValue, Tag, TagExt, TagItem, TagType};
use std::path::{Path, PathBuf};

/// What to do with one field of one file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Change<T> {
    Keep,
    Set(T),
    Clear,
}

impl<T> Change<T> {
    pub fn is_keep(&self) -> bool {
        matches!(self, Change::Keep)
    }
}

/// Which ID3 a file whose canonical tag is ID3v2 is written as.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Id3Version {
    #[default]
    V24,
    /// For players that do not read 2.4.
    V23,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Options {
    pub id3: Id3Version,
    /// Writes the same changes into the other writable layers a file already
    /// carries. ID3v1 is never one of them: thirty bytes of Latin-1 would
    /// cut a title short without saying so.
    pub secondary_layers: bool,
}

/// A front cover, already checked by whoever hands it in.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Cover {
    pub bytes: Vec<u8>,
    /// "image/jpeg" or "image/png".
    pub mime: &'static str,
}

/// Every change to one file. A field left at `Keep` is not touched.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FileChanges {
    pub path: PathBuf,
    pub title: Change<String>,
    pub artist_credit: Change<String>,
    pub artists: Change<Vec<String>>,
    pub album: Change<String>,
    pub album_artist: Change<String>,
    pub album_artists: Change<Vec<String>>,
    pub compilation: Change<bool>,
    pub explicit: Change<bool>,
    pub date: Change<String>,
    pub genres: Change<Vec<String>>,
    pub catalog_number: Change<String>,
    pub label: Change<String>,
    pub track_number: Change<u32>,
    pub disc_number: Change<u32>,
    pub track_total: Change<u32>,
    pub disc_total: Change<u32>,
    pub disc_subtitle: Change<String>,
    pub work: Change<String>,
    pub section: Change<String>,
    pub movement: Change<String>,
    pub movement_number: Change<u32>,
    pub movement_total: Change<u32>,
    pub work_type: Change<String>,
    pub opus: Change<String>,
    pub composers: Change<Vec<String>>,
    pub composer_sort: Change<Vec<String>>,
    pub musicbrainz_composer_ids: Change<Vec<String>>,
    pub musicbrainz_work_id: Change<String>,
    pub musicbrainz_recording_work_id: Change<String>,
    pub album_composers: Change<Vec<String>>,
    pub lyricists: Change<Vec<String>>,
    pub arrangers: Change<Vec<String>>,
    pub conductors: Change<Vec<String>>,
    pub orchestras: Change<Vec<String>>,
    pub ensembles: Change<Vec<String>>,
    pub choirs: Change<Vec<String>>,
    pub performers: Change<Vec<String>>,
    pub musicbrainz_release_id: Change<String>,
    pub musicbrainz_release_group_id: Change<String>,
    pub musicbrainz_album_artist_ids: Change<Vec<String>>,
    pub musicbrainz_recording_id: Change<String>,
    pub musicbrainz_track_id: Change<String>,
    pub musicbrainz_artist_ids: Change<Vec<String>>,
    pub replaygain_track_gain: Change<String>,
    pub replaygain_track_peak: Change<String>,
    pub replaygain_album_gain: Change<String>,
    pub replaygain_album_peak: Change<String>,
    pub cover: Change<Cover>,
}

/// The fields that hold one text, by the name the editor gives them and the
/// key they are written under. Title, album and artist are not here: they
/// go through the tag's own accessors.
const TEXTS: [(&str, ItemKey); 13] = [
    ("album_artist", ItemKey::AlbumArtist),
    ("catalog_number", ItemKey::CatalogNumber),
    ("label", ItemKey::Label),
    ("disc_subtitle", ItemKey::SetSubtitle),
    ("work", ItemKey::Work),
    ("musicbrainz_release_id", ItemKey::MusicBrainzReleaseId),
    ("musicbrainz_release_group_id", ItemKey::MusicBrainzReleaseGroupId),
    ("musicbrainz_recording_id", ItemKey::MusicBrainzRecordingId),
    ("musicbrainz_track_id", ItemKey::MusicBrainzTrackId),
    ("replaygain_track_gain", ItemKey::ReplayGainTrackGain),
    ("replaygain_track_peak", ItemKey::ReplayGainTrackPeak),
    ("replaygain_album_gain", ItemKey::ReplayGainAlbumGain),
    ("replaygain_album_peak", ItemKey::ReplayGainAlbumPeak),
];

/// The fields that hold several.
const LISTS: [(&str, ItemKey); 7] = [
    ("artists", ItemKey::TrackArtists),
    ("album_artists", ItemKey::AlbumArtists),
    ("genres", ItemKey::Genre),
    ("composers", ItemKey::Composer),
    ("performers", ItemKey::Performer),
    ("musicbrainz_album_artist_ids", ItemKey::MusicBrainzReleaseArtistId),
    ("musicbrainz_artist_ids", ItemKey::MusicBrainzArtistId),
];

/// The fields every tag that can be written has a place for.
const ALWAYS: [&str; 7] = ["title", "artist_credit", "album", "date", "track_number", "disc_number", "cover"];

impl FileChanges {
    /// Every field at `Keep`.
    pub fn none(path: PathBuf) -> Self {
        Self {
            path,
            title: Change::Keep,
            artist_credit: Change::Keep,
            artists: Change::Keep,
            album: Change::Keep,
            album_artist: Change::Keep,
            album_artists: Change::Keep,
            compilation: Change::Keep,
            explicit: Change::Keep,
            date: Change::Keep,
            genres: Change::Keep,
            catalog_number: Change::Keep,
            label: Change::Keep,
            track_number: Change::Keep,
            disc_number: Change::Keep,
            track_total: Change::Keep,
            disc_total: Change::Keep,
            disc_subtitle: Change::Keep,
            work: Change::Keep,
            section: Change::Keep,
            movement: Change::Keep,
            movement_number: Change::Keep,
            movement_total: Change::Keep,
            work_type: Change::Keep,
            opus: Change::Keep,
            composers: Change::Keep,
            composer_sort: Change::Keep,
            musicbrainz_composer_ids: Change::Keep,
            musicbrainz_work_id: Change::Keep,
            musicbrainz_recording_work_id: Change::Keep,
            album_composers: Change::Keep,
            lyricists: Change::Keep,
            arrangers: Change::Keep,
            conductors: Change::Keep,
            orchestras: Change::Keep,
            ensembles: Change::Keep,
            choirs: Change::Keep,
            performers: Change::Keep,
            musicbrainz_release_id: Change::Keep,
            musicbrainz_release_group_id: Change::Keep,
            musicbrainz_album_artist_ids: Change::Keep,
            musicbrainz_recording_id: Change::Keep,
            musicbrainz_track_id: Change::Keep,
            musicbrainz_artist_ids: Change::Keep,
            replaygain_track_gain: Change::Keep,
            replaygain_track_peak: Change::Keep,
            replaygain_album_gain: Change::Keep,
            replaygain_album_peak: Change::Keep,
            cover: Change::Keep,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.title.is_keep()
            && self.artist_credit.is_keep()
            && self.album.is_keep()
            && self.date.is_keep()
            && self.compilation.is_keep()
            && self.explicit.is_keep()
            && self.track_number.is_keep()
            && self.disc_number.is_keep()
            && self.track_total.is_keep()
            && self.disc_total.is_keep()
            && self.cover.is_keep()
            && !native::has_changes(self)
            && TEXTS.iter().all(|(name, _)| self.text(name).is_keep())
            && LISTS.iter().all(|(name, _)| self.list(name).is_keep())
    }

    /// The change to one of `TEXTS`.
    fn text(&self, name: &str) -> &Change<String> {
        match name {
            "album_artist" => &self.album_artist,
            "catalog_number" => &self.catalog_number,
            "label" => &self.label,
            "disc_subtitle" => &self.disc_subtitle,
            "work" => &self.work,
            "musicbrainz_release_id" => &self.musicbrainz_release_id,
            "musicbrainz_release_group_id" => &self.musicbrainz_release_group_id,
            "musicbrainz_recording_id" => &self.musicbrainz_recording_id,
            "replaygain_track_gain" => &self.replaygain_track_gain,
            "replaygain_track_peak" => &self.replaygain_track_peak,
            "replaygain_album_gain" => &self.replaygain_album_gain,
            "replaygain_album_peak" => &self.replaygain_album_peak,
            _ => &self.musicbrainz_track_id,
        }
    }

    /// The change to one of `LISTS`.
    fn list(&self, name: &str) -> &Change<Vec<String>> {
        match name {
            "artists" => &self.artists,
            "album_artists" => &self.album_artists,
            "genres" => &self.genres,
            "composers" => &self.composers,
            "performers" => &self.performers,
            "musicbrainz_album_artist_ids" => &self.musicbrainz_album_artist_ids,
            _ => &self.musicbrainz_artist_ids,
        }
    }
}

#[derive(Debug)]
pub enum WriteError {
    Refused { path: PathBuf, why: Refusal },
    Copy { path: PathBuf, error: std::io::Error },
    Write { path: PathBuf, reason: String },
    /// Written, read back, and it does not say what was asked.
    Verify { path: PathBuf, field: &'static str },
    /// The audio came out different: duration, rate, depth or channels.
    Audio { path: PathBuf },
    /// The canonical tag has no place for that field.
    NoPlace { path: PathBuf, field: &'static str },
    /// A copy could not be moved over its original. `replaced` are the
    /// originals that already were.
    Replace { path: PathBuf, error: std::io::Error, replaced: Vec<PathBuf> },
}

/// Copies written and checked, waiting beside their originals.
pub struct Staged {
    /// The copy, the file it replaces -- a link's target, not the link --
    /// and the path it was asked for by, in the order they came.
    pairs: Vec<(PathBuf, PathBuf, PathBuf)>,
    _leases: Vec<super::WriteLease>,
}

impl Staged {
    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Moves every copy over its original, in the order given to `stage`.
    /// Returns the originals replaced.
    pub fn commit(mut self) -> Result<Vec<PathBuf>, WriteError> {
        let mut replaced = Vec::with_capacity(self.pairs.len());
        while !self.pairs.is_empty() {
            let (copy, target, original) = self.pairs.remove(0);
            if let Err(error) = std::fs::rename(&copy, &target) {
                let _ = std::fs::remove_file(&copy);
                // The copies still waiting go when `self` is dropped.
                return Err(WriteError::Replace { path: original, error, replaced });
            }
            replaced.push(original);
        }
        Ok(replaced)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        for (copy, _, _) in &self.pairs {
            let _ = std::fs::remove_file(copy);
        }
    }
}

/// Where a file's copy waits: beside it, under a name that is not audio, so
/// a scan that finds one left behind does not take it for a track.
///
/// Built from the name as the system has it, not as text: two names that
/// are not valid UTF-8 would otherwise come out as the same copy.
fn copy_path(original: &Path) -> std::io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let mut name = std::ffi::OsString::from(".");
        name.push(original.file_name().unwrap_or_default());
        name.push(format!(".{}-{}.chilpa-tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let path = original.with_file_name(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

/// A copy is named for what it is and not for what it holds, so its kind is
/// read from its bytes.
fn read_copy(path: &Path) -> Result<TaggedFile, String> {
    Probe::open(path)
        .map_err(|e| e.to_string())?
        .guess_file_type()
        .map_err(|e| e.to_string())?
        .read()
        .map_err(|e| e.to_string())
}

/// What the audio is, as far as a tag write could get it wrong.
fn sound(file: &TaggedFile) -> (u128, Option<u32>, Option<u8>, Option<u8>) {
    let p = file.properties();
    (p.duration().as_millis(), p.sample_rate(), p.bit_depth(), p.channels())
}

/// A picture as the length and hash of its bytes: enough to tell whether it
/// is still there without holding a second copy of every cover.
fn fingerprint(data: &[u8]) -> (usize, u64) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    (data.len(), hasher.finish())
}

fn fingerprints(tag: Option<&Tag>) -> Vec<(usize, u64)> {
    tag.map(|tag| tag.pictures().iter().map(|picture| fingerprint(picture.data())).collect()).unwrap_or_default()
}

/// The pictures a write must leave in the file: every one when the cover is
/// left alone; when it is set or cleared, all but the front covers, and the
/// new cover. `put_cover` keeps the others, and so does clearing.
///
/// MP4 has no picture types: lofty reads and writes every picture there as
/// `Other` (lofty `mp4/ilst/read.rs:412-413`, `mp4/ilst/mod.rs:910-913`).
/// The first is the cover, as most players take it: a set cover takes its
/// place and the others stay in their order, and clearing takes every one,
/// or the next would show as the cover. For MP4 the list is in the order
/// the file must hold them.
fn kept_pictures(tag: Option<&Tag>, cover: &Change<Cover>) -> Vec<(usize, u64)> {
    let Some(tag) = tag else {
        return match cover {
            Change::Set(new) => vec![fingerprint(&new.bytes)],
            _ => Vec::new(),
        };
    };
    if tag.tag_type() == TagType::Mp4Ilst {
        let mut kept = fingerprints(Some(tag));
        match cover {
            Change::Keep => {},
            Change::Set(new) => match kept.first_mut() {
                Some(first) => *first = fingerprint(&new.bytes),
                None => kept.push(fingerprint(&new.bytes)),
            },
            Change::Clear => kept.clear(),
        }
        return kept;
    }
    let mut kept: Vec<(usize, u64)> = tag
        .pictures()
        .iter()
        .filter(|picture| cover.is_keep() || picture.pic_type() != PictureType::CoverFront)
        .map(|picture| fingerprint(picture.data()))
        .collect();
    if let Change::Set(new) = cover {
        kept.push(fingerprint(&new.bytes));
    }
    kept
}

/// Whether a picture of `kept` is missing from `now`. A picture there twice
/// must be there twice after.
fn lost_picture(kept: &[(usize, u64)], now: &[(usize, u64)]) -> bool {
    kept.iter().any(|picture| {
        kept.iter().filter(|other| *other == picture).count() > now.iter().filter(|other| *other == picture).count()
    })
}

/// The same audio. The length is given a tenth of a second: where a format
/// has no count of samples it is worked out from the file's size, which a
/// tag changes.
fn same_sound(a: (u128, Option<u32>, Option<u8>, Option<u8>), b: (u128, Option<u32>, Option<u8>, Option<u8>)) -> bool {
    a.0.abs_diff(b.0) <= 100 && a.1 == b.1 && a.2 == b.2 && a.3 == b.3
}

/// A date as the editor hands it in: `1984`, `1984-09`, `1984-09-03`.
fn timestamp(date: &str) -> Option<Timestamp> {
    let mut parts = date.split('-');
    let year: u16 = parts.next()?.parse().ok()?;
    let month = match parts.next() {
        Some(m) => Some(m.parse::<u8>().ok()?),
        None => None,
    };
    let day = match parts.next() {
        Some(d) => Some(d.parse::<u8>().ok()?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some(Timestamp { year, month, day, ..Timestamp::default() })
}

/// The new front cover goes first. A reader that shows the first picture
/// it finds, and there are many, shows this one. In MP4 it takes the first
/// picture's place and the others stay (`kept_pictures`); elsewhere it
/// replaces every front cover.
fn put_cover(tag: &mut Tag, cover: &Cover) {
    let kind = if cover.mime == "image/png" { MimeType::Png } else { MimeType::Jpeg };
    let new = Picture::unchecked(cover.bytes.clone()).pic_type(PictureType::CoverFront).mime_type(kind).build();
    if tag.tag_type() == TagType::Mp4Ilst {
        // Pushed when there is no picture (lofty `tag/mod.rs:622-628`).
        tag.set_picture(0, new);
        return;
    }
    let others: Vec<Picture> = tag.pictures().iter().filter(|p| p.pic_type() != PictureType::CoverFront).cloned().collect();
    while tag.picture_count() > 0 {
        tag.remove_picture(0);
    }
    tag.push_picture(new);
    for other in others {
        tag.push_picture(other);
    }
}

/// Lays the changes over one tag.
///
/// `strict` is for the canonical tag: a field it has no place for stops the
/// write and is named. Another layer takes what it can and skips the rest.
fn apply(tag: &mut Tag, changes: &FileChanges, strict: bool) -> Result<(), &'static str> {
    match &changes.title {
        Change::Keep => {}
        Change::Set(v) => tag.set_title(v.clone()),
        Change::Clear => tag.remove_title(),
    }
    match &changes.album {
        Change::Keep => {}
        Change::Set(v) => tag.set_album(v.clone()),
        Change::Clear => tag.remove_album(),
    }
    // A sort tag says where the name it was written for files: a new name
    // takes it out, or the library would file the new name under the old
    // one. lofty reads ARTISTSORT/ALBUMARTISTSORT, TSOP/TSO2 and soar/soaa
    // under these keys (lofty 0.25.4 src/tag/item.rs:110-112, 182-184,
    // 282-284, 394-396), so one removal covers every container; the Vorbis
    // comments put back after the save keep only the keys lofty does not
    // map (src/ogg/tag.rs:538-585), so it stays out.
    let renamed = |before: Option<&str>, after: &Change<String>| match after {
        Change::Keep => false,
        Change::Set(name) => !before.unwrap_or_default().trim().eq_ignore_ascii_case(name.trim()),
        Change::Clear => before.is_some_and(|name| !name.trim().is_empty()),
    };
    if renamed(tag.artist().as_deref(), &changes.artist_credit) {
        tag.remove_key(ItemKey::TrackArtistSortOrder);
    }
    if renamed(tag.get_string(ItemKey::AlbumArtist), &changes.album_artist) {
        tag.remove_key(ItemKey::AlbumArtistSortOrder);
    }
    match &changes.artist_credit {
        Change::Keep => {}
        // One value: the credit as it is shown. The names that make it up
        // are `artists`.
        Change::Set(v) => {
            tag.remove_key(ItemKey::TrackArtist);
            tag.set_artist(v.clone());
        }
        Change::Clear => tag.remove_key(ItemKey::TrackArtist),
    }
    for (name, key) in TEXTS {
        match changes.text(name) {
            Change::Keep => {}
            Change::Set(v) => {
                if !tag.insert_text(key, v.clone()) && strict {
                    return Err(name);
                }
            }
            Change::Clear => tag.remove_key(key),
        }
    }
    for (name, key) in LISTS {
        match changes.list(name) {
            Change::Keep => {}
            Change::Set(values) => {
                tag.remove_key(key);
                for v in values {
                    if !tag.push(TagItem::new(key, ItemValue::Text(v.clone()))) && strict {
                        return Err(name);
                    }
                }
            }
            Change::Clear => tag.remove_key(key),
        }
    }
    match &changes.compilation {
        Change::Keep => {}
        Change::Set(true) => {
            if !tag.insert_text(ItemKey::FlagCompilation, "1".to_string()) && strict {
                return Err("compilation");
            }
        }
        // A record that is not a compilation says nothing about it.
        Change::Set(false) | Change::Clear => tag.remove_key(ItemKey::FlagCompilation),
    }
    if tag.tag_type() != TagType::VorbisComments {
        match &changes.explicit {
            Change::Keep => {}
            Change::Set(value) => {
                if !tag.insert_text(ItemKey::ParentalAdvisory, if *value { "1" } else { "2" }.into()) && strict {
                    return Err("explicit");
                }
            }
            Change::Clear => tag.remove_key(ItemKey::ParentalAdvisory),
        }
    }
    match &changes.date {
        Change::Keep => {}
        Change::Set(v) => match timestamp(v) {
            Some(stamp) => tag.set_date(stamp),
            None if strict => return Err("date"),
            None => {}
        },
        Change::Clear => tag.remove_date(),
    }
    match changes.track_number {
        Change::Keep => {}
        Change::Set(n) => tag.set_track(n),
        Change::Clear => tag.remove_track(),
    }
    match changes.disc_number {
        Change::Keep => {}
        Change::Set(n) => tag.set_disk(n),
        Change::Clear => tag.remove_disk(),
    }
    for (name,key,change) in [("track_total",ItemKey::TrackTotal,&changes.track_total),("disc_total",ItemKey::DiscTotal,&changes.disc_total)] {
        if strict && !change.is_keep() && key.map_key(tag.tag_type()).is_none() { return Err(name); }
    }
    match changes.track_total {
        Change::Keep => {}, Change::Set(number) => tag.set_track_total(number), Change::Clear => tag.remove_track_total(),
    }
    match changes.disc_total {
        Change::Keep => {}, Change::Set(number) => tag.set_disk_total(number), Change::Clear => tag.remove_disk_total(),
    }
    match &changes.cover {
        Change::Keep => {}
        Change::Set(cover) => put_cover(tag, cover),
        Change::Clear if tag.tag_type() == TagType::Mp4Ilst => {
            while tag.picture_count() > 0 {
                tag.remove_picture(0);
            }
        },
        Change::Clear => tag.remove_picture_type(PictureType::CoverFront),
    }
    Ok(())
}

/// What one of `TEXTS` reads as.
fn said_text<'a>(said: &'a Snapshot, name: &str) -> Option<&'a str> {
    match name {
        "album_artist" => said.album_artist.as_deref(),
        "catalog_number" => said.catalog_number.as_deref(),
        "label" => said.label.as_deref(),
        "disc_subtitle" => said.disc_subtitle.as_deref(),
        "work" => said.work.as_deref(),
        "musicbrainz_release_id" => said.musicbrainz_release_id.as_deref(),
        "musicbrainz_release_group_id" => said.musicbrainz_release_group_id.as_deref(),
        "musicbrainz_recording_id" => said.musicbrainz_recording_id.as_deref(),
        "replaygain_track_gain" => said.replaygain_track_gain.as_deref(),
        "replaygain_track_peak" => said.replaygain_track_peak.as_deref(),
        "replaygain_album_gain" => said.replaygain_album_gain.as_deref(),
        "replaygain_album_peak" => said.replaygain_album_peak.as_deref(),
        _ => said.musicbrainz_track_id.as_deref(),
    }
}

/// What one of `LISTS` reads as.
fn said_list<'a>(said: &'a Snapshot, name: &str) -> &'a [String] {
    match name {
        "artists" => &said.artists,
        "album_artists" => &said.album_artists,
        "genres" => &said.genres,
        "composers" => &said.composers,
        "performers" => &said.performers,
        "musicbrainz_album_artist_ids" => &said.musicbrainz_album_artist_ids,
        _ => &said.musicbrainz_artist_ids,
    }
}

/// What the copy says now against what it was told to say. Only the fields
/// that were changed are looked at. `Err` names the first that differs.
/// A set cover is the first picture; in MP4 a cleared one leaves none. The
/// pictures beside it are checked by `one`.
/// ID3 files its arrangers by role and reads the role "arranger" first, so
/// there the names are checked and their order is not.
fn verify(said: &Snapshot, first_picture: Option<&[u8]>, changes: &FileChanges, kind: TagType) -> Result<(), &'static str> {
    let text = |change: &Change<String>, now: Option<&str>| match change {
        Change::Keep => true,
        Change::Set(v) => now == Some(v.as_str()),
        Change::Clear => now.is_none(),
    };
    let number = |change: Change<u32>, now: Option<u32>| match change {
        Change::Keep => true,
        Change::Set(n) => now == Some(n),
        Change::Clear => now.is_none(),
    };
    if !text(&changes.title, said.title.as_deref()) {
        return Err("title");
    }
    if !text(&changes.album, said.album.as_deref()) {
        return Err("album");
    }
    let credit = match &changes.artist_credit {
        Change::Keep => true,
        Change::Set(v) => said.artist_credit.len() == 1 && said.artist_credit[0] == *v,
        Change::Clear => said.artist_credit.is_empty(),
    };
    if !credit {
        return Err("artist_credit");
    }
    for (name, _) in TEXTS {
        if !text(changes.text(name), said_text(said, name)) {
            return Err(name);
        }
    }
    for (name, _) in LISTS {
        let same = match changes.list(name) {
            Change::Keep => true,
            Change::Set(values) => said_list(said, name) == values.as_slice(),
            Change::Clear => said_list(said, name).is_empty(),
        };
        if !same {
            return Err(name);
        }
    }
    let compilation = match changes.compilation {
        Change::Keep => true,
        Change::Set(true) => said.compilation == Some(true),
        Change::Set(false) | Change::Clear => said.compilation.is_none(),
    };
    if !compilation {
        return Err("compilation");
    }
    let explicit = match changes.explicit {
        Change::Keep => true,
        Change::Set(value) => said.explicit == Some(value),
        Change::Clear => said.explicit.is_none(),
    };
    if !explicit { return Err("explicit"); }
    if !text(&changes.date, said.date.as_deref()) {
        return Err("date");
    }
    if !number(changes.track_total.clone(),said.track_total) { return Err("track_total"); }
    if !number(changes.disc_total.clone(),said.disc_total) { return Err("disc_total"); }
    if !number(changes.track_number.clone(), said.track_number) {
        return Err("track_number");
    }
    if !number(changes.disc_number.clone(), said.disc_number) {
        return Err("disc_number");
    }
    for (field, change, now) in [
        ("section", &changes.section, said.section.as_deref()),
        ("movement", &changes.movement, said.movement.as_deref()),
        ("work_type", &changes.work_type, said.work_type.as_deref()),
        ("opus", &changes.opus, said.opus.as_deref()),
        ("musicbrainz_work_id", &changes.musicbrainz_work_id, said.musicbrainz_work_id.as_deref()),
        ("musicbrainz_recording_work_id", &changes.musicbrainz_recording_work_id, said.musicbrainz_recording_work_id.as_deref()),
    ] {
        if !text(change, now) {
            return Err(field);
        }
    }
    if !number(changes.movement_number.clone(), said.movement_number) {
        return Err("movement_number");
    }
    if !number(changes.movement_total.clone(), said.movement_total) {
        return Err("movement_total");
    }
    for (field, change, now) in [
        ("composer_sort", &changes.composer_sort, said.composer_sort.as_slice()),
        ("musicbrainz_composer_ids", &changes.musicbrainz_composer_ids, said.musicbrainz_composer_ids.as_slice()),
        ("album_composers", &changes.album_composers, said.album_composers.as_slice()),
        ("lyricists", &changes.lyricists, said.lyricists.as_slice()),
        ("arrangers", &changes.arrangers, said.arrangers.as_slice()),
        ("conductors", &changes.conductors, said.conductors.as_slice()),
        ("orchestras", &changes.orchestras, said.orchestras.as_slice()),
        ("ensembles", &changes.ensembles, said.ensembles.as_slice()),
        ("choirs", &changes.choirs, said.choirs.as_slice()),
    ] {
        let same = match change {
            Change::Keep => true,
            Change::Set(values) if field == "arrangers" && kind == TagType::Id3v2 => same_names(now, values),
            Change::Set(values) => now == values.as_slice(),
            Change::Clear => now.is_empty(),
        };
        if !same {
            return Err(field);
        }
    }
    let cover = match &changes.cover {
        Change::Keep => true,
        Change::Set(c) => first_picture == Some(c.bytes.as_slice()),
        Change::Clear if kind == TagType::Mp4Ilst => said.pictures == 0,
        Change::Clear => !said.front_cover,
    };
    if !cover {
        return Err("cover");
    }
    Ok(())
}

/// Whether both lists hold the same names, each as many times.
fn same_names(a: &[String], b: &[String]) -> bool {
    let sorted = |names: &[String]| {
        let mut names = names.to_vec();
        names.sort();
        names
    };
    sorted(a) == sorted(b)
}

/// One file: copied, written, read back.
fn one(changes: &FileChanges, copy: &Path, options: Options) -> Result<(), WriteError> {
    let path = &changes.path;
    let failed = |reason: String| WriteError::Write { path: path.clone(), reason };

    std::fs::copy(path, copy).map_err(|error| WriteError::Copy { path: path.clone(), error })?;

    let (audio, covers) = {
        let before = lofty::read_from_path(path).map_err(|e| failed(e.to_string()))?;
        let tag = before.tag(before.primary_tag_type()).or_else(|| before.first_tag());
        (sound(&before), kept_pictures(tag, &changes.cover))
    };
    // A native writer rewrites the movement as one, so the parts of it left
    // alone are checked against what the file said before.
    let movement_changed = !changes.movement.is_keep() || !changes.movement_number.is_keep() || !changes.movement_total.is_keep();
    let movement_before = if movement_changed { Some(super::read::snapshot(path).map_err(|e| failed(e.to_string()))?) } else { None };

    let mut file = read_copy(copy).map_err(&failed)?;
    let primary = file.primary_tag_type();
    let native_comments = if primary == TagType::VorbisComments { Some(super::advisory::comments(copy).map_err(&failed)?) } else { None };
    let previous_movement_index = if primary == TagType::Id3v2 {
        let before = crate::native::open_once(copy, false, false).map(|(_, extras)| extras).unwrap_or_default();
        match (before.movement_index(), before.movement_total) {
            (Some(n), Some(t)) => Some(format!("{n}/{t}")),
            (Some(n), None) => Some(n.to_string()),
            (None, Some(t)) => Some(format!("0/{t}")),
            (None, None) => None,
        }
    } else {
        None
    };
    if file.tag(primary).is_none() {
        // A file whose only tag is of another kind is read through that one.
        // The canonical tag starts as its copy, or what was not changed
        // would stop being said the moment the canonical one exists.
        let mut born = file.first_tag().cloned().unwrap_or_else(|| Tag::new(primary));
        born.re_map(primary);
        file.insert_tag(born);
    }
    let others: Vec<TagType> = if options.secondary_layers {
        file.tags()
            .iter()
            .map(Tag::tag_type)
            .filter(|kind| *kind != primary && *kind != TagType::Id3v1 && file.tag_support(*kind).is_writable())
            .collect()
    } else {
        Vec::new()
    };
    // A side and place, "A1", is not a number, and lofty's ID3 writer leaves
    // out a track field that is not one. A save that keeps it puts it back
    // as the file had it, and the read back checks it is there.
    let sided = match changes.track_number {
        Change::Keep => file.tag(primary).and_then(crate::track_text).filter(|text| crate::position(text).is_some()).map(str::to_string),
        _ => None,
    };
    let file_has_classical = native::has_changes(changes);
    if file_has_classical && !native::supports_classical(primary) {
        let field = [
            ("section", !changes.section.is_keep()),
            ("movement", !changes.movement.is_keep()),
            ("movement_number", !changes.movement_number.is_keep()),
            ("movement_total", !changes.movement_total.is_keep()),
            ("work_type", !changes.work_type.is_keep()),
            ("opus", !changes.opus.is_keep()),
            ("composer_sort", !changes.composer_sort.is_keep()),
            ("musicbrainz_composer_ids", !changes.musicbrainz_composer_ids.is_keep()),
            ("musicbrainz_work_id", !changes.musicbrainz_work_id.is_keep()),
            ("musicbrainz_recording_work_id", !changes.musicbrainz_recording_work_id.is_keep()),
            ("album_composers", !changes.album_composers.is_keep()),
            ("lyricists", !changes.lyricists.is_keep()),
            ("arrangers", !changes.arrangers.is_keep()),
            ("conductors", !changes.conductors.is_keep()),
            ("orchestras", !changes.orchestras.is_keep()),
            ("ensembles", !changes.ensembles.is_keep()),
            ("choirs", !changes.choirs.is_keep()),
        ]
        .into_iter()
        .find_map(|(name, changed)| changed.then_some(name))
        .unwrap_or("section");
        return Err(WriteError::NoPlace { path: path.clone(), field });
    }
    match file.tag_mut(primary) {
        Some(tag) => apply(tag, changes, true).map_err(|field| WriteError::NoPlace { path: path.clone(), field })?,
        None => return Err(failed("the canonical tag could not be made".to_string())),
    }
    // Lofty 0.25 maps WORK to ID3's TXXX:WORK on read, but its generic
    // writer classifies it as a four-character text frame and refuses the
    // whole MP3. Let the generic writer handle the other fields, then put
    // this one back through Lofty's native ID3 frame writer.
    let (id3_work, id3_subtitle) = if primary == TagType::Id3v2 {
        file.tag_mut(primary).and_then(|tag| {
            let work = tag.get_strings(ItemKey::Work).next().map(str::to_string);
            let subtitle = tag.get_strings(ItemKey::SetSubtitle).next().map(str::to_string);
            tag.remove_key(ItemKey::Work);
            Some((work, subtitle))
        }).unwrap_or_default()
    } else { (None, None) };
    for kind in others {
        if let Some(tag) = file.tag_mut(kind) {
            let _ = apply(tag, changes, false);
        }
    }

    let mut write = WriteOptions::new();
    write.use_id3v23(options.id3 == Id3Version::V23);
    // A title that does not fit the encoding fails the write. It is never
    // turned into question marks.
    write.lossy_text_encoding(false);
    file.save_to_path(copy, write).map_err(|e| failed(e.to_string()))?;
    drop(file);
    if let Some(comments) = native_comments {
        use lofty::tag::{MergeTag, SplitTag};
        // These comments were captured before the generic write. Lofty's merge
        // consumes EncoderSoftware as the vendor, so retain both native forms.
        let vendor = comments.vendor().to_string();
        let encoders: Vec<_> = comments.items().filter(|(key, _)| key.eq_ignore_ascii_case("ENCODER"))
            .map(|(key, value)| (key.to_string(), value.to_string())).collect();
        let mut fresh = read_copy(copy).map_err(&failed)?;
        let mut tag = fresh.remove(primary).unwrap_or_else(|| Tag::new(primary));
        drop(fresh);
        // The vendor and ENCODER are put back from the captured comments.
        // Left in, EncoderSoftware is taken by the merge with a swap that
        // moves the tag's first item, and reverses a field such as ARTIST.
        tag.remove_key(ItemKey::EncoderSoftware);
        // The merge drops a picture it cannot describe, such as one under
        // eight bytes (lofty `ogg/tag.rs:676-680`), where lofty's own save
        // keeps it with empty information (`ogg/tag.rs:757-760`). Every
        // picture goes back in its order, the same way. `insert_picture`
        // keeps one icon of a kind (`ogg/picture_storage.rs:27-34`), and
        // `set_picture` within range keeps every one (`:114-120`), so each
        // goes in as a placeholder replaced in place. With `Some`
        // information, `insert_picture` cannot fail.
        let pictures: Vec<Picture> = tag.pictures().to_vec();
        let mut comments = comments.split_tag().0.merge_tag(tag);
        drop(comments.remove_pictures());
        for picture in pictures {
            let information = PictureInformation::from_picture(&picture).unwrap_or_default();
            let at = comments.pictures().len();
            let placeholder = Picture::unchecked(Vec::new()).pic_type(PictureType::Other).build();
            let _ = comments.insert_picture(placeholder, Some(PictureInformation::default()));
            comments.set_picture(at, picture, information);
        }
        comments.set_vendor(vendor);
        native::remove_vorbis(&mut comments, "ENCODER");
        for (key, value) in encoders { comments.push(key, value); }
        if !changes.explicit.is_keep() { native::remove_vorbis(&mut comments, "ITUNESADVISORY"); }
        if let Change::Set(value) = changes.explicit {
            comments.insert("ITUNESADVISORY".into(), if value { "1" } else { "2" }.into());
        }
        native::apply_vorbis(&mut comments, changes);
        comments.save_to_path(copy, write).map_err(|error| failed(error.to_string()))?;
    }
    if primary == TagType::Id3v2 && (id3_work.is_some() || !changes.work.is_keep() || sided.is_some()
        || file_has_classical
        || options.id3 == Id3Version::V23 && (id3_subtitle.is_some() || !changes.disc_subtitle.is_keep())) {
        let fresh = read_copy(copy).map_err(&failed)?;
        let mut id3 = fresh.tag(primary).cloned().map(Id3v2Tag::from).unwrap_or_default();
        id3.remove_user_text("WORK");
        if let Some(work) = id3_work { id3.insert_user_text("WORK".to_string(), work); }
        if let Some(text) = &sided {
            // Latin-1 or UTF-16: both versions of ID3 take them.
            let encoding = if text.is_ascii() { TextEncoding::Latin1 } else { TextEncoding::UTF16 };
            id3.insert(Frame::Text(TextInformationFrame::new(FrameId::Valid("TRCK".into()), encoding, text.clone())));
        }
        if options.id3 == Id3Version::V23 {
            // TSST is a v2.4 frame. In v2.3 a user text frame named TSST
            // keeps the subtitle legal and maps back to SetSubtitle.
            id3.remove_user_text("TSST");
            if let Some(subtitle) = id3_subtitle { id3.insert_user_text("TSST".to_string(), subtitle); }
        }
        native::apply_id3(&mut id3, changes, previous_movement_index.as_deref());
        let mut write = WriteOptions::new();
        write.use_id3v23(options.id3 == Id3Version::V23);
        write.lossy_text_encoding(false);
        id3.save_to_path(copy, write).map_err(|e| failed(e.to_string()))?;
    }
    if primary == TagType::Mp4Ilst && file_has_classical {
        native::write_mp4(copy, changes, write).map_err(failed)?;
    }

    let (after, extras) = crate::native::open_once(copy, true, true).map_err(|e| failed(e.to_string()))?;
    if !same_sound(sound(&after), audio) {
        return Err(WriteError::Audio { path: path.clone() });
    }
    let primary = after.primary_tag_type();
    let mut said = after.tag(primary).map(|tag| of_tag_with_extras(tag, &extras)).unwrap_or_default();
    if primary == TagType::VorbisComments { said.explicit = extras.explicit; }
    let tag = after.tag(primary);
    let picture = tag.and_then(|t| t.pictures().first()).map(Picture::data);
    verify(&said, picture, changes, primary).map_err(|field| WriteError::Verify { path: path.clone(), field })?;
    // `verify` looks only at the first picture. A native writer saves a
    // whole tag, and lofty's Vorbis merge drops a picture it cannot describe
    // (`ogg/tag.rs:676-679`), so every picture the write keeps is checked
    // to still be there, as many times as it was. In MP4, where the order
    // says which is the cover, they must be in the order `kept_pictures`
    // gives: after a set cover, the new one first and the rest as they were.
    let now = fingerprints(tag);
    let lost = if primary == TagType::Mp4Ilst { now != covers } else { lost_picture(&covers, &now) };
    if lost {
        return Err(WriteError::Verify { path: path.clone(), field: "cover" });
    }
    if let Some(before) = movement_before {
        let moved = [
            ("movement", changes.movement.is_keep() && said.movement != before.movement),
            ("movement_number", changes.movement_number.is_keep() && said.movement_number != before.movement_number),
            ("movement_total", changes.movement_total.is_keep() && said.movement_total != before.movement_total),
        ]
        .into_iter()
        .find_map(|(field, moved)| moved.then_some(field));
        if let Some(field) = moved {
            return Err(WriteError::Verify { path: path.clone(), field });
        }
    }
    if sided.is_some_and(|text| said.track_position != crate::position(&text).map(|place| place.label)) {
        return Err(WriteError::Verify { path: path.clone(), field: "track_number" });
    }

    // On disk before it is moved over the original: a copy still in a cache
    // when the power goes is an original replaced by half a file.
    // Opened for writing: flushing a file needs that on Windows.
    std::fs::OpenOptions::new().write(true).open(copy).and_then(|f| f.sync_all()).map_err(|e| failed(e.to_string()))
}

/// Writes every file's changes into a copy beside it, and checks each copy.
///
/// Nothing is replaced: that is `Staged::commit`. On any error every copy
/// made so far is removed, and no original was touched.
pub fn stage(
    files: &[FileChanges],
    options: Options,
    on_progress: &mut dyn FnMut(usize, usize),
) -> Result<Staged, WriteError> {
    let files: Vec<&FileChanges> = files.iter().filter(|f| !f.is_empty()).collect();
    // A link is written through: the copy goes beside the file it points to
    // and replaces that file, and the link stays a link. Two paths to one
    // file are the same file twice.
    let targets: Vec<PathBuf> = files.iter().map(|f| std::fs::canonicalize(&f.path).unwrap_or_else(|_| f.path.clone())).collect();
    for (i, file) in files.iter().enumerate() {
        if targets[..i].contains(&targets[i]) {
            return Err(WriteError::Write { path: file.path.clone(), reason: "the same file twice".to_string() });
        }
    }
    // Every file is asked before the first is copied: what can be known
    // beforehand is not found out halfway.
    let paths: Vec<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
    let layers = inspect(&paths);
    for (path, refusal) in paths.iter().zip(&layers.refusals) {
        if let Some(why) = refusal {
            return Err(WriteError::Refused { path: path.clone(), why: *why });
        }
    }
    // A picture lofty could not read is not in the tag a write starts
    // from, and the write would take it out. Only clearing the cover asks
    // for that.
    for file in &files {
        if !matches!(file.cover, Change::Clear) && super::covr::drops_pictures(&file.path) {
            let reason = "its cover art holds a picture that cannot be read, and the write would drop it".to_string();
            return Err(WriteError::Write { path: file.path.clone(), reason });
        }
    }

    let total = files.len();
    let leases = targets.iter().map(|target| super::WriteLease::acquire(target)
        .map_err(|error| WriteError::Write { path:target.clone(),reason:error.to_string() })).collect::<Result<Vec<_>,_>>()?;
    let mut staged = Staged { pairs: Vec::with_capacity(total),_leases:leases };
    for (done, (changes, target)) in files.iter().zip(targets).enumerate() {
        let copy = copy_path(&target).map_err(|error| WriteError::Copy { path:changes.path.clone(),error })?;
        // `staged` owns the copy from here: an error below drops it, and
        // dropping it removes every copy it holds.
        staged.pairs.push((copy.clone(), target, changes.path.clone()));
        one(changes, &copy, options)?;
        on_progress(done + 1, total);
    }
    Ok(staged)
}

/// The fields a file's canonical tag has a place for, by the names the
/// editor gives them. What is not here goes to the sidecar.
pub fn placed(path: &Path) -> Result<Vec<&'static str>, WriteError> {
    let file = lofty::read_from_path(path)
        .map_err(|e| WriteError::Write { path: path.to_path_buf(), reason: e.to_string() })?;
    let kind = file.primary_tag_type();
    let mut out: Vec<&'static str> = ALWAYS.to_vec();
    for (name, key) in TEXTS.into_iter().chain(LISTS) {
        if key.map_key(kind).is_some() {
            out.push(name);
        }
    }
    for (name,key) in [("track_total",ItemKey::TrackTotal),("disc_total",ItemKey::DiscTotal)] {
        if key.map_key(kind).is_some() { out.push(name); }
    }
    if ItemKey::FlagCompilation.map_key(kind).is_some() {
        out.push("compilation");
    }
    if kind == TagType::VorbisComments || ItemKey::ParentalAdvisory.map_key(kind).is_some() {
        out.push("explicit");
    }
    if native::supports_classical(kind) {
        out.extend_from_slice(&native::CLASSICAL_FIELDS);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_picture_kept_twice_must_be_there_twice() {
        let same = super::fingerprint(b"same picture");
        let other = super::fingerprint(b"another picture");
        assert!(super::lost_picture(&[same, same], &[same, other]), "one of the two went");
        assert!(!super::lost_picture(&[same, same], &[other, same, same]));
        assert!(!super::lost_picture(&[], &[same]));
    }
}
