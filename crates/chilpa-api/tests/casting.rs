//! A silent renderer fetches the original bytes through the facade.
use chilpa_api::{CastDevice, CastKind, Chilpa};
use std::{io::Write, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};

#[derive(Default)]
struct State { uri: String, next_uri: String, playing: bool, paused: bool, finish: bool, loads: usize, bytes: Vec<u8>, mime: String, seeks: usize, volume: u8, muted: bool, position: u32, duration: u32, reject_transport: bool, reject_seek: bool, stop_delay: bool, playing_polls: usize }
struct Renderer { device: CastDevice, state: Arc<Mutex<State>>, done: Arc<AtomicBool>, thread: Option<std::thread::JoinHandle<()>> }
impl Renderer {
    fn new() -> Self {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap(); let address = server.server_addr().to_ip().unwrap();
        let state = Arc::new(Mutex::new(State { position: 9, duration: 10, ..Default::default() })); let shared = state.clone();
        let done = Arc::new(AtomicBool::new(false)); let stopped = done.clone();
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let Some(mut request) = server.recv_timeout(Duration::from_millis(50)).unwrap() else { continue };
                let (status, xml) = if request.method() == &tiny_http::Method::Get {
                    (200, "<root><device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType><friendlyName>Silent renderer</friendlyName><manufacturer>Test</manufacturer><modelName>Silent</modelName><UDN>uuid:silent</UDN><serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:3</serviceType><serviceId>urn:upnp-org:serviceId:AVTransport</serviceId><SCPDURL>/transport.xml</SCPDURL><controlURL>/transport</controlURL><eventSubURL>/transport/events</eventSubURL></service><service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType><serviceId>urn:upnp-org:serviceId:RenderingControl</serviceId><SCPDURL>/volume.xml</SCPDURL><controlURL>/volume</controlURL><eventSubURL>/volume/events</eventSubURL></service><service><serviceType>urn:schemas-upnp-org:service:ConnectionManager:1</serviceType><serviceId>urn:upnp-org:serviceId:ConnectionManager</serviceId><SCPDURL>/connection.xml</SCPDURL><controlURL>/connection</controlURL><eventSubURL>/connection/events</eventSubURL></service></serviceList></device></root>".to_string())
                } else {
                    let action = request.headers().iter().find(|h| h.field.equiv("SOAPAction")).unwrap().value.as_str().trim_matches('"').rsplit('#').next().unwrap().to_string();
                    let mut body = String::new(); request.as_reader().read_to_string(&mut body).unwrap();
                    let field = |name: &str| body.split(&format!("<{name}>")).nth(1).and_then(|s| s.split(&format!("</{name}>")).next()).unwrap_or("").to_string();
                    let mut state = shared.lock().unwrap();
                    let answer: String = match action.as_str() {
                        "GetProtocolInfo" => "<Source/><Sink>http-get:*:audio/*:*</Sink>".into(),
                        "SetAVTransportURI" => { state.uri = field("CurrentURI"); state.loads += 1; state.finish = false; "".into() }
                        "SetNextAVTransportURI" => { state.next_uri = field("NextURI"); "".into() }
                        "Play" => {
                            state.playing = true; state.paused = false;
                            let reply = chilpa_core::call_server(&chilpa_core::Call { method: "GET", url: &state.uri, headers: &[], body: None, timeout: Duration::from_secs(3), max_bytes: 1_000_000 }).unwrap();
                            assert_eq!(reply.status, 200); state.mime = reply.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case("content-type")).unwrap().1.clone(); state.bytes = reply.body; "".into()
                        }
                        "Pause" => { state.paused = true; "".into() }
                        "Stop" => { if state.stop_delay { std::thread::sleep(Duration::from_millis(500)); } state.playing = false; "".into() }
                        "Seek" => { state.seeks += 1; state.position = field("Target").rsplit(':').next().unwrap().parse().unwrap(); if state.reject_seek { "<errorCode>710</errorCode>".into() } else { "".into() } }
                        "SetVolume" => { state.volume = field("DesiredVolume").parse().unwrap(); "".into() }
                        "SetMute" => { state.muted = field("DesiredMute") == "1"; "".into() }
                        "GetVolume" => format!("<CurrentVolume>{}</CurrentVolume>", state.volume),
                        "GetMute" => format!("<CurrentMute>{}</CurrentMute>", u8::from(state.muted)),
                        "GetPositionInfo" => {
                            let uri = if state.finish && !state.next_uri.is_empty() { &state.next_uri } else { &state.uri };
                            format!("<RelTime>00:00:{:02}</RelTime><TrackDuration>00:00:{:02}</TrackDuration><TrackURI>{}</TrackURI>", state.position, state.duration, uri)
                        }
                        "GetTransportInfo" if state.reject_transport => "<errorCode>501</errorCode>".into(),
                        "GetTransportInfo" => {
                            let word = if state.finish || !state.playing { "STOPPED" } else if state.paused { "PAUSED_PLAYBACK" } else { "PLAYING" };
                            if word == "PLAYING" { state.playing_polls += 1; }
                            format!("<CurrentTransportState>{word}</CurrentTransportState>")
                        }
                        _ => panic!("unexpected action: {action}"),
                    };
                    envelope(&action, &answer)
                };
                let _ = request.respond(tiny_http::Response::from_string(xml).with_status_code(status));
            }
        });
        Self { device: CastDevice { id: "uuid:silent".into(), name: "Silent renderer".into(), model: "Test".into(), kind: CastKind::Dlna, address, description: format!("http://{address}/device.xml") }, state, done, thread: Some(thread) }
    }
}
/// A SOAP answer as a renderer sends it: `<errorCode>` alone is a UPnP fault.
fn envelope(action: &str, answer: &str) -> (u16, String) {
    const OPEN: &str = "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>";
    const CLOSE: &str = "</s:Body></s:Envelope>";
    match answer.strip_prefix("<errorCode>").and_then(|rest| rest.strip_suffix("</errorCode>")) {
        Some(code) => (500, format!("{OPEN}<s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail><UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{code}</errorCode><errorDescription>Refused</errorDescription></UPnPError></detail></s:Fault>{CLOSE}")),
        None => (200, format!("{OPEN}<u:{action}Response xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">{answer}</u:{action}Response>{CLOSE}")),
    }
}
impl Drop for Renderer { fn drop(&mut self) { self.done.store(true, Ordering::Release); self.thread.take().unwrap().join().unwrap(); } }
#[track_caller]
fn wait(api: &mut Chilpa, test: impl Fn(&chilpa_api::NowPlaying) -> bool) {
    let until = Instant::now() + Duration::from_secs(18);
    loop { let now = api.poll(); if test(now) { return; } assert!(Instant::now() < until, "cast did not reach expected state: playing={} paused={} title={:?} index={} seconds={} error={:?}", now.playing, now.paused, now.title, now.index, now.seconds, now.error); std::thread::sleep(Duration::from_millis(40)); }
}
#[test]
fn facade_casts_queue_controls_and_remote_originals_without_local_playback() {
    let dir = std::env::temp_dir().join(format!("chilpa-cast-smoke-{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap();
    for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.join(key)); }
    std::env::set_var("TMPDIR", &dir);
    let cover = dir.join("cover.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([40, 80, 120])).save(&cover).unwrap();
    let path = dir.join("first.wav");
    let mut file = std::fs::File::create(&path).unwrap();
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF"); bytes.extend((36u32 + 176400).to_le_bytes()); bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes()); bytes.extend(1u16.to_le_bytes()); bytes.extend(2u16.to_le_bytes());
    bytes.extend(44100u32.to_le_bytes()); bytes.extend(176400u32.to_le_bytes()); bytes.extend(4u16.to_le_bytes()); bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data"); bytes.extend(176400u32.to_le_bytes()); bytes.resize(176444, 0); file.write_all(&bytes).unwrap(); drop(file);
    let second = dir.join("second.wav"); std::fs::write(&second, &bytes).unwrap();
    let renderer = Renderer::new(); let mut api = Chilpa::new();
    api.cast_connect_device(renderer.device.clone());
    let start = Instant::now();
    api.play_tracks(&[path.display().to_string(), second.display().to_string()], "file:capture", false);
    assert!(start.elapsed() < Duration::from_secs(1), "dispatch waits on the network");
    wait(&mut api, |n| n.playing && n.title == "first" && n.seconds > 0.0);
    assert_eq!(renderer.state.lock().unwrap().bytes, bytes);
    assert!(!api.poll().bit_perfect);
    assert_eq!(api.now_playing().artwork_path, cover.display().to_string());
    assert_eq!(serde_json::from_str::<serde_json::Value>(&api.cast_json()).unwrap()["icon"], "dlna");
    assert_eq!(api.now_playing().quality.bits, Some(16));
    assert_eq!(api.now_playing().quality.rate_hz, Some(44100));
    api.set_paused(true); wait(&mut api, |n| n.paused && renderer.state.lock().unwrap().paused);
    api.set_paused(false); wait(&mut api, |n| !n.paused && n.playing && !renderer.state.lock().unwrap().paused);
    api.seek(4.0); api.set_player_volume(42); api.set_player_muted(true);
    wait(&mut api, |_| { let s = renderer.state.lock().unwrap(); s.seeks > 0 && s.volume == 42 && s.muted });
    wait(&mut api, |n| n.seconds == 4.0);
    assert_eq!(renderer.state.lock().unwrap().position, 4);
    // Preparing another tab cannot send audio; activating it replaces this one queue.
    let original = serde_json::from_str::<serde_json::Value>(&api.listen_json()).unwrap()["active"].as_str().unwrap().parse().unwrap();
    let loads = renderer.state.lock().unwrap().loads;
    let buffer = api.listen_create("Other", &[second.display().to_string()]);
    api.listen_select(buffer); api.listen_rename(buffer, "Later");
    api.poll();
    assert_eq!(renderer.state.lock().unwrap().loads, loads);
    assert_eq!(api.now_playing().title, "first");
    assert!(api.listen_play(buffer, ""));
    wait(&mut api, |n| n.title == "second" && renderer.state.lock().unwrap().loads > loads);
    let loads = renderer.state.lock().unwrap().loads;
    assert!(api.listen_play(original, ""));
    wait(&mut api, |n| n.title == "first" && n.total_seconds == 1.0 && n.seconds == 4.0 && renderer.state.lock().unwrap().loads > loads);
    // Once the renderer has answered PLAYING for it, the file's own second
    // still stands, though the renderer reports 10.
    let polls = renderer.state.lock().unwrap().playing_polls;
    wait(&mut api, |_| renderer.state.lock().unwrap().playing_polls > polls + 1);
    assert_eq!(api.poll().total_seconds, 1.0);
    assert_eq!(api.queue_paths().len(), 2);
    let loads = renderer.state.lock().unwrap().loads;
    renderer.state.lock().unwrap().finish = true;
    wait(&mut api, |n| n.index == 1 && n.title == "second");
    assert_eq!(renderer.state.lock().unwrap().loads, loads, "the renderer advanced to its preloaded URI");
    api.previous_track("file:capture", false); wait(&mut api, |n| n.index == 0 && n.title == "first");
    api.next_track(); wait(&mut api, |n| n.index == 1 && n.title == "second");
    // The position query can work even when the transport query faults.
    renderer.state.lock().unwrap().reject_transport = true;
    api.set_paused(true); wait(&mut api, |n| n.paused && renderer.state.lock().unwrap().paused);
    let until = Instant::now() + Duration::from_secs(6);
    while Instant::now() < until {
        let now = api.poll();
        assert!(now.paused && now.error.is_empty(), "a live position query was treated as a lost renderer");
        assert!(api.cast_destination().is_some());
        std::thread::sleep(Duration::from_millis(40));
    }
    api.set_paused(false); wait(&mut api, |n| !n.paused && n.playing && !renderer.state.lock().unwrap().paused);
    renderer.state.lock().unwrap().reject_transport = false;

    // Selecting an output with a stopped queue must not start it.
    api.stop();
    api.cast_disconnect();
    let loads = renderer.state.lock().unwrap().loads;
    api.cast_connect_device(renderer.device.clone());
    let until = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < until { api.poll(); std::thread::sleep(Duration::from_millis(30)); }
    assert_eq!(renderer.state.lock().unwrap().loads, loads, "connecting started a stopped queue");
    assert!(!api.now_playing().playing);
    api.set_paused(false);
    wait(&mut api, |n| n.playing && n.title == "second" && n.seconds > 0.0);

    // A receiver that cannot seek still owns a loaded, controllable track.
    // A DLNA transfer resumes the position only past 5 s.
    renderer.state.lock().unwrap().position = 7;
    wait(&mut api, |n| n.seconds >= 7.0);
    let other = Renderer::new();
    let mut other_device = other.device.clone(); other_device.id = "uuid:other".into();
    other.state.lock().unwrap().reject_seek = true;
    api.cast_connect_device(other_device);
    wait(&mut api, |n| n.title == "second" && n.playing && !n.error.is_empty());
    assert!(other.state.lock().unwrap().playing);
    api.set_paused(true); wait(&mut api, |n| n.paused && other.state.lock().unwrap().paused);
    api.set_paused(false); wait(&mut api, |n| !n.paused && n.playing && !other.state.lock().unwrap().paused);
    let loads = other.state.lock().unwrap().loads;
    assert_eq!(loads, 1, "resume reloaded an already playing track");
    api.cast_connect_device(renderer.device.clone());
    wait(&mut api, |n| n.title == "second" && n.playing && n.seconds > 0.0);
    drop(other);

    // Pause/resume queued behind LOAD controls that load, without replacing it.
    let loads = renderer.state.lock().unwrap().loads;
    api.play_file(&path, "file:capture", false);
    api.set_paused(true);
    api.set_paused(false);
    wait(&mut api, |n| n.title == "first" && n.playing && n.seconds > 0.0);
    assert_eq!(renderer.state.lock().unwrap().loads, loads + 1);
    let url = renderer.state.lock().unwrap().uri.clone(); api.stop();
    let reply = chilpa_core::call_server(&chilpa_core::Call { method: "GET", url: &url, headers: &[], body: None, timeout: Duration::from_secs(3), max_bytes: 1 }).unwrap();
    assert_eq!(reply.status, 404);
    let origin = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = origin.server_addr().to_ip().unwrap();
    let original = bytes.clone();
    let origin_thread = std::thread::spawn(move || {
        let mut count = 0;
        while let Some(request) = origin.recv_timeout(Duration::from_secs(3)).unwrap() {
            assert!(request.headers().iter().any(|h| h.field.equiv("Authorization") && h.value.as_str() == "Bearer fixture-only"));
            let value = request.headers().iter().find(|h| h.field.equiv("Range")).unwrap().value.as_str();
            let (start, length) = chilpa_cast::media_server::range(value, original.len() as u64).unwrap();
            let header = tiny_http::Header::from_bytes("Content-Range", format!("bytes {start}-{}/{}", start + length - 1, original.len())).unwrap();
            request.respond(tiny_http::Response::from_data(original[start as usize..(start + length) as usize].to_vec()).with_status_code(206).with_header(header)).unwrap();
            count += 1;
        }
        count
    });
    let reports = Arc::new(Reports::default());
    chilpa_core::remote::install(Arc::new(Opener(format!("http://{address}/private"), cover.clone(), reports.clone())));
    { let mut state = renderer.state.lock().unwrap(); state.duration = 0; state.position = 9; }
    let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("fixture", "instance"), "track").to_entry();
    api.play_file(std::path::Path::new(&entry), "file:capture", false);
    wait(&mut api, |n| n.title == "Remote fixture" && n.seconds > 0.0);
    assert_eq!(renderer.state.lock().unwrap().bytes, bytes);
    assert!(!renderer.state.lock().unwrap().uri.contains("private"));
    assert_eq!(api.now_playing().artwork_path, cover.display().to_string());
    assert_eq!(api.now_playing().artist, "Fixture artist");
    assert_eq!(api.now_playing().album, "Fixture album");
    assert_eq!(api.now_playing().total_seconds, 30.0, "catalog duration enables seeking before the receiver supplies it");
    assert!(reports.0.lock().unwrap().is_empty(), "loading bytes is not a listen");
    renderer.state.lock().unwrap().position = 10;
    wait(&mut api, |_| !reports.0.lock().unwrap().is_empty());
    api.seek(20.0);
    wait(&mut api, |n| n.seconds == 20.0 && renderer.state.lock().unwrap().position == 20);
    api.stop();
    wait(&mut api, |_| reports.0.lock().unwrap().iter().any(|(_, end)| end.is_some()));
    let measured = reports.0.lock().unwrap().clone();
    assert!(measured.last().unwrap().0 <= 1000, "seek positions must not become listening time");
    assert_eq!(measured.iter().filter(|(_, end)| end.is_some()).count(), 1);
    assert!(origin_thread.join().unwrap() >= 2);
    // I verify original-byte delivery and MIME selection, not decoder support.
    for (extension, mime) in [("AIFF", "audio/aiff"), ("dsf", "audio/x-dsf"), ("dff", "audio/x-dff"),
        ("ape", "audio/x-ape"), ("alac", "audio/mp4"), ("oga", "audio/ogg"), ("opus", "audio/opus"), ("unknown", "application/octet-stream")] {
        let original = b"opaque original fixture";
        let path = dir.join(format!("original.{extension}")); std::fs::write(&path, original).unwrap();
        let loads = renderer.state.lock().unwrap().loads;
        api.play_file(&path, "file:capture", false);
        wait(&mut api, |n| n.playing && n.title == "original" && renderer.state.lock().unwrap().loads > loads);
        let state = renderer.state.lock().unwrap();
        assert_eq!(state.bytes, original);
        assert_eq!(state.mime, mime);
    }
    api.cast_disconnect(); assert!(api.cast_destination().is_none()); assert!(!api.poll().playing);
    exercise_cast_receiver(&mut api, &path, &second, &bytes);
    api.cast_connect_device(renderer.device.clone());
    api.play_file(&path, "file:capture", false);
    wait(&mut api, |n| n.playing && n.title == "first" && n.seconds > 0.0);
    renderer.state.lock().unwrap().stop_delay = true;
    api.cast_disconnect();
    api.play_file(&path, "file:capture", false);
    let capture = chilpa_core::capture_path();
    assert!(!capture.exists(), "the local output opened before renderer teardown");
    wait(&mut api, |_| capture.exists());
    assert!(!renderer.state.lock().unwrap().playing);
    drop(api); drop(renderer); let _ = std::fs::remove_dir_all(dir);
}

#[cfg(target_os = "linux")]
#[path = "support/collections.rs"]
mod collections;

#[cfg(target_os = "linux")]
#[test]
fn a_collection_goes_on_arriving_while_casting() {
    collections::isolated("a_collection_goes_on_arriving_while_casting", true, |mut world| {
        let slow = collections::streamed(chilpa_mixtapes::Kind::Album, "album:slow");
        let id = world.collection(&[world.track("one", "Ana", 1.0), world.track("two", "Ana", 1.0), slow]);
        let renderer = Renderer::new();
        world.api.cast_connect_device(renderer.device.clone());
        world.use_it(id, &[], "play");
        wait(&mut world.api, |now| now.playing && now.title == "one" && renderer.state.lock().unwrap().loads == 1);
        world.api.set_paused(true);
        wait(&mut world.api, |now| now.paused && renderer.state.lock().unwrap().paused);
        assert!(world.api.queue_busy());
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), ["one", "two", "track:slow1", "track:slow2"]);
        assert_eq!((world.api.now_playing().index, renderer.state.lock().unwrap().loads), (0, 1), "what plays is left as it was");
        world.api.set_paused(false);
        // A track ends only for a receiver that said it plays.
        let polls = renderer.state.lock().unwrap().playing_polls;
        wait(&mut world.api, |now| !now.paused && renderer.state.lock().unwrap().playing_polls > polls);
        renderer.state.lock().unwrap().finish = true;
        let loads = renderer.state.lock().unwrap().loads;
        wait(&mut world.api, |now| now.title == "two");
        assert_eq!(renderer.state.lock().unwrap().loads, loads, "the renderer advanced to the preloaded URI");
    });
}

