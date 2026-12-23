//! A device on the loopback that answers a search sent to it, and one that
//! does not.
use chilpa_upnp_locate::{locate_on, typed};
use std::{net::{TcpListener, UdpSocket}, sync::{atomic::{AtomicBool, Ordering}, mpsc}, time::{Duration, Instant}};

const LIMIT: Duration = Duration::from_secs(8);
static ON: AtomicBool = AtomicBool::new(true);

/// Answers the first search with these replies, in order, and reports what it was asked.
fn device(replies: Vec<String>) -> (u16, mpsc::Receiver<String>) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    let (tell, asked) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 2048];
        let (size, from) = socket.recv_from(&mut buffer).unwrap();
        tell.send(String::from_utf8_lossy(&buffer[..size]).into_owned()).unwrap();
        for reply in replies { socket.send_to(reply.as_bytes(), from).unwrap(); }
    });
    (port, asked)
}
fn reply(location: &str, st: &str) -> String { format!("HTTP/1.1 200 OK\r\nLOCATION: {location}\r\nST: {st}\r\n\r\n") }
const RENDERER: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";

#[test]
fn an_address_alone_finds_the_renderer_the_device_names() {
    // It names an address of its own network, and a server before the renderer.
    let (ssdp, asked) = device(vec![
        reply("http://10.9.9.9:8200/rootDesc.xml", "upnp:rootdevice"),
        reply("http://10.9.9.9:49152/description.xml", RENDERER),
        reply("http://10.9.9.9:49152/description.xml", RENDERER),
    ]);
    let mut tried = Vec::new();
    let found = locate_on(&typed("127.0.0.1").unwrap(), ssdp, LIMIT, &ON, |url, _| { tried.push(url.to_string()); url.contains("49152").then(|| url.to_string()) });
    assert_eq!(found.as_deref(), Some("http://127.0.0.1:49152/description.xml"), "the address that was typed, never the one in the answer");
    assert_eq!(tried, ["http://127.0.0.1:49152/description.xml"], "the renderer is read first, and once");
    let request = asked.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(request.starts_with("M-SEARCH * HTTP/1.1\r\n") && request.contains(&format!("ST: {RENDERER}\r\n")), "{request}");
}

#[test]
fn a_name_stays_in_the_url_it_finds() {
    let (ssdp, _asked) = device(vec![reply("http://127.0.0.1:49152/description.xml", RENDERER)]);
    let found = locate_on(&typed("localhost").unwrap(), ssdp, LIMIT, &ON, |url, _| Some(url.to_string()));
    assert_eq!(found.as_deref(), Some("http://localhost:49152/description.xml"));
}

#[test]
fn a_description_that_names_no_type_is_read_after_the_window() {
    let (ssdp, _asked) = device(vec![reply("http://127.0.0.1:1234/root.xml", "upnp:rootdevice")]);
    assert_eq!(locate_on(&typed("127.0.0.1").unwrap(), ssdp, LIMIT, &ON, |url, _| Some(url.to_string())).as_deref(), Some("http://127.0.0.1:1234/root.xml"));
}

#[test]
fn a_url_is_asked_as_it_is_and_nothing_else_is_tried() {
    let mut tried = Vec::new();
    assert_eq!(locate_on(&typed("http://127.0.0.1:9/own/desc.xml").unwrap(), 9, LIMIT, &ON, |url, _| { tried.push(url.to_string()); None::<()> }), None);
    assert_eq!(tried, ["http://127.0.0.1:9/own/desc.xml"]);
}

#[test]
fn a_port_is_looked_at_before_any_search() {
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let there = held.local_addr().unwrap();
    let started = Instant::now();
    let found = locate_on(&typed(&there.to_string()).unwrap(), 9, LIMIT, &ON, |url, _| url.ends_with("/dmr").then(|| url.to_string()));
    assert_eq!(found.as_deref(), Some(format!("http://{there}/dmr").as_str()));
    assert!(started.elapsed() < Duration::from_secs(1), "nothing was waited for");
}

#[test]
fn a_device_that_says_nothing_ends_within_the_limit() {
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let started = Instant::now();
    let limit = Duration::from_secs(2);
    assert_eq!(locate_on(&typed("127.0.0.1").unwrap(), silent.local_addr().unwrap().port(), limit, &ON, |_, _| None::<()>), None);
    assert!(started.elapsed() < limit + Duration::from_secs(2), "{:?}", started.elapsed());
}

#[test]
fn an_answer_cannot_start_an_endless_round() {
    let (ssdp, _asked) = device((0..40).map(|n| reply(&format!("http://127.0.0.1:{}/d.xml", 2000 + n), RENDERER)).collect());
    let mut tried = 0;
    let _ = locate_on(&typed("127.0.0.1").unwrap(), ssdp, LIMIT, &ON, |url, _| { if url.ends_with("/d.xml") { tried += 1; } None::<()> });
    assert_eq!(tried, 8);
}

#[test]
fn a_port_nobody_listens_on_gives_way_to_the_search() {
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let (ssdp, _asked) = device(vec![reply("http://127.0.0.1:49152/description.xml", RENDERER)]);
    let mut tried = Vec::new();
    let found = locate_on(&typed(&closed.to_string()).unwrap(), ssdp, LIMIT, &ON, |url, _| { tried.push(url.to_string()); Some(url.to_string()) });
    assert_eq!(found.as_deref(), Some("http://127.0.0.1:49152/description.xml"));
    assert_eq!(tried.len(), 1, "nothing was asked of the closed port: {tried:?}");
}

#[test]
fn nothing_more_is_asked_once_it_is_cancelled() {
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (port, running) = (silent.local_addr().unwrap().port(), AtomicBool::new(true));
    std::thread::scope(|scope| {
        scope.spawn(|| { std::thread::sleep(Duration::from_millis(300)); running.store(false, Ordering::Release); });
        let started = Instant::now();
        assert_eq!(locate_on(&typed("127.0.0.1").unwrap(), port, LIMIT, &running, |_, _| -> Option<()> { panic!("asked after it was cancelled") }), None);
        assert!(started.elapsed() < Duration::from_millis(1500), "{:?}", started.elapsed());
    });
}

#[test]
fn a_port_that_says_nothing_leaves_time_for_the_search() {
    let mute = TcpListener::bind("127.0.0.1:0").unwrap();
    let there = mute.local_addr().unwrap();
    let (ssdp, _asked) = device(vec![reply("http://127.0.0.1:49152/description.xml", RENDERER)]);
    let found = locate_on(&typed(&there.to_string()).unwrap(), ssdp, Duration::from_secs(2), &ON, |url, left| {
        if url.contains(":49152/") { return Some(url.to_string()); }
        std::thread::sleep(left.min(Duration::from_millis(300)));
        None
    });
    assert_eq!(found.as_deref(), Some("http://127.0.0.1:49152/description.xml"));
}
