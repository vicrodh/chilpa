//! The tracks a CUE sheet cuts from its audio file, each addressed on its own.
//!
//! A queue, a playlist and the library hold one string per track, and an
//! image holds many. A track is `cue:<sheet>#<number>`, the sheet being the
//! `.cue` file and the number the sheet's own TRACK number. This is QBZ's
//! approach ported (`cue_to_tracks`, and playback seeking to the track's
//! start inside the shared file, `qbz-source/src/sources/local.rs`): one
//! audio file, many virtual tracks, each a range of it.
//!
//! Only a sheet that names one audio file is expanded, and only when that
//! file sits next to it and plays as PCM. A sheet of several files describes
//! files that are already split: it holds nothing and they scan as usual. A
//! DSD file or disc image named by a sheet keeps scanning as it did.

use chilpa_decode::{DecodeError, Decoded};
use chilpa_library::scan::{ContainedTrack, Containers, Contents};
use chilpa_models::inside::CUE;
use chilpa_tags::cue::{CueSheet, Span};
use chilpa_tags::{FileInfo, Tags};
use std::path::{Path, PathBuf};

/// The path of track `number` of `sheet`.
pub fn path_of(sheet: &Path, number: u16) -> PathBuf {
    PathBuf::from(format!("{CUE}{}#{number}", sheet.display()))
}

/// The sheet and the track number a path names, when it names one.
pub fn parse(path: &Path) -> Option<(PathBuf, u16)> {
    let rest = path.to_str()?.strip_prefix(CUE)?;
    let (sheet, number) = rest.rsplit_once('#')?;
    Some((PathBuf::from(sheet), number.parse().ok()?))
}

/// True if the file is a CUE sheet, by its extension.
pub fn is_sheet(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cue"))
}

/// An audio file the sheet can cut: one the library scans and the decoder
/// plays, which leaves out one-bit audio.
fn cuttable(audio: &Path) -> bool {
    chilpa_library::scan_walk::is_audio(audio)
        && !audio.extension().and_then(|e| e.to_str()).is_some_and(|e| ["dsf", "dff", "dsd", "iso"].iter().any(|d| e.eq_ignore_ascii_case(d)))
}

