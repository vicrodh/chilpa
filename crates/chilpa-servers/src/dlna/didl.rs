//! What a listing says: the DIDL-Lite a `Browse` or a `Search` answers,
//! read into containers and tracks.

use super::*;
use crate::model::Track;
use crate::text::artist_line;
use std::borrow::Cow;

/// Prefixes some servers use without declaring them, which no XML reader
/// accepts, and what they stand for.
const PREFIXES: [(&str, &str); 6] = [
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("upnp", "urn:schemas-upnp-org:metadata-1-0/upnp/"),
    ("dlna", "urn:schemas-dlna-org:metadata-1-0/"),
    ("sec", "http://www.sec.co.kr/"),
    ("pv", "http://www.pv.com/pvns/"),
    ("av", "urn:schemas-sony-com:av"),
];

/// A container a page listed.
pub(super) struct Folder {
    pub(super) id: String,
    /// What it is: the container its `refID` names, or itself.
    pub(super) same: String,
    pub(super) title: String,
    /// Its `upnp:albumArtURI`, as kept (`kept`); empty when it has none.
    pub(super) art: String,
    /// Its `upnp:class`.
    pub(super) class: String,
}

/// What one page listed: containers, the tracks among its items, and how
/// many of its items were songs (audio, read or not), video or pictures,
/// or anything else; and the first of those others, by id and title, as a
/// server's settings list their values.
#[derive(Default)]
pub(super) struct Listing {
    pub(super) folders: Vec<Folder>,
    pub(super) tracks: Vec<Track>,
    pub(super) audio: usize,
    pub(super) pictures: usize,
    pub(super) others: Vec<(String, String)>,
}

/// What a container holds, as far as music goes: told by its class, or by
/// a look at its first page (`holds_of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    /// Songs, containers of music, or a class that is music's.
    Music,
    /// Containers that do not say what they hold: it may hold music.
    Unknown,
    /// Nothing at all.
    Empty,
    /// Only video or pictures.
    Pictures,
    /// Only items that are not songs, as a server's own settings are.
    Others,
}

impl Holds {
    /// Whether it may be chosen as music and walked.
    pub fn music(self) -> bool {
        matches!(self, Holds::Music | Holds::Unknown)
    }
}

/// Classes of containers that hold music by what they are, and ones that
/// hold none by what they are (UPnP AV ContentDirectory, appendix B).
const MUSIC_CLASSES: [&str; 4] = [
    "object.container.album.musicAlbum",
    "object.container.person.musicArtist",
    "object.container.genre.musicGenre",
    "object.container.playlistContainer",
];
const PICTURE_CLASSES: [&str; 3] = [
    "object.container.album.photoAlbum",
    "object.container.genre.movieGenre",
    "object.container.channelGroup.videoChannelGroup",
];

pub(super) fn class_holds(class: &str) -> Option<Holds> {
    let class = class.trim();
    if MUSIC_CLASSES.iter().any(|c| class.starts_with(c)) {
        Some(Holds::Music)
    } else if PICTURE_CLASSES.iter().any(|c| class.starts_with(c)) {
        Some(Holds::Pictures)
    } else {
        None
    }
}

/// What a container holds, by what its first page lists.
pub(super) fn holds_of(listing: &Listing) -> Holds {
    let classes: Vec<Option<Holds>> = listing.folders.iter().map(|f| class_holds(&f.class)).collect();
    if listing.audio > 0 || classes.contains(&Some(Holds::Music)) {
        Holds::Music
    } else if classes.contains(&None) {
        Holds::Unknown
    } else if !listing.others.is_empty() {
        Holds::Others
    } else if listing.pictures > 0 || !classes.is_empty() {
        Holds::Pictures
    } else {
        Holds::Empty
    }
}

/// The container a walk groups the records of `folder` under: the folder
/// itself, or, when it is one disc of a set ("CD1", "Disc 2 - Live"), the
/// one its parent is grouped under. The scan of local files reads a disc's
/// folder the same way (`chilpa_library::album_folder`), so the two discs
/// of a record are one record here too.
pub(super) fn grouped_under(folder: &Folder, parent: &str) -> String {
    if is_disc(&folder.title) {
        parent.to_string()
    } else {
        folder.id.clone()
    }
}

