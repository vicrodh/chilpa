//! An SSDP search sent to one device. Many answer it though the search that
//! goes to everybody never reaches them.
use std::{net::{SocketAddr, UdpSocket}, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};

const RENDERER: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";
/// Descriptions one device may name. Each embedded device and service
/// answers a search for everything, nearly always with the same one.
const MOST: usize = 8;
/// How long a wait lasts before it looks whether it is still wanted.
const GLANCE: Duration = Duration::from_millis(200);

/// Hands `found` the port and the path of each description the device names,
/// each once, until one is what it looks for or `window` is over.
///
/// Only its own port and path are taken from the answer: behind a router the
/// device may name an address that means nothing here, and no answer may send
/// Chilpa to another machine.
pub(crate) fn ask<T>(to: SocketAddr, window: Duration, running: &AtomicBool, mut found: impl FnMut(u16, &str) -> Option<T>) -> Option<T> {
    let socket = UdpSocket::bind(if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?;
    let mut others = Vec::new();
    let mut seen: Vec<(u16, String)> = Vec::new();
    let until = Instant::now() + window;
    // Datagrams get lost: asked again halfway while nobody has answered.
    let mut again = Some(Instant::now() + window / 2);
    send(&socket, to);
    let mut buffer = [0u8; 8192];
    while seen.len() < MOST && running.load(Ordering::Acquire) {
        let now = Instant::now();
        if now >= until { break; }
        if again.is_some_and(|at| now >= at) { again = None; if seen.is_empty() { send(&socket, to); } }
        let wait = again.unwrap_or(until).saturating_duration_since(now).clamp(Duration::from_millis(1), GLANCE);
        if socket.set_read_timeout(Some(wait)).is_err() { break; }
        let Ok((size, from)) = socket.recv_from(&mut buffer) else { continue };
        if from.ip() != to.ip() { continue; }
        let answer = String::from_utf8_lossy(&buffer[..size]);
        let Some((port, path)) = field(&answer, "location").and_then(place) else { continue };
        if seen.iter().any(|(p, q)| *p == port && *q == path) { continue; }
        seen.push((port, path.clone()));
        // A renderer says so. The rest waits: it may be a server beside it.
        if field(&answer, "st").is_some_and(|st| st.contains(":device:MediaRenderer:")) {
            if let Some(it) = found(port, &path) { return Some(it); }
        } else { others.push((port, path)); }
    }
    others.into_iter().find_map(|(port, path)| found(port, &path))
}

fn send(socket: &UdpSocket, to: SocketAddr) {
    for target in [RENDERER, "ssdp:all"] {
        let request = format!("M-SEARCH * HTTP/1.1\r\nHOST: {to}\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {target}\r\n\r\n");
        let _ = socket.send_to(request.as_bytes(), to);
    }
}

fn field<'a>(answer: &'a str, name: &str) -> Option<&'a str> {
    answer.lines().filter_map(|line| line.split_once(':')).find(|(key, _)| key.trim().eq_ignore_ascii_case(name)).map(|(_, value)| value.trim())
}

fn place(location: &str) -> Option<(u16, String)> {
    match crate::typed(location)? {
        crate::Typed::Description(url) => {
            let rest = url.strip_prefix("http://")?;
            let (authority, path) = rest.split_at(rest.find('/')?);
            Some((authority.rsplit_once(':')?.1.parse().ok()?, path.to_string()))
        }
        crate::Typed::Host { port, .. } => Some((port.unwrap_or(80), "/".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_location_gives_its_port_and_its_path_alone() {
        assert_eq!(place("http://10.0.0.5:49153/desc.xml?a=1"), Some((49153, "/desc.xml?a=1".into())));
        assert_eq!(place("http://10.0.0.5/desc.xml"), Some((80, "/desc.xml".into())));
        assert_eq!(place("http://10.0.0.5:1234"), Some((1234, "/".into())));
        assert_eq!(place("https://10.0.0.5/desc.xml"), None);
        assert_eq!(field("HTTP/1.1 200 OK\r\nLocation:  http://a/b \r\nST: x\r\n", "location"), Some("http://a/b"));
    }
}
