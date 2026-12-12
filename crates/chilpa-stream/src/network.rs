//! I apply the listener's network preferences before opening a connection.

use std::sync::atomic::{AtomicU8, Ordering};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub offline: bool,
    pub proxy: bool,
    pub lyrics: bool,
    pub lyrics_service: bool,
    pub musicbrainz: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self { offline: false, proxy: true, lyrics: true, lyrics_service: true, musicbrainz: true }
    }
}

static POLICY: AtomicU8 = AtomicU8::new(30);

pub fn configure(policy: Policy) {
    let bits = u8::from(policy.offline) | (u8::from(policy.proxy) << 1)
        | (u8::from(policy.lyrics) << 2) | (u8::from(policy.lyrics_service) << 3)
        | (u8::from(policy.musicbrainz) << 4);
    POLICY.store(bits, Ordering::Release);
}

pub fn current() -> Policy {
    let bits = POLICY.load(Ordering::Acquire);
    Policy { offline: bits & 1 != 0, proxy: bits & 2 != 0, lyrics: bits & 4 != 0,
        lyrics_service: bits & 8 != 0, musicbrainz: bits & 16 != 0 }
}

impl Policy {
    pub fn lyrics_online(self) -> bool { !self.offline && self.lyrics && self.lyrics_service }
    pub fn artist_network(self) -> bool { !self.offline && (self.proxy || self.musicbrainz) }

    pub fn allows(self, address: &str) -> bool {
        if self.offline { return false; }
        let Ok(uri) = address.parse::<ureq::http::Uri>() else { return false; };
        let Some(host) = uri.host() else { return false; };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let within = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
        if within("api.chilpa.app") { return self.proxy; }
        if within("lyrics.chilpa.app") { return self.lyrics_online(); }
        if within("musicbrainz.org") || within("coverartarchive.org") { return self.musicbrainz; }
        true
    }
}

pub fn check(address: &str) -> Result<(), String> {
    if current().allows(address) { Ok(()) } else { Err(blocked()) }
}

pub fn blocked() -> String { chilpa_i18n::t("Network access is disabled in Settings > Integrations.") }

#[derive(Debug)]
struct GuardedResolver;

impl Resolver for GuardedResolver {
    fn resolve(&self, uri: &ureq::http::Uri, config: &ureq::config::Config, timeout: NextTimeout)
        -> Result<ResolvedSocketAddrs, ureq::Error> {
        let address = uri.to_string();
        check(&address).map_err(|why| ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, why)))?;
        // `guard` asked the gate for this request already; a request sent
        // without it, or a redirect, asks here.
        let pinned = match ANSWERED.with(|answered| answered.borrow().as_ref().filter(|(asked, _)| *asked == address).map(|(_, to)| to.clone())) {
            Some(pinned) => pinned,
            None => GATE.get().map_or(Ok(None), |gate| gate.pins(&address)).map_err(held_back)?,
        };
        match pinned {
            Some(to) => {
                let mut only = self.empty();
                // Tried in order: one that refuses passes the connection to the next.
                to.into_iter().take(PINNED).for_each(|to| only.push(to));
                Ok(only)
            }
            None => DefaultResolver::default().resolve(uri, config, timeout),
        }
    }
}

/// The most addresses a connection is given: what ureq holds.
const PINNED: usize = 16;

pub(crate) fn agent(config: ureq::config::Config) -> ureq::Agent {
    ureq::Agent::with_parts(config, DefaultConnector::default(), GuardedResolver)
}

