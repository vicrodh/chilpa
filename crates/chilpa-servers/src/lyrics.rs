//! The lyrics a server keeps for one of its own tracks. A server is never
//! asked to find lyrics by name.
//!
//! - **OpenSubsonic** answers `getLyricsBySongId` when it advertises the
//!   `songLyrics` extension. A line's `start` and the lyrics' `offset` are
//!   milliseconds, and a positive offset shows the lyrics sooner: a line is
//!   due at `start - offset`. Unsynced lines have no `start`. Several
//!   versions may come back: a synced one is taken first. The classic
//!   `getLyrics` searches by artist and title, and some servers go to the
//!   web for it: it is not used.
//!
//!   Version 2 of the extension times words and syllables (`cueLine`), and
//!   sends them only to a client that asks with `enhanced=true`: without it
//!   the lines come with their word stamps taken out (Navidrome since
//!   0.63). Asked so, a server also sends translations and pronunciations
//!   as entries of another `kind`; they are not the lyrics sung and are not
//!   read. A cue places its piece in `cueLine.value` by bytes, `byteEnd`
//!   included, and the offset moves it as it moves the line.
//! - **Jellyfin** (10.9 and later) answers `/Audio/{id}/Lyrics` with the
//!   lyrics it found for the file, `Start` in ticks of 100 ns, and 404 when
//!   there are none. `Start` is read as it comes, the way Jellyfin's own
//!   client shows it; its `Metadata.Offset` is not applied. From 10.11 a
//!   line timed word by word carries `Cues`, each from a `Position` in the
//!   line's `Text` counted in UTF-16 units, as .NET counts characters.
//! - **Plex** keeps lyrics as a stream of the track's part, not read until
//!   it is seen on a server that has some.
//! - **A media server** keeps none.
//!
//! Words travel to `chilpa-lyrics` as enhanced LRC: `<mm:ss.mmm>` before
//! each timed piece of a line.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::model::{Credential, Failure, Kind, Server};
use crate::net::{Net, Request};
use crate::text::encode;
use crate::{jellyfin, subsonic};

/// The lyrics a server gave, in a form `chilpa-lyrics` reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lyrics {
    /// Timed lines, as LRC; a line the server timed word by word carries
    /// enhanced LRC's word stamps.
    Lrc(String),
    /// Lines with no time.
    Plain(String),
}

/// The extension a Subsonic server needs to be asked.
const EXTENSION: &str = "songLyrics";

/// Whether this server can be asked for a track's lyrics at all.
pub fn offered(server: &Server) -> bool {
    match server.kind {
        Kind::Subsonic => server.details.supports_extension(EXTENSION, 1),
        Kind::Jellyfin => true,
        Kind::Plex | Kind::Dlna => false,
    }
}

/// The lyrics of track `id`, or `None` when the server has none for it.
pub fn lyrics(net: &dyn Net, server: &Server, key: &Credential, id: &str, timeout: Duration) -> Result<Option<Lyrics>, Failure> {
    if !offered(server) {
        return Ok(None);
    }
    match server.kind {
        Kind::Subsonic => {
            // Version 2 sends the timing of each word only when asked.
            let words = if server.details.supports_extension(EXTENSION, 2) { "&enhanced=true" } else { "" };
            let mut request = Request::get(subsonic::url(server, "getLyricsBySongId", Some(key), &format!("&id={}{words}", encode(id)))?, Vec::new());
            request.timeout = timeout;
            match subsonic::send(net, request, not_found) {
                Ok(response) => Ok(from_subsonic(&response)),
                Err(Failure::Gone(_)) => Ok(None),
                Err(failure) => Err(failure),
            }
        }
        Kind::Jellyfin => {
            let mut request = Request::get(format!("{}/Audio/{}/Lyrics", server.address, encode(id)), jellyfin::headers(&server.client, Some(key)));
            request.timeout = timeout;
            let reply = net.send(&request).map_err(Failure::Unreachable)?;
            if reply.status == 404 {
                return Ok(None);
            }
            Ok(from_jellyfin(&jellyfin::read(&reply)?))
        }
        Kind::Plex | Kind::Dlna => Ok(None),
    }
}

/// Subsonic's errors, where "not found" (70) is that there are no lyrics
/// for the song.
fn not_found(error: &Value) -> Failure {
    match error.get("code").and_then(Value::as_i64) {
        Some(70) => Failure::Gone(String::new()),
        _ => subsonic::error_of(error),
    }
}

