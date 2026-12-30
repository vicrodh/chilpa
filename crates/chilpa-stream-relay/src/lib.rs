//! A process plugin's own stream, read for the engine through its channel.
//!
//! A plugin may build a track itself and serve it on a loopback port of its
//! own. Where its sandbox keeps Chilpa off that port (Windows keeps an
//! AppContainer off the loopback), the engine is handed an address of this
//! relay instead: a loopback port Chilpa owns, outside every sandbox. Each
//! request the engine makes there is read from the plugin with `stream.read`,
//! at most [`CHUNK`] bytes at a time, and answered the way the plugin's own
//! server answers it: the same statuses, lengths and `Content-Range`, so the
//! engine's reader cannot tell the two apart.
//!
//! A plugin may also serve a track through its channel alone, with no port
//! at all: it resolves an address of its own scheme, `stream:` and an id it
//! chose ([`CHANNEL`]), and every read of it, on any system, goes through
//! this relay. The id is handed back to the plugin as the `url` of each
//! `stream.read` and means nothing to Chilpa: no file, socket or port of the
//! plugin is ever opened for it.
//!
//! An address names one resolved track by a token nobody can guess, and any
//! other path is refused: the port is of no use to another program. The
//! listener opens with the first relayed track and closes when the last
//! plugin with one stops, or with Chilpa.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use chilpa_plugin::native::NativeError;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

/// The most bytes one `stream.read` asks for. Its reply carries them in
/// base64, well inside the longest line the channel reads.
pub(crate) const CHUNK: u64 = 1024 * 1024;
/// Connections served at once: the track that plays and the next one, each
/// with a window on its way, and one a renderer reads. Another connection
/// waits in the system's queue until one ends.
const CONNECTIONS: usize = 6;
/// Tracks with an address at once; the one read longest ago goes first.
const TICKETS: usize = 32;
/// How long an address lasts after its last read: as long as a plugin keeps
/// what it serves.
const TICKET_IDLE: Duration = Duration::from_secs(3600);
/// How long one `stream.read` may take. The engine waits 20 s for the first
/// bytes of an answer.
const PER_CALL: Duration = Duration::from_secs(20);
/// How long a connection may take to send its whole request.
const REQUEST_WAIT: Duration = Duration::from_secs(10);
/// How long a write may wait for a reader that stopped reading.
const WRITE_WAIT: Duration = Duration::from_secs(60);
/// The longest line of a request, and the most header lines read.
const LINE: u64 = 8 * 1024;
const HEADERS: usize = 64;
/// The scheme of a stream a plugin serves only through its channel.
pub const CHANNEL: &str = "stream:";
/// The longest id such a stream may carry.
const CHANNEL_ID: usize = 1024;

/// Why a stream of a plugin's channel cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChannelFault {
    /// The plugin does not answer `stream.read`.
    NoStreamRead,
    /// Nothing follows `stream:`.
    EmptyId,
    /// The id is longer than [`CHANNEL_ID`] bytes.
    LongId,
    /// The id holds a control character.
    ControlCharacter,
}

impl ChannelFault {
    /// The fault as the log names it. The id itself is never logged.
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::NoStreamRead => "no-stream-read",
            Self::EmptyId => "empty-id",
            Self::LongId => "id-too-long",
            Self::ControlCharacter => "control-character-in-id",
        }
    }
}

/// Why `id`, what follows `stream:`, cannot be asked for, if it cannot.
fn unusable_id(id: &str) -> Option<ChannelFault> {
    if id.is_empty() {
        Some(ChannelFault::EmptyId)
    } else if id.len() > CHANNEL_ID {
        Some(ChannelFault::LongId)
    } else if id.chars().any(char::is_control) {
        Some(ChannelFault::ControlCharacter)
    } else {
        None
    }
}

/// Whether `url` names a stream a plugin serves only through its channel,
/// with an id it can be asked for: not empty, not too long, and without
/// control characters.
#[cfg(test)]
fn through_channel(url: &str) -> bool {
    url.strip_prefix(CHANNEL).is_some_and(|id| unusable_id(id).is_none())
}

/// What the answer is said to be when the plugin does not say.
const UNTYPED: &str = "application/octet-stream";

/// What a plugin answered to one read.
#[derive(Debug)]
pub(crate) struct Chunk {
    /// The whole stream's length, in bytes.
    pub(crate) total: u64,
    pub(crate) data: Vec<u8>,
    /// The media type its own server sends, if it said.
    pub(crate) kind: Option<String>,
}

