use crate::{Error, Result, CONTENT_FEATURES};
use std::{
    io::{self, Read},
    net::{IpAddr, SocketAddr, UdpSocket},
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}},
    thread::{self, JoinHandle},
    time::Duration,
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

pub trait RangeSource: Send + Sync {
    fn open(&self, start: u64, length: u64) -> io::Result<Box<dyn Read + Send>>;
}
#[derive(Clone)]
pub struct ExternalAsset {
    pub length: u64,
    pub mime: String,
    pub source: Arc<dyn RangeSource>,
}
#[derive(Clone)]
struct Cancellation {
    epoch: Arc<AtomicU64>,
    stamp: u64,
    generation: Option<(Arc<AtomicU64>, u64)>,
}
impl Cancellation {
    fn active(&self) -> bool {
        self.epoch.load(Ordering::Acquire) == self.stamp
            && self.generation.as_ref().is_none_or(|(g, stamp)| g.load(Ordering::Acquire) == *stamp)
    }
    fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }
}
#[derive(Clone)]
struct Current { id: u64, asset: ExternalAsset, extension: Option<&'static str>, cancellation: Cancellation }
/// The cover of the track, whole in memory: it is small, and a renderer
/// takes it in one piece.
#[derive(Clone)]
struct Cover { id: u64, mime: &'static str, extension: &'static str, bytes: Arc<Vec<u8>> }
/// A cover larger than this is not worth a renderer's memory.
const COVER_LIMIT: u64 = 8 * 1024 * 1024;

pub struct MediaServer {
    address: SocketAddr,
    token: String,
    next_id: AtomicU64,
    generation: Option<Arc<AtomicU64>>,
    current: Arc<Mutex<Option<Current>>>,
    next: Arc<Mutex<Option<Current>>>,
    cover: Arc<Mutex<Option<Cover>>>,
    stopped: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    /// Requests that reached the server, whatever they asked for.
    requests: Arc<AtomicU64>,
}
/// The address of this machine a renderer reaches.
pub fn interface_to(renderer: SocketAddr) -> Result<IpAddr> {
    let routed = route(renderer)?.ip();
    Ok(crate::near::beside(renderer.ip(), routed).map_or(routed, |near| near.address))
}
/// Ask the routing table without sending a UDP datagram.
fn route(renderer: SocketAddr) -> Result<SocketAddr> {
    let bind = if renderer.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let socket = UdpSocket::bind(bind).map_err(|_| Error::Network)?;
    socket.connect(renderer).map_err(|_| Error::Network)?;
    socket.local_addr().map_err(|_| Error::Network)
}
impl MediaServer {
    pub fn start(renderer: SocketAddr) -> Result<Self> { Self::start_guarded(renderer, None) }
    pub fn start_guarded(renderer: SocketAddr, generation: Option<Arc<AtomicU64>>) -> Result<Self> {
        let mut address = route(renderer)?;
        let near = crate::near::beside(renderer.ip(), address.ip());
        if let Some(near) = &near {
            crate::trace::event("cast.http", "same_network", format_args!("interface={} instead_of_a_tunnel=true", near.interface));
            address.set_ip(near.address);
        }
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| Error::Entropy)?;
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let (preferred, fallback) = if renderer.is_ipv4() { ("0.0.0.0:9876", "0.0.0.0:0") } else { ("[::]:9876", "[::]:0") };
        let listen = |at: &str| -> std::result::Result<Server, Box<dyn std::error::Error + Send + Sync>> {
            let listener = std::net::TcpListener::bind(at)?;
            if let Some(near) = &near { near.keep(&listener); }
            Server::from_listener(listener, None)
        };
        let server = listen(preferred).or_else(|error| {
            crate::trace::event("cast.http", "port_fallback", format_args!("port=9876 error={}", crate::trace::redact(&error.to_string())));
            listen(fallback)
        }).map_err(|_| Error::Network)?;
        address.set_port(server.server_addr().to_ip().ok_or(Error::Network)?.port());
        let current = Arc::new(Mutex::new(None));
        let next = Arc::new(Mutex::new(None));
        let cover = Arc::new(Mutex::new(None));
        let stopped = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(AtomicU64::new(0));
        let pictured = cover.clone();
        let (entry, following, done, expected_token, arrived) = (current.clone(), next.clone(), stopped.clone(), token.clone(), requests.clone());
        let worker = thread::spawn(move || {
            crate::trace::event("cast.http", "started", format_args!("address={address}"));
            while !done.load(Ordering::Acquire) {
                match server.recv_timeout(Duration::from_millis(250)) {
                    Ok(Some(request)) => {
                        arrived.fetch_add(1, Ordering::AcqRel);
                        // A slow body must not block a HEAD probe or another seek.
                        // Match the reference server: one thread per request, no cap.
                        let (entry, following, pictured, token) = (entry.clone(), following.clone(), pictured.clone(), expected_token.clone());
                        thread::spawn(move || {
                            let (response, tally) = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                match cover_request(&request, &pictured, &token) { Some(picture) => (picture, None), None => handle_request(&request, &entry, &following, &token) }
                            })) {
                                Ok(answer) => answer,
                                Err(_) => (failure(500, &request, format_args!("handler panicked")), None),
                            };
                            let sent = request.respond(response);
                            if let Some(tally) = tally { tally.finish(&sent); }
                        });
                    }
                    Ok(None) => {}
                    Err(error) => {
                        crate::trace::event("cast.http", "receive_failed", format_args!("error={}", crate::trace::redact(&error.to_string())));
                        break;
                    }
                }
            }
            crate::trace::event("cast.http", "stopped", format_args!("address={address}"));
        });
        Ok(Self { address, token, next_id: AtomicU64::new(1), generation, current, next, cover, stopped, worker: Some(worker), requests })
    }
    pub fn publish(&self, asset: ExternalAsset) -> Result<String> {
        self.publish_to(asset, &self.current)
    }
    /// Publishes a track which the renderer may advance to without replacing
    /// the track currently published.
    pub fn publish_next(&self, asset: ExternalAsset) -> Result<String> {
        self.publish_to(asset, &self.next)
    }
    fn publish_to(&self, asset: ExternalAsset, slot: &Arc<Mutex<Option<Current>>>) -> Result<String> {
        if asset.length == 0 || asset.mime.contains(['\r', '\n']) { return Err(Error::Asset); }
        let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        if let Some(previous) = slot.as_ref() { previous.cancellation.invalidate(); }
        let cancellation = Cancellation {
            epoch: Arc::new(AtomicU64::new(0)), stamp: 0,
            generation: self.generation.as_ref().map(|g| (g.clone(), g.load(Ordering::Acquire))),
        };
        // The address ends in the extension of the bytes served, for renderers
        // that tell a format by it; a type without a known one gets none.
        let extension = extension(&asset.mime);
        // Only the latest id is addressable. Existing bodies keep their source
        // until completion, revoke, a generation change, or server shutdown.
        *slot = Some(Current { id, asset, extension, cancellation });
        Ok(format!("http://{}/audio/{}/{id}{}", self.address, self.token, extension.map(|e| format!(".{e}")).unwrap_or_default()))
    }
    /// Makes the published next track the current one. Both the URL and its
    /// source remain available; only the slot name changes.
    pub fn promote_next(&self) {
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(previous) = current.as_ref() { previous.cancellation.invalidate(); }
        *current = next.take();
    }
    /// The address a renderer fetches this picture at, until the next one or
    /// a revoke. None for a file that is no JPEG or PNG, the two every
    /// renderer draws, or that is too large.
    pub fn publish_cover(&self, file: &std::path::Path) -> Option<String> {
        let mut bytes = Vec::new();
        std::fs::File::open(file).ok()?.take(COVER_LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > COVER_LIMIT { return None; }
        let (mime, extension) = if bytes.starts_with(&[0xff, 0xd8, 0xff]) { ("image/jpeg", "jpg") } else if bytes.starts_with(b"\x89PNG\r\n") { ("image/png", "png") } else { return None };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        *self.cover.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cover { id, mime, extension, bytes: Arc::new(bytes) });
        Some(format!("http://{}/audio/{}/{id}/cover.{extension}", self.address, self.token))
    }
    pub fn revoke(&self) {
        self.cover.lock().unwrap_or_else(|e| e.into_inner()).take();
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(current) = current.as_ref() { current.cancellation.invalidate(); }
        if let Some(next) = next.as_ref() { next.cancellation.invalidate(); }
        current.take();
        next.take();
    }
    pub fn revoke_next(&self) {
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(next) = next.as_ref() { next.cancellation.invalidate(); }
        next.take();
    }
    pub fn address(&self) -> SocketAddr { self.address }
    /// How many requests have reached the server since it started. A
    /// renderer that fails a track with this unchanged since it was
    /// published never reached the server.
    pub fn requests(&self) -> u64 { self.requests.load(Ordering::Acquire) }
}
impl Drop for MediaServer {
    fn drop(&mut self) {
        self.revoke();
        self.stopped.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

/// The file extension of the bytes served under `mime`; none for a type
/// without a single well-known one.
pub fn extension(mime: &str) -> Option<&'static str> {
    let base = mime.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    Some(match base.as_str() {
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/mpeg" => "mp3",
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "wav",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/aac" | "audio/x-aac" => "aac",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/aiff" | "audio/x-aiff" => "aiff",
        "audio/x-dsf" => "dsf",
        "audio/x-dff" => "dff",
        "audio/x-ape" => "ape",
        _ => return None,
    })
}

/// What one body sent and how it ended, said once when it ends.
struct Tally { id: u64, expected: u64, sent: Arc<AtomicU64>, source_failed: Arc<AtomicBool>, revoked: Arc<AtomicBool> }
impl Tally {
    /// Bytes handed to the socket are not bytes the renderer decoded: this
    /// says only whether the server delivered the whole range.
    fn finish(&self, written: &io::Result<()>) {
        let sent = self.sent.load(Ordering::Acquire);
        let outcome = if self.source_failed.load(Ordering::Acquire) { "source_error" }
            else if self.revoked.load(Ordering::Acquire) { "revoked" }
            else if written.is_err() { "client_closed" }
            else if sent == self.expected { "complete" }
            else { "short" };
        crate::trace::event("cast.http", "finished", format_args!("id={} bytes={sent}/{} outcome={outcome}", self.id, self.expected));
    }
}

struct CancelledReader {
    reader: io::Take<Box<dyn Read + Send>>,
    cancellation: Cancellation,
    sent: Arc<AtomicU64>,
    source_failed: Arc<AtomicBool>,
    revoked: Arc<AtomicBool>,
}
impl Read for CancelledReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if !self.cancellation.active() { self.revoked.store(true, Ordering::Release); return Ok(0); }
        let read = self.reader.read(output);
        // A source may block waiting for bytes. Discard its result if cancelled
        // while it was blocked; the RangeSource API cannot interrupt that read.
        if !self.cancellation.active() { self.revoked.store(true, Ordering::Release); return Ok(0); }
        match &read {
            Ok(count) => { self.sent.fetch_add(*count as u64, Ordering::AcqRel); }
            Err(_) => self.source_failed.store(true, Ordering::Release),
        }
        read
    }
}
/// The answer to a request for a cover; None for any other address.
fn cover_request(request: &Request, cover: &Mutex<Option<Cover>>, expected_token: &str) -> Option<Response<Box<dyn Read>>> {
    let path = request.url().split('?').next().unwrap_or_default();
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let ["audio", token, id, name] = parts[..] else { return None };
    let found = cover.lock().unwrap_or_else(|e| e.into_inner()).clone()
        .filter(|cover| token == expected_token && id == cover.id.to_string() && name == format!("cover.{}", cover.extension));
    let Some(cover) = found else { return Some(failure(404, request, format_args!("no such cover"))) };
    if !matches!(request.method(), Method::Get | Method::Head) { return Some(failure(405, request, format_args!("unsupported method {}", request.method()))); }
    let length = cover.bytes.len();
    let bytes = if request.method() == &Method::Head { Vec::new() } else { cover.bytes.to_vec() };
    Some(Response::new(StatusCode(200), vec![header("Content-Type", cover.mime)], Box::new(io::Cursor::new(bytes)) as Box<dyn Read>, Some(length), None).with_chunked_threshold(usize::MAX))
}
fn handle_request(request: &Request, current: &Mutex<Option<Current>>, next: &Mutex<Option<Current>>, expected_token: &str) -> (Response<Box<dyn Read>>, Option<Tally>) {
    crate::trace::event("cast.http", "request", format_args!("method={} peer={:?} path={}", request.method(), request.remote_addr(), crate::trace::redact(request.url())));
    let is_head = request.method() == &Method::Head;
    if request.method() != &Method::Get && !is_head {
        return (failure(405, request, format_args!("unsupported method {}", request.method())), None);
    }
    let Some((token, id, asked)) = parse_audio_request(request.url()) else {
        return (failure(404, request, format_args!("invalid audio path")), None);
    };
    if token != expected_token { return (failure(403, request, format_args!("token mismatch")), None); }
    let entry = current.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        .filter(|entry| entry.id == id && entry.cancellation.active()).cloned()
        .or_else(|| next.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .filter(|entry| entry.id == id && entry.cancellation.active()).cloned());
    let Some(entry) = entry else { return (failure(404, request, format_args!("missing or cancelled id={id}")), None); };
    // The address published, or the bare id; never another format's name.
    if asked.is_some() && asked != entry.extension {
        return (failure(404, request, format_args!("id={id} is not served as {}", asked.unwrap_or_default())), None);
    }
    let total = entry.asset.length;
    let headers = vec![
        header("Content-Type", &entry.asset.mime),
        header("Accept-Ranges", "bytes"),
        header("transferMode.dlna.org", "Streaming"),
        header("contentFeatures.dlna.org", CONTENT_FEATURES),
    ];
    // Range is defined for GET only (RFC 9110 14.2): a HEAD describes the whole.
    if is_head {
        crate::trace::event("cast.http", "serving", format_args!("id={id} method=HEAD status=200 bytes={total} content_range=none"));
        return (Response::new(StatusCode(200), headers, Box::new(io::empty()) as Box<dyn Read>, Some(total as usize), None)
            .with_chunked_threshold(usize::MAX), None);
    }
    let asked_range = request.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string());
    let (start, length, content_range) = match asked_range.as_deref().map_or(Ranged::Whole, |value| ranged(value, total)) {
        Ranged::Whole => (0, total, None),
        Ranged::Part { start, length } => (start, length, Some(format!("bytes {start}-{}/{total}", start + length - 1))),
        Ranged::Unsatisfiable => {
            crate::trace::event("cast.http", "rejected", format_args!("status=416 id={id} range={} bytes={total}", asked_range.as_deref().unwrap_or_default()));
            return (Response::new(StatusCode(416), vec![header("Content-Range", &format!("bytes */{total}"))], Box::new(io::empty()) as Box<dyn Read>, Some(0), None), None);
        }
    };
    let status = if content_range.is_some() { 206 } else { 200 };
    let reader = match entry.asset.source.open(start, length) {
        Ok(reader) => reader,
        Err(error) => return (failure(500, request, format_args!("cannot open id={id} range={} bytes={total} error={}", asked_range.as_deref().unwrap_or("none"), crate::trace::redact(&error.to_string()))), None),
    };
    let tally = Tally { id, expected: length, sent: Arc::default(), source_failed: Arc::default(), revoked: Arc::default() };
    let body = CancelledReader {
        reader: reader.take(length), cancellation: entry.cancellation,
        sent: tally.sent.clone(), source_failed: tally.source_failed.clone(), revoked: tally.revoked.clone(),
    };
    crate::trace::event("cast.http", "serving", format_args!("id={id} method=GET status={status} bytes={length} range={} content_range={}", asked_range.as_deref().unwrap_or("none"), content_range.as_deref().unwrap_or("none")));
    let mut response = Response::new(StatusCode(status), headers, Box::new(body) as Box<dyn Read>, Some(length as usize), None)
        .with_chunked_threshold(usize::MAX);
    if let Some(content_range) = content_range { response = response.with_header(header("Content-Range", &content_range)); }
    (response, Some(tally))
}
fn failure(code: u16, request: &Request, reason: std::fmt::Arguments<'_>) -> Response<Box<dyn Read>> {
    crate::trace::event("cast.http", "rejected", format_args!("status={code} reason={reason} path={}", crate::trace::redact(request.url())));
    Response::new(StatusCode(code), Vec::new(), Box::new(io::empty()), Some(0), None)
}
fn header(name: &str, value: &str) -> Header { Header::from_bytes(name, value).unwrap() }
/// `/audio/<token>/<id>` or `/audio/<token>/<id>.<extension>`, the query
/// left aside: the token, the id and the extension asked for.
fn parse_audio_request(url: &str) -> Option<(&str, u64, Option<&str>)> {
    let path = url.split('?').next().unwrap_or(url);
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    if parts.len() != 3 || parts[0] != "audio" { return None; }
    let (id, extension) = match parts[2].split_once('.') { Some((id, extension)) => (id, Some(extension)), None => (parts[2], None) };
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) { return None; }
    Some((parts[1], id.parse().ok()?, extension))
}

