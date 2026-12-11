//! A track cast to a renderer is logged by what the renderer says it played.
//! Its own suite: the test sets the XDG variables, and a second test in the
//! same binary would race on them.
use chilpa_api::listening::ListenFilter;
use chilpa_api::{CastDevice, CastKind, Chilpa};
use std::{io::Write, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

#[derive(Default)]
struct State { uri: String, playing: bool, paused: bool, position: u32, duration: u32, volume: u8, muted: bool }

/// A silent DLNA renderer whose position the test moves by hand.
struct Renderer { device: CastDevice, state: Arc<Mutex<State>>, done: Arc<AtomicBool>, thread: Option<std::thread::JoinHandle<()>> }
impl Renderer {
    fn new(duration: u32) -> Self {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap(); let address = server.server_addr().to_ip().unwrap();
        let state = Arc::new(Mutex::new(State { duration, ..Default::default() })); let shared = state.clone();
        let done = Arc::new(AtomicBool::new(false)); let stopped = done.clone();
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let Some(mut request) = server.recv_timeout(Duration::from_millis(50)).unwrap() else { continue };
                let (status, xml) = if request.method() == &tiny_http::Method::Get {
                    (200, "<root><device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType><friendlyName>Silent renderer</friendlyName><manufacturer>Test</manufacturer><modelName>Silent</modelName><UDN>uuid:silent-listens</UDN><serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:3</serviceType><serviceId>urn:upnp-org:serviceId:AVTransport</serviceId><SCPDURL>/transport.xml</SCPDURL><controlURL>/transport</controlURL><eventSubURL>/transport/events</eventSubURL></service><service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType><serviceId>urn:upnp-org:serviceId:RenderingControl</serviceId><SCPDURL>/volume.xml</SCPDURL><controlURL>/volume</controlURL><eventSubURL>/volume/events</eventSubURL></service><service><serviceType>urn:schemas-upnp-org:service:ConnectionManager:1</serviceType><serviceId>urn:upnp-org:serviceId:ConnectionManager</serviceId><SCPDURL>/connection.xml</SCPDURL><controlURL>/connection</controlURL><eventSubURL>/connection/events</eventSubURL></service></serviceList></device></root>".to_string())
                } else {
                    let action = request.headers().iter().find(|h| h.field.equiv("SOAPAction")).unwrap().value.as_str().trim_matches('"').rsplit('#').next().unwrap().to_string();
                    let mut body = String::new(); request.as_reader().read_to_string(&mut body).unwrap();
                    let field = |name: &str| body.split(&format!("<{name}>")).nth(1).and_then(|s| s.split(&format!("</{name}>")).next()).unwrap_or("").to_string();
                    let mut state = shared.lock().unwrap();
                    let answer: String = match action.as_str() {
                        "GetProtocolInfo" => "<Source/><Sink>http-get:*:audio/*:*</Sink>".into(),
                        "SetAVTransportURI" => { state.uri = field("CurrentURI"); "".into() }
                        "Play" => {
                            state.playing = true; state.paused = false;
                            let reply = chilpa_core::call_server(&chilpa_core::Call { method: "GET", url: &state.uri, headers: &[], body: None, timeout: Duration::from_secs(3), max_bytes: 1_000_000 }).unwrap();
                            assert_eq!(reply.status, 200); "".into()
                        }
                        "Pause" => { state.paused = true; "".into() }
                        "Stop" => { state.playing = false; "".into() }
                        "Seek" => { state.position = field("Target").rsplit(':').next().unwrap().parse().unwrap(); "".into() }
                        "SetVolume" => { state.volume = field("DesiredVolume").parse().unwrap(); "".into() }
                        "SetMute" => { state.muted = field("DesiredMute") == "1"; "".into() }
                        "GetVolume" => format!("<CurrentVolume>{}</CurrentVolume>", state.volume),
                        "GetMute" => format!("<CurrentMute>{}</CurrentMute>", u8::from(state.muted)),
                        "GetPositionInfo" => format!("<RelTime>{}</RelTime><TrackDuration>{}</TrackDuration>", clock(state.position), clock(state.duration)),
                        "GetTransportInfo" => {
                            let word = if !state.playing { "STOPPED" } else if state.paused { "PAUSED_PLAYBACK" } else { "PLAYING" };
                            format!("<CurrentTransportState>{word}</CurrentTransportState>")
                        }
                        _ => panic!("unexpected action: {action}"),
                    };
                    envelope(&action, &answer)
                };
                let _ = request.respond(tiny_http::Response::from_string(xml).with_status_code(status));
            }
        });
        Self { device: CastDevice { id: "uuid:silent-listens".into(), name: "Silent renderer".into(), model: "Test".into(), kind: CastKind::Dlna, address, description: format!("http://{address}/device.xml") }, state, done, thread: Some(thread) }
    }
}
impl Drop for Renderer { fn drop(&mut self) { self.done.store(true, Ordering::Release); self.thread.take().unwrap().join().unwrap(); } }