/// A container named for one disc: a disc word, its number, and at most a
/// subtitle after a separator. "Now 75 - CD1" is a record, not a disc.
pub(super) fn is_disc(title: &str) -> bool {
    let lower = title.trim().to_lowercase();
    // Longest first, so "disco" is not read as "disc" and an "o".
    let Some(rest) = ["disco", "disc", "disk", "cd"]
        .into_iter()
        .find_map(|word| lower.strip_prefix(word))
    else {
        return false;
    };
    let rest = rest.trim_start_matches([' ', '_', '-', '.']);
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || rest[..digits].parse::<u16>().map_or(true, |n| n == 0) {
        return false;
    }
    let tail = rest[digits..].trim_start();
    tail.is_empty() || tail.starts_with(['-', '\u{2013}', ':', '(', '['])
}

/// What a page lists. `regroup` is the container a walk reads and the one
/// its records are grouped under, when they differ (`grouped_under`);
/// `art` is the container's art, for a track that names none; `folders`
/// are the folders the container is, when it is one of the server's own.
pub(super) fn listing(
    server: &Server,
    didl: &str,
    regroup: Option<(&str, &str)>,
    art: Option<&str>,
    folders: Option<&[String]>,
) -> Result<Listing, Failure> {
    let mut out = Listing::default();
    if didl.trim().is_empty() {
        return Ok(out);
    }
    let (didl, _) = super::soap::allowed_only(didl);
    let text = declare_missing(&didl);
    let doc = parse(&text).ok_or_else(not_a_listing)?;
    for node in doc.root_element().children().filter(|n| n.is_element()) {
        if node.has_tag_name("container") {
            if let Some(id) = node
                .attribute("id")
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                let same = node
                    .attribute("refID")
                    .map(str::trim)
                    .filter(|r| !r.is_empty())
                    .unwrap_or(id);
                out.folders.push(Folder {
                    id: id.to_string(),
                    same: same.to_string(),
                    title: field(node, "title"),
                    art: art_of(server, node).unwrap_or_default(),
                    class: field(node, "class"),
                });
            }
        } else if node.has_tag_name("item") {
            let class = field(node, "class");
            if class.starts_with("object.item.audioItem") {
                out.audio += 1;
            } else if class.starts_with("object.item.videoItem") || class.starts_with("object.item.imageItem") {
                out.pictures += 1;
            } else if out.others.len() < SETTINGS {
                let id = node.attribute("id").map(str::trim).unwrap_or("");
                if !id.is_empty() {
                    out.others.push((id.to_string(), field(node, "title")));
                }
            }
            out.tracks.extend(track(server, node, regroup, art, folders));
        }
    }
    Ok(out)
}

