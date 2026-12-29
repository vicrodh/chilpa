use chilpa_cast::{chromecast::Chromecast, Metadata, RemoteTransport, State};
use serde_json::{json, Value};
use std::{net::{SocketAddr, TcpListener}, time::Duration};
#[path = "../src/cast_wire.rs"]
mod wire;
// The shared wire module uses the crate's error type.
use chilpa_cast::{Error, Result};

/// A receiver whose media channel answers `media`, given each request and
/// every kind of request so far. It gives those when the sender closes.
fn receiver(media: impl Fn(&Value, &[String]) -> Value + Send + 'static) -> (SocketAddr, std::thread::JoinHandle<Vec<String>>) {
    let cert = include_bytes!("fixtures/cast-test.pem");
    let key = include_bytes!("fixtures/cast-test.key");
    let identity = native_tls::Identity::from_pkcs8(cert, key).unwrap();
    let acceptor = native_tls::TlsAcceptor::new(identity).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        let mut stream = acceptor.accept(socket).unwrap();
        let mut calls: Vec<String> = Vec::new();
        loop {
            let (sender, namespace, request) = wire::receive(&mut stream).unwrap();
            let kind = request["type"].as_str().unwrap();
            calls.push(kind.to_string());
            if kind == "CLOSE" { break; }
            if matches!(kind, "CONNECT" | "PONG" | "PING") { continue; }
            let mut response = if namespace.ends_with("receiver") {
                json!({"type":"RECEIVER_STATUS","status":{"volume":{"level":0.42,"muted":true},"applications":[{"appId":"CC1AD845","sessionId":"app-session","transportId":"transport-1"}]}})
            } else { media(&request, &calls) };
            response["requestId"] = request["requestId"].clone();
            wire::send(&mut stream, "receiver-0", &sender, "urn:x-cast:com.google.cast.tp.heartbeat", &json!({"type":"PING"})).unwrap();
            wire::send(&mut stream, "receiver-0", &sender, &namespace, &response).unwrap();
        }
        calls
    });
    (addr, worker)
}
fn count(calls: &[String], kind: &str) -> usize { calls.iter().filter(|name| *name == kind).count() }

#[test]
fn a_pause_that_finds_the_track_over_is_no_error() {
    let (addr, worker) = receiver(|request, _| match request["type"].as_str().unwrap() {
        "PAUSE" => json!({"type":"INVALID_PLAYER_STATE"}),
        "LOAD" => json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":42,"playerState":"PLAYING"}]}),
        _ => json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":42,"playerState":"IDLE","idleReason":"FINISHED"}]}),
    });
    let mut cast = Chromecast::connect(addr).unwrap();
    cast.load("http://127.0.0.1/audio/test/1", "audio/flac", &Metadata::default()).unwrap();
    assert_eq!(cast.pause(), Ok(()));
    cast.disconnect().unwrap();
    assert_eq!(count(&worker.join().unwrap(), "PAUSE"), 1);
}

#[test]
fn a_track_still_loading_is_paused_once_it_can_be() {
    let (addr, worker) = receiver(|request, calls| match request["type"].as_str().unwrap() {
        "PAUSE" if count(calls, "PAUSE") < 3 => json!({"type":"INVALID_PLAYER_STATE"}),
        "PAUSE" => json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":42,"playerState":"PAUSED"}]}),
        _ => json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":42,"playerState":"IDLE","extendedStatus":{"playerState":"LOADING"}}]}),
    });
    let mut cast = Chromecast::connect(addr).unwrap();
    cast.load("http://127.0.0.1/audio/test/1", "audio/flac", &Metadata::default()).unwrap();
    assert_eq!(cast.pause(), Ok(()));
    cast.disconnect().unwrap();
    assert_eq!(count(&worker.join().unwrap(), "PAUSE"), 3);
}