/// Adds headers to the requests it vouches for and reads their replies.
///
/// The program installs one before its first request. Which hosts it signs
/// for is its own decision; this module only asks, on every request that
/// passes `guard`, plugins' included.
pub trait Signer: Send + Sync {
    /// The headers for a request to `host` (lower case, no trailing dot) at
    /// `path` (no query), or none when it does not sign for that host. A
    /// header the request already carries is kept, not replaced.
    fn sign(&self, method: &str, host: &str, path: &str) -> Vec<(&'static str, String)>;
    /// The headers of the reply to a request it signed, and the host that
    /// sent them, which is another one when a redirect was followed.
    fn answered(&self, host: &str, headers: &ureq::http::HeaderMap);
}

static SIGNER: std::sync::OnceLock<Box<dyn Signer>> = std::sync::OnceLock::new();

/// Installs the signer. There is one per process: a second is refused.
pub fn sign_with(signer: Box<dyn Signer>) -> bool {
    SIGNER.set(signer).is_ok()
}

/// Holds back a request that must not leave now, whoever built it and
/// however long ago: a stream asks again with the same address for every
/// window, and the network under it can change between two.
///
/// The program installs one before its first request; this module only
/// asks, once for every request that passes `guard`, before it is sent.
pub trait Gate: Send + Sync {
    /// Where a request to `uri` may go: `None` lets its name resolve as
    /// usual; addresses, never none, are the only ones a connection for it
    /// may go to, tried in order; a refusal holds it back.
    fn pins(&self, uri: &str) -> Result<Option<Vec<std::net::SocketAddr>>, Refusal>;
}

/// Why the gate holds a request back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// In words the window can show.
    pub why: String,
    /// What decides it could not be read yet, as a server waking up that
    /// has not answered: a window asks again, as after a connection that
    /// failed. Any other refusal is final.
    pub passing: bool,
}

static GATE: std::sync::OnceLock<Box<dyn Gate>> = std::sync::OnceLock::new();

/// Installs the gate. There is one per process: a second is refused.
pub fn gate_with(gate: Box<dyn Gate>) -> bool {
    GATE.set(gate).is_ok()
}

/// A request the gate held back, in its words.
#[derive(Debug)]
struct HeldBack(Refusal);

impl std::fmt::Display for HeldBack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.why)
    }
}

impl std::error::Error for HeldBack {}

fn held_back(refusal: Refusal) -> ureq::Error {
    ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, HeldBack(refusal)))
}

fn refusal_of(error: &ureq::Error) -> Option<&Refusal> {
    let ureq::Error::Io(error) = error else { return None };
    error.get_ref()?.downcast_ref::<HeldBack>().map(|held| &held.0)
}

/// The gate's words, when `error` is a request it held back.
pub(crate) fn held_back_why(error: &ureq::Error) -> Option<String> {
    refusal_of(error).map(|refusal| refusal.why.clone())
}

/// Whether `error` is a request the gate held back for good: asking again
/// at once would be held back again.
pub(crate) fn held_back_for_good(error: &ureq::Error) -> bool {
    refusal_of(error).is_some_and(|refusal| !refusal.passing)
}

thread_local! {
    /// The gate's answer for the request this thread is sending, from
    /// `guard` to the connection it opens (`GuardedResolver`): the gate is
    /// asked once per request, and nothing it said outlives the request.
    static ANSWERED: std::cell::RefCell<Option<(String, Option<Vec<std::net::SocketAddr>>)>> = const { std::cell::RefCell::new(None) };
}

/// Holds the gate's answer for one request, and puts back what was there
/// when the request ends.
struct Answered(Option<(String, Option<Vec<std::net::SocketAddr>>)>);

impl Answered {
    fn hold(uri: String, pinned: Option<Vec<std::net::SocketAddr>>) -> Self {
        Self(ANSWERED.with(|answered| answered.replace(Some((uri, pinned)))))
    }
}

impl Drop for Answered {
    fn drop(&mut self) {
        let before = self.0.take();
        ANSWERED.with(|answered| *answered.borrow_mut() = before);
    }
}

pub(crate) fn guard(request: ureq::http::Request<ureq::SendBody>, next: ureq::middleware::MiddlewareNext)
    -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let denied = |why: String| ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, why));
    let uri = request.uri().to_string();
    check(&uri).map_err(denied)?;
    let pinned = match GATE.get() {
        Some(gate) => gate.pins(&uri).map_err(held_back)?,
        None => None,
    };
    let _answered = Answered::hold(uri, pinned);
    signing(SIGNER.get().map(|signer| signer.as_ref()), request, next)
}

