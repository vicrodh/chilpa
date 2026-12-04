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
//! - **Jellyfin** (10.9 and later) answers `/Audio/{id}/Lyrics` with the
//!   lyrics it found for the file, `Start` in ticks of 100 ns, and 404 when
//!   there are none. `Start` is read as it comes, the way Jellyfin's own
//!   client shows it; its `Metadata.Offset` is not applied.
//! - **Plex** keeps lyrics as a stream of the track's part, not read until
//!   it is seen on a server that has some.
//! - **A media server** keeps none.

use serde_json::Value;
use std::time::Duration;

use crate::model::{Credential, Failure, Kind, Server};
use crate::net::{Net, Request};
use crate::text::encode;
use crate::{jellyfin, subsonic};

/// The lyrics a server gave, in a form `chilpa-lyrics` reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lyrics {
    /// Timed lines, as LRC.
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
            let mut request = Request::get(subsonic::url(&server.address, "getLyricsBySongId", Some(key), &format!("&id={}", encode(id))), Vec::new());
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
    let versions = response.get("lyricsList")?.get("structuredLyrics")?.as_array()?;
    let lines = |version: &Value| version.get("line").and_then(Value::as_array).cloned().unwrap_or_default();
    let synced = versions.iter().find(|version| version.get("synced").and_then(Value::as_bool) == Some(true) && !lines(version).is_empty());
    if let Some(version) = synced {
        let offset = version.get("offset").and_then(Value::as_i64).unwrap_or(0);
        let timed = lines(version)
            .iter()
            .filter_map(|line| Some((line.get("start")?.as_i64()?.saturating_sub(offset).max(0) as u64, text(line, "value"))))
            .collect::<Vec<_>>();
        return lrc(&timed);
    }
    let version = versions.iter().find(|version| !lines(version).is_empty())?;
    plain(lines(version).iter().map(|line| text(line, "value")))
}

/// A Jellyfin `LyricDto`.
fn from_jellyfin(answer: &Value) -> Option<Lyrics> {
    let lines = answer.get("Lyrics")?.as_array()?;
    // Ticks of 100 ns.
    let timed: Vec<(u64, String)> = lines.iter().filter_map(|line| Some((line.get("Start")?.as_u64()? / 10_000, text(line, "Text")))).collect();
    let synced = answer.get("Metadata").and_then(|m| m.get("IsSynced")).and_then(Value::as_bool).unwrap_or(!timed.is_empty());
    if synced && timed.len() == lines.len() && !timed.is_empty() {
        return lrc(&timed);
    }
    plain(lines.iter().map(|line| text(line, "Text")))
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
