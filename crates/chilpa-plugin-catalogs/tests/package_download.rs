//! A package through the real client and a server of this machine: what every
//! plugin is installed with. Each test that changes something of the whole
//! process, as its certificates or the offline mode, has a process of its own.

use chilpa_core::network::{self, Gate, Policy, Refusal, Signer};
use chilpa_plugin::catalog::{CatalogEntry, Digest};
use chilpa_plugin::download::Halt;
use chilpa_plugin_catalogs::{Addresses, PluginRepositories};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What is said once all of a package came and it is not the catalog's: the
/// test bodies are no package, so it is as far as one gets.
const CAME: &str = "The plugin package does not match the catalog checksum.";
const ID: &str = "app.example.portable";

/// Whether this is the process of the test `name`. It starts it, and waits
/// for it, when it is not.
fn alone(name: &str, environment: &[(&str, &str)]) -> bool {
    if std::env::var("CHILPA_TEST_ALONE").as_deref() == Ok(name) {
        return true;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("CHILPA_TEST_ALONE", name)
        .envs(environment.iter().copied())
        .status()
        .unwrap();
    assert!(status.success(), "{name}");
    false
}

/// A server that says the same to everyone, and how many it is still with.
struct Server {
    address: SocketAddr,
    with: Arc<AtomicUsize>,
    came: Arc<AtomicUsize>,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn package(&self) -> CatalogEntry {
        entry(format!("http://{}/one.zip", self.address))
    }
}

/// `say` has each connection once its request was read. The server is with it
/// until the other side closes.
fn serve(say: impl Fn(&mut TcpStream, &str) + Send + Sync + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = Server { address: listener.local_addr().unwrap(), with: Arc::default(), came: Arc::default(), heads: Arc::default() };
    let (with, came, heads, say) = (server.with.clone(), server.came.clone(), server.heads.clone(), Arc::new(say));
    std::thread::spawn(move || {
        for peer in listener.incoming() {
            let (mut peer, with, heads, say) = (peer.unwrap(), with.clone(), heads.clone(), say.clone());
            with.fetch_add(1, Ordering::SeqCst);
            came.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let head = head_of(&mut peer);
                heads.lock().unwrap().push(head.clone());
                say(&mut peer, &head);
                let _ = peer.read(&mut [0; 1]);
                with.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    server
}

fn head_of(peer: &mut impl Read) -> String {
    let (mut head, mut byte) = (Vec::new(), [0]);
    while !head.ends_with(b"\r\n\r\n") && peer.read(&mut byte).is_ok_and(|read| read == 1) {
        head.push(byte[0]);
    }
    String::from_utf8_lossy(&head).to_ascii_lowercase()
}

const LARGE: u64 = 50_000_000;

/// Gives the part it is asked for, of a large package, `piece` bytes every
/// `every`.
fn parts(piece: usize, every: Duration) -> impl Fn(&mut TcpStream, &str) + Send + Sync {
    move |peer, head| {
        let span = head.split("range: bytes=").nth(1).expect("a part").lines().next().unwrap();
        let (from, to) = span.split_once('-').unwrap();
        let (from, to) = (from.parse::<u64>().unwrap(), to.parse::<u64>().unwrap().min(LARGE - 1));
        let mut left = (to + 1 - from) as usize;
        let _ = write!(peer, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{LARGE}\r\nContent-Length: {left}\r\n\r\n");
        while left > 0 && peer.write_all(&vec![7; piece.min(left)]).is_ok() {
            left -= piece.min(left);
            std::thread::sleep(every);
        }
    }
}

fn repositories(root: &Path) -> PluginRepositories {
    let closed = "http://127.0.0.1:9/index.json";
    PluginRepositories::load(root.into(), Addresses { native: closed, third_party: closed }).unwrap()
}

fn entry(package: String) -> CatalogEntry {
    CatalogEntry { id: ID.into(), package, digest: Digest { algorithm: "sha256".into(), value: "0".repeat(64) }, ..Default::default() }
}

/// As Plugins does: by its name, from a catalog that has it.
fn stage_by_name(root: &Path, server: &Server) -> Result<(), String> {
    let index = root.join("index.json");
    let plugin = serde_json::json!({"id": ID, "name": "Portable", "repository": "https://example.org/source",
        "package": server.package().package, "sha256": "0".repeat(64), "api": {"min": 1, "max": 1}});
    std::fs::write(&index, serde_json::json!({"version": 1, "plugins": [plugin]}).to_string()).unwrap();
    let repositories = repositories(root);
    assert_eq!(repositories.load_native_file(&index, "EN").unwrap()[0].problem, "");
    repositories.stage("native", ID).map(drop)
}

fn until(what: &str, limit: Duration, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < limit, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Only on Linux are the system's certificates read from a file a test can
/// name. The key is of this test and of nothing else.
#[cfg(target_os = "linux")]
#[test]
fn a_package_comes_from_a_server_the_system_trusts() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tls");
    if !alone("a_package_comes_from_a_server_the_system_trusts", &[("SSL_CERT_FILE", &format!("{folder}/ca.pem"))]) { return }
    use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
    let chain = vec![CertificateDer::from_pem_file(format!("{folder}/server.pem")).unwrap()];
    let key = PrivateKeyDer::from_pem_file(format!("{folder}/server.key")).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().unwrap().with_no_client_auth().with_single_cert(chain, key).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (peer, _) = listener.accept().unwrap();
        let mut peer = rustls::StreamOwned::new(rustls::ServerConnection::new(Arc::new(config)).unwrap(), peer);
        if head_of(&mut peer).ends_with("\r\n\r\n") {
            peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabcd").unwrap();
        }
        let _ = peer.read(&mut [0; 1]);
    });
    let root = tempfile::tempdir().unwrap();
    let halt = repositories(root.path()).stage_entry(&entry(format!("https://{address}/one.zip")), &mut |_| true).err();
    assert_eq!(halt, Some(Halt::Failed(CAME.into())));
}

/// The program's say over every request: where it may go and who signs it.
struct Program(SocketAddr);

impl Gate for Program {
    fn pins(&self, uri: &str) -> Result<Option<Vec<SocketAddr>>, Refusal> {
        if uri.contains("held.invalid") {
            return Err(Refusal { why: "held back".into(), passing: false });
        }
        Ok(uri.contains("catalog.invalid").then(|| vec![self.0]))
    }
}

impl Signer for Program {
    fn sign(&self, method: &str, host: &str, path: &str) -> Vec<(&'static str, String)> {
        vec![("x-signed", format!("{method} {host} {path}"))]
    }
    fn answered(&self, _: &str, _: &ureq::http::HeaderMap) {}
}

#[test]
fn a_package_is_asked_for_as_every_other_request_is() {
    if !alone("a_package_is_asked_for_as_every_other_request_is", &[]) { return }
    let server = serve(|peer, _| peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabcd").unwrap());
    assert!(network::gate_with(Box::new(Program(server.address))) && network::sign_with(Box::new(Program(server.address))));
    let root = tempfile::tempdir().unwrap();
    let stage = |host: &str| repositories(root.path()).stage_entry(&entry(format!("http://{host}/one.zip")), &mut |_| true).err();
    assert_eq!(stage("catalog.invalid"), Some(Halt::Failed(CAME.into())));
    assert!(server.heads.lock().unwrap()[0].contains("x-signed: get catalog.invalid /one.zip"), "{:?}", server.heads);
    assert!(matches!(stage("held.invalid"), Some(Halt::Failed(_))));
    assert_eq!(server.came.load(Ordering::SeqCst), 1);
}

#[test]
fn going_offline_ends_a_download_from_anywhere() {
    if !alone("going_offline_ends_a_download_from_anywhere", &[]) { return }
    // About a second for each part.
    let server = serve(parts(32 * 1024, Duration::from_millis(100)));
    let offline = |offline| network::configure(Policy { offline, ..Policy::default() });
    let root = tempfile::tempdir().unwrap();

    let halt = repositories(root.path()).stage_entry(&server.package(), &mut |come| {
        if come != Some(0) { offline(true); }
        true
    });
    assert_eq!(halt.err(), Some(Halt::Failed(network::blocked())));
    let came = server.came.load(Ordering::SeqCst);

    offline(false);
    let count = server.came.clone();
    std::thread::spawn(move || {
        until("it is asked for", Duration::from_secs(5), || count.load(Ordering::SeqCst) > came);
        offline(true);
    });
    let began = Instant::now();
    assert_eq!(stage_by_name(root.path(), &server), Err(network::blocked()));
    assert!(began.elapsed() < Duration::from_secs(4), "{:?}", began.elapsed());
    until("nothing is left of either", Duration::from_secs(2), || server.with.load(Ordering::SeqCst) == 0);
}

/// The threads that read a package now.
#[cfg(target_os = "linux")]
fn reading() -> usize {
    std::fs::read_dir("/proc/self/task").unwrap().flatten()
        .filter(|task| std::fs::read_to_string(task.path().join("comm")).is_ok_and(|name| name.starts_with("chilpa-plugin-d"))).count()
}

#[cfg(not(target_os = "linux"))]
fn reading() -> usize { 0 }

#[test]
fn a_download_that_is_left_leaves_no_thread_and_no_connection() {
    if !alone("a_download_that_is_left_leaves_no_thread_and_no_connection", &[]) { return }
    let server = serve(parts(256 * 1024, Duration::ZERO));
    let root = tempfile::tempdir().unwrap();
    for _ in 0..8 {
        let halt = repositories(root.path()).stage_entry(&server.package(), &mut |come| come.is_some_and(|come| come < 1_000_000));
        assert_eq!(halt.err(), Some(Halt::Left));
    }
    until("the connections end", Duration::from_secs(2), || server.with.load(Ordering::SeqCst) == 0);
    assert_eq!(reading(), 0);
}

/// It says how large it is and then nothing, whatever part it is asked for.
#[test]
fn trying_again_with_a_server_without_parts_keeps_one_connection() {
    if !alone("trying_again_with_a_server_without_parts_keeps_one_connection", &[]) { return }
    let server = serve(|peer, head| {
        peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 50000000\r\n\r\n").unwrap();
        let first = if head.contains("range: bytes=") { 300 * 1024 } else { 4 };
        let _ = peer.write_all(&vec![7; first]);
    });
    let root = tempfile::tempdir().unwrap();
    for _ in 0..6 {
        let mut unknown = 0;
        let began = Instant::now();
        let halt = repositories(root.path()).stage_entry(&server.package(), &mut |come| { unknown += usize::from(come.is_none()); unknown < 5 });
        assert_eq!(halt.err(), Some(Halt::Left));
        assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
    }
    until("one is left", Duration::from_secs(2), || server.with.load(Ordering::SeqCst) == 1);
    assert_eq!(reading(), 1);
}

/// All of it, from a server without parts.
#[test]
fn a_package_comes_from_a_server_without_parts() {
    let server = serve(|peer, _| {
        let _ = peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\n").and_then(|()| peer.write_all(&vec![7; 1_000_000]));
    });
    let root = tempfile::tempdir().unwrap();
    assert_eq!(stage_by_name(root.path(), &server), Err(CAME.into()));
    assert_eq!(server.came.load(Ordering::SeqCst), 2);
}

/// Never quiet, and slower than any package is worth waiting for.
#[test]
#[ignore = "it takes a minute"]
fn a_download_too_slow_to_end_is_given_up_after_a_minute() {
    let server = serve(parts(1024, Duration::from_secs(1)));
    let root = tempfile::tempdir().unwrap();
    let began = Instant::now();
    let halt = repositories(root.path()).stage_entry(&server.package(), &mut |_| true);
    assert_eq!(halt.err(), Some(Halt::Failed("The plugin download is too slow to go on.".into())));
    assert!((58..66).contains(&began.elapsed().as_secs()), "{:?}", began.elapsed());
}

/// Fast enough to go on, for as long as Plugins waits and no longer.
#[test]
#[ignore = "it takes ten minutes"]
fn plugins_waits_ten_minutes_for_a_download_and_no_more() {
    let server = serve(parts(6 * 1024, Duration::from_secs(1)));
    let root = tempfile::tempdir().unwrap();
    let began = Instant::now();
    assert_eq!(stage_by_name(root.path(), &server), Err("The plugin download took too long.".into()));
    assert!((598..606).contains(&began.elapsed().as_secs()), "{:?}", began.elapsed());
}
