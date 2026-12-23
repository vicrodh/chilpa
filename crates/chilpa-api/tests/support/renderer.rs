//! A silent DLNA renderer whose position a test moves by hand, and what the
//! cast suites drive it with.
use chilpa_api::{CastDevice, CastKind, Chilpa};
use std::{io::Write, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};

#[derive(Default)]
pub struct State { pub uri: String, pub playing: bool, pub paused: bool, pub position: u32, pub duration: u32, pub volume: u8, pub muted: bool,
    /// It says it plays for a while after it was paused.
    pub late: bool,
    /// It takes a pause and plays on.
    pub deaf: bool,
    /// It says it is opening the track.
    pub opening: bool }

/// A silent DLNA renderer whose position the test moves by hand.
pub struct Renderer { pub device: CastDevice, pub state: Arc<Mutex<State>>, done: Arc<AtomicBool>, thread: Option<std::thread::JoinHandle<()>> }
impl Renderer {
    pub fn new(duration: u32) -> Self {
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
                        "Pause" => { state.paused = !state.deaf; "".into() }
                        "Stop" => { state.playing = false; "".into() }
                        "Seek" => { state.position = field("Target").rsplit(':').next().unwrap().parse().unwrap(); "".into() }
                        "SetVolume" => { state.volume = field("DesiredVolume").parse().unwrap(); "".into() }
                        "SetMute" => { state.muted = field("DesiredMute") == "1"; "".into() }
                        "GetVolume" => format!("<CurrentVolume>{}</CurrentVolume>", state.volume),
                        "GetMute" => format!("<CurrentMute>{}</CurrentMute>", u8::from(state.muted)),
                        "GetPositionInfo" => format!("<RelTime>{}</RelTime><TrackDuration>{}</TrackDuration>", clock(state.position), clock(state.duration)),
                        "GetTransportInfo" => {
                            let word = if !state.playing { "STOPPED" } else if state.opening { "TRANSITIONING" } else if state.paused && !state.late { "PAUSED_PLAYBACK" } else { "PLAYING" };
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

/// `seconds` of silence, 8 kHz mono 16-bit: up to a minute is under what
/// the renderer fetches.
pub fn silence(path: &std::path::Path, seconds: u32) {
    let data: u32 = 8_000 * 2 * seconds;
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF"); bytes.extend((36 + data).to_le_bytes()); bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes()); bytes.extend(1u16.to_le_bytes()); bytes.extend(1u16.to_le_bytes());
    bytes.extend(8_000u32.to_le_bytes()); bytes.extend(16_000u32.to_le_bytes()); bytes.extend(2u16.to_le_bytes()); bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data"); bytes.extend(data.to_le_bytes()); bytes.resize(44 + data as usize, 0);
    std::fs::File::create(path).unwrap().write_all(&bytes).unwrap();
}

#[track_caller]
pub fn wait(api: &mut Chilpa, test: impl Fn(&chilpa_api::NowPlaying) -> bool) {
    let until = Instant::now() + Duration::from_secs(18);
    loop {
        let now = api.poll();
        if test(now) { return; }
        assert!(Instant::now() < until, "cast did not reach expected state: playing={} title={:?} seconds={} error={:?}", now.playing, now.title, now.seconds, now.error);
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Keeps the facade reading the renderer for that long.
pub fn pump(api: &mut Chilpa, how_long: Duration) {
    let until = Instant::now() + how_long;
    while Instant::now() < until { api.poll(); std::thread::sleep(Duration::from_millis(40)); }
}
