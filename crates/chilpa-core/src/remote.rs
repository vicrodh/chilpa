//! Tracks that live on a server of mine (ADR-017).
//!
//! The queue names them with a `chilpa_models::RemoteEntry`. How to fetch
//! one -- the address, the credential -- belongs to the facade, which knows
//! the servers and holds the secrets. It installs an opener once, and the
//! player asks it as each track comes up. The player never sees a
//! credential; it gets a request and reads the bytes.

use chilpa_models::RemoteEntry;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

/// The loudness the source gives for a track and its album.
pub type Normalization = crate::loudness::Told;

/// Where a track is read from.

pub enum Media {
    Remote(chilpa_stream::RangedRequest),
    /// An open handle pins the exact verified bytes, even across a rename.
    File {file:std::fs::File,lease:Arc<dyn Send+Sync>},
}

pub struct Located {
    /// Provider gain replaces local normalization metadata, including a zero gain.
    pub normalization: Option<Normalization>,
    pub media: Media,
    /// The file's own extension ("flac", "m4a"). The address has none.
    pub extension: Option<String>,
    /// The exact MIME type of the bytes when the source provides one.
    pub mime: Option<String>,
    /// The server's name, as Settings shows it: an error names it.
    pub server: String,
    /// An observer bound to this exact resource, including preloaded resources.
    pub playback: Option<Arc<dyn crate::playback_events::Observer>>,
}

/// What the window shows while it plays. The file's own tags are on the
/// server; what the library knows of it stands in for them.
#[derive(Clone, Debug, Default)]
pub struct Described {
    pub duration: std::time::Duration,
    pub tags: chilpa_tags::Tags,
    pub artwork: Option<PathBuf>,
}

pub trait RemoteOpener: Send + Sync {
    fn locate(&self, entry: &RemoteEntry) -> Result<Located, String>;
    fn describe(&self, entry: &RemoteEntry) -> Described;
    /// The track could not be opened. The facade decides whether its server
    /// stopped answering, and how fast to ask again: nothing else. It is not
    /// told which play asked, and it says nothing of any queue: the play
    /// that reaches the track says it passed it over.
    fn failed(&self, _entry: &RemoteEntry, _why: &str) {}
}

static OPENER: RwLock<Option<Arc<dyn RemoteOpener>>> = RwLock::new(None);

/// The frames of the remote tracks opened last, for the event that
/// announces each: the decoder knows them exactly and the server only to the
/// second. A few, not one: two players (a test, a relaunch on another
/// output) may open one each before either announces.
static OPENED: Mutex<Vec<(PathBuf, u64)>> = Mutex::new(Vec::new());
/// And the codec each was decoded with, which its address does not say.
static CODECS: Mutex<Vec<(PathBuf, &'static str)>> = Mutex::new(Vec::new());
const REMEMBERED: usize = 8;

/// Sets who fetches remote tracks. The facade calls it once, at startup.
pub fn install(opener: Arc<dyn RemoteOpener>) {
    *OPENER.write().unwrap_or_else(|e| e.into_inner()) = Some(opener);
}

fn opener() -> Option<Arc<dyn RemoteOpener>> {
    OPENER.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn entry(path: &Path) -> Option<RemoteEntry> {
    path.to_str().and_then(RemoteEntry::parse)
}

/// What a remote track opened as.
pub(crate) enum Opened {
    /// For the decoder, with the observer bound to it and its loudness.
    Pcm(chilpa_decode::Decoded, Option<Arc<dyn crate::playback_events::Observer>>, Option<Normalization>),
    /// A DSF or a DSDIFF, read as it is, as a file on disk is. Its first
    /// bytes say which, whatever the server calls it. With the observer
    /// bound to it.
    Dsd(Box<dyn chilpa_dsd::DsdSource>, Option<Arc<dyn crate::playback_events::Observer>>),
}

/// A verified copy and the lease that keeps it, read as one.
struct Pinned {
    file: std::fs::File,
    _lease: Arc<dyn Send + Sync>,
}

impl std::io::Read for Pinned {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        std::io::Read::read(&mut self.file, buf)
    }
}

impl std::io::Seek for Pinned {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        std::io::Seek::seek(&mut self.file, to)
    }
}