#[test]
fn self_signed_receiver_loads_controls_reports_and_closes_without_audio() {
    let (addr, worker) = receiver(|request, calls| {
        let kind = request["type"].as_str().unwrap();
        if kind == "LOAD" {
            assert_eq!(request["media"]["contentType"], if count(calls, "LOAD") == 1 { "audio/flac" } else { "audio/opus" });
            assert_eq!(request["media"]["contentId"], "http://127.0.0.1/audio/test/1");
            assert_eq!(request["media"]["metadata"]["title"], "Fixture");
        } else { assert_eq!(request["mediaSessionId"], 42); }
        // Still opening the track, it is no moment to pause.
        if kind == "PAUSE" && count(calls, "PAUSE") < 3 { return json!({"type":"INVALID_PLAYER_STATE"}); }
        json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":42,"playerState":"PLAYING","currentTime":83,"media":{"duration":300}}]})
    });
    let mut cast = Chromecast::connect(addr).unwrap();
    cast.load("http://127.0.0.1/audio/test/1", "audio/flac", &Metadata { title: "Fixture".into(), ..Default::default() }).unwrap();
    cast.load("http://127.0.0.1/audio/test/1", "audio/opus", &Metadata { title: "Fixture".into(), ..Default::default() }).unwrap();
    cast.pause().unwrap(); cast.play().unwrap(); cast.seek(83.0).unwrap(); cast.volume(0.42).unwrap(); cast.mute(true).unwrap();
    let status = cast.status().unwrap();
    assert_eq!(status.state, State::Playing); assert_eq!(status.position, Some(83.0)); assert_eq!(status.duration, Some(300.0)); assert_eq!(status.volume, Some(0.42)); assert_eq!(status.muted, Some(true));
    cast.stop().unwrap(); cast.disconnect().unwrap();
    let calls = worker.join().unwrap();
    assert_eq!(count(&calls, "PAUSE"), 3, "asked again until it could");
    for name in ["LAUNCH", "LOAD", "PLAY", "PAUSE", "SEEK", "SET_VOLUME", "GET_STATUS", "STOP", "CLOSE", "PONG"] { assert!(calls.contains(&name.to_string()), "missing {name}"); }
}
#[test]
fn album_art_is_sent_on_load_updated_on_track_change_and_omitted_when_missing() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let capture = seen.clone();
    let (addr, worker) = receiver(move |request, _| {
        if request["type"] == "LOAD" {
            capture.lock().unwrap().push(request["media"]["metadata"].clone());
        }
        json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":42,"playerState":"PLAYING"}]})
    });
    let mut cast = Chromecast::connect(addr).unwrap();
    let first = "http://127.0.0.1:9876/audio/tok/1/cover.jpg";
    let second = "http://127.0.0.1:9876/audio/tok/2/cover.png";
    cast.load("http://127.0.0.1/audio/test/1", "audio/flac", &Metadata { title: "One".into(), artwork: first.into(), ..Default::default() }).unwrap();
    cast.load("http://127.0.0.1/audio/test/2", "audio/flac", &Metadata { title: "Two".into(), artwork: second.into(), ..Default::default() }).unwrap();
    cast.load("http://127.0.0.1/audio/test/3", "audio/flac", &Metadata { title: "Three".into(), ..Default::default() }).unwrap();
    cast.disconnect().unwrap();
    let _ = worker.join().unwrap();
    let loads = seen.lock().unwrap();
    assert_eq!(loads.len(), 3);
    assert_eq!(loads[0]["images"], json!([{"url": first}]));
    assert_eq!(loads[1]["images"], json!([{"url": second}]));
    assert!(loads[2].get("images").is_none(), "missing artwork must omit images: {}", loads[2]);
}

#[test]
fn malformed_cast_frames_are_bounded() {
    assert!(wire::receive(&mut std::io::Cursor::new(u32::MAX.to_be_bytes())).is_err());
    assert!(wire::receive(&mut std::io::Cursor::new([0,0,0,3,18,255,255])).is_err());
}