/// Why a read brought no bytes: a status the plugin's own server would
/// answer, or a failure after which that server answers nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Status(u16),
    Failed,
}

/// The process plugins, as the relay needs them; the facade lends them.
pub trait Plugins: Send + Sync + 'static {
    /// Whether the engine can connect to a port a plugin listens on.
    fn reaches_loopback(&self) -> bool;
    /// The loopback port of a plugin's desktop companion, if one runs.
    fn companion_port(&self, plugin: &str) -> Option<u16>;
    /// Whether a plugin answers `stream.read`.
    fn reads_streams(&self, plugin: &str) -> bool;
    /// Asks a plugin through its channel, for at most `within`.
    fn ask(self: &Arc<Self>, plugin: &str, method: &str, params: Value, within: Duration) -> Result<Value, NativeError>;
}

/// Reads `length` bytes at `offset` of the stream that `plugin` resolved to
/// `url`.
pub(crate) type Reader = Arc<dyn Fn(&str, &str, u64, u64) -> Result<Chunk, Refused> + Send + Sync>;

/// How the engine reaches an address a plugin resolved.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// As it came.
    Direct,
    /// Through this relay.
    Relayed,
    /// Not at all: the plugin serves it where Chilpa cannot connect, and
    /// cannot hand it over through its channel.
    Unreachable,
    /// Not at all: the plugin names a stream of its channel, and does not
    /// answer `stream.read`, or names it with an id it cannot be asked for.
    Unanswered(ChannelFault),
}

/// Where a plugin's `url` is read from. `reaches_loopback`: Chilpa can
/// connect to a port the plugin listens on. `companion`: the loopback port
/// of its desktop companion, which runs outside the sandbox. `reads_streams`:
/// it answers `stream.read`.
pub(crate) fn route(
    url: &str,
    reaches_loopback: bool,
    companion: Option<u16>,
    reads_streams: bool,
) -> Route {
    // A stream of the plugin's channel is read through it on any system.
    if let Some(id) = url.strip_prefix(CHANNEL) {
        return match (reads_streams, unusable_id(id)) {
            (false, _) => Route::Unanswered(ChannelFault::NoStreamRead),
            (true, Some(fault)) => Route::Unanswered(fault),
            (true, None) => Route::Relayed,
        };
    }
    if reaches_loopback {
        return Route::Direct;
    }
    let Ok(parsed) = url::Url::parse(url) else {
        return Route::Direct;
    };
    let loopback = match parsed.host() {
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        Some(url::Host::Domain(name)) => {
            name.trim_end_matches('.').eq_ignore_ascii_case("localhost")
        }
        None => false,
    };
    // The plugin serves plain http on its own port; nothing else is its.
    if parsed.scheme() != "http" || !loopback || (companion.is_some() && parsed.port_or_known_default() == companion) {
        return Route::Direct;
    }
    if reads_streams {
        Route::Relayed
    } else {
        Route::Unreachable
    }
}

/// The address the engine is handed for one a plugin resolved: the same,
/// unless the plugin serves it where Chilpa cannot connect.
pub fn playable<P: Plugins>(relay: &Relay, plugins: &Arc<P>, plugin: &str, url: &str) -> Result<String, String> {
    match route(url, plugins.reaches_loopback(), plugins.companion_port(plugin), plugins.reads_streams(plugin)) {
        Route::Direct => Ok(url.to_string()),
        Route::Relayed => {
            let weak = Arc::downgrade(plugins);
            relay.address(plugin, url, move || reader(weak))
        }
        Route::Unreachable => Err(chilpa_i18n::t(
            "this plugin serves the track from inside its sandbox, where Chilpa cannot read it on this system: update the plugin, or choose a quality in its settings that it does not serve that way",
        )),
        Route::Unanswered(fault) => {
            // The resolve already logged ok=true: say here why nothing plays.
            eprintln!("stream-relay: channel stream refused plugin={plugin} reason={}", fault.reason());
            Err(chilpa_i18n::t("the source gave no address to play"))
        }
    }
}

/// `CHILPA_STREAM_RELAY=1` reads every stream a plugin serves on the
/// loopback through the relay, as where the sandbox keeps Chilpa off it: to
/// try the relay on a system whose sandbox would not need it.
pub fn forced() -> bool {
    static FORCED: OnceLock<bool> = OnceLock::new();
    *FORCED
        .get_or_init(|| std::env::var_os("CHILPA_STREAM_RELAY").is_some_and(|value| value == "1"))
}