/// What `guard` does once the request is allowed, with the signer given.
fn signing(signer: Option<&dyn Signer>, mut request: ureq::http::Request<ureq::SendBody>, next: ureq::middleware::MiddlewareNext)
    -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let Some(signer) = signer else { return next.handle(request) };
    let mut signed = false;
    for (name, value) in signer.sign(request.method().as_str(), &host_of(request.uri()), request.uri().path()) {
        let (Ok(name), Ok(value)) = (ureq::http::HeaderName::from_bytes(name.as_bytes()), ureq::http::HeaderValue::from_str(&value)) else { continue };
        // A header the caller set stays: its own credential goes out instead.
        if let ureq::http::header::Entry::Vacant(slot) = request.headers_mut().entry(name) {
            slot.insert(value);
            signed = true;
        }
    }
    if !signed {
        return next.handle(request);
    }
    let reply = next.handle(request)?;
    // ureq follows redirects inside `handle`, so the reply can be another
    // host's; it records whose on every reply it returns (ResponseUri).
    signer.answered(&host_of(ureq::ResponseExt::get_uri(&reply)), reply.headers());
    Ok(reply)
}

fn host_of(uri: &ureq::http::Uri) -> String {
    uri.host().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_switches_match_hosts_without_blocking_unrelated_sources() {
        let p = Policy { proxy: false, musicbrainz: false, lyrics_service: false, ..Policy::default() };
        for url in ["https://api.chilpa.app/lastfm", "https://API.CHILPA.APP./x", "https://musicbrainz.org/ws/2",
            "https://coverartarchive.org/release/x", "https://lyrics.chilpa.app/resolve"] {
            assert!(!p.allows(url), "{url}");
        }
        for url in ["https://api.chilpa.app.example/x", "https://example.org/music", "http://127.0.0.1:8765/file"] {
            assert!(p.allows(url), "{url}");
        }
        assert!(!Policy { offline: true, ..Policy::default() }.allows("http://127.0.0.1:8765/file"));
    }

    /// Signs one path of this machine, so no other test's request is touched.
    struct OnePath {
        answered: std::sync::Mutex<Vec<String>>,
    }

    impl Signer for OnePath {
        fn sign(&self, method: &str, host: &str, path: &str) -> Vec<(&'static str, String)> {
            if host != "127.0.0.1" || path != "/signed-by-the-test" { return Vec::new(); }
            vec![("authorization", format!("Test {method} {host} {path}"))]
        }
        fn answered(&self, host: &str, headers: &ureq::http::HeaderMap) {
            let time = headers.get("x-test-time").and_then(|value| value.to_str().ok()).unwrap_or("none");
            self.answered.lock().unwrap().push(format!("{host} {time}"));
        }
    }

    fn loopback() -> std::net::TcpListener {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap()
    }

    /// A listener on an address `localhost` names, so a request to it has
    /// another host than `127.0.0.1`. ureq tries every address the name has.
    fn localhost() -> std::net::TcpListener {
        use std::net::ToSocketAddrs;
        ("localhost", 0).to_socket_addrs().unwrap().find_map(|address| std::net::TcpListener::bind(address).ok())
            .expect("localhost names an address of this machine")
    }

    /// The request's head, read until the blank line that ends it.
    fn head_of(peer: &mut std::net::TcpStream) -> String {
        use std::io::Read;
        let mut head = Vec::new();
        let mut chunk = [0u8; 1024];
        while !head.windows(4).any(|end| end == b"\r\n\r\n") && head.len() < 16 * 1024 {
            match peer.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => head.extend_from_slice(&chunk[..n]),
            }
        }
        String::from_utf8_lossy(&head).to_ascii_lowercase()
    }

    /// Answers one connection per reply, in order, and hands back the head
    /// each one asked with. It gives up after ten seconds, so a request that
    /// never comes fails the test instead of hanging it.
    fn answering(server: std::net::TcpListener, replies: Vec<String>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        use std::io::Write;
        use std::time::{Duration, Instant};
        server.set_nonblocking(true).unwrap();
        let port = server.local_addr().unwrap().port();
        let asked = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut asked = Vec::new();
            for reply in replies {
                let mut peer = loop {
                    match server.accept() {
                        Ok((peer, _)) => break peer,
                        Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                        Err(_) => return asked,
                    }
                };
                // An accepted socket inherits non-blocking on some systems.
                peer.set_nonblocking(false).unwrap();
                peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                asked.push(head_of(&mut peer));
                peer.write_all(reply.as_bytes()).unwrap();
            }
            asked
        });
        (port, asked)
    }

    fn ok(time: Option<u64>) -> String {
        let time = time.map(|time| format!("X-Test-Time: {time}\r\n")).unwrap_or_default();
        format!("HTTP/1.1 200 OK\r\n{time}Content-Length: 2\r\nConnection: close\r\n\r\nok")
    }

    #[test]
    fn a_signer_adds_what_the_caller_did_not_set_and_its_signature_stops_at_a_redirect() {
        // Its own agent: the process-wide signer stays free.
        let signer: &'static OnePath = Box::leak(Box::new(OnePath { answered: std::sync::Mutex::new(Vec::new()) }));
        let agent = agent(ureq::Agent::config_builder().http_status_as_error(false)
            .middleware(move |request: ureq::http::Request<ureq::SendBody>, next: ureq::middleware::MiddlewareNext| signing(Some(signer as &dyn Signer), request, next))
            .build());

        let (elsewhere, after) = answering(localhost(), vec![ok(Some(1_800_000_000))]);
        let redirect = format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{elsewhere}/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let (port, asked) = answering(loopback(), vec![ok(Some(1_700_000_000)), ok(None), ok(None), redirect]);
        let url = |path: &str| format!("http://127.0.0.1:{port}{path}?query=left-out");
        agent.get(&url("/signed-by-the-test")).call().unwrap();
        agent.get(&url("/signed-by-the-test")).header("Authorization", "Caller credential").call().unwrap();
        agent.get(&url("/not-signed")).call().unwrap();
        agent.get(&url("/signed-by-the-test")).call().unwrap();
        let asked = asked.join().unwrap();
        let after = after.join().unwrap();
        assert_eq!((asked.len(), after.len()), (4, 1), "every request arrived");

        assert!(asked[0].contains("authorization: test get 127.0.0.1 /signed-by-the-test\r\n"), "{}", asked[0]);
        assert!(asked[1].contains("authorization: caller credential\r\n") && !asked[1].contains("test get"),
            "the caller's own header is kept: {}", asked[1]);
        assert!(!asked[2].contains("authorization"), "a path it does not sign goes out as it was: {}", asked[2]);
        assert!(asked[3].contains("authorization: test get"), "{}", asked[3]);
        assert!(!after[0].contains("authorization"), "the signature does not follow a redirect: {}", after[0]);
        assert_eq!(*signer.answered.lock().unwrap(), ["127.0.0.1 1700000000", "localhost 1800000000"],
            "only signed requests are read, each from the host whose reply ended it");
    }

    #[test]
    fn a_connection_the_gate_pins_goes_to_its_address_and_names_the_server() {
        test_gate::install();
        // No proxy from the environment: it would be asked instead of the address.
        let agent = agent(ureq::Agent::config_builder().http_status_as_error(false).proxy(None).middleware(guard).build());
        let (port, asked) = answering(loopback(), vec![ok(None)]);
        // `.invalid` never resolves (RFC 6761): only the gate's address is reached.
        let reply = agent.get(&format!("http://pinned.invalid:{port}/pinned")).call().unwrap();
        assert_eq!(reply.status(), 200);
        let asked = asked.join().unwrap();
        assert!(asked[0].contains(&format!("host: pinned.invalid:{port}\r\n")), "the server is told its own name: {}", asked[0]);
        assert_eq!(test_gate::PINNED.load(std::sync::atomic::Ordering::SeqCst), 1, "the gate is asked once for the request and its connection");
    }

    #[test]
    fn a_connection_pinned_to_several_addresses_goes_to_the_first_that_takes_it() {
        test_gate::install();
        let agent = agent(ureq::Agent::config_builder().http_status_as_error(false).proxy(None).middleware(guard).build());
        // The first address refuses, as this machine in the family a server
        // does not listen on.
        let closed = loopback().local_addr().unwrap().port();
        let (port, asked) = answering(loopback(), vec![ok(None)]);
        let reply = agent.get(&format!("http://fallback.invalid:{port}/closed/{closed}")).call().unwrap();
        assert_eq!(reply.status(), 200);
        assert_eq!(asked.join().unwrap().len(), 1);
    }

    #[test]
    fn without_a_signer_the_request_goes_out_as_it_was() {
        let agent = agent(ureq::Agent::config_builder().http_status_as_error(false)
            .middleware(|request: ureq::http::Request<ureq::SendBody>, next: ureq::middleware::MiddlewareNext| signing(None, request, next))
            .build());
        let (port, asked) = answering(loopback(), vec![ok(None)]);
        agent.get(&format!("http://127.0.0.1:{port}/signed-by-the-test")).call().unwrap();
        let asked = asked.join().unwrap();
        assert!(!asked[0].contains("authorization"), "{}", asked[0]);
    }
}

