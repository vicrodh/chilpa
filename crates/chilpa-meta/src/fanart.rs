//! The pictures fanart.tv has of an artist, listed by Chilpa's proxy under
//! the artist's MusicBrainz identity, and the logos of a record label:
//! `{"backgrounds":[{"id","url","likes"}],"portraits":[...]}`, the best
//! liked first.
use crate::Net;
use serde_json::Value;
use std::time::Duration;

pub const PROXY: &str = "https://api.chilpa.app/fanart/music/";
pub const LABELS: &str = "https://api.chilpa.app/fanart/label/";
/// The only place its pictures are read from.
pub const DOMAIN: &str = "fanart.tv";
/// What an answer of forty addresses takes, with room to spare.
const ANSWER: usize = 64 * 1024;
/// Addresses kept of each list: what a page tries, and one more.
const KEPT: usize = 3;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pictures {
    pub backgrounds: Vec<String>,
    /// `None` from a proxy that does not list them yet.
    pub portraits: Option<Vec<String>>,
}

/// Asks for the pictures of the artist `id`. `Err` when the answer may
/// change if it is asked again soon.
pub fn pictures(net: &Net, id: &str) -> Result<Pictures, ()> {
    net.pace.wait();
    let reply = net.http.get(&format!("{PROXY}{id}"), "application/json", Duration::from_secs(8), ANSWER).map_err(drop)?;
    if reply.status != 200 { return Err(()); }
    read(&reply.body).ok_or(())
}

/// Asks for the logos of the record label `id`, by its MusicBrainz identity:
/// `{"logos":[{"id","url","likes","colour"}]}`. `None` from a proxy that does
/// not list them yet.
pub fn logos(net: &Net, id: &str) -> Result<Option<Vec<String>>, ()> {
    net.pace.wait();
    let reply = net.http.get(&format!("{LABELS}{id}"), "application/json", Duration::from_secs(8), ANSWER).map_err(drop)?;
    match reply.status {
        200 => list(&serde_json::from_slice(&reply.body).map_err(drop)?, "logos").map(Some).ok_or(()),
        404 => Ok(None),
        _ => Err(()),
    }
}

/// The addresses in an answer, or `None` when it is not one.
fn read(body: &[u8]) -> Option<Pictures> {
    let answer: Value = serde_json::from_slice(body).ok()?;
    Some(Pictures { backgrounds: list(&answer, "backgrounds")?, portraits: list(&answer, "portraits") })
}

fn list(answer: &Value, kind: &str) -> Option<Vec<String>> {
    Some(answer[kind].as_array()?.iter()
        .filter_map(|picture| picture["url"].as_str()).filter(|url| from_service(url))
        .take(KEPT).map(str::to_string).collect())
}

/// Only fanart.tv's own hosts, over https, on no odd port or account.
fn from_service(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://").filter(|_| url.len() <= 1024) else { return false; };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host == "fanart.tv" || host.strip_suffix(".fanart.tv").is_some_and(|sub| {
        !sub.is_empty() && sub.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pictures_of_the_service_are_taken_and_only_a_few() {
        let body = br#"{"backgrounds":[{"url":"http://assets.fanart.tv/a.jpg"},{"url":"https://evil.example/fanart.tv/a.jpg"},
            {"url":"https://evil@assets.fanart.tv/a.jpg"},{"url":"https://notfanart.tv/a.jpg"},{"url":"https://assets.fanart.tv:81/a.jpg"},
            {"url":"https://assets.fanart.tv/1.jpg"},{"url":"https://assets.fanart.tv/2.jpg"},{"url":"https://fanart.tv/3.jpg"},{"url":"https://fanart.tv/4.jpg"}],
            "portraits":[{"url":"https://notfanart.tv/b.jpg"},{"url":"https://assets.fanart.tv/face.jpg"}]}"#;
        let found = read(body).unwrap();
        assert_eq!(found.backgrounds, ["https://assets.fanart.tv/1.jpg", "https://assets.fanart.tv/2.jpg", "https://fanart.tv/3.jpg"]);
        assert_eq!(found.portraits.unwrap(), ["https://assets.fanart.tv/face.jpg"]);
    }

    #[test]
    fn an_artist_without_pictures_is_an_answer_and_an_error_page_is_not() {
        assert_eq!(read(br#"{"backgrounds":[]}"#), Some(Pictures::default()));
        assert_eq!(read(b"<html>"), None);
        assert_eq!(read(br#"{"error":"later"}"#), None);
    }
}