/// Reads through the plugin's channel. A plugin that ended or was removed
/// reads nothing.
fn reader<P: Plugins>(plugins: Weak<P>) -> Reader {
    Arc::new(
        move |plugin: &str, url: &str, offset: u64, length: u64| -> Result<Chunk, Refused> {
            let plugins = plugins.upgrade().ok_or(Refused::Failed)?;
            let params = json!({"url": url, "offset": offset, "length": length});
            chunk(
                plugins.ask(plugin, "stream.read", params, PER_CALL),
                length,
            )
        },
    )
}

/// What a reply to `stream.read` says, checked: never more bytes than were
/// asked for, and an error's status only when it is one a server answers.
fn chunk(reply: Result<Value, NativeError>, length: u64) -> Result<Chunk, Refused> {
    let reply = match reply {
        Ok(reply) => reply,
        Err(NativeError::Rpc { data, .. }) => {
            let status = data
                .as_ref()
                .and_then(|data| data["status"].as_u64())
                .filter(|status| (400..600).contains(status));
            return Err(status.map_or(Refused::Failed, |status| Refused::Status(status as u16)));
        }
        Err(_) => return Err(Refused::Failed),
    };
    let total = reply["total"].as_u64().ok_or(Refused::Failed)?;
    let data = STANDARD
        .decode(reply["data"].as_str().ok_or(Refused::Failed)?)
        .map_err(|_| Refused::Failed)?;
    if data.len() as u64 > length {
        return Err(Refused::Failed);
    }
    let kind = reply["type"]
        .as_str()
        .filter(|kind| valid_type(kind))
        .map(str::to_string);
    Ok(Chunk { total, data, kind })
}

/// A media type that can go in a header as it is.
fn valid_type(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 100
        && kind
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte == b' ')
}

/// The relay, idle until a plugin's stream needs it.
#[derive(Default)]
pub struct Relay {
    running: Mutex<Option<Arc<Listening>>>,
}

impl Relay {
    /// An address of this relay for the stream `plugin` resolved to `url`.
    /// The listener opens with the first one, reading with what `reader`
    /// makes.
    pub(crate) fn address(
        &self,
        plugin: &str,
        url: &str,
        reader: impl FnOnce() -> Reader,
    ) -> Result<String, String> {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let listening = match running
            .as_ref()
            .filter(|listening| !listening.stopped.load(Ordering::SeqCst))
        {
            Some(listening) => listening.clone(),
            None => {
                let started = Listening::start(reader()).map_err(|error| {
                    eprintln!("stream-relay: no listener ({})", error.kind());
                    chilpa_i18n::t("the relay for this plugin's audio could not start")
                })?;
                *running = Some(started.clone());
                started
            }
        };
        let token = rand::random::<[u8; 32]>()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let ticket = Ticket {
            token: token.clone(),
            plugin: plugin.to_string(),
            url: url.to_string(),
            used: Instant::now(),
        };
        listening
            .tickets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(ticket, Instant::now());
        Ok(format!("http://127.0.0.1:{}/{token}", listening.port))
    }

    /// Whether its port is open.
    pub fn is_listening(&self) -> bool {
        self.running.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Forgets the streams of a plugin that stopped or started again, and
    /// closes the listener once no stream is left.
    pub fn forget(&self, plugin: &str) {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let Some(listening) = running.as_ref() else {
            return;
        };
        let empty = {
            let mut tickets = listening.tickets.lock().unwrap_or_else(|e| e.into_inner());
            tickets.entries.retain(|ticket| ticket.plugin != plugin);
            tickets.entries.is_empty()
        };
        if empty {
            if let Some(listening) = running.take() {
                listening.stop();
            }
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        if let Some(listening) = self
            .running
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            listening.stop();
        }
    }
}

/// One address: the track it names, and when it was last read.
struct Ticket {
    token: String,
    plugin: String,
    url: String,
    used: Instant,
}

/// The addresses handed out, the one read longest ago first.
#[derive(Default)]
struct Tickets {
    entries: VecDeque<Ticket>,
}

impl Tickets {
    fn insert(&mut self, ticket: Ticket, now: Instant) {
        self.entries
            .retain(|kept| now.duration_since(kept.used) <= TICKET_IDLE);
        while self.entries.len() >= TICKETS {
            self.entries.pop_front();
        }
        self.entries.push_back(ticket);
    }