/// The gate of this crate's tests, the only one a process may have. It lets
/// the first request to a path under `/gated/` go and holds back every one
/// after it, as when the network changes between two windows; holds back
/// the second request to a path under `/waking/` as one that may pass, and
/// lets every other go, as a server that dozed off between two windows;
/// and sends a connection to
/// `pinned.invalid` to this machine at the port named, and one to
/// `fallback.invalid` first to the port after `/closed/` and then to the
/// one named. No other test's request goes to any of them.
#[cfg(test)]
pub(crate) mod test_gate {
    use super::Refusal;
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// How many requests to `/gated/` it was asked about.
    pub(crate) static ASKED: AtomicUsize = AtomicUsize::new(0);
    /// How many requests to `/waking/` it was asked about.
    pub(crate) static WAKING: AtomicUsize = AtomicUsize::new(0);
    /// How many requests to `pinned.invalid` it was asked about.
    pub(crate) static PINNED: AtomicUsize = AtomicUsize::new(0);

    struct TestGate;

    impl super::Gate for TestGate {
        fn pins(&self, uri: &str) -> Result<Option<Vec<SocketAddr>>, Refusal> {
            if uri.contains("/gated/") && ASKED.fetch_add(1, Ordering::SeqCst) > 0 {
                return Err(Refusal { why: "another network".into(), passing: false });
            }
            if uri.contains("/waking/") && WAKING.fetch_add(1, Ordering::SeqCst) == 1 {
                return Err(Refusal { why: "the server could not be reached".into(), passing: true });
            }
            let Ok(uri) = uri.parse::<ureq::http::Uri>() else { return Ok(None) };
            let here = |port: u16| SocketAddr::from(([127, 0, 0, 1], port));
            let Some(port) = uri.port_u16() else { return Ok(None) };
            match uri.host() {
                Some("pinned.invalid") => {
                    PINNED.fetch_add(1, Ordering::SeqCst);
                    Ok(Some(vec![here(port)]))
                }
                Some("fallback.invalid") => {
                    let closed = uri.path().strip_prefix("/closed/").and_then(|closed| closed.parse().ok());
                    Ok(Some(closed.map(here).into_iter().chain([here(port)]).collect()))
                }
                _ => Ok(None),
            }
        }
    }

    pub(crate) fn install() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| assert!(super::gate_with(Box::new(TestGate)), "the only gate in these tests"));
    }
}
