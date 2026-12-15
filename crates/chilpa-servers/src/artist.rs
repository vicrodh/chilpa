//! What a server knows of an artist: its biography and the artists it
//! holds alike, by name.
//!
//! - **Subsonic** finds the artist with `search3` and answers
//!   `getArtistInfo2`. Navidrome draws both from its agents, so one with
//!   none configured answers them empty.
//! - **Jellyfin** finds the artist among its `MusicArtist` items, with its
//!   `Overview`, and answers `/Items/{id}/Similar`.
//! - **Plex** finds the artist in its music libraries and keeps a
//!   `summary` and `Similar` tags in the artist's metadata.
//! - A media server keeps neither.
//!
//! Only the artist named exactly, letter case aside, counts: a search
//! answers others too.

use serde_json::Value;

use crate::model::{Credential, Failure, Kind, Server};
use crate::net::{Net, Request};
use crate::text::{encode, id, string};
use crate::{jellyfin, plex, subsonic};

/// The most artists alike kept.
pub const SIMILAR: usize = 12;
/// The most artists a search is asked for, to find the one named.
const FOUND: usize = 10;

/// A server's word on an artist. Any of it may be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    /// Plain text: no markup, no link back to where it was read.
    pub bio: String,
    /// The server's own page of the artist elsewhere, when it names one.
    pub url: String,
    pub similar: Vec<String>,
}

impl About {
    pub fn is_empty(&self) -> bool {
        self.bio.is_empty() && self.similar.is_empty()
    }
}

/// Whether Chilpa asks this kind of server about an artist.
pub fn offered(kind: Kind) -> bool {
    !matches!(kind, Kind::Dlna)
}

/// What the server knows of the artist called `name`; `None` when it has no
/// artist by that name. An error is that it could not be asked.
pub fn about(net: &dyn Net, server: &Server, key: &Credential, name: &str) -> Result<Option<About>, Failure> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    let found = match server.kind {
        Kind::Subsonic => from_subsonic(net, server, key, name),
        Kind::Jellyfin => from_jellyfin(net, server, key, name),
        Kind::Plex => from_plex(net, server, key, name),
        Kind::Dlna => Ok(None),
    };
    match found {
        Err(Failure::Gone(_)) => Ok(None),
        other => other.map(|about| about.map(trimmed)),
    }
}

fn trimmed(mut about: About) -> About {
    about.bio = plain(&about.bio);
    let mut seen = std::collections::HashSet::new();
    about.similar.retain(|other| !other.trim().is_empty() && seen.insert(other.trim().to_lowercase()));
    about.similar.truncate(SIMILAR);
    about
}

fn named(candidate: &str, name: &str) -> bool {
    candidate.trim().to_lowercase() == name.to_lowercase()
}

fn listed(list: Option<&Value>) -> impl Iterator<Item = &Value> {
    list.and_then(Value::as_array).into_iter().flatten()
}

fn from_subsonic(net: &dyn Net, server: &Server, key: &Credential, name: &str) -> Result<Option<About>, Failure> {
    let search = format!("&query={}&artistCount={FOUND}&albumCount=0&songCount=0", encode(name));
    let found = subsonic::send(net, Request::get(subsonic::url(server, "search3", Some(key), &search)?, Vec::new()), unknown)?;
    let Some(artist) = listed(found.pointer("/searchResult3/artist")).find(|a| string(a, "name").is_some_and(|n| named(&n, name))).and_then(|a| id(a, "id"))
    else {
        return Ok(None);
    };
    let extra = format!("&id={}&count={SIMILAR}&includeNotPresent=true", encode(&artist));
    let info = subsonic::send(net, Request::get(subsonic::url(server, "getArtistInfo2", Some(key), &extra)?, Vec::new()), unknown)?;
    let info = info.get("artistInfo2").cloned().unwrap_or(Value::Null);
    Ok(Some(About {
        bio: string(&info, "biography").unwrap_or_default(),
        url: string(&info, "lastFmUrl").unwrap_or_default(),
        similar: listed(info.get("similarArtist")).filter_map(|a| string(a, "name")).collect(),
    }))
}