/// `lyricsList` of an OpenSubsonic answer.
fn from_subsonic(response: &Value) -> Option<Lyrics> {
    // An entry with no `kind` is the lyrics sung (`main`).
    let versions: Vec<&Value> = response
        .get("lyricsList")?
        .get("structuredLyrics")?
        .as_array()?
        .iter()
        .filter(|version| version.get("kind").and_then(Value::as_str).is_none_or(|kind| kind == "main"))
        .collect();
    let lines = |version: &Value| version.get("line").and_then(Value::as_array).cloned().unwrap_or_default();
    let synced = versions.iter().copied().find(|version| version.get("synced").and_then(Value::as_bool) == Some(true) && !lines(version).is_empty());
    if let Some(version) = synced {
        let offset = version.get("offset").and_then(Value::as_i64).unwrap_or(0);
        let at = |start: i64| start.saturating_sub(offset).max(0) as u64;
        let words = subsonic_words(version, &at);
        let timed = lines(version)
            .iter()
            .enumerate()
            .filter_map(|(index, line)| {
                let start = at(line.get("start")?.as_i64()?);
                Some((start, words.get(&(index as u64)).cloned().unwrap_or_else(|| text(line, "value"))))
            })
            .collect::<Vec<_>>();
        return lrc(&timed);
    }
    let version = versions.iter().copied().find(|version| !lines(version).is_empty())?;
    plain(lines(version).iter().map(|line| text(line, "value")))
}

/// The words of the lines an OpenSubsonic server timed one by one, as
/// enhanced LRC, by the position of their line in `line`.
///
/// A line sung by several voices has a cue line for each, the lead's first.
/// Only that one is read: its text is the lead's words alone, and LRC has
/// no way to say a word is a backing voice's, so one read with them would
/// light up as the lead.
fn subsonic_words(version: &Value, at: &dyn Fn(i64) -> u64) -> BTreeMap<u64, String> {
    let mut seen = BTreeSet::new();
    let mut words = BTreeMap::new();
    for cue_line in version.get("cueLine").and_then(Value::as_array).into_iter().flatten() {
        let Some(index) = cue_line.get("index").and_then(Value::as_u64) else { continue };
        if !seen.insert(index) {
            continue;
        }
        let value = cue_line.get("value").and_then(Value::as_str).unwrap_or_default();
        let cues = cue_line
            .get("cue")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|cue| {
                Some(Cue {
                    from: usize::try_from(cue.get("byteStart")?.as_u64()?).ok()?,
                    to: usize::try_from(cue.get("byteEnd")?.as_u64()?).ok()?.checked_add(1)?,
                    start: at(cue.get("start")?.as_i64()?),
                    end: cue.get("end").and_then(Value::as_i64).map(at),
                })
            })
            .collect::<Option<Vec<_>>>();
        if let Some(line) = cues.and_then(|cues| stamped(value, &cues)) {
            words.insert(index, line);
        }
    }
    words
}

/// A Jellyfin `LyricDto`.
fn from_jellyfin(answer: &Value) -> Option<Lyrics> {
    let lines = answer.get("Lyrics")?.as_array()?;
    // Ticks of 100 ns.
    let starts: Vec<u64> = lines.iter().filter_map(|line| Some(line.get("Start")?.as_u64()? / 10_000)).collect();
    let synced = answer.get("Metadata").and_then(|m| m.get("IsSynced")).and_then(Value::as_bool).unwrap_or(!starts.is_empty());
    if synced && starts.len() == lines.len() && !starts.is_empty() {
        let timed: Vec<(u64, String)> = lines.iter().zip(starts).map(|(line, start)| (start, jellyfin_words(line).unwrap_or_else(|| text(line, "Text")))).collect();
        return lrc(&timed);
    }
    plain(lines.iter().map(|line| text(line, "Text")))
}