/// Opens a remote track: DSD as it is, anything else for the decoder.
pub(crate) fn open(path: &Path, entry: &RemoteEntry) -> Result<Opened, String> {
    let Some(opener) = opener() else {
        return Err(chilpa_i18n::t("this track is on a server, and servers are not connected"));
    };
    let opened = opener.locate(entry).and_then(|located| {
        let (server, playback) = (located.server, located.playback);
        let named = |e: String| if server.is_empty() { e } else { chilpa_i18n::t_args("the track on {} could not be read: {}", &[&server, &e]) };
        let decoded = match located.media {
            Media::Remote(request) => {
                let mut file = chilpa_stream::Ranged::open(request).map_err(|e| named(e.to_string()))?;
                if let Some(container) = chilpa_dsd::Container::of(&mut file).map_err(|e| named(e.to_string()))? {
                    return container.read(Box::new(file)).map(|reader| Opened::Dsd(reader, playback)).map_err(|e| named(e.to_string()));
                }
                chilpa_decode::Decoded::open_remote(file, located.extension.as_deref())
            }
            Media::File {mut file,lease} => {
                if let Some(container) = chilpa_dsd::Container::of(&mut file).map_err(|e| named(e.to_string()))? {
                    return container.read(Box::new(Pinned { file, _lease: lease })).map(|reader| Opened::Dsd(reader, playback)).map_err(|e| named(e.to_string()));
                }
                chilpa_decode::Decoded::open_file(file, located.extension.as_deref())
                    .map(|mut decoded| {decoded.pin(lease);decoded})
            }
        };
        decoded.map(|decoded| Opened::Pcm(decoded, playback, located.normalization.and_then(Normalization::valid))).map_err(|e| named(e.to_string()))
    });
    match opened {
        Ok(Opened::Dsd(reader, playback)) => Ok(Opened::Dsd(reader, playback)),
        Ok(Opened::Pcm(decoded, playback, normalization)) => {
            if !decoded.codec().is_empty() {
                let mut codecs = CODECS.lock().unwrap_or_else(|e| e.into_inner());
                codecs.retain(|(p, _)| p != path);
                codecs.push((path.to_path_buf(), decoded.codec()));
                if codecs.len() > REMEMBERED {
                    codecs.remove(0);
                }
            }
            if let Some(frames) = decoded.frame_count() {
                let mut opened = OPENED.lock().unwrap_or_else(|e| e.into_inner());
                opened.retain(|(p, _)| p != path);
                opened.push((path.to_path_buf(), frames));
                if opened.len() > REMEMBERED {
                    opened.remove(0);
                }
            }
            Ok(Opened::Pcm(decoded, playback, normalization))
        }
        Err(why) => {
            opener.failed(entry, &why);
            Err(why)
        }
    }
}

/// The codec a remote track that was opened is decoded with.
pub fn opened_codec(path: &str) -> Option<&'static str> {
    CODECS.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|(p, _)| p.to_str() == Some(path)).map(|(_, c)| *c)
}

/// What to announce for a remote track that just started.
pub(crate) fn describe(path: &Path, entry: &RemoteEntry) -> (Described, Option<u64>) {
    let described = opener().map(|o| o.describe(entry)).unwrap_or_default();
    let frames = OPENED.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|(p, _)| p == path).map(|(_, f)| *f);
    (described, frames)
}

/// A remote track's name, as the library knows it: what a queue shows
/// before the track plays. `None` for anything that is not one, or when
/// nobody can say.
pub fn title(path: &Path) -> Option<String> {
    let entry = entry(path)?;
    opener()?.describe(&entry).tags.title
}

/// I resolve an original external asset with the same opener as playback.
/// Only the facade's network worker calls this; credentials stay there.
pub fn external(entry: &RemoteEntry) -> Result<(Located, Described), String> {
    let opener = opener().ok_or_else(|| chilpa_i18n::t("this track is on a server, and servers are not connected"))?;
    Ok((opener.locate(entry)?, opener.describe(entry)))
}

/// Validation runs on the download worker and never opens an audio output.
pub fn validate_copy(mut file: std::fs::File, extension: Option<&str>, cancelled:impl Fn()->bool) -> Result<String,String> {
    match chilpa_dsd::Container::of(&mut file).map_err(|error| error.to_string())? {
        Some(container) => validate_dsd(container, file, cancelled),
        None => chilpa_decode::verification::file(file,extension,cancelled).map_err(|error| error.to_string()),
    }
}

/// A DSD copy is whole when it is as long as its header says, and every
/// block of its audio reads: the reader takes a short file for a read
/// error, not for the end.
fn validate_dsd(container: chilpa_dsd::Container, mut file: std::fs::File, cancelled: impl Fn() -> bool) -> Result<String, String> {
    let incomplete = || chilpa_i18n::t("The download is incomplete. Try again.");
    let mut head = [0u8; 20];
    std::io::Read::read_exact(&mut file, &mut head).map_err(|_| incomplete())?;
    let declared = match container {
        // "DSD ", the chunk's size, then the whole file's.
        chilpa_dsd::Container::Dsf => u64::from_le_bytes(head[12..20].try_into().unwrap_or_default()),
        // "FRM8" and the size of everything after its 12 bytes.
        chilpa_dsd::Container::Dff => u64::from_be_bytes(head[4..12].try_into().unwrap_or_default()).saturating_add(12),
    };
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    if length < declared {
        return Err(incomplete());
    }
    std::io::Seek::rewind(&mut file).map_err(|error| error.to_string())?;
    let mut reader = container.read(Box::new(file)).map_err(|error| error.to_string())?;
    if reader.info().samples == 0 {
        return Err(chilpa_i18n::t("the length of the track is not known"));
    }
    loop {
        if cancelled() {
            return Err(chilpa_i18n::t("Download cancelled."));
        }
        if reader.next_block().map_err(|error| error.to_string())?.is_none() {
            break;
        }
    }
    if cancelled() {
        return Err(chilpa_i18n::t("Download cancelled."));
    }
    Ok(match container {
        chilpa_dsd::Container::Dsf => "dsf",
        chilpa_dsd::Container::Dff => "dff",
    }
    .to_string())
}
