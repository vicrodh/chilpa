//! The headers a listener adds for a proxy in front of a server: a service
//! token, a session cookie, a basic sign-in the proxy asks before the
//! server sees anything. They go with every request to the server's
//! addresses (`net::carry`).
//!
//! A name is a header's token, and never one that frames the request, nor
//! one the server's protocol sends itself: a proxy's would replace it.

use chilpa_servers::Kind;
use serde::Deserialize;

/// The most a server takes.
pub(crate) const MOST: usize = 16;
const LONGEST_NAME: usize = 64;
const LONGEST_VALUE: usize = 4_096;

/// Names that frame a request or that every request sets.
const FRAMING: &[&str] = &[
    "accept", "accept-encoding", "connection", "content-length", "content-type", "host", "keep-alive", "proxy-connection", "range", "te", "trailer",
    "transfer-encoding", "upgrade",
];

#[derive(Deserialize)]
struct Typed {
    #[serde(default)]
    name: String,
    #[serde(default)]
    value: String,
}

/// Whether the protocol sends that name itself.
fn sent_by(kind: Kind, name: &str) -> bool {
    match kind {
        Kind::Jellyfin => name == "authorization",
        Kind::Plex => name.starts_with("x-plex-"),
        Kind::Subsonic | Kind::Dlna => false,
    }
}

/// A header's token: letters, digits and ``!#$%&'*+-.^_`|~``.
fn token(name: &str) -> bool {
    !name.is_empty() && name.len() <= LONGEST_NAME && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// The headers as the form typed them (`[{"name", "value"}]`), checked;
/// a row left empty is none. Otherwise why not, in the window's words.
pub(crate) fn read(kind: Kind, json: &str) -> Result<Vec<(String, String)>, String> {
    let typed: Vec<Typed> = if json.trim().is_empty() { Vec::new() } else { serde_json::from_str(json).map_err(|_| chilpa_i18n::t("the headers could not be read"))? };
    let mut headers: Vec<(String, String)> = Vec::new();
    for row in typed {
        let (name, value) = (row.name.trim().to_string(), row.value.trim().to_string());
        if name.is_empty() && value.is_empty() {
            continue;
        }
        if !token(&name) {
            return Err(chilpa_i18n::t_args("“{}” cannot be the name of a header.", &[&name]));
        }
        let lower = name.to_ascii_lowercase();
        if FRAMING.contains(&lower.as_str()) || sent_by(kind, &lower) {
            return Err(chilpa_i18n::t_args("Chilpa sends the {} header itself.", &[&name]));
        }
        if headers.iter().any(|(held, _)| held.eq_ignore_ascii_case(&name)) {
            return Err(chilpa_i18n::t_args("The {} header is there twice.", &[&name]));
        }
        if value.chars().any(char::is_control) {
            return Err(chilpa_i18n::t_args("The value of {} cannot hold a line break or a tab.", &[&name]));
        }
        if value.len() > LONGEST_VALUE {
            return Err(chilpa_i18n::t_args("The value of {} is too long.", &[&name]));
        }
        headers.push((name, value));
    }
    if headers.len() > MOST {
        return Err(chilpa_i18n::tf("A server takes up to {} header.", "A server takes up to {} headers.", MOST as i64, &[&MOST.to_string()]));
    }
    Ok(headers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_s_headers_are_taken_as_typed_and_refused_with_why() {
        let typed = r#"[{"name":" CF-Access-Client-Id ","value":" id.access "},{"name":"","value":""},{"name":"Cookie","value":"authelia_session=abc"}]"#;
        assert_eq!(
            read(Kind::Subsonic, typed).unwrap(),
            [("CF-Access-Client-Id".to_string(), "id.access".to_string()), ("Cookie".to_string(), "authelia_session=abc".to_string())]
        );
        assert!(read(Kind::Subsonic, "").unwrap().is_empty(), "none typed is none");
        assert_eq!(read(Kind::Subsonic, r#"[{"name":"Authorization","value":"Basic bGFiOnB3"}]"#).unwrap().len(), 1, "a proxy's own sign-in in front of a server that takes its key in the address");
        for (kind, refused) in [
            (Kind::Jellyfin, r#"[{"name":"authorization","value":"x"}]"#),
            (Kind::Plex, r#"[{"name":"X-Plex-Token","value":"x"}]"#),
            (Kind::Subsonic, r#"[{"name":"Host","value":"x"}]"#),
            (Kind::Subsonic, r#"[{"name":"My Header","value":"x"}]"#),
            (Kind::Subsonic, r#"[{"name":"","value":"orphan"}]"#),
            (Kind::Subsonic, r#"[{"name":"X-A","value":"1"},{"name":"x-a","value":"2"}]"#),
            (Kind::Subsonic, r#"[{"name":"X-A","value":"one\r\nX-B: two"}]"#),
            (Kind::Subsonic, "not json"),
        ] {
            assert!(read(kind, refused).is_err(), "{refused}");
        }
        let long = format!(r#"[{{"name":"X-A","value":"{}"}}]"#, "v".repeat(LONGEST_VALUE + 1));
        assert!(read(Kind::Subsonic, &long).is_err());
        let many: Vec<String> = (0..=MOST).map(|n| format!(r#"{{"name":"X-{n}","value":"v"}}"#)).collect();
        assert!(read(Kind::Subsonic, &format!("[{}]", many.join(","))).is_err());
        assert_eq!(read(Kind::Subsonic, &format!("[{}]", many[..MOST].join(","))).unwrap().len(), MOST);
    }
}