/// `one`, a record of the source that waits, and `two`, all played with
/// `one` paused where it starts.
#[cfg(target_os = "linux")]
fn paused_at_the_first(world: &mut collections::World) {
    let slow = collections::streamed(chilpa_mixtapes::Kind::Album, "album:slow");
    let id = world.collection(&[world.track("one", "Ana", 1.0), slow, world.track("two", "Ana", 1.0)]);
    world.use_it(id, &[], "play");
}

#[cfg(target_os = "linux")]
const WHOLE: [&str; 4] = ["one", "track:slow1", "track:slow2", "two"];

/// The rest arrives and nothing sounds, here or there; Play starts `one` at
/// the receiver, with all of it behind.
#[cfg(target_os = "linux")]
fn arrives_in_silence(world: &mut collections::World, loads: impl Fn() -> usize) {
    let before = loads();
    world.tell_in_silence("go");
    world.wait(0.5);
    assert_eq!(world.names(), WHOLE);
    assert_eq!(loads(), before, "nothing was sent to it");
}

#[cfg(target_os = "linux")]
#[test]
fn the_rest_waits_in_a_queue_taken_to_a_receiver_while_paused() {
    collections::isolated("the_rest_waits_in_a_queue_taken_to_a_receiver_while_paused", true, |mut world| {
        paused_at_the_first(&mut world);
        world.api.set_paused(true);
        let renderer = Renderer::new();
        let loads = || renderer.state.lock().unwrap().loads;
        world.api.cast_connect_device(renderer.device.clone());
        assert!(!world.api.now_playing().playing, "nothing goes on by itself at a receiver");
        arrives_in_silence(&mut world, loads);
        world.api.set_paused(false);
        wait(&mut world.api, |now| now.playing && now.title == "one" && loads() == 1);
        assert_eq!(world.names(), WHOLE);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn the_rest_waits_in_a_queue_whose_receiver_was_lost() {
    collections::isolated("the_rest_waits_in_a_queue_whose_receiver_was_lost", true, |mut world| {
        let renderer = Renderer::new();
        world.api.cast_connect_device(renderer.device.clone());
        paused_at_the_first(&mut world);
        wait(&mut world.api, |now| now.playing && now.title == "one");
        assert_eq!(renderer.state.lock().unwrap().loads, 1);
        // It is gone, as when it is unplugged.
        drop(renderer);
        wait(&mut world.api, |now| !now.playing && !now.error.is_empty());
        assert!(world.api.queue_busy());
        arrives_in_silence(&mut world, || 0);
        assert_eq!(world.api.now_playing().index, 0);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_queue_that_ran_out_at_a_receiver_does_not_go_on_without_it() {
    collections::isolated("a_queue_that_ran_out_at_a_receiver_does_not_go_on_without_it", true, |mut world| {
        let renderer = Renderer::new();
        let loads = || renderer.state.lock().unwrap().loads;
        world.api.cast_connect_device(renderer.device.clone());
        paused_at_the_first(&mut world);
        wait(&mut world.api, |now| now.playing && now.title == "one" && renderer.state.lock().unwrap().playing_polls > 0);
        renderer.state.lock().unwrap().finish = true;
        world.until(|api| collections::ran_out(api.now_playing()));
        world.api.cast_disconnect();
        arrives_in_silence(&mut world, loads);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn what_plays_again_at_a_receiver_is_not_cut_off_by_the_rest() {
    collections::isolated("what_plays_again_at_a_receiver_is_not_cut_off_by_the_rest", true, |mut world| {
        let renderer = Renderer::new();
        let loads = || renderer.state.lock().unwrap().loads;
        world.api.cast_connect_device(renderer.device.clone());
        paused_at_the_first(&mut world);
        wait(&mut world.api, |now| now.playing && now.title == "one" && renderer.state.lock().unwrap().playing_polls > 0);
        renderer.state.lock().unwrap().finish = true;
        world.until(|api| collections::ran_out(api.now_playing()));
        world.api.set_paused(false);
        wait(&mut world.api, |now| now.playing && now.title == "one" && loads() == 2);
        world.tell("go");
        world.settle();
        world.wait(0.5);
        assert_eq!(world.names(), WHOLE);
        assert_eq!((world.api.now_playing().playing, world.api.now_playing().index, loads()), (true, 0, 2), "it goes on, and the rest is behind it");
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_press_with_nowhere_to_go_at_a_receiver_does_not_cancel_a_collection() {
    collections::isolated("a_press_with_nowhere_to_go_at_a_receiver_does_not_cancel_a_collection", true, |mut world| {
        let renderer = Renderer::new();
        world.api.cast_connect_device(renderer.device.clone());
        world.track("other", "Ana", 1.0);
        world.api.play_list(&[world.path("other")], false);
        wait(&mut world.api, |now| now.playing && now.title == "other" && renderer.state.lock().unwrap().playing_polls > 0);
        let id = world.collection(&[collections::streamed(chilpa_mixtapes::Kind::Album, "album:slow"), world.track("two", "Ana", 1.0)]);
        world.use_it(id, &[], "play");
        world.api.previous_track("file:capture", false);
        world.api.next_track();
        world.until(|api| collections::ran_out(api.now_playing()));
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), WHOLE[1..]);
    });
}

/// On this computer a Next does nothing once it is stopped, and at a receiver
/// it does not turn a stop into an end.
#[cfg(target_os = "linux")]
#[test]
fn a_next_after_a_stop_at_a_receiver_starts_nothing() {
    collections::isolated("a_next_after_a_stop_at_a_receiver_starts_nothing", true, |mut world| {
        let renderer = Renderer::new();
        let loads = || renderer.state.lock().unwrap().loads;
        world.api.cast_connect_device(renderer.device.clone());
        paused_at_the_first(&mut world);
        wait(&mut world.api, |now| now.playing && now.title == "one" && renderer.state.lock().unwrap().playing_polls > 0);
        world.api.stop();
        world.wait(0.3);
        world.api.next_track();
        arrives_in_silence(&mut world, loads);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_queue_that_ran_out_at_a_receiver_goes_on_there() {
    collections::isolated("a_queue_that_ran_out_at_a_receiver_goes_on_there", true, |mut world| {
        let renderer = Renderer::new();
        world.api.cast_connect_device(renderer.device.clone());
        let two = world.track("two", "Ana", 1.0);
        let id = world.collection(&[world.track("one", "Ana", 1.0), collections::streamed(chilpa_mixtapes::Kind::Album, "album:down"),
            collections::streamed(chilpa_mixtapes::Kind::Album, "album:slow"), two]);
        world.use_it(id, &[], "play");
        wait(&mut world.api, |now| now.playing && now.title == "one" && renderer.state.lock().unwrap().playing_polls > 0);
        renderer.state.lock().unwrap().finish = true;
        world.until(|api| collections::ran_out(api.now_playing()));
        world.tell("go");
        world.settle();
        assert_eq!(world.names(), WHOLE);
        // A track without an address is what comes next, and the receiver is
        // the one asked to play it.
        assert_eq!((world.api.now_playing().index, world.api.cast_destination().is_some()), (1, true));
    });
}

#[derive(Default)]
struct Reports(Mutex<Vec<(u64, Option<&'static str>)>>);
impl chilpa_core::playback_events::Observer for Reports {
    fn update(&self, frames: u64, rate: u32, _: &'static str, reason: Option<&'static str>) {
        assert_eq!(rate, 1000);
        self.0.lock().unwrap().push((frames, reason));
    }
}
struct Opener(String, std::path::PathBuf, Arc<Reports>);
impl chilpa_core::remote::RemoteOpener for Opener {
    fn locate(&self, _: &chilpa_models::RemoteEntry) -> std::result::Result<chilpa_core::remote::Located, String> {
        Ok(chilpa_core::remote::Located { normalization: None, playback: Some(self.2.clone()), media: chilpa_core::remote::Media::Remote(chilpa_core::RangedRequest { url: self.0.clone(), headers: vec![("Authorization".into(), "Bearer fixture-only".into())] }), extension: Some("wav".into()), mime: None, server: "Fixture".into() })
    }
    fn describe(&self, _: &chilpa_models::RemoteEntry) -> chilpa_core::remote::Described {
        chilpa_core::remote::Described { tags: chilpa_tags::Tags { title: Some("Remote fixture".into()), artists: vec!["Fixture artist".into()], album: Some("Fixture album".into()), ..Default::default() }, artwork: Some(self.1.clone()), duration: Duration::from_secs(30) }
    }
}

#[path = "../../chilpa-cast/src/cast_wire.rs"]
mod cast_wire;
use chilpa_cast::{Error, Result};
fn exercise_cast_receiver(api: &mut Chilpa, first: &std::path::Path, second: &std::path::Path, bytes: &[u8]) {
    use serde_json::json;
    let identity = native_tls::Identity::from_pkcs8(include_bytes!("../../chilpa-cast/tests/fixtures/cast-test.pem"), include_bytes!("../../chilpa-cast/tests/fixtures/cast-test.key")).unwrap();
    let acceptor = native_tls::TlsAcceptor::new(identity).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let address = listener.local_addr().unwrap();
    let shared = Arc::new(Mutex::new(State::default())); let state = shared.clone();
    let thread = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap(); socket.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut stream = acceptor.accept(socket).unwrap();
        loop {
            let (sender, namespace, request) = cast_wire::receive(&mut stream).unwrap();
            let kind = request["type"].as_str().unwrap();
            if kind == "CLOSE" { break; }
            if matches!(kind, "PING" | "PONG" | "CONNECT") { continue; }
            let mut state = state.lock().unwrap();
            let mut response = if namespace.ends_with("receiver") {
                if kind == "SET_VOLUME" {
                    if let Some(v) = request["volume"]["level"].as_f64() { state.volume = (v * 100.0).round() as u8; }
                    if let Some(v) = request["volume"]["muted"].as_bool() { state.muted = v; }
                }
                json!({"type":"RECEIVER_STATUS","status":{"volume":{"level":f64::from(state.volume)/100.0,"muted":state.muted},"applications":[{"appId":"CC1AD845","transportId":"transport","sessionId":"app"}]}})
            } else {
                match kind {
                    "LOAD" => {
                        state.uri = request["media"]["contentId"].as_str().unwrap().into();
                        state.loads += 1; state.finish = false; state.playing = true; state.paused = false;
                        let reply = chilpa_core::call_server(&chilpa_core::Call { method: "GET", url: &state.uri, headers: &[], body: None, timeout: Duration::from_secs(3), max_bytes: 1_000_000 }).unwrap();
                        assert_eq!(reply.status, 200); state.mime = reply.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case("content-type")).unwrap().1.clone(); state.bytes = reply.body;
                    }
                    "PLAY" => state.paused = false,
                    "PAUSE" => state.paused = true,
                    "SEEK" => state.seeks += 1,
                    "STOP" => state.playing = false,
                    "GET_STATUS" => {},
                    _ => panic!("unexpected Cast command"),
                }
                json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":state.loads,"playerState":if state.finish || !state.playing {"IDLE"} else if state.paused {"PAUSED"} else {"PLAYING"},"idleReason":if state.finish {"FINISHED"} else {"CANCELLED"},"currentTime":9,"media":{"duration":10}}]})
            };
            response["requestId"] = request["requestId"].clone();
            cast_wire::send(&mut stream, "receiver-0", &sender, &namespace, &response).unwrap();
        }
    });
    api.cast_connect_device(CastDevice { id: "cast-test".into(), name: "Silent Cast".into(), model: "Test".into(), kind: CastKind::Chromecast, address, description: String::new() });
    api.play_tracks(&[first.display().to_string(), second.display().to_string()], "file:capture", false);
    wait(api, |n| n.title == "first" && n.seconds > 0.0); assert_eq!(shared.lock().unwrap().bytes, bytes);
    api.set_paused(true); wait(api, |n| n.paused); api.set_paused(false); wait(api, |n| n.playing && !n.paused);
    api.seek(3.0); api.set_player_volume(31); api.set_player_muted(true);
    wait(api, |_| { let s = shared.lock().unwrap(); s.seeks > 0 && s.volume == 31 && s.muted });
    shared.lock().unwrap().finish = true;
    wait(api, |n| n.index == 1 && n.title == "second");
    api.previous_track("file:capture", false); wait(api, |n| n.title == "first");
    api.next_track(); wait(api, |n| n.title == "second");
    api.cast_disconnect();
    wait(api, |_| !shared.lock().unwrap().uri.is_empty());
    // Shutdown joins the facade worker before the test receiver is joined.
    let until = Instant::now() + Duration::from_secs(8);
    while !thread.is_finished() { api.poll(); assert!(Instant::now() < until, "receiver was not closed"); std::thread::sleep(Duration::from_millis(30)); }
    thread.join().unwrap();
}