/// An item, when it is a track with an original Chilpa can read.
fn track(
    server: &Server,
    node: roxmltree::Node<'_, '_>,
    regroup: Option<(&str, &str)>,
    art: Option<&str>,
    folders: Option<&[String]>,
) -> Option<Track> {
    let class = field(node, "class");
    if !class.starts_with("object.item.audioItem")
        || class.starts_with("object.item.audioItem.audioBroadcast")
    {
        return None;
    }
    let reference = node
        .attribute("refID")
        .map(str::trim)
        .filter(|r| !r.is_empty());
    let id = reference
        .or_else(|| node.attribute("id").map(str::trim))
        .filter(|id| !id.is_empty())?
        .to_string();
    let original = node
        .children()
        .filter(|n| n.has_tag_name("res"))
        .find_map(|res| original(server, res))?;
    let names = performers(node);
    let artist = if names.is_empty() {
        field(node, "creator")
    } else {
        artist_line(&names)
    };
    let album = field(node, "album");
    let album_artist = node
        .children()
        .find(|n| {
            n.has_tag_name("albumArtist")
                || (n.has_tag_name("artist")
                    && n.attribute("role")
                        .is_some_and(|r| r.trim().eq_ignore_ascii_case("AlbumArtist")))
        })
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
        .unwrap_or_default();
    // A record is grouped the way the library groups local files: its
    // title in the folder that holds it, the container here, and a disc's
    // folder stands for the one above it (`grouped_under`). A reference sits
    // in a view the server made up, not a folder, so there the record artist
    // decides, when the server says it: an empty id is the library's own
    // title and album artist.
    let parent = node.attribute("parentID").unwrap_or("").trim();
    // A track the server names no record for, in the folder of the server's
    // own that holds the file and not in a view: the library reads a record
    // from that folder, grouped as any other is.
    let folder = match (regroup, folders) {
        (Some((container, _)), Some(folders))
            if album.is_empty() && reference.is_none() && parent == container && !folders.is_empty() =>
        {
            folders.to_vec()
        }
        _ => Vec::new(),
    };
    let parent = match regroup {
        Some((container, under)) if parent == container => under,
        _ => parent,
    };
    let album_id = if !folder.is_empty() {
        format!("{parent}\u{1f}")
    } else if album.is_empty() || (reference.is_some() && !album_artist.is_empty()) {
        String::new()
    } else {
        format!("{parent}\u{1f}{album}")
    };
    let mut genres: Vec<String> = Vec::new();
    for genre in node
        .children()
        .filter(|n| n.has_tag_name("genre"))
        .filter_map(|n| n.text())
        .map(str::trim)
    {
        // Plex Media Server writes "Unknown" for a track without one.
        if !genre.is_empty()
            && !genre.eq_ignore_ascii_case("Unknown")
            && !genres.iter().any(|g| g == genre)
        {
            genres.push(genre.to_string());
        }
    }
    // Its own art, or the container's when it names none.
    let cover = art_of(server, node)
        .or_else(|| art.filter(|a| !a.is_empty()).map(str::to_string));
    let mut track = Track {
        id,
        title: field(node, "title"),
        artist,
        artists: if names.len() > 1 { names } else { Vec::new() },
        album,
        album_artist,
        album_id,
        cover,
        disc: number(&field(node, "originalDiscNumber")),
        discs: None,
        number: number(&field(node, "originalTrackNumber")),
        year: year(&field(node, "date")),
        genres,
        duration_ms: original.duration_ms,
        codec: original.codec.clone(),
        bits: original.bits,
        rate: original.rate,
        channels: original.channels,
        kbps: original.kbps,
        isrc: None,
        recording_mbid: None,
        revision: None,
        added_at: None,
        complete: true,
        gain: Default::default(),
        folder,
        credits: crate::model::Credits {
            composers: artists_with_role(node, &["composer"]),
            roles: ["conductor", "orchestra", "ensemble", "choir", "chorus"].into_iter()
                .flat_map(|role| artists_with_role(node, &[role]).into_iter().map(move |name| (role.to_string(), name))).collect(),
            ..Default::default()
        },
        explicit: None,
    };
    let stamp = fingerprint(&format!(
        "{}\u{1f}{:?}\u{1f}{}",
        track.described(), original.size, original.url
    ));
    track.revision = Some(format!("{stamp:016x} {}", original.url));
    Some(track)
}

/// The art an item or a container names, as kept (`kept`): its
/// `upnp:albumArtURI`, or else a `res` that is an image, the way some
/// servers give a cover. Only on the server's own host.
fn art_of(server: &Server, node: roxmltree::Node<'_, '_>) -> Option<String> {
    let on_host = |uri: &str| {
        resolve(&server.address, uri)
            .and_then(|url| kept_on(&server.address, &server.details.hosts, &url))
    };
    let named = node
        .children()
        .filter(|n| n.has_tag_name("albumArtURI"))
        .filter_map(|n| n.text())
        .find_map(&on_host);
    named.or_else(|| {
        node.children()
            .filter(|n| n.has_tag_name("res"))
            .filter(|res| {
                res.attribute("protocolInfo")
                    .and_then(|info| info.split(':').nth(2))
                    .is_some_and(|mime| mime.trim().to_ascii_lowercase().starts_with("image/"))
            })
            .filter_map(|res| res.text())
            .find_map(&on_host)
    })
}

