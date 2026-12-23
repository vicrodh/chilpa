//! A player made of a socket and a script. It holds what a test puts in it
//! and does the inconvenient things real ones were seen doing: it drops the
//! connection of a seek, becomes seekable late, and answers a long request
//! only when something changed.
use std::{io::{BufRead, BufReader, Write}, net::{SocketAddr, TcpListener, TcpStream}, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, MutexGuard}, time::{Duration, Instant}};

#[derive(Clone, Debug)]
pub struct Script {
    pub name: String, pub mac: String, pub version: String, pub paired: bool, pub grouped: bool,
    pub state: String, pub url: Option<String>, pub seconds: u32, pub total: u32, pub can_seek: bool,
    pub volume: i32, pub muted: bool,
    /// Closes the connection of a seek without an answer, after doing it.
    pub drops_seeks: bool,
    /// Answers every status with this HTTP status instead.
    pub refuses: Option<u16>,
    /// The address it gives back for the one it streams, when not that one.
    pub echoes: Option<String>,
    /// Takes an address and never begins to play it.
    pub mute_to_urls: bool,
    /// Refuses commands that hold this text, with this HTTP status, and does
    /// not do them.
    pub rejects: Option<(&'static str, u16)>,
    /// Closes the connection of a handover without an answer, after it.
    pub drops_urls: bool,
    /// How long a status takes to arrive after it was composed.
    pub lag: Duration,
    /// Every request but the status ones, in order.
    pub commands: Vec<String>,
    /// Status requests, with the moment each arrived.
    pub asked: Vec<(Instant, String)>,
}
impl Default for Script {
    fn default() -> Self {
        Self { name: "Simulated player".into(), mac: "00:00:5E:00:53:01".into(), version: "4.18.26".into(), paired: false, grouped: false,
            state: "stop".into(), url: None, seconds: 0, total: 0, can_seek: true, volume: 30, muted: false, drops_seeks: false, refuses: None, echoes: None, mute_to_urls: false, rejects: None, drops_urls: false, lag: Duration::ZERO,
            commands: Vec::new(), asked: Vec::new() }
    }
}
pub struct Simulated { pub address: SocketAddr, script: Arc<Mutex<Script>>, done: Arc<AtomicBool> }
impl Simulated {
    pub fn new() -> Self { Self::with(Script::default()) }
    pub fn with(script: Script) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let address = listener.local_addr().expect("its address");
        let (script, done) = (Arc::new(Mutex::new(script)), Arc::new(AtomicBool::new(false)));
        let (shared, stopped) = (script.clone(), done.clone());
        std::thread::spawn(move || for socket in listener.incoming() {
            if stopped.load(Ordering::Acquire) { break; }
            let (Ok(socket), shared, stopped) = (socket, shared.clone(), stopped.clone()) else { continue };
            std::thread::spawn(move || answer(socket, &shared, &stopped));
        });
        Self { address, script, done }
    }
    pub fn script(&self) -> MutexGuard<'_, Script> { self.script.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn commands(&self) -> Vec<String> { self.script().commands.clone() }
}
impl Default for Simulated { fn default() -> Self { Self::new() } }
impl Drop for Simulated {
    fn drop(&mut self) { self.done.store(true, Ordering::Release); let _ = TcpStream::connect(self.address); }
}