/// No such artist (70), or no such call (0, as an older server answers).
fn unknown(error: &Value) -> Failure {
    match error.get("code").and_then(Value::as_i64) {
        Some(70) | Some(0) => Failure::Gone(String::new()),
        _ => subsonic::error_of(error),
    }
}

fn from_jellyfin(net: &dyn Net, server: &Server, key: &Credential, name: &str) -> Result<Option<About>, Failure> {
    let headers = || jellyfin::headers(&server.client, Some(key));
    let user = encode(&server.details.user_id);
    let search = format!(
        "{}/Items?userId={user}&searchTerm={}&IncludeItemTypes=MusicArtist&Recursive=true&Limit={FOUND}&Fields=Overview&EnableImages=false&EnableUserData=false",
        server.address,
        encode(name)
    );
    let found = jellyfin::ask(net, Request::get(search, headers()))?;
    let Some(artist) = listed(found.get("Items")).find(|item| string(item, "Name").is_some_and(|n| named(&n, name))).cloned() else {
        return Ok(None);
    };
    let Some(item) = string(&artist, "Id") else { return Ok(None) };
    let similar = format!("{}/Items/{}/Similar?userId={user}&limit={SIMILAR}", server.address, encode(&item));
    let similar = match jellyfin::ask(net, Request::get(similar, headers())) {
        Ok(found) => listed(found.get("Items")).filter_map(|item| string(item, "Name")).collect(),
        // The biography is worth keeping without them.
        Err(Failure::Unreachable(why)) => return Err(Failure::Unreachable(why)),
        Err(_) => Vec::new(),
    };
    Ok(Some(About { bio: string(&artist, "Overview").unwrap_or_default(), url: String::new(), similar }))
}

fn from_plex(net: &dyn Net, server: &Server, key: &Credential, name: &str) -> Result<Option<About>, Failure> {
    let headers = || plex::headers(&server.client, plex::server_token(key));
    let sections = if server.libraries.is_empty() { plex::libraries(net, server, key)?.into_iter().map(|l| l.id).collect() } else { server.libraries.clone() };
    for section in sections {
        let search = format!("{}/library/sections/{}/all?type=8&title={}", server.address, encode(&section), encode(name));
        let mut asked = headers();
        asked.push(("X-Plex-Container-Start".into(), "0".into()));
        asked.push(("X-Plex-Container-Size".into(), FOUND.to_string()));
        let found = plex::ask(net, Request::get(search, asked))?;
        let artist = listed(found.pointer("/MediaContainer/Metadata")).find(|m| string(m, "title").is_some_and(|n| named(&n, name)));
        let Some(rating_key) = artist.and_then(|m| id(m, "ratingKey")) else { continue };
        let full = plex::ask(net, Request::get(format!("{}/library/metadata/{}", server.address, encode(&rating_key)), headers()))?;
        let Some(meta) = listed(full.pointer("/MediaContainer/Metadata")).next() else { return Ok(None) };
        return Ok(Some(About {
            bio: string(meta, "summary").unwrap_or_default(),
            url: String::new(),
            similar: listed(meta.get("Similar")).filter_map(|tag| string(tag, "tag")).collect(),
        }));
    }
    Ok(None)
}

/// A biography as text: what comes before a closing "read more" link, with
/// any other markup taken off and the common entities read.
fn plain(html: &str) -> String {
    let before_link = html.split("<a ").next().unwrap_or_default();
    let mut text = String::with_capacity(before_link.len());
    let mut in_tag = false;
    for c in before_link.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = [("&amp;", "&"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", " ")]
        .iter()
        .fold(text, |text, (entity, character)| text.replace(entity, character));
    text.trim().to_string()
}

#[cfg(test)]
mod tests;
