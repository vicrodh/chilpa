//! The gate the program installs, with a stream read as the player reads it.
//!
//! Each server is named by a name of the LAN that only these tests resolve,
//! to this machine (`test_names`): a connection that went anywhere but
//! where the gate pinned it would find nothing there.

use chilpa_servers::network_mark::test_names;
use chilpa_servers::{Credential, Details, Kind, Server};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A server of one file on this machine, which sends any part of it and
/// keeps the range of every request it was sent; its port.
fn serving(file: Vec<u8>) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for peer in listener.incoming() {
            let Ok(mut peer) = peer else { continue };
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && head.len() < 16 * 1024 && peer.read(&mut byte).is_ok_and(|n| n == 1) {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
            let range = head.lines().find_map(|line| line.strip_prefix("range: bytes=")).unwrap_or("0-").to_string();
            kept.lock().unwrap().push(range.clone());
            let (from, to) = range.split_once('-').unwrap_or(("0", ""));
            let from: usize = from.parse().unwrap_or(0);
            let to: usize = to.parse().map_or(file.len() - 1, |to: usize| to.min(file.len() - 1));
            let part = &file[from..=to];
            let reply = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/flac\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                file.len(),
                part.len()
            );
            let _ = peer.write_all(reply.as_bytes()).and_then(|()| peer.write_all(part));
        }
    });
    (port, asked)
}

/// The address of a server at `host`, a name only these tests resolve,
/// to this machine at `port`.
fn named(host: &str, port: u16) -> String {
    test_names::resolve(host, port, vec![SocketAddr::from(([127, 0, 0, 1], port))]);
    format!("http://{host}:{port}")
}

fn flac() -> Vec<u8> {
    b"fLaC".iter().copied().chain((0..6 * 1024 * 1024).map(|i: u32| (i % 251) as u8)).collect()
}

/// Waits for the stream's first window and the one after it.
fn two_windows(asked: &Mutex<Vec<String>>) {
    let until = Instant::now() + Duration::from_secs(10);
    while asked.lock().unwrap().len() < 2 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(asked.lock().unwrap().len(), 2, "the first window and the one after it");
}

#[test]
fn a_stream_held_to_a_network_is_held_back_at_the_next_window_once_its_settings_change() {
    super::hold_back_streams();
    super::hold_back_streams();
    let file = flac();
    let (port, asked) = serving(file.clone());
    let address = named("held-to-a-network.home.arpa", port);
    let only_here = Details { password_networks: vec!["loopback".into()], ..Details::default() };
    let server = Server { kind: Kind::Subsonic, address: address.clone(), client: super::client("e2e"), libraries: Vec::new(), details: only_here };
    let key = Credential::Password { user: "walker".into(), password: "walker-password".into(), legacy: true };
    let stream = chilpa_servers::stream(&server, &key, "1", Some("flac"), None);
    if !chilpa_servers::network_mark::readable_here() {
        // Where the networks are not read, a password held to them goes
        // as with the switch off, inside the LAN.
        assert!(stream.is_ok(), "{:?}", stream.err());
        return;
    }
    let stream = stream.unwrap();
    assert!(stream.url.starts_with(&format!("{address}/rest/")) && stream.url.contains("&p=enc:"), "asked by its name, with the password itself");

    let mut track = chilpa_stream::Ranged::open(chilpa_stream::RangedRequest { url: stream.url, headers: stream.headers }).expect("on this machine, the first window goes");
    two_windows(&asked);

    // The networks kept for the server no longer hold this one, as when
    // the computer moved: the next window is held back once, and says why.
    let elsewhere = Details { password_networks: vec!["a4:2b:b0:11:22:33".into()], ..Details::default() };
    chilpa_servers::subsonic::settings_changed(&address, "walker", &elsewhere);
    track.seek(SeekFrom::Start(5 * 1024 * 1024)).unwrap();
    let mut chunk = vec![0; 4096];
    let started = Instant::now();
    let held = track.read(&mut chunk).expect_err("the window after the move is held back");
    // Asked again, it would have waited 1.25 s for the two tries after it.
    assert!(started.elapsed() < Duration::from_secs(1), "not asked again: {:?}", started.elapsed());
    let why = chilpa_i18n::t("This server takes the password itself, and Chilpa sends it only on the networks where you signed in. If this is your network, sign in again from it to add it.");
    assert_eq!(held.to_string(), why, "the gate's words reach the track");
    assert_eq!(asked.lock().unwrap().len(), 2, "nothing more reached the server");

    // The switch turned off: the paused track goes on from where it was.
    chilpa_servers::subsonic::settings_changed(&address, "walker", &Details { password_any_network: true, ..elsewhere });
    let n = track.read(&mut chunk).expect("with the switch off it goes");
    assert_eq!(chunk[..n], file[5 * 1024 * 1024..5 * 1024 * 1024 + n]);
}