fn artists_with_role(node: roxmltree::Node<'_, '_>, wanted: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for artist in node.children().filter(|n| n.has_tag_name("artist")) {
        let role = artist
            .attribute("role")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !wanted.contains(&role.as_str()) {
            continue;
        }
        if let Some(name) = artist.text().map(str::trim).filter(|n| !n.is_empty()) {
            if !names.iter().any(|known| known == name) {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// The performers an item names: its artists without a role, or with the
/// role of one who plays. A composer or a record artist is not one.
fn performers(node: roxmltree::Node<'_, '_>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for artist in node.children().filter(|n| n.has_tag_name("artist")) {
        let role = artist
            .attribute("role")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !matches!(role.as_str(), "" | "performer" | "artist") {
            continue;
        }
        if let Some(name) = artist.text().map(str::trim).filter(|n| !n.is_empty()) {
            if !names.iter().any(|known| known == name) {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// The original of the item `id` in a `BrowseMetadata` answer: where it is,
/// whole, and the `protocolInfo` the server gives it.
pub(super) fn original_of(server: &Server, didl: &str, id: &str) -> Option<Res> {
    let (didl, _) = super::soap::allowed_only(didl);
    let text = declare_missing(&didl);
    let doc = parse(&text)?;
    let item = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("item") && n.attribute("id").map(str::trim) == Some(id))?;
    item.children()
        .filter(|n| n.has_tag_name("res"))
        .find_map(|res| {
            let found = original(server, res)?;
            Some(Res {
                url: absolute(&server.address, &found.url),
                protocol_info: res.attribute("protocolInfo")?.trim().to_string(),
            })
        })
}

/// An original among an item's `res`.
struct Original {
    /// As kept: a path on the server, or a whole address on its host.
    url: String,
    codec: Option<String>,
    duration_ms: u64,
    rate: Option<u32>,
    bits: Option<u8>,
    channels: Option<u16>,
    kbps: Option<u32>,
    size: Option<u64>,
}

fn original(server: &Server, res: roxmltree::Node<'_, '_>) -> Option<Original> {
    let info = res.attribute("protocolInfo")?;
    let mut parts = info.splitn(4, ':');
    let (protocol, _network, mime, flags) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next().unwrap_or(""),
    );
    // Converted on the fly is never the original, whatever else it says.
    if !protocol.trim().eq_ignore_ascii_case("http-get")
        || flags
            .split(';')
            .any(|flag| flag.trim().eq_ignore_ascii_case("DLNA.ORG_CI=1"))
    {
        return None;
    }
    let codec = match codec_of(mime)? {
        Some("dsd") => Some(dsd_profile(flags).unwrap_or("dsd")),
        codec => codec,
    };
    let url = resolve(&server.address, res.text()?)
        .and_then(|url| kept_on(&server.address, &server.details.hosts, &url))?;
    let attribute = |name: &str| {
        res.attribute(name)
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|n| *n > 0)
    };
    Some(Original {
        url,
        codec: codec.map(str::to_string),
        duration_ms: res.attribute("duration").and_then(duration_ms).unwrap_or(0),
        rate: attribute("sampleFrequency").and_then(|n| u32::try_from(n).ok()),
        bits: attribute("bitsPerSample").and_then(|n| u8::try_from(n).ok()),
        channels: attribute("nrAudioChannels").and_then(|n| u16::try_from(n).ok()),
        // UPnP states it in bytes per second.
        kbps: attribute("bitrate").and_then(|n| u32::try_from(n.saturating_mul(8) / 1000).ok()),
        size: attribute("size"),
    })
}

/// The DSD container a `res` names in its DLNA profile, for a type that
/// says only DSD (`audio/x-dsd`, as MiniDLNA gives it).
fn dsd_profile(flags: &str) -> Option<&'static str> {
    flags.split(';').find_map(|flag| {
        let (name, value) = flag.split_once('=')?;
        if !name.trim().eq_ignore_ascii_case("DLNA.ORG_PN") {
            return None;
        }
        match value.trim().to_ascii_uppercase().as_str() {
            "DSF" => Some("dsf"),
            "DFF" | "DSDIFF" => Some("dff"),
            _ => None,
        }
    })
}

/// What a `res` type says of its file. `None` when Chilpa does not read it
/// as it is: not audio, or raw PCM a renderer is fed. Otherwise its codec,
/// when the type names one; `dsd` when it says DSD and not which container.
fn codec_of(mime: &str) -> Option<Option<&'static str>> {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    Some(match mime.as_str() {
        "audio/flac" | "audio/x-flac" | "application/flac" | "application/x-flac" => Some("flac"),
        "audio/mpeg" | "audio/mp3" | "audio/x-mp3" | "audio/mpeg3" => Some("mp3"),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => Some("m4a"),
        "audio/ogg" | "audio/x-ogg" | "application/ogg" | "audio/vorbis" => Some("ogg"),
        "audio/opus" => Some("opus"),
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => Some("wav"),
        "audio/aiff" | "audio/x-aiff" => Some("aiff"),
        "audio/x-wavpack" | "audio/wavpack" => Some("wavpack"),
        "audio/x-ape" | "audio/ape" | "audio/x-monkeys-audio" => Some("ape"),
        "audio/l8" | "audio/l16" | "audio/l24" | "audio/lpcm" => return None,
        "audio/x-dsf" | "audio/dsf" => Some("dsf"),
        "audio/x-dff" | "audio/dff" => Some("dff"),
        "audio/x-dsd" | "audio/dsd" => Some("dsd"),
        other if other.starts_with("audio/") => None,
        _ => return None,
    })
}

/// `H+:MM:SS[.F+]`, as `res@duration` writes it, in milliseconds.
pub(super) fn duration_ms(text: &str) -> Option<u64> {
    let mut parts = text.trim().split(':');
    let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (hours, minutes): (u64, u64) = (hours.parse().ok()?, minutes.parse().ok()?);
    let (whole, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    let whole: u64 = whole.parse().ok()?;
    if hours > 1_000 || minutes > 59 || whole > 59 {
        return None;
    }
    // Decimal, or F0/F1: only its first three digits count.
    let digits: String = fraction
        .chars()
        .take_while(char::is_ascii_digit)
        .take(3)
        .collect();
    let millis = format!("{digits:0<3}").parse::<u64>().unwrap_or(0);
    Some(((hours * 60 + minutes) * 60 + whole) * 1_000 + millis)
}

fn number(text: &str) -> Option<u16> {
    text.parse::<u16>().ok().filter(|n| *n > 0)
}

/// The year of a `dc:date` ("2016-01-08", "2016").
fn year(text: &str) -> Option<u32> {
    text.get(..4)
        .and_then(|y| y.parse::<u32>().ok())
        .filter(|y| (1000..=9999).contains(y))
}

/// The DIDL-Lite with the usual prefixes declared on its root, when it uses
/// them and they are missing there.
pub(super) fn declare_missing(didl: &str) -> Cow<'_, str> {
    let Some(start) = didl.find("<DIDL-Lite") else {
        return Cow::Borrowed(didl);
    };
    let open = start + "<DIDL-Lite".len();
    let root = didl[open..].split('>').next().unwrap_or("");
    let missing: String = PREFIXES
        .iter()
        .filter(|(prefix, _)| {
            !root.contains(&format!("xmlns:{prefix}=")) && didl.contains(&format!("{prefix}:"))
        })
        .map(|(prefix, uri)| format!(" xmlns:{prefix}=\"{uri}\""))
        .collect();
    if missing.is_empty() {
        return Cow::Borrowed(didl);
    }
    Cow::Owned(format!("{}{missing}{}", &didl[..open], &didl[open..]))
}