fn clock(seconds: u32) -> String { format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60) }

/// A SOAP answer as a renderer sends it.
fn envelope(action: &str, answer: &str) -> (u16, String) {
    (200, format!("<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:{action}Response xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">{answer}</u:{action}Response></s:Body></s:Envelope>"))
}

/// One minute of silence, 8 kHz mono 16-bit: under what the renderer fetches.
fn minute_of_silence(path: &std::path::Path) {
    let data: u32 = 8_000 * 2 * 60;
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF"); bytes.extend((36 + data).to_le_bytes()); bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes()); bytes.extend(1u16.to_le_bytes()); bytes.extend(1u16.to_le_bytes());
    bytes.extend(8_000u32.to_le_bytes()); bytes.extend(16_000u32.to_le_bytes()); bytes.extend(2u16.to_le_bytes()); bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data"); bytes.extend(data.to_le_bytes()); bytes.resize(44 + data as usize, 0);
    std::fs::File::create(path).unwrap().write_all(&bytes).unwrap();
}

#[track_caller]
fn wait(api: &mut Chilpa, test: impl Fn(&chilpa_api::NowPlaying) -> bool) {
    let until = Instant::now() + Duration::from_secs(18);
    loop {
        let now = api.poll();
        if test(now) { return; }
        assert!(Instant::now() < until, "cast did not reach expected state: playing={} title={:?} seconds={} error={:?}", now.playing, now.title, now.seconds, now.error);
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Keeps the facade reading the renderer for that long.
fn pump(api: &mut Chilpa, how_long: Duration) {
    let until = Instant::now() + how_long;
    while Instant::now() < until { api.poll(); std::thread::sleep(Duration::from_millis(40)); }
}

#[test]
fn a_cast_track_is_logged_by_what_the_renderer_played_not_by_its_position() {
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("chilpa-cast-listens-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.join(key)); }
    std::env::set_var("TMPDIR", &dir);
    let path = dir.join("listen.wav");
    minute_of_silence(&path);
    let renderer = Renderer::new(60);
    let mut api = Chilpa::new();
    api.cast_connect_device(renderer.device.clone());
    api.play_tracks(&[path.display().to_string()], "file:capture", false);
    wait(&mut api, |n| n.playing && n.title == "listen");
    assert!(renderer.state.lock().unwrap().playing);

    // Three seconds played, one at a time, as fast as real time goes.
    for second in 1..=3u32 {
        pump(&mut api, Duration::from_millis(1100));
        renderer.state.lock().unwrap().position = second;
        wait(&mut api, |n| n.seconds == f64::from(second));
    }
    // A jump nobody played is no listening time.
    renderer.state.lock().unwrap().position = 50;
    wait(&mut api, |n| n.seconds == 50.0);
    api.stop();
    assert!(!api.poll().bit_perfect);

    let logged = api.listening_summary(&ListenFilter::default()).unwrap();
    assert_eq!(logged.events, 1, "the cast track is one listen: {logged:?}");
    assert!((2_000..=4_500).contains(&logged.listened_ms), "the time played, not the position: {logged:?}");
    assert_eq!(logged.skips, 1, "a stopped track is cut short: {logged:?}");
    assert_eq!(logged.bit_perfect, 0, "a cast is never bit-perfect: {logged:?}");
    drop(api); drop(renderer); let _ = std::fs::remove_dir_all(dir);
}