#[test]
fn a_window_held_back_until_its_server_answers_plays_once_it_does() {
    super::hold_back_streams();
    let file = flac();
    let (port, asked) = serving(file.clone());
    let host = "waking.home.arpa";
    let address = named(host, port);
    // With the switch off the name is read again for every window, on any
    // system.
    let anywhere = Details { password_any_network: true, ..Details::default() };
    let server = Server { kind: Kind::Subsonic, address, client: super::client("e2e"), libraries: Vec::new(), details: anywhere };
    let key = Credential::Password { user: "waking".into(), password: "waking-password".into(), legacy: true };
    let stream = chilpa_servers::stream(&server, &key, "1", Some("flac"), None).unwrap();
    let mut track = chilpa_stream::Ranged::open(chilpa_stream::RangedRequest { url: stream.url, headers: stream.headers }).expect("the first window goes");
    two_windows(&asked);

    // The server dozed off and its name gives no address, until it answers
    // after the first try of the next window.
    test_names::resolve(host, port, Vec::new());
    let answers = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        test_names::resolve(host, port, vec![SocketAddr::from(([127, 0, 0, 1], port))]);
    });
    track.seek(SeekFrom::Start(5 * 1024 * 1024)).unwrap();
    let mut chunk = vec![0; 4096];
    let n = track.read(&mut chunk).expect("asked again, the window plays once the server answers");
    answers.join().unwrap();
    assert_eq!(chunk[..n], file[5 * 1024 * 1024..5 * 1024 * 1024 + n]);
}

#[test]
fn a_request_with_the_password_itself_that_nothing_holds_does_not_go() {
    super::hold_back_streams();
    let (port, asked) = serving(flac());
    let url = format!("http://127.0.0.1:{port}/rest/stream.view?u=nobody&p=enc:00&id=1");
    let call = chilpa_core::Call { method: "GET", url: &url, headers: &[], body: None, timeout: Duration::from_secs(5), max_bytes: 1024 };
    let failed = chilpa_core::call_server(&call).expect_err("held back");
    assert_eq!(failed.to_string(), chilpa_servers::subsonic::password_held_back().to_string());
    std::thread::sleep(Duration::from_millis(50));
    assert!(asked.lock().unwrap().is_empty(), "nothing reached the server");
}

#[test]
fn a_proxy_s_headers_go_with_every_request_to_the_server_s_addresses_and_no_other() {
    let ask = |url: &str| {
        let mut headers = vec![("accept".to_string(), "application/json".to_string()), ("X-Kept".to_string(), "the request's".to_string())];
        super::with_carried(&mut headers, url);
        headers
    };
    let proxy = [("X-Proxy-Key".to_string(), "k1".to_string()), ("X-Kept".to_string(), "the proxy's".to_string())];
    super::carry(["https://proxied.example.org/music", "http://192.168.77.20:4533"], &proxy);
    let carried = ask("https://proxied.example.org:443/music/rest/ping.view?u=lab");
    assert_eq!(carried.len(), 3, "{carried:?}");
    assert!(carried.contains(&("X-Proxy-Key".to_string(), "k1".to_string())));
    assert!(carried.contains(&("X-Kept".to_string(), "the request's".to_string())), "a name the request holds is the request's");
    assert_eq!(ask("http://192.168.77.20:4533/rest/stream.view?id=1").len(), 3, "home too");
    assert_eq!(ask("https://proxied.example.org.evil.example/rest").len(), 2, "another host is another origin");
    assert_eq!(ask("http://proxied.example.org/rest").len(), 2, "another scheme too");
    super::carry(["https://proxied.example.org"], &[]);
    assert_eq!(ask("https://proxied.example.org/rest").len(), 2, "none carried is nothing");
    super::carry(["http://192.168.77.20:4533"], &[]);
}