/// The words of a Jellyfin line, as enhanced LRC.
///
/// A cue's piece runs from its `Position` to the next cue's, and the last
/// one to the end of the line. `EndPosition` is not read: Jellyfin counts
/// it past the word, while Navidrome's Jellyfin API counts both positions
/// in bytes and stops at the word's last one. Cut at the starts, the line
/// keeps all its text either way.
fn jellyfin_words(line: &Value) -> Option<String> {
    let text = line.get("Text")?.as_str()?;
    let found = line
        .get("Cues")?
        .as_array()?
        .iter()
        .map(|cue| {
            let from = byte_of(text, cue.get("Position")?.as_u64()?)?;
            Some((from, cue.get("Start")?.as_u64()? / 10_000, cue.get("End").and_then(Value::as_u64).map(|end| end / 10_000)))
        })
        .collect::<Option<Vec<_>>>()?;
    let cues: Vec<Cue> = found
        .iter()
        .enumerate()
        .map(|(i, &(from, start, end))| Cue { from, to: found.get(i + 1).map_or(text.len(), |next| next.0), start, end })
        .collect();
    stamped(text, &cues)
}

/// The byte of `text` where UTF-16 unit `units` starts, if a character
/// starts there.
fn byte_of(text: &str, units: u64) -> Option<usize> {
    let mut counted = 0u64;
    for (byte, character) in text.char_indices() {
        if counted == units {
            return Some(byte);
        }
        counted += character.len_utf16() as u64;
    }
    (counted == units).then_some(text.len())
}

/// A piece of a line the server timed: where it sits in the line's text,
/// in bytes, the end excluded, and when it is sung, in milliseconds.
struct Cue {
    from: usize,
    to: usize,
    start: u64,
    end: Option<u64>,
}

/// A line's text with its pieces stamped as enhanced LRC writes them:
/// `<mm:ss.mmm>` before each one, and after it as well when it ends before
/// the next one starts. Text between pieces stays where it was.
///
/// `None` when the cues do not fit the text (out of order, past its end,
/// through the middle of a character) or time nothing but spaces: the line
/// keeps its line timing.
fn stamped(value: &str, cues: &[Cue]) -> Option<String> {
    let mut placed = 0;
    let mut since = 0;
    for cue in cues {
        if cue.from < placed || cue.to < cue.from || !value.is_char_boundary(cue.from) || !value.is_char_boundary(cue.to) || cue.start < since {
            return None;
        }
        placed = cue.to;
        since = cue.start;
    }
    // A piece that is only a space is the gap between two words.
    let pieces: Vec<&Cue> = cues.iter().filter(|cue| !value[cue.from..cue.to].trim().is_empty()).collect();
    if pieces.is_empty() {
        return None;
    }
    let mut line = String::new();
    let mut written = 0;
    for (i, cue) in pieces.iter().enumerate() {
        let piece = &value[cue.from..cue.to];
        let sung = piece.trim_end();
        line.push_str(&value[written..cue.from]);
        line.push_str(&stamp(cue.start));
        line.push_str(sung);
        // An end the next piece's start already says is not written twice.
        if let Some(end) = cue.end.filter(|end| pieces.get(i + 1).is_none_or(|next| next.start != *end)) {
            line.push_str(&stamp(end));
        }
        line.push_str(&piece[sung.len()..]);
        written = cue.to;
    }
    line.push_str(&value[written..]);
    Some(line.replace(['\r', '\n'], " ").trim().to_string())
}

/// A word stamp of enhanced LRC, with milliseconds.
fn stamp(ms: u64) -> String {
    format!("<{:02}:{:02}.{:03}>", ms / 60_000, ms / 1_000 % 60, ms % 1_000)
}

fn text(line: &Value, key: &str) -> String {
    line.get(key).and_then(Value::as_str).unwrap_or("").replace(['\r', '\n'], " ").trim().to_string()
}

/// Timed lines as LRC, with milliseconds.
fn lrc(lines: &[(u64, String)]) -> Option<Lyrics> {
    if !lines.iter().any(|(_, text)| !text.is_empty()) {
        return None;
    }
    let text = lines
        .iter()
        .map(|(at, line)| format!("[{:02}:{:02}.{:03}]{line}", at / 60_000, at / 1_000 % 60, at % 1_000))
        .collect::<Vec<_>>()
        .join("\n");
    Some(Lyrics::Lrc(text))
}

fn plain(lines: impl Iterator<Item = String>) -> Option<Lyrics> {
    let text = lines.collect::<Vec<_>>().join("\n");
    (!text.trim().is_empty()).then(|| Lyrics::Plain(text))
}

#[cfg(test)]
mod tests;
