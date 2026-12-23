//! Where a UPnP device describes itself, from what a person typed: the way in
//! on a network that carries no discovery, such as another VLAN.
//!
//! A description URL is asked as it is. For an address alone the device is
//! asked first, with an SSDP search sent to it and to nobody else, and then a
//! short list of places is tried. It reads no description: whoever calls it
//! does, and says whether one is what it wants.
mod known;
mod search;

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The port devices answer a search on.
pub const SSDP: u16 = 1900;
/// How long the device has to answer the search.
const ANSWERS: Duration = Duration::from_secs(3);
/// How long a name has to resolve.
const NAME: Duration = Duration::from_secs(3);
const MAX_TEXT: usize = 4096;

/// What was typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// A whole description URL.
    Description(String),
    /// An IP address or a host name, with a port or without one.
    Host { host: String, port: Option<u16> },
}

/// An IP address, a host name or an http URL; `None` for anything else.
pub fn typed(text: &str) -> Option<Typed> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_TEXT || text.chars().any(|c| c.is_whitespace() || c.is_control()) { return None; }
    // An IPv6 address typed bare has colons of its own.
    if let Ok(ip) = text.parse::<IpAddr>() { return Some(Typed::Host { host: ip.to_string(), port: None }); }
    let rest = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => rest,
        Some(_) => return None,
        None => text,
    };
    let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (host, port) = authority_of(authority)?;
    let path = path.split('#').next().unwrap_or_default();
    if path.is_empty() || path == "/" { return Some(Typed::Host { host, port }); }
    Some(Typed::Description(url(&host, port.unwrap_or(80), path)))
}

/// A host and its port. Credentials are refused: no description needs them.
fn authority_of(text: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = if let Some(rest) = text.strip_prefix('[') {
        let (ip, after) = rest.split_once(']')?;
        (ip.parse::<std::net::Ipv6Addr>().ok()?.to_string(), if after.is_empty() { None } else { Some(after.strip_prefix(':')?) })
    } else {
        let (host, port) = text.split_once(':').map_or((text, None), |(host, port)| (host, Some(port)));
        let label = |label: &str| !label.is_empty() && label.len() <= 63 && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        let name = host.strip_suffix('.').unwrap_or(host);
        // All digits and dots is an address, and it has to be a good one.
        let numeric = name.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        if name.len() > 253 || !name.split('.').all(label) || (numeric && name.parse::<std::net::Ipv4Addr>().is_err()) { return None; }
        (host.to_ascii_lowercase(), port)
    };
    let port = match port { Some(port) => Some(port.parse::<u16>().ok().filter(|port| *port != 0)?), None => None };
    Some((host, port))
}

fn url(host: &str, port: u16, path: &str) -> String {
    let slash = if path.starts_with('/') { "" } else { "/" };
    if host.contains(':') { format!("http://[{host}]:{port}{slash}{path}") } else { format!("http://{host}:{port}{slash}{path}") }
}

/// The first place where `wanted` finds what it looks for, over within
/// `limit`, or before the next request once `running` clears. `wanted` gets a URL and the time it may take. The host stays as it
/// was typed, so a name still finds the device after its address changes.
pub fn locate<T>(typed: &Typed, limit: Duration, running: &AtomicBool, wanted: impl FnMut(&str, Duration) -> Option<T>) -> Option<T> {
    locate_on(typed, SSDP, limit, running, wanted)
}

