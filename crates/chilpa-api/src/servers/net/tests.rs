//! The gate the program installs, with a stream read as the player reads it.

use chilpa_servers::{Credential, Details, Kind, Server};
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A server of one file on this machine, which sends any part of it and
/// keeps the range of every request it was sent.
fn serving(file: Vec<u8>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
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
    (address, asked)
}

#[test]
fn a_stream_held_to_a_network_is_held_back_at_the_next_window_once_its_settings_change() {
    super::hold_back_streams();
    super::hold_back_streams();
    let file: Vec<u8> = b"fLaC".iter().copied().chain((0..6 * 1024 * 1024).map(|i: u32| (i % 251) as u8)).collect();
    let (address, asked) = serving(file.clone());
    let only_here = Details { password_networks: vec!["loopback".into()], ..Details::default() };
    let server = Server { kind: Kind::Subsonic, address: address.clone(), client: super::client("e2e"), libraries: Vec::new(), details: only_here };
    let key = Credential::Password { user: "walker".into(), password: "walker-password".into(), legacy: true };
    let stream = chilpa_servers::stream(&server, &key, "1", Some("flac"), None).unwrap();
    assert!(stream.url.contains("&p=enc:"), "the password itself goes");

    let mut track = chilpa_stream::Ranged::open(chilpa_stream::RangedRequest { url: stream.url, headers: stream.headers }).expect("on this machine, the first window goes");
    let until = Instant::now() + Duration::from_secs(10);
    while asked.lock().unwrap().len() < 2 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(asked.lock().unwrap().len(), 2, "the first window and the one after it");

    // The networks kept for the server no longer hold this one, as when
    // the computer moved: the next window is held back, and says why.
    let elsewhere = Details { password_networks: vec!["a4:2b:b0:11:22:33".into()], ..Details::default() };
    chilpa_servers::subsonic::settings_changed(&address, "walker", &elsewhere);
    track.seek(SeekFrom::Start(5 * 1024 * 1024)).unwrap();
    let mut chunk = vec![0; 4096];
    let held = track.read(&mut chunk).expect_err("the window after the move is held back");
    let why = chilpa_i18n::t("This server takes the password itself, and Chilpa sends it only on the networks where you signed in. If this is your network, sign in again from it to add it.");
    assert_eq!(held.to_string(), why, "the gate's words reach the track");
    assert_eq!(asked.lock().unwrap().len(), 2, "nothing more reached the server");

    // The switch turned off: the paused track goes on from where it was.
    chilpa_servers::subsonic::settings_changed(&address, "walker", &Details { password_any_network: true, ..elsewhere });
    let n = track.read(&mut chunk).expect("with the switch off it goes");
    assert_eq!(chunk[..n], file[5 * 1024 * 1024..5 * 1024 * 1024 + n]);
}