/// What a Range header asks of a body of some length, read as RFC 9110 14
/// reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ranged {
    /// No range this server honors: another unit, several ranges (it sends
    /// no multipart), a last byte before the first, or a malformed value.
    /// The field is ignored and the whole body is the answer (14.2).
    Whole,
    /// One satisfiable range, clamped to the body.
    Part { start: u64, length: u64 },
    /// A valid range no byte of the body satisfies: 416 (15.5.17).
    Unsatisfiable,
}
pub fn ranged(value: &str, total: u64) -> Ranged {
    let Some((unit, set)) = value.trim().split_once('=') else { return Ranged::Whole };
    // Range units are case-insensitive (14.1).
    if !unit.trim().eq_ignore_ascii_case("bytes") || set.contains(',') { return Ranged::Whole; }
    let Some((first, last)) = set.trim().split_once('-') else { return Ranged::Whole };
    let number = |text: &str| -> Option<u64> { if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) { None } else { text.parse().ok() } };
    match (first.is_empty(), last.is_empty()) {
        (true, true) => Ranged::Whole,
        // A suffix: the last n bytes, or all of them when n is larger.
        (true, false) => match number(last) {
            None => Ranged::Whole,
            Some(0) => Ranged::Unsatisfiable,
            Some(_) if total == 0 => Ranged::Unsatisfiable,
            Some(n) => { let start = total.saturating_sub(n); Ranged::Part { start, length: total - start } }
        },
        (false, open) => {
            let Some(start) = number(first) else { return Ranged::Whole };
            let end = if open { None } else { match number(last) { Some(end) => Some(end), None => return Ranged::Whole } };
            // A last position before the first makes the range-spec invalid (14.1.1).
            if end.is_some_and(|end| end < start) { return Ranged::Whole; }
            if start >= total { return Ranged::Unsatisfiable; }
            let end = end.map_or(total - 1, |end| end.min(total - 1));
            Ranged::Part { start, length: end - start + 1 }
        }
    }
}
/// (start, length) of the one satisfiable range a header asks for.
pub fn range(value: &str, length: u64) -> Option<(u64, u64)> {
    match ranged(value, length) { Ranged::Part { start, length } => Some((start, length)), _ => None }
}