fn escaped(text: &str) -> String { text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;") }
/// A query value of a recorded command, decoded.
pub fn value(path: &str, name: &str) -> Option<String> {
    path.split_once('?')?.1.split('&').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name).map(|(_, value)| crate::wire::decoded(value)))
}
fn status(script: &Script) -> String {
    let url = script.url.as_deref().map(|url| format!("<streamUrl>{}</streamUrl>", escaped(url))).unwrap_or_default();
    // The tag changes with everything but the position, as a player's does.
    let etag = format!("{}-{}-{}-{}-{}-{}", script.state, script.total, script.can_seek, script.volume, script.muted, url.len() + url.bytes().map(usize::from).sum::<usize>());
    let volume = if script.muted { format!("<volume>0</volume><mute>1</mute><muteVolume>{}</muteVolume>", script.volume) } else { format!("<volume>{}</volume><mute>0</mute>", script.volume) };
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><status etag=\"{etag}\"><canSeek>{}</canSeek><secs>{}</secs><state>{}</state>{url}<totlen>{}</totlen>{volume}</status>", u8::from(script.can_seek), script.seconds, script.state, script.total)
}
fn etag(xml: &str) -> &str { xml.split("etag=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_default() }

fn answer(socket: TcpStream, shared: &Mutex<Script>, stopped: &AtomicBool) {
    let script = || shared.lock().unwrap_or_else(|e| e.into_inner());
    let mut lines = BufReader::new(&socket).lines();
    let Some(path) = lines.next().and_then(|line| line.ok()).and_then(|line| line.split(' ').nth(1).map(str::to_string)) else { return };
    while lines.next().and_then(|line| line.ok()).is_some_and(|line| !line.is_empty()) {}
    let mut code = 200;
    let body = match path.split('?').next().unwrap_or_default() {
        "/Status" => {
            script().asked.push((Instant::now(), path.clone()));
            let until = Instant::now() + Duration::from_secs(value(&path, "timeout").and_then(|t| t.parse().ok()).unwrap_or(0));
            let known = value(&path, "etag");
            loop {
                let now = script().clone();
                if let Some(refused) = now.refuses { code = refused; break String::new(); }
                let xml = status(&now);
                if known.as_deref() != Some(etag(&xml)) || Instant::now() >= until || stopped.load(Ordering::Acquire) { std::thread::sleep(now.lag); break xml; }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        "/SyncStatus" => {
            let script = script();
            let zone = if script.paired { " zone=\"Pair\" zoneMaster=\"true\"" } else { "" };
            let slave = if script.grouped { "<slave id=\"192.0.2.99\" port=\"11000\"/>" } else { "" };
            format!("<SyncStatus version=\"{}\" volume=\"{}\" name=\"{}\" modelName=\"Simulated\" brand=\"Test\" mac=\"{}\"{zone}>{slave}</SyncStatus>", script.version, script.volume, escaped(&script.name), script.mac)
        }
        command => {
            let mut script = script();
            // Reading the volume is no command.
            if command != "/Volume" || path.contains('?') { script.commands.push(path.clone()); }
            match command {
                _ if script.rejects.is_some_and(|(text, _)| path.contains(text)) => code = script.rejects.map_or(500, |(_, refused)| refused),
                "/Play" => {
                    if let Some(url) = value(&path, "url") { if !script.mute_to_urls { script.url = Some(script.echoes.clone().unwrap_or(url)); script.state = "stream".into(); script.seconds = 0; } if script.drops_urls { return; } }
                    else if let Some(to) = value(&path, "seek").and_then(|to| to.parse().ok()) {
                        script.seconds = to; script.state = "stream".into();
                        if script.drops_seeks { return; }
                    } else { script.state = "stream".into(); }
                }
                // One that plays nothing has nothing to pause.
                "/Pause" => if script.state == "stream" || script.state == "play" { script.state = "pause".into(); },
                "/Stop" => { script.state = "stop".into(); script.url = None; script.seconds = 0; }
                "/Volume" => {
                    if let Some(level) = value(&path, "level").and_then(|level| level.parse().ok()) { script.volume = level; }
                    if let Some(mute) = value(&path, "mute") { script.muted = mute == "1"; }
                }
                _ => code = 404,
            }
            if command == "/Volume" {
                if script.muted { format!("<volume mute=\"1\" muteVolume=\"{}\">0</volume>", script.volume) } else { format!("<volume mute=\"0\">{}</volume>", script.volume) }
            } else { format!("<state>{}</state>", script.state) }
        }
    };
    let _ = write!(&socket, "HTTP/1.1 {code} Simulated\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}