/// `locate`, with the port a test's device answers searches on.
#[doc(hidden)]
pub fn locate_on<T>(typed: &Typed, ssdp: u16, limit: Duration, running: &AtomicBool, mut wanted: impl FnMut(&str, Duration) -> Option<T>) -> Option<T> {
    let until = Instant::now() + limit;
    let left = || until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero() && running.load(Ordering::Acquire));
    let (host, port) = match typed {
        Typed::Description(url) => return wanted(url, limit),
        Typed::Host { host, port } => (host.as_str(), *port),
    };
    let ip = resolve(host, NAME.min(limit))?;
    let mut asked: Vec<String> = Vec::new();
    let mut ask = |place: String, time: Duration| {
        if asked.contains(&place) { return None; }
        let found = wanted(&place, time);
        asked.push(place);
        found
    };
    // A port typed by hand says where to look: what is there is asked first.
    // One that takes no connection is left at once for the search, and one
    // that takes it and says nothing, halfway.
    if let Some(port) = port.filter(|port| known::takes(ip, *port, limit)) {
        for path in known::PATHS {
            let Some(time) = left()?.checked_sub(limit / 2) else { break };
            if let Some(found) = ask(url(host, port, path), time) { return Some(found); }
        }
    }
    if let Some(found) = search::ask(SocketAddr::new(ip, ssdp), ANSWERS.min(left()?), running, |port, path| ask(url(host, port, path), left()?)) { return Some(found); }
    if port.is_none() {
        for (port, path) in known::open(ip, left()?) { if let Some(found) = ask(url(host, port, path), left()?) { return Some(found); } }
    }
    None
}

/// The address behind a name, IPv4 first: a renderer is handed a track
/// address of the same kind. The system's resolver takes no time limit, so it
/// answers from a thread that is left behind when it is too slow.
fn resolve(host: &str, limit: Duration) -> Option<IpAddr> {
    if let Ok(ip) = host.parse() { return Some(ip); }
    let (tell, told) = std::sync::mpsc::sync_channel(1);
    let name = host.to_string();
    std::thread::Builder::new().name("chilpa-upnp-name".into()).spawn(move || {
        let found = (name.as_str(), 0u16).to_socket_addrs().ok().and_then(|all| all.map(|at| at.ip()).min_by_key(|ip| !ip.is_ipv4()));
        let _ = tell.send(found);
    }).ok()?;
    told.recv_timeout(limit).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(name: &str, port: Option<u16>) -> Option<Typed> { Some(Typed::Host { host: name.into(), port }) }
    fn description(url: &str) -> Option<Typed> { Some(Typed::Description(url.into())) }

    #[test]
    fn an_address_a_name_or_a_url_is_understood() {
        assert_eq!(typed(" 192.0.2.7 "), host("192.0.2.7", None));
        assert_eq!(typed("192.0.2.7:49152"), host("192.0.2.7", Some(49152)));
        assert_eq!(typed("http://192.0.2.7/"), host("192.0.2.7", None));
        assert_eq!(typed("Living-Room.lan"), host("living-room.lan", None));
        assert_eq!(typed("streamer"), host("streamer", None));
        assert_eq!(typed("2001:db8::7"), host("2001:db8::7", None));
        assert_eq!(typed("[2001:db8::7]:8080"), host("2001:db8::7", Some(8080)));
        assert_eq!(typed("http://192.0.2.7:49152/description.xml"), description("http://192.0.2.7:49152/description.xml"));
        assert_eq!(typed("HTTP://streamer.lan/Dev/Desc.xml?id=1#top"), description("http://streamer.lan:80/Dev/Desc.xml?id=1"));
        assert_eq!(typed("streamer.lan:8080/desc.xml"), description("http://streamer.lan:8080/desc.xml"), "the scheme may be left out");
        assert_eq!(typed("http://[2001:db8::7]:8080/desc.xml"), description("http://[2001:db8::7]:8080/desc.xml"));
    }

    #[test]
    fn what_is_not_one_is_refused() {
        for text in ["", "   ", "192.0.2", "192.0.2.300", "192.0.2.7:0", "192.0.2.7:99999", "192.0.2.7:", "two words", "a..b",
            "https://192.0.2.7/desc.xml", "ftp://192.0.2.7", "http://user:secret@192.0.2.7/desc.xml", "[2001:db8::7", "http:///desc.xml", "a\nb"] {
            assert_eq!(typed(text), None, "{text:?}");
        }
        assert_eq!(typed(&"a".repeat(MAX_TEXT + 1)), None);
    }
}
