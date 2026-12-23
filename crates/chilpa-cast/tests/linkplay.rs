//! A renderer built on a Linkplay module, simulated from what was seen of
//! real ones: through the transport, each oddity is read for what it is, and
//! a renderer without the vendor's service is left as it was.
use chilpa_cast::{dlna::Dlna, Device, Error, Kind, Metadata, RemoteTransport, State};
use std::{sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex}, time::Duration};

const URL: &str = "http://127.0.0.1:9876/audio/private/1.flac";
#[derive(Default)]
struct Script { uri: String, position: u32, refuses: bool, calls: Vec<String> }
struct Renderer { device: Device, script: Arc<Mutex<Script>>, done: Arc<AtomicBool>, thread: Option<std::thread::JoinHandle<()>> }
impl Renderer {
    fn new(vendor: bool) -> Self {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = server.server_addr().to_ip().unwrap();
        let service = |urn: &str, name: &str| format!("<service><serviceType>urn:{urn}:service:{name}:1</serviceType><serviceId>urn:upnp-org:serviceId:{name}</serviceId><SCPDURL>/{name}.xml</SCPDURL><controlURL>/{name}</controlURL><eventSubURL>/{name}/event</eventSubURL></service>");
        let mut services = service("schemas-upnp-org", "AVTransport") + &service("schemas-upnp-org", "RenderingControl");
        if vendor { services += &service("schemas-wiimu-com", "PlayQueue"); }
        let description = format!("<root xmlns=\"urn:schemas-upnp-org:device-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion><device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType><friendlyName>Module</friendlyName><manufacturer>Test</manufacturer><modelName>Module</modelName><UDN>uuid:module</UDN><serviceList>{services}</serviceList></device></root>");
        let (script, done) = (Arc::new(Mutex::new(Script::default())), Arc::new(AtomicBool::new(false)));
        let (shared, stopped) = (script.clone(), done.clone());
        let thread = std::thread::spawn(move || while !stopped.load(Ordering::Acquire) {
            let Some(mut request) = server.recv_timeout(Duration::from_millis(30)).unwrap() else { continue };
            let mut body = String::new();
            request.as_reader().read_to_string(&mut body).unwrap();
            let action = request.headers().iter().find(|h| h.field.equiv("SOAPAction")).map(|h| h.value.as_str().trim_matches('"').to_string());
            let answer = match &action {
                None => description.clone(),
                Some(action) => {
                    let (service, action) = action.rsplit_once('#').unwrap();
                    let mut script = shared.lock().unwrap();
                    if !action.starts_with("Get") { script.calls.push(action.into()); }
                    if script.refuses && action == "SetAVTransportURI" { drop(script); let _ = request.respond(tiny_http::Response::from_string("").with_status_code(500)); continue; }
                    let field = |name: &str| body.split(&format!("<{name}>")).nth(1).and_then(|s| s.split('<').next()).unwrap_or_default().to_string();
                    let out = match action {
                        "SetAVTransportURI" => { script.uri = field("CurrentURI"); String::new() }
                        "GetPositionInfo" => format!("<TrackDuration>0:03:20</TrackDuration><TrackURI>{}</TrackURI><RelTime>0:{:02}:{:02}</RelTime>", script.uri, script.position / 60, script.position % 60),
                        "GetTransportInfo" => "<CurrentTransportState>PLAYING</CurrentTransportState>".into(),
                        "GetVolume" => "<CurrentVolume>30</CurrentVolume>".into(),
                        "GetMute" => "<CurrentMute>0</CurrentMute>".into(),
                        _ => String::new(),
                    };
                    format!("<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:{action}Response xmlns:u=\"{service}\">{out}</u:{action}Response></s:Body></s:Envelope>")
                }
            };
            let _ = request.respond(tiny_http::Response::from_string(answer).with_header(tiny_http::Header::from_bytes("Content-Type", "text/xml").unwrap()));
        });
        Self { device: Device { id: "uuid:module".into(), name: "Module".into(), model: "Module".into(), kind: Kind::Dlna, address, description: format!("http://{address}/device.xml") }, script, done, thread: Some(thread) }
    }
    fn playing(&self) -> Dlna {
        let mut remote = Dlna::connect(&self.device).unwrap();
        remote.load(URL, "audio/flac", &Metadata { duration: 200.0, ..Default::default() }).unwrap();
        self.script.lock().unwrap().calls.clear();
        remote
    }
    fn calls(&self) -> Vec<String> { self.script.lock().unwrap().calls.clone() }
}
impl Drop for Renderer { fn drop(&mut self) { self.done.store(true, Ordering::Release); self.thread.take().unwrap().join().unwrap(); } }

#[test]
fn the_end_of_the_track_before_is_not_taken_for_this_one_s_position() {
    let module = Renderer::new(true);
    let mut remote = module.playing();
    module.script.lock().unwrap().position = 198;
    let status = remote.status().unwrap();
    assert_eq!((status.state.clone(), status.transport.as_deref()), (State::Buffering, Some("TRANSITIONING")));
    assert!(status.position.unwrap() < 3.0, "{status:?}");
    module.script.lock().unwrap().position = 1;
    assert_eq!(remote.status().unwrap().state, State::Playing);
    let other = Renderer::new(false);
    let mut remote = other.playing();
    other.script.lock().unwrap().position = 198;
    assert_eq!(remote.status().unwrap().position, Some(198.0), "another renderer is taken at its word");
}
#[test]
fn a_level_set_while_muted_waits_for_the_unmute() {
    let module = Renderer::new(true);
    let mut remote = module.playing();
    remote.mute(true).unwrap();
    remote.volume(0.5).unwrap();
    let status = remote.status().unwrap();
    assert_eq!((status.volume, status.muted), (Some(0.5), Some(true)));
    assert_eq!(module.calls(), ["SetMute"], "the level would unmute it");
    remote.mute(false).unwrap();
    assert_eq!(module.calls(), ["SetMute", "SetMute", "SetVolume"]);
    let other = Renderer::new(false);
    let mut remote = other.playing();
    remote.mute(true).unwrap();
    remote.volume(0.5).unwrap();
    assert_eq!(other.calls(), ["SetMute", "SetVolume"]);
}
#[test]
fn a_renderer_somebody_else_took_is_let_go_without_a_stop() {
    let module = Renderer::new(true);
    let mut remote = module.playing();
    remote.status().unwrap();
    module.script.lock().unwrap().uri = "http://192.0.2.9/radio".into();
    remote.status().unwrap();
    assert_eq!(remote.status().unwrap_err(), Error::Taken);
    remote.disconnect().unwrap();
    assert!(module.calls().is_empty(), "{:?}", module.calls());
}
#[test]
fn a_track_opened_in_the_middle_and_refused_the_second_time_is_an_error_until_the_next_one() {
    let module = Renderer::new(true);
    let mut remote = module.playing();
    module.script.lock().unwrap().refuses = true;
    let limit = std::time::Instant::now() + Duration::from_secs(9);
    let mut position = 90;
    while remote.status().is_ok() {
        assert!(std::time::Instant::now() < limit, "it was never handed over again");
        position += 1;
        module.script.lock().unwrap().position = position;
        std::thread::sleep(Duration::from_millis(500));
    }
    for _ in 0..5 { assert!(remote.status().is_err(), "nothing plays, and it has to be known"); }
    module.script.lock().unwrap().refuses = false;
    remote.load(URL, "audio/flac", &Metadata { duration: 200.0, ..Default::default() }).unwrap();
    assert!(remote.status().is_ok());
}