/// The entry of `dir` called `name`, spelled as the directory spells it.
/// The exact name when there is one. Else, when the wrong spelling opens (a
/// file system that ignores case or Unicode form -- a share without POSIX
/// extensions, vfat, exFAT, HFS+, APFS -- opens it, and the library must
/// hold the path the walk names): the entry that differs only in case and is
/// that file or, when no entry differs only in case, the entry that is that
/// file (another Unicode form). Else the first that differs only in case.
/// `identity` says which file a path is ([`file_identity`]). `Err` is a
/// folder that cannot be listed this time; a name that leads nowhere (no
/// such folder, or a file where the name has a folder) is `None`.
///
/// Only the entries that differ in case are asked first, and the folder is
/// swept only when there are none: asking every entry until one matched cost
/// one `stat` per file of the folder, at least twice per sheet and scan and
/// once inside the scan's write, and on a share whose inode numbers never
/// match (cifs `noserverino`, FUSE) every one of them was asked for nothing.
fn real_entry_by(dir: &Path, name: &std::ffi::OsStr, identity: &dyn Fn(&Path) -> Option<(u64, u64)>) -> std::io::Result<Option<PathBuf>> {
    match listing(dir) {
        Ok(names) => Ok(real_entry_among(dir, &names, name, identity)),
        Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The names in `dir`, read once for a lookup. An entry that cannot be read
/// fails the listing: a folder listed in part does not say a file is not
/// there.
fn listing(dir: &Path) -> std::io::Result<Vec<std::ffi::OsString>> {
    #[cfg(test)]
    tests::LISTINGS.with(|count| count.set(count.get() + 1));
    std::fs::read_dir(dir)?.map(|entry| entry.map(|entry| entry.file_name())).collect()
}

/// [`real_entry_by`] among `names`, what [`listing`] gave for `dir`.
fn real_entry_among(dir: &Path, names: &[std::ffi::OsString], name: &std::ffi::OsStr, identity: &dyn Fn(&Path) -> Option<(u64, u64)>) -> Option<PathBuf> {
    if names.iter().any(|found| found == name) {
        return Some(dir.join(name));
    }
    let wanted = name.to_string_lossy().to_lowercase();
    let mut loose: Vec<PathBuf> = Vec::new();
    let mut others = Vec::new();
    for found in names {
        if found.to_string_lossy().to_lowercase() == wanted {
            loose.push(dir.join(found));
        } else {
            others.push(dir.join(found));
        }
    }
    loose.sort();
    // The wrong spelling opens: the entry that is that file is the name.
    if let Some(same_file) = identity(&dir.join(name)) {
        if let Some(same) = loose.iter().find(|entry| identity(entry) == Some(same_file)) {
            return Some(same.clone());
        }
        if loose.is_empty() {
            others.sort();
            if let Some(same) = others.into_iter().find(|entry| identity(entry) == Some(same_file)) {
                return Some(same);
            }
        }
    }
    loose.into_iter().next()
}

/// Which file a path is, whatever it is called: device and inode.
#[cfg(unix)]
fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn file_identity(_: &Path) -> Option<(u64, u64)> {
    None
}

/// The audio file a FILE directive names, found where the sheet is: by its
/// path under the sheet's folder, or failing that by its last name there,
/// whatever the case, or failing that by its name with another extension
/// ([`converted`]). Sheets are written on one system and read on another.
/// The path is the one the directory lists. Only a sheet of one file has it.
/// `Err` is a folder or a file that cannot be read this time, which says
/// nothing of what the sheet cuts.
///
/// The scan asks here, and so does every start of one of its tracks, on the
/// window's thread too: the sheet's folder is listed once, and only a sheet
/// that needs [`converted`] reads a file's length.
fn find_audio(sheet: &Path, parsed: &CueSheet) -> std::io::Result<Option<PathBuf>> {
    find_audio_by(sheet, parsed, &file_identity)
}

/// [`find_audio`], told by `identity` which file a path is.
fn find_audio_by(sheet: &Path, parsed: &CueSheet, identity: &dyn Fn(&Path) -> Option<(u64, u64)>) -> std::io::Result<Option<PathBuf>> {
    let (Some(name), Some(folder)) = (parsed.single_file(), sheet.parent()) else { return Ok(None) };
    let names = listing(folder)?;
    match named_audio(sheet, name, &names, identity)? {
        Some(found) => Ok(Some(found)),
        None => converted(sheet, parsed, name, &names, identity),
    }
}

/// What [`converted`] takes: lossless audio only. A lossy copy made beside
/// the rip (for a phone) is not cut by timings written for another encoding,
/// and a video of the name is never the sheet's audio.
const CONVERTED: &[&str] = &["flac", "wav", "aif", "aiff"];

/// The audio a FILE line names when no file has that name. A rip made as a
/// WAV and converted afterwards keeps a sheet that still says "x.wav" beside
/// "x.flac". It is taken only where nothing else can be meant: the sheet is
/// the only one in its folder, exactly one lossless file there has the name
/// before the extension (matched as [`named_audio`] matches a name: as
/// written, whatever its case, or the entry that spelling opens where the
/// file system ignores case or Unicode form), and that file plays past the
/// start of the sheet's last track. Any other folder cuts nothing, as before
/// there was a stand-in: two sheets (EAC's "CDImage.cue" beside a
/// "CDImage.flac.cue", two discs converted together), two files of the
/// name, or one whose length cannot be told. `Err` is a file that cannot be
/// read this time.
fn converted(sheet: &Path, parsed: &CueSheet, name: &str, names: &[std::ffi::OsString], identity: &dyn Fn(&Path) -> Option<(u64, u64)>) -> std::io::Result<Option<PathBuf>> {
    let Some(folder) = sheet.parent() else { return Ok(None) };
    if names.iter().filter(|found| is_sheet(Path::new(found))).count() != 1 {
        return Ok(None);
    }
    let last = name.replace('\\', "/");
    let Some(stem) = last.rsplit('/').next().and_then(|last| Path::new(last).file_stem()) else { return Ok(None) };
    let mut found: Vec<PathBuf> = Vec::new();
    for kind in CONVERTED {
        let mut asked = stem.to_os_string();
        asked.push(".");
        asked.push(kind);
        for path in spellings(folder, names, &asked, identity) {
            if !found.contains(&path) && is_file(&path)? {
                found.push(path);
            }
        }
    }
    let [only] = found.as_slice() else { return Ok(None) };
    let last_start = parsed.tracks.iter().map(|track| track.start.to_frames(1000)).max().unwrap_or(0);
    Ok(length_of(only)?.filter(|length| length.as_millis() > u128::from(last_start)).map(|_| only.clone()))
}

/// Every entry of `names` that `asked` may be: those spelled as it is,
/// whatever their case, or when there is none the entry that spelling opens
/// where the file system ignores case or Unicode form ([`real_entry_among`]).
/// Two of them are two files, which [`converted`] does not choose between.
fn spellings(dir: &Path, names: &[std::ffi::OsString], asked: &std::ffi::OsStr, identity: &dyn Fn(&Path) -> Option<(u64, u64)>) -> Vec<PathBuf> {
    let wanted = asked.to_string_lossy().to_lowercase();
    let loose: Vec<PathBuf> = names.iter().filter(|found| found.to_string_lossy().to_lowercase() == wanted).map(|found| dir.join(found)).collect();
    if loose.is_empty() {
        real_entry_among(dir, names, asked, identity).into_iter().collect()
    } else {
        loose
    }
}

/// Whether `path` is a file. One gone since the listing is not; `Err` is one
/// that cannot be looked at this time.
fn is_file(path: &Path) -> std::io::Result<bool> {
    match std::fs::metadata(path) {
        Ok(meta) => Ok(meta.is_file()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// How long `audio` plays, from its stream's properties alone: no tag and no
/// cover is read. `None` when that cannot be told (a file that is not what
/// its name says, or one that does not say); `Err` when the file cannot be
/// read this time.
fn length_of(audio: &Path) -> std::io::Result<Option<std::time::Duration>> {
    #[cfg(test)]
    tests::LENGTHS.with(|count| count.set(count.get() + 1));
    match chilpa_tags::duration(audio) {
        Ok(length) => Ok(Some(length).filter(|length| !length.is_zero())),
        Err(chilpa_tags::TagError::Open(error)) => Err(error),
        Err(_) => Ok(None),
    }
}

/// The audio file a FILE directive names by that name: [`find_audio`]
/// before it tries another extension. `names` is the sheet's folder.
fn named_audio(sheet: &Path, name: &str, names: &[std::ffi::OsString], identity: &dyn Fn(&Path) -> Option<(u64, u64)>) -> std::io::Result<Option<PathBuf>> {
    let Some(folder) = sheet.parent() else { return Ok(None) };
    let name = name.replace('\\', "/");
    let relative = Path::new(&name);
    let last = name.rsplit('/').next().filter(|last| !last.is_empty());
    // A walk of one name asks the folder what the last-name lookup below
    // asks it again.
    let parts: Vec<&std::ffi::OsStr> = relative.components().filter(|part| matches!(part, std::path::Component::Normal(_))).map(|part| part.as_os_str()).collect();
    let repeats = matches!(parts.as_slice(), [only] if Some(*only) == last.map(std::ffi::OsStr::new));
    if !relative.is_absolute() && !repeats {
        let mut found = folder.to_path_buf();
        let mut resolved = true;
        for part in relative.components() {
            match part {
                std::path::Component::Normal(part) => {
                    // The sheet's own folder is listed already.
                    let next = if found == folder { real_entry_among(folder, names, part, identity) } else { real_entry_by(&found, part, identity)? };
                    match next {
                        Some(next) => found = next,
                        None => {
                            resolved = false;
                            break;
                        }
                    }
                }
                std::path::Component::CurDir => {}
                _ => {
                    resolved = false;
                    break;
                }
            }
        }
        if resolved && found != folder && found.is_file() {
            return Ok(Some(found));
        }
    }
    let Some(last) = last else { return Ok(None) };
    Ok(real_entry_among(folder, names, std::ffi::OsStr::new(last), identity).filter(|path| path.is_file()))
}

/// What a sheet is, as far as the library needs to know before it reads
/// anything.
enum Target {
    /// It cuts this file.
    Cuts(PathBuf),
    /// It cuts nothing: several files, a missing or one-bit one.
    Nothing,
}

/// Reads the sheet and finds what it cuts. `Err` is a sheet, or the folder
/// or file it is cut against, that cannot be read this time.
fn target(sheet: &Path) -> Result<Target, std::io::Error> {
    // A sheet that reads and lists no track cuts nothing; one that could not
    // be opened or understood is unreadable this time.
    let parsed = match chilpa_tags::cue::read(sheet) {
        Ok(parsed) => parsed,
        Err(chilpa_tags::cue::CueError::Open(e)) => return Err(e),
        Err(chilpa_tags::cue::CueError::NoTracks) => return Ok(Target::Nothing),
        Err(other) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, other.to_string())),
    };
    Ok(match find_audio(sheet, &parsed)? {
        Some(audio) if cuttable(&audio) => Target::Cuts(audio),
        _ => Target::Nothing,
    })
}

/// What the audio file says of itself, read once for the tracks cut from it
/// in a row: the last file's answer is kept while its size and time stand.
fn audio_info(audio: &Path) -> Result<FileInfo, std::io::Error> {
    type Kept = Option<(PathBuf, u64, Option<std::time::SystemTime>, FileInfo)>;
    static LAST: std::sync::Mutex<Kept> = std::sync::Mutex::new(None);
    let meta = std::fs::metadata(audio)?;
    let stamp = (meta.len(), meta.modified().ok());
    if let Ok(last) = LAST.lock() {
        if let Some((path, len, time, info)) = last.as_ref() {
            if path == audio && (*len, *time) == stamp {
                return Ok(info.clone());
            }
        }
    }
    let info = chilpa_tags::read(audio).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    if let Ok(mut last) = LAST.lock() {
        *last = Some((audio.to_path_buf(), stamp.0, stamp.1, info.clone()));
    }
    Ok(info)
}

/// A sheet read against its audio: where each track is.
struct Plan {
    sheet: CueSheet,
    audio_info: FileInfo,
    rate: u32,
    spans: Vec<Span>,
}

/// `None` is a sheet that cuts nothing of this audio: no track, or none that
/// starts inside it.
fn plan(sheet: &Path, audio: &Path) -> Result<Option<Plan>, std::io::Error> {
    let parsed = chilpa_tags::cue::read(sheet).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    let decoded = Decoded::open(audio).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    let rate = decoded.stream_format().sample_rate_hz;
    // The audio's tags are a bonus: a file whose tags cannot be read still
    // plays, and a normal scan lists it. The sheet's words and the decoder's
    // length are enough.
    let audio_info = audio_info(audio).unwrap_or_else(|_| FileInfo {
        tags: Tags::default(),
        duration: decoded.frame_count().map_or(std::time::Duration::ZERO, |frames| chilpa_audio::seek::position_of(frames, rate)),
        sample_rate_hz: Some(rate),
        bit_depth: None,
        channels: Some(decoded.stream_format().channels as u8),
    });
    // The tag's length first: a container's frame count of a lossy file is an
    // estimate that includes the encoder's padding.
    let total = Some(chilpa_audio::seek::frames_at(audio_info.duration, rate)).filter(|frames| *frames > 0).or_else(|| decoded.frame_count());
    let spans = parsed.spans(rate, total);
    if spans.is_empty() {
        return Ok(None);
    }
    Ok(Some(Plan { sheet: parsed, audio_info, rate, spans }))
}

/// What a track says about itself: the sheet's words over the audio file's
/// album-level tags. The ones that describe the whole image and not one
/// track of it are dropped.
fn tags_of(sheet_path: &Path, sheet: &CueSheet, audio: &Tags, number: u16) -> Tags {
    let track = sheet.tracks.iter().find(|track| track.number == number);
    let mut tags = audio.clone();
    tags.title = Some(track.and_then(|t| t.title.clone()).unwrap_or_else(|| chilpa_i18n::t_args("Track {}", &[&number.to_string()])));
    let performer = track.and_then(|t| t.performer.clone()).or_else(|| sheet.performer.clone());
    if let Some(performer) = performer {
        tags.artists = vec![performer];
    }
    tags.album = sheet
        .title
        .clone()
        .or_else(|| audio.album.clone())
        .or_else(|| sheet_path.file_stem().map(|s| s.to_string_lossy().to_string()));
    tags.album_artist = sheet.performer.clone().or_else(|| audio.album_artist.clone());
    tags.track_number = Some(number);
    tags.disc_number = sheet.disc_number.or(audio.disc_number);
    if let Some(genre) = &sheet.genre {
        tags.genres = vec![genre.clone()];
    }
    if sheet.date.is_some() {
        tags.date = sheet.date.clone();
    }
    if let Some(writer) = track.and_then(|t| t.songwriter.clone()).or_else(|| sheet.songwriter.clone()) {
        tags.composers = vec![writer];
    }
    tags.isrc = None;
    tags.musicbrainz_recording_id = None;
    tags.work = None;
    tags.replaygain_track_gain = None;
    tags.replaygain_track_peak = None;
    tags.r128_track_gain = None;
    tags
}

/// What the audio is encoded as, told by its extension: what a quality label
/// says for a track cut from it.
fn codec_of(audio: &Path) -> Option<String> {
    audio.extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase()).filter(|extension| !extension.is_empty())
}

/// The codec of the audio a `cue:` path is cut from, for what plays.
pub fn audio_codec(path: &Path) -> Option<String> {
    locate(path).ok().flatten().and_then(|found| codec_of(&found.audio))
}

/// CUE sheets as the library sees them: files that hold tracks, and that
/// hold the audio file they cut.
pub struct CueSheets;

impl Containers for CueSheets {
    fn may_hold(&self, path: &Path) -> bool {
        is_sheet(path)
    }

    /// The audio's size and time: a sheet's tracks are as old as the audio
    /// they cut, which can change without the sheet doing so.
    fn evidence_stamp(&self, sheet: &Path) -> u64 {
        use std::hash::{Hash, Hasher};
        let Ok(Target::Cuts(audio)) = target(sheet) else { return 0 };
        let Ok(meta) = std::fs::metadata(&audio) else { return 0 };
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        // Bumped when what is stored for a sheet's tracks gains something, so
        // a sheet that did not change is read again once (2: the codec).
        2u8.hash(&mut hash);
        audio.file_name().hash(&mut hash);
        meta.len().hash(&mut hash);
        meta.modified().ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map(|time| time.as_nanos()).hash(&mut hash);
        hash.finish()
    }

    fn tracks(&self, sheet: &Path) -> Option<Vec<ContainedTrack>> {
        match self.contents(sheet) {
            Contents::Tracks(tracks) => Some(tracks),
            _ => None,
        }
    }

    fn contents(&self, sheet: &Path) -> Contents {
        let audio = match target(sheet) {
            Ok(Target::Cuts(audio)) => audio,
            Ok(Target::Nothing) => return Contents::Nothing,
            Err(error) => return Contents::Unreadable(error),
        };
        let plan = match plan(sheet, &audio) {
            Ok(Some(plan)) => plan,
            Ok(None) => return Contents::Nothing,
            Err(error) => return Contents::Unreadable(error),
        };
        let length = |frames: u64| chilpa_audio::seek::position_of(frames, plan.rate);
        let total = plan.spans.last().and_then(|span| span.end);
        let codec = codec_of(&audio);
        Contents::Tracks(
            plan.spans
                .iter()
                .map(|span| {
                    let frames = span.end.or(total).map_or(0, |end| end.saturating_sub(span.start));
                    ContainedTrack {
                        path: path_of(sheet, span.number).display().to_string(),
                        info: FileInfo {
                            tags: tags_of(sheet, &plan.sheet, &plan.audio_info.tags, span.number),
                            duration: length(frames),
                            sample_rate_hz: Some(plan.rate),
                            bit_depth: plan.audio_info.bit_depth,
                            channels: plan.audio_info.channels,
                        },
                        codec: codec.clone(),
                    }
                })
                .collect(),
        )
    }

    fn claims(&self, sheet: &Path) -> Option<Vec<PathBuf>> {
        match target(sheet) {
            Ok(Target::Cuts(audio)) => Some(vec![audio]),
            Ok(Target::Nothing) => Some(Vec::new()),
            Err(_) => None,
        }
    }

    fn cover_from(&self, sheet: &Path) -> Option<PathBuf> {
        match target(sheet) {
            Ok(Target::Cuts(audio)) => Some(audio),
            _ => None,
        }
    }
}

fn unsupported(text: String) -> DecodeError {
    DecodeError::Unsupported(text)
}

/// The track a `cue:` path names, found in its sheet: read once, the audio
/// not opened.
struct Located {
    audio: PathBuf,
    sheet: PathBuf,
    parsed: CueSheet,
    number: u16,
}

fn locate(path: &Path) -> Result<Option<Located>, DecodeError> {
    let Some((sheet, number)) = parse(path) else { return Ok(None) };
    let parsed = chilpa_tags::cue::read(&sheet).map_err(|error| match error {
        chilpa_tags::cue::CueError::Open(e) => DecodeError::Open(e),
        other => unsupported(other.to_string()),
    })?;
    let audio = match find_audio(&sheet, &parsed).map_err(DecodeError::Open)? {
        Some(audio) if cuttable(&audio) => audio,
        _ => return Err(unsupported(chilpa_i18n::t("the CUE sheet no longer cuts an audio file"))),
    };
    Ok(Some(Located { audio, sheet, parsed, number }))
}

impl Located {
    /// The track's frames at `rate`. The last runs to the end of the file as
    /// it is when it plays, not to a length estimated beforehand.
    fn span(&self, rate: u32) -> Result<Span, DecodeError> {
        self.parsed
            .spans(rate, None)
            .into_iter()
            .find(|span| span.number == self.number)
            .ok_or_else(|| unsupported(chilpa_i18n::t_args("the CUE sheet has no track {}", &[&self.number.to_string()])))
    }

    fn tags(&self) -> Tags {
        let audio_tags = audio_info(&self.audio).map(|info| info.tags).unwrap_or_default();
        tags_of(&self.sheet, &self.parsed, &audio_tags, self.number)
    }
}

/// What a `cue:` path stands for: its audio file and the frames of it, and
/// the tags the sheet gives it.
pub(crate) struct Resolved {
    pub audio: PathBuf,
    pub start: u64,
    pub end: Option<u64>,
    pub tags: Tags,
}

/// Finds the track a `cue:` path names in its sheet.
pub(crate) fn resolve(path: &Path) -> Result<Option<Resolved>, DecodeError> {
    let Some(found) = locate(path)? else { return Ok(None) };
    // The rate the tags give, which the decoder agrees with; the audio is
    // opened for it only when they do not say.
    let rate = match audio_info(&found.audio).ok().and_then(|info| info.sample_rate_hz) {
        Some(rate) => rate,
        None => Decoded::open(&found.audio)?.stream_format().sample_rate_hz,
    };
    let span = found.span(rate)?;
    Ok(Some(Resolved { tags: found.tags(), audio: found.audio, start: span.start, end: span.end }))
}

/// The decoder for a path: the file itself, or for a `cue:` path its audio
/// file held to the track's range. Every place that decodes a path asks
/// here, so a track of a sheet is never decoded as a whole file.
pub fn open_decoder(path: &Path) -> Result<Decoded, DecodeError> {
    match locate(path)? {
        Some(found) => open_located(&found),
        None => Decoded::open(path),
    }
}

/// The audio of a located track, held to the track's range.
fn open_located(found: &Located) -> Result<Decoded, DecodeError> {
    let mut decoded = Decoded::open(&found.audio)?;
    let span = found.span(decoded.stream_format().sample_rate_hz)?;
    decoded.restrict_to(span.start, span.end)?;
    Ok(decoded)
}

/// [`open_decoder`] with what the track says of itself and its cover, when
/// it is a track of a sheet: the sheet read once and the audio opened once
/// for all of it, which is what starting a track to play costs. Analysis,
/// waveforms and the like open with [`open_decoder`] and read no tags.
pub(crate) fn open_with_about(path: &Path) -> Result<(Decoded, Option<(Tags, Option<PathBuf>)>), DecodeError> {
    let Some(found) = locate(path)? else { return Ok((Decoded::open(path)?, None)) };
    let decoded = open_located(&found)?;
    let artwork = chilpa_tags::artwork_for(&found.audio, &crate::artwork_cache());
    Ok((decoded, Some((found.tags(), artwork))))
}

/// The audio file a `cue:` path is cut from and the frames of it, `None`
/// for a path that is no track of a sheet or whose sheet cannot say.
pub fn range_of(path: &Path) -> Option<(PathBuf, u64, Option<u64>)> {
    resolve(path).ok().flatten().map(|track| (track.audio, track.start, track.end))
}

/// A sheet as the tracks it cuts, one path each; `None` when it cuts
/// nothing, so it stays what it is.
pub fn expand_sheet(sheet: &Path) -> Option<Vec<PathBuf>> {
    let Ok(Target::Cuts(audio)) = target(sheet) else { return None };
    let plan = plan(sheet, &audio).ok()??;
    Some(plan.spans.iter().map(|span| path_of(sheet, span.number)).collect())
}

/// A track's title as its sheet gives it, when the path names a track of a
/// sheet. The sheet is read, not its audio.
pub fn title(path: &Path) -> Option<String> {
    let (sheet, number) = parse(path)?;
    let parsed = chilpa_tags::cue::read(&sheet).ok()?;
    parsed.tracks.into_iter().find(|track| track.number == number)?.title
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// How many times this thread listed a folder.
        pub(super) static LISTINGS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        /// How many audio files this thread read for their length.
        pub(super) static LENGTHS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn a_file_named_with_folders_of_another_machine_lists_the_sheet_folder_once() {
        let dir = tempfile::tempdir().unwrap();
        let sheet = dir.path().join("image.cue");
        std::fs::write(&sheet, "FILE \"C:\\rips\\image.wav\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n").unwrap();
        std::fs::copy(silence(), dir.path().join("image.flac")).unwrap();
        let parsed = chilpa_tags::cue::read(&sheet).unwrap();
        let before = LISTINGS.with(std::cell::Cell::get);
        assert_eq!(find_audio(&sheet, &parsed).unwrap(), Some(dir.path().join("image.flac")));
        assert_eq!(LISTINGS.with(std::cell::Cell::get) - before, 1);
    }

    #[test]
    fn a_missing_name_lists_the_folder_once_per_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let sheet = dir.path().join("image.cue");
        std::fs::write(&sheet, "FILE \"image.wav\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n").unwrap();
        let parsed = chilpa_tags::cue::read(&sheet).unwrap();
        std::fs::copy(silence(), dir.path().join("image.flac")).unwrap();
        let before = LISTINGS.with(|count| count.get());
        assert_eq!(find_audio(&sheet, &parsed).unwrap(), Some(dir.path().join("image.flac")));
        assert_eq!(LISTINGS.with(|count| count.get()) - before, 1, "one listing for the lookup");
        std::fs::write(dir.path().join("image.aiff"), b"").unwrap();
        for _ in 0..3 {
            assert_eq!(find_audio(&sheet, &parsed).unwrap(), None, "two files of the name are not chosen between");
        }
        assert_eq!(LISTINGS.with(|count| count.get()) - before, 4, "one listing per lookup");
    }

    /// A sheet in `dir` that cuts one file it names `file`.
    fn sheet_in(dir: &Path, name: &str, file: &str) -> (PathBuf, CueSheet) {
        let sheet = dir.join(name);
        std::fs::write(&sheet, format!("FILE \"{file}\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n")).unwrap();
        let parsed = chilpa_tags::cue::read(&sheet).unwrap();
        (sheet, parsed)
    }

    #[test]
    fn the_name_of_a_converted_file_is_matched_whatever_its_case() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(silence(), dir.path().join("image.flac")).unwrap();
        let (sheet, parsed) = sheet_in(dir.path(), "image.cue", "IMAGE.wav");
        assert_eq!(find_audio(&sheet, &parsed).unwrap(), Some(dir.path().join("image.flac")));
        // Another sheet in the folder: nothing is taken.
        let _ = sheet_in(dir.path(), "image.flac.cue", "IMAGE.FLAC");
        assert_eq!(find_audio(&sheet, &parsed).unwrap(), None);
    }

    #[test]
    fn the_name_of_a_converted_file_is_matched_in_another_unicode_form_where_it_opens() {
        // A sheet written in NFC beside a file a Mac stored in NFD.
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(silence(), dir.path().join("Cafe\u{301}.flac")).unwrap();
        let (sheet, parsed) = sheet_in(dir.path(), "Caf\u{e9}.cue", "Caf\u{e9}.wav");
        let asked = std::cell::Cell::new(0);
        assert_eq!(find_audio_by(&sheet, &parsed, &folding(&asked)).unwrap(), Some(dir.path().join("Cafe\u{301}.flac")));
        assert_eq!(find_audio(&sheet, &parsed).unwrap(), None, "where that spelling does not open it, as named_audio");
    }

    #[test]
    fn a_track_path_goes_out_and_comes_back() {
        let sheet = Path::new("/music/Pink Floyd #1/Wish You Were Here.cue");
        let path = path_of(sheet, 3);
        assert_eq!(path, PathBuf::from("cue:/music/Pink Floyd #1/Wish You Were Here.cue#3"));
        assert_eq!(parse(&path), Some((sheet.to_path_buf(), 3)), "a '#' in a folder is not the track's");
        assert_eq!(parse(Path::new("/music/a.flac")), None);
        assert_eq!(parse(Path::new("cue:/music/a.cue#x")), None);
        assert_eq!(parse(Path::new("sacd:/music/a.iso#1")), None);
    }

    /// A folder of `fillers` files that sort before the one a sheet names.
    fn folder(fillers: usize, named: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..fillers {
            std::fs::write(dir.path().join(format!("{n:02} - filler.flac")), b"").unwrap();
        }
        std::fs::write(dir.path().join(named), b"").unwrap();
        dir
    }

    /// How a file system that ignores case and Unicode form says which file a
    /// path is, counting every time it is asked.
    fn folding(asked: &std::cell::Cell<usize>) -> impl Fn(&Path) -> Option<(u64, u64)> + '_ {
        let fold = |name: &str| name.to_lowercase().replace("e\u{301}", "\u{e9}");
        move |path: &Path| {
            asked.set(asked.get() + 1);
            let wanted = fold(&path.file_name()?.to_string_lossy());
            let mut names: Vec<String> = std::fs::read_dir(path.parent()?).ok()?.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().to_string()).collect();
            names.sort();
            names.iter().position(|name| fold(name) == wanted).map(|at| (1, at as u64))
        }
    }

    #[test]
    fn a_name_in_another_case_asks_only_the_entries_that_differ_in_case() {
        let dir = folder(50, "Album.flac");
        let asked = std::cell::Cell::new(0);
        let found = real_entry_by(dir.path(), std::ffi::OsStr::new("ALBUM.FLAC"), &folding(&asked)).unwrap();
        assert_eq!(found, Some(dir.path().join("Album.flac")));
        assert!(asked.get() <= 2, "the name and the entry that differs in case, not the whole folder: {} asked", asked.get());
    }

    #[test]
    fn identities_that_never_match_do_not_sweep_the_folder() {
        // A share that makes inode numbers up per lookup: the entry that
        // differs only in case is the answer, as it was before identities.
        let dir = folder(50, "Album.flac");
        let asked = std::cell::Cell::new(0);
        let counter = std::cell::Cell::new(0u64);
        let made_up = |_: &Path| {
            asked.set(asked.get() + 1);
            counter.set(counter.get() + 1);
            Some((2, counter.get()))
        };
        let found = real_entry_by(dir.path(), std::ffi::OsStr::new("ALBUM.FLAC"), &made_up).unwrap();
        assert_eq!(found, Some(dir.path().join("Album.flac")));
        assert!(asked.get() <= 2, "{} asked", asked.get());
    }

    #[test]
    fn a_name_in_another_unicode_form_is_still_found_by_a_sweep() {
        let dir = folder(5, "Cafe\u{301}.wav");
        let asked = std::cell::Cell::new(0);
        let found = real_entry_by(dir.path(), std::ffi::OsStr::new("Caf\u{e9}.wav"), &folding(&asked)).unwrap();
        assert_eq!(found, Some(dir.path().join("Cafe\u{301}.wav")));
    }

    /// One second of silence, a FLAC whose length can be read.
    fn silence() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../chilpa-decode/tests/fixtures/offline/silence.flac")
    }

    /// The file [`target`] says a sheet cuts; `None` when it cuts nothing.
    fn cut_by(sheet: &Path) -> std::io::Result<Option<PathBuf>> {
        target(sheet).map(|target| match target {
            Target::Cuts(audio) => Some(audio),
            Target::Nothing => None,
        })
    }

    #[test]
    fn a_folder_of_two_converted_sheets_cuts_neither() {
        // Two discs converted in one folder: which sheet a file belongs to
        // is not guessed from names.
        let dir = tempfile::tempdir().unwrap();
        for disc in ["CD1", "CD2"] {
            std::fs::copy(silence(), dir.path().join(format!("{disc}.flac"))).unwrap();
            let _ = sheet_in(dir.path(), &format!("{disc}.cue"), &format!("{disc}.wav"));
        }
        assert_eq!(cut_by(&dir.path().join("CD1.cue")).unwrap(), None);
        assert_eq!(cut_by(&dir.path().join("CD2.cue")).unwrap(), None);
    }

    #[test]
    fn a_sheet_beside_another_that_cannot_be_read_takes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(silence(), dir.path().join("image.flac")).unwrap();
        let (sheet, _) = sheet_in(dir.path(), "image.cue", "image.wav");
        let other = dir.path().join("image (UTF-8).cue");
        std::fs::write(&other, "REM padding\n".repeat(100_000)).unwrap();
        assert!(chilpa_tags::cue::read(&other).is_err(), "over the size a sheet may have");
        assert_eq!(cut_by(&sheet).unwrap(), None);
    }

    #[test]
    fn a_file_whose_length_cannot_be_read_is_not_taken() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("image.flac"), b"not a FLAC stream, though long enough to be probed as one").unwrap();
        let (sheet, _) = sheet_in(dir.path(), "image.cue", "image.wav");
        assert_eq!(cut_by(&sheet).unwrap(), None);
        std::fs::write(dir.path().join("image.flac"), b"").unwrap();
        assert_eq!(cut_by(&sheet).unwrap(), None, "nor an empty one");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn two_files_of_the_name_in_another_case_are_not_chosen_between() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(silence(), dir.path().join("image.flac")).unwrap();
        std::fs::copy(silence(), dir.path().join("IMAGE.FLAC")).unwrap();
        let (sheet, _) = sheet_in(dir.path(), "image.cue", "image.wav");
        assert_eq!(cut_by(&sheet).unwrap(), None);
    }

    #[test]
    fn a_file_that_ends_before_the_last_track_starts_is_not_taken() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(silence(), dir.path().join("image.flac")).unwrap();
        let sheet = dir.path().join("image.cue");
        let text = |last: &str| format!("FILE \"image.wav\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    INDEX 01 {last}\n");
        std::fs::write(&sheet, text("00:01:00")).unwrap();
        assert_eq!(cut_by(&sheet).unwrap(), None, "the last track would start where the second of silence ends");
        std::fs::write(&sheet, text("00:00:74")).unwrap();
        assert_eq!(cut_by(&sheet).unwrap(), Some(dir.path().join("image.flac")), "one CD frame before it, it is taken");
    }

    /// Sets a file's permissions and puts the old ones back when dropped, so
    /// the folder can be removed.
    #[cfg(unix)]
    struct Mode(PathBuf, u32);

    #[cfg(unix)]
    impl Mode {
        fn set(path: &Path, mode: u32) -> Mode {
            use std::os::unix::fs::PermissionsExt;
            let before = std::fs::metadata(path).unwrap().permissions().mode();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
            Mode(path.to_path_buf(), before)
        }
    }

    #[cfg(unix)]
    impl Drop for Mode {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(self.1));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_listed_does_not_say_what_its_sheet_cuts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(silence(), dir.path().join("image.flac")).unwrap();
        let (converted, _) = sheet_in(dir.path(), "image.cue", "image.wav");
        let (named, _) = sheet_in(dir.path(), "named.cue", "image.flac");
        let _mode = Mode::set(dir.path(), 0o300);
        assert!(std::fs::read_dir(dir.path()).is_err(), "permissions bind this user");
        assert!(cut_by(&converted).is_err(), "unknown, so the scan keeps what the sheet held");
        assert!(cut_by(&named).is_err(), "the same for a sheet that names its file");
    }

    #[cfg(unix)]
    #[test]
    fn a_converted_file_that_cannot_be_opened_does_not_say_what_its_sheet_cuts() {
        let dir = tempfile::tempdir().unwrap();
        let flac = dir.path().join("image.flac");
        std::fs::copy(silence(), &flac).unwrap();
        let (sheet, _) = sheet_in(dir.path(), "image.cue", "image.wav");
        let _mode = Mode::set(&flac, 0o000);
        assert!(std::fs::File::open(&flac).is_err(), "permissions bind this user");
        assert!(cut_by(&sheet).is_err(), "unknown, so the scan keeps what the sheet held");
    }

    #[test]
    fn a_track_start_lists_the_folder_once_and_reads_one_length_only_when_converted() {
        let count = |cell: &'static std::thread::LocalKey<std::cell::Cell<usize>>| cell.with(std::cell::Cell::get);
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(silence(), dir.path().join("image.flac")).unwrap();
        let (sheet, _) = sheet_in(dir.path(), "image.cue", "image.wav");
        for _ in 0..2 {
            let (listings, lengths) = (count(&LISTINGS), count(&LENGTHS));
            assert_eq!(audio_codec(&path_of(&sheet, 1)).as_deref(), Some("flac"));
            assert_eq!(count(&LISTINGS) - listings, 1, "one listing");
            assert!(count(&LENGTHS) - lengths <= 1, "one length read at most");
        }
        let named = tempfile::tempdir().unwrap();
        std::fs::copy(silence(), named.path().join("image.flac")).unwrap();
        let (sheet, _) = sheet_in(named.path(), "image.cue", "image.flac");
        let (listings, lengths) = (count(&LISTINGS), count(&LENGTHS));
        assert_eq!(audio_codec(&path_of(&sheet, 1)).as_deref(), Some("flac"));
        assert_eq!((count(&LISTINGS) - listings, count(&LENGTHS) - lengths), (1, 0), "a sheet that names its file reads no length");
        let (beside, _) = sheet_in(named.path(), "image.wav.cue", "image.wav");
        let lengths = count(&LENGTHS);
        assert!(audio_codec(&path_of(&beside, 1)).is_none());
        assert_eq!(count(&LENGTHS), lengths, "nor one beside another sheet");
    }
}