    /// The plugin and the stream an address names, as read now.
    fn find(&mut self, token: &str, now: Instant) -> Option<(String, String)> {
        self.entries
            .retain(|kept| now.duration_since(kept.used) <= TICKET_IDLE);
        let at = self.entries.iter().position(|kept| kept.token == token)?;
        let mut ticket = self.entries.remove(at)?;
        ticket.used = now;
        let found = (ticket.plugin.clone(), ticket.url.clone());
        self.entries.push_back(ticket);
        Some(found)
    }
}

/// An open listener, its addresses and the connections it serves.
struct Listening {
    port: u16,
    tickets: Mutex<Tickets>,
    reader: Reader,
    serving: Mutex<usize>,
    freed: Condvar,
    stopped: AtomicBool,
}

impl Listening {
    fn start(reader: Reader) -> std::io::Result<Arc<Listening>> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let listening = Arc::new(Listening {
            port,
            tickets: Mutex::default(),
            reader,
            serving: Mutex::new(0),
            freed: Condvar::new(),
            stopped: AtomicBool::new(false),
        });
        let accepting = listening.clone();
        std::thread::Builder::new()
            .name("chilpa-stream-relay".into())
            .spawn(move || accepting.accept(listener))?;
        eprintln!("stream-relay: listening");
        Ok(listening)
    }

    /// Takes a connection only while fewer than [`CONNECTIONS`] are served;
    /// the rest wait in the system's queue. Nothing here wakes on its own.
    fn accept(self: Arc<Self>, listener: TcpListener) {
        loop {
            {
                let mut serving = self.serving.lock().unwrap_or_else(|e| e.into_inner());
                while *serving >= CONNECTIONS && !self.stopped.load(Ordering::SeqCst) {
                    serving = self.freed.wait(serving).unwrap_or_else(|e| e.into_inner());
                }
            }
            if self.stopped.load(Ordering::SeqCst) {
                return;
            }
            let stream = match listener.accept() {
                Ok((stream, _)) => stream,
                // A connection its client gave up on before it was taken:
                // that one is gone, the listener is not.
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::ConnectionAborted
                            | ErrorKind::ConnectionReset
                            | ErrorKind::Interrupted
                    ) =>
                {
                    continue
                }
                Err(error) => {
                    // Any other failure would come back on every turn: the
                    // listener closes, and the next relayed track opens another.
                    eprintln!("stream-relay: stopped ({})", error.kind());
                    self.stopped.store(true, Ordering::SeqCst);
                    return;
                }
            };
            if self.stopped.load(Ordering::SeqCst) {
                return;
            }
            *self.serving.lock().unwrap_or_else(|e| e.into_inner()) += 1;
            let serving = self.clone();
            let spawned = std::thread::Builder::new()
                .name("chilpa-stream-relay-in".into())
                .spawn(move || {
                    // Freed however the answer ends, a panic included.
                    let _slot = Slot(serving.clone());
                    serving.serve(stream);
                });
            if spawned.is_err() {
                self.done();
            }
        }
    }

    fn done(&self) {
        *self.serving.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        self.freed.notify_one();
    }

    fn serve(&self, stream: TcpStream) {
        let _ = stream.set_write_timeout(Some(WRITE_WAIT));
        let Ok(mut out) = stream.try_clone() else {
            return;
        };
        let deadline = Instant::now() + REQUEST_WAIT;
        let Some(request) = read_request(&mut BufReader::new(Until { stream, deadline })) else {
            return;
        };
        let now = Instant::now();
        let find = |token: &str| {
            self.tickets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .find(token, now)
        };
        answer(&request, find, &*self.reader, &mut out);
    }

    /// Ends the listener. Connections being served finish their answer.
    fn stop(&self) {
        {
            // Under the lock the acceptor checks it with, so its wait cannot
            // miss the wake-up.
            let _serving = self.serving.lock().unwrap_or_else(|e| e.into_inner());
            self.stopped.store(true, Ordering::SeqCst);
        }
        self.freed.notify_all();
        // An acceptor blocked in `accept` wakes with a connection of its own.
        let _ = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_secs(1),
        );
        eprintln!("stream-relay: closed");
    }
}

/// One of the places a connection holds while it is served, given back
/// when its answer ends, however it ends.
struct Slot(Arc<Listening>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.done();
    }
}

/// A connection read under one deadline for its whole request: one that
/// sends a byte now and then cannot hold a place past [`REQUEST_WAIT`].
struct Until {
    stream: TcpStream,
    deadline: Instant,
}

impl Read for Until {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer)
    }
}

/// The parts of a request the relay reads.
#[derive(Debug)]
struct Request {
    /// The request line had a method, a path and a version.
    whole: bool,
    method: String,
    path: String,
    range: Option<String>,
}

/// Reads a request line and its headers. None: the connection ended, or
/// sent a line longer than [`LINE`] or more than [`HEADERS`] headers, and is
/// closed without an answer.
fn read_request(reader: &mut impl BufRead) -> Option<Request> {
    let line = read_line(reader)?;
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 3 {
        return Some(Request {
            whole: false,
            method: String::new(),
            path: String::new(),
            range: None,
        });
    }
    let (method, path) = (parts[0].to_string(), parts[1].to_string());
    let mut range = None;
    for _ in 0..=HEADERS {
        let header = read_line(reader)?;
        let header = header.trim_end();
        if header.is_empty() {
            return Some(Request {
                whole: true,
                method,
                path,
                range,
            });
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.trim().eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_string());
            }
        }
    }
    None
}

fn read_line(reader: &mut impl BufRead) -> Option<String> {
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take(LINE)
        .read_until(b'\n', &mut line)
        .ok()?;
    if read == 0 || !line.ends_with(b"\n") {
        return None;
    }
    String::from_utf8(line).ok()
}

/// The range as the plugin's own server reads it: `bytes=first-` or
/// `bytes=first-last`, its end exclusive and not yet cut to the stream's
/// length. No range is the whole stream; anything else is None.
fn span(range: Option<&str>) -> Option<(u64, Option<u64>)> {
    let Some(range) = range else {
        return Some((0, None));
    };
    let (first, last) = range.strip_prefix("bytes=")?.split_once('-')?;
    let first = first.parse().ok()?;
    let last = if last.is_empty() {
        None
    } else {
        Some(last.parse::<u64>().ok()?.saturating_add(1))
    };
    Some((first, last))
}

/// Answers one request the way the plugin's own server answers it. `find`
/// gives the plugin and the stream an address names; `read` reads it.
fn answer(
    request: &Request,
    find: impl FnOnce(&str) -> Option<(String, String)>,
    read: &dyn Fn(&str, &str, u64, u64) -> Result<Chunk, Refused>,
    out: &mut impl Write,
) {
    if !request.whole {
        return refuse(out, 400);
    }
    let head = request.method == "HEAD";
    if !head && request.method != "GET" {
        return refuse(out, 501);
    }
    let Some((plugin, url)) = find(request.path.trim_start_matches('/')) else {
        return refuse(out, 404);
    };
    let Some((first, last)) = span(request.range.as_deref()) else {
        return refuse(out, 416);
    };
    if last.is_some_and(|last| first >= last) {
        return refuse(out, 416);
    }
    let read = |offset: u64, length: u64| read(&plugin, &url, offset, length);
    // The length is known with the first read, before anything is answered.
    let opening = match read(
        first,
        if head {
            0
        } else {
            last.map_or(CHUNK, |last| (last - first).min(CHUNK))
        },
    ) {
        Ok(opening) => opening,
        Err(Refused::Status(status)) => return refuse(out, status),
        Err(Refused::Failed) => return,
    };
    let (total, ranged) = (opening.total, request.range.is_some());
    let end = last.map_or(total, |last| last.min(total));
    if ranged && first >= end {
        return refuse(out, 416);
    }
    let expected = if head {
        0
    } else {
        end.saturating_sub(first).min(CHUNK)
    };
    if opening.data.len() as u64 != expected {
        return;
    }
    let mut response = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n",
        if ranged {
            "206 Partial Content"
        } else {
            "200 OK"
        },
        opening.kind.as_deref().unwrap_or(UNTYPED),
        end.saturating_sub(first)
    );
    if ranged {
        response.push_str(&format!(
            "Content-Range: bytes {first}-{}/{total}\r\n",
            end - 1
        ));
    }
    response.push_str("Connection: close\r\n\r\n");
    if out.write_all(response.as_bytes()).is_err() || head || out.write_all(&opening.data).is_err()
    {
        return;
    }
    let mut position = first + expected;
    while position < end {
        let length = (end - position).min(CHUNK);
        // A read that fails ends the answer short, as the plugin's server does.
        let Ok(chunk) = read(position, length) else {
            return;
        };
        if chunk.total != total
            || chunk.data.len() as u64 != length
            || out.write_all(&chunk.data).is_err()
        {
            return;
        }
        position += length;
    }
    let _ = out.flush();
}

/// An answer with a status and nothing else, as the plugin's server sends it.
fn refuse(out: &mut impl Write, status: u16) {
    let reason = match status {
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        410 => "Gone",
        416 => "Range Not Satisfiable",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    };
    let _ = write!(
        out,
        "HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = out.flush();
}

#[cfg(test)]
mod tests;
