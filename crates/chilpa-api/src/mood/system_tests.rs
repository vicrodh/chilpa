//! Its plugin through the real plugin system, up to the process: the backend
//! that starts one is a double, and so is what answers inside.
#![cfg(any(target_os = "linux", target_os = "macos"))]

use super::*;
use crate::test_support::in_own_profile;
use crate::Chilpa;
use chilpa_library::store::sonic::VECTOR_LENGTH;
use chilpa_library::Library;
use chilpa_moods::Host;
use chilpa_plugin::native::NativeClient;
use serde_json::json;
use sha2::Digest;
use std::io::{BufRead, Read, Write};
use std::path::Path;

/// A backend whose processes answer as the plugin does. What it keeps on the
/// disk is kept here, over a restart of it.
#[derive(Clone, Default)]
struct Stage(Arc<Mutex<Disk>>);

#[derive(Default)]
struct Disk {
    starts: usize,
    enabled: bool,
    models: bool,
    /// It never greets.
    broken: bool,
}

struct Process;

impl chilpa_bwrap::NativeProcess for Process {
    fn alive(&self) -> bool { false }
    fn terminate(&self) {}
    fn wait(&self) {}
}

impl chilpa_bwrap::NativeLauncher for Stage {
    fn availability(&self) -> Result<(), chilpa_bwrap::Unavailable> { Ok(()) }

    fn launch(&self, _: &chilpa_bwrap::NativePaths, _: &str, _: usize, _: bool, _: chilpa_bwrap::Notice)
        -> Result<chilpa_bwrap::LaunchedNative, chilpa_plugin::bridge::BridgeError> {
        let broken = { let mut kept = self.0.lock().unwrap(); kept.starts += 1; kept.broken };
        let (reads, input) = std::io::pipe().unwrap();
        let (output, mut writes) = std::io::pipe().unwrap();
        let stage = self.clone();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(reads).lines().map_while(Result::ok) {
                let asked: Value = serde_json::from_str(&line).unwrap();
                if broken { break }
                let reply = json!({"jsonrpc": "2.0", "id": asked["id"], "result": stage.answer(asked["method"].as_str().unwrap(), &asked["params"])});
                if writeln!(writes, "{reply}").is_err() { break }
            }
        });
        let client = NativeClient::start(input, output, || {}, |_, _| {});
        Ok(chilpa_bwrap::LaunchedNative { client, guest_directories: ("/guest/data".into(), "/guest/cache".into()), export: None, process: Arc::new(Process) })
    }
}

impl Stage {
    fn starts(&self) -> usize { self.0.lock().unwrap().starts }

    fn answer(&self, method: &str, params: &Value) -> Value {
        let mut kept = self.0.lock().unwrap();
        match method {
            "initialize" => json!({"protocol": crate::natives::PROTOCOL, "capabilities": {"settings": true}}),
            "analysis.status" => {
                let state = if !kept.enabled { "disabled" } else if kept.models { "ready" } else { "missing" };
                json!({"enabled": kept.enabled, "ready": state == "ready", "state": state, "model": "m", "version": 1, "concurrency": 1})
            }
            "settings.open" | "settings.submit" => {
                match params["action"].as_str() {
                    Some("enable") => (kept.enabled, kept.models) = (true, true),
                    Some("disable") => kept.enabled = false,
                    _ => {}
                }
                json!({"revision": 1, "form": {"fields": [], "actions": [{"key": if kept.enabled { "disable" } else { "enable" }, "label": "", "fields": []}]}})
            }
            "analysis.begin" => json!({"stream": "1"}),
            "analysis.finish" => json!({"model": "m", "version": 1, "embedding": vec![0.5; VECTOR_LENGTH], "scores":
                {"mood_happy": 0.1, "mood_sad": 0.9, "mood_relaxed": 0.1, "mood_aggressive": 0.1, "mood_party": 0.1, "danceability": 0.1}}),
            _ => json!({}),
        }
    }
}

fn manifest(version: &str) -> String {
    json!({"id": ANALYZER, "name": "Mood", "version": version, "api_version": 1, "kind": "analyzer", "runtime": "process",
        "capabilities": [{"type": "network", "domains": ["models.example.org"]}, {"type": "storage"}]}).to_string()
}

fn put(root: &Path, version: &str) {
    std::fs::create_dir_all(root.join(ANALYZER)).unwrap();
    std::fs::write(root.join(ANALYZER).join("manifest.json"), manifest(version)).unwrap();
    std::fs::write(root.join(ANALYZER).join("plugin"), b"never run").unwrap();
}

fn plugins(root: &Path, stage: &Stage) -> Plugins {
    let plugins = Plugins::new(root.into()).unwrap();
    crate::natives::tests::with_launcher(&plugins.natives, Arc::new(stage.clone()));
    plugins
}

fn listed(plugins: &Plugins) -> (String, String) {
    plugins.list().into_iter().find(|plugin| plugin.id == ANALYZER).map(|plugin| (plugin.state, plugin.problem)).unwrap()
}

fn package(version: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [("manifest.json", manifest(version).into_bytes()), ("plugin", b"never run".to_vec())] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A catalog that offers these bytes, behind a redirect as a release is, in
/// the profile's own copy. It is served once.
fn offered(root: &Path, version: &str, bytes: Vec<u8>, manifest: &Value) {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.local_addr().unwrap());
    let sha256 = format!("{:x}", sha2::Sha256::digest(&bytes));
    let index = json!({"version": 1, "plugins": [{"id": ANALYZER, "name": "Mood", "repository": "https://example.org/mood", "version": version,
        "description": "Listens to your music.", "author": "", "package": format!("{address}/moved"), "sha256": sha256, "api": {"min": 1, "max": 1},
        "kind": manifest["kind"], "permissions": manifest["capabilities"], "package_bytes": bytes.len(), "extra_bytes": 1000,
        "packages": {format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH):
            {"package": format!("{address}/moved"), "sha256": sha256, "package_bytes": bytes.len()}}}]});
    let file = root.with_file_name("index.json");
    std::fs::write(&file, index.to_string()).unwrap();
    crate::plugins::catalogs(root).unwrap().load_native_file(&file, "EN").unwrap();
    std::thread::spawn(move || {
        for (head, body) in [(format!("302 Found\r\nLocation: {address}/package\r\nContent-Length: 0"), Vec::new()),
            (format!("200 OK\r\nContent-Length: {}", bytes.len()), bytes)] {
            let (mut peer, _) = server.accept().unwrap();
            let _ = peer.read(&mut [0; 4096]);
            let _ = peer.write_all(format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\n").as_bytes()).and_then(|()| peer.write_all(&body));
        }
    });
}

/// Points 10 and 12: whatever loads the plugins again, one that is held does
/// not start, and says why.
#[test]
fn one_that_is_held_starts_by_no_way_but_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let (root, stage) = (folder.path().join("plugins"), Stage::default());
    put(&root, "0.1.4");
    let mut loaded = plugins(&root, &stage);
    loaded.natives.hold(ANALYZER);
    loaded.load_all();
    assert_eq!(listed(&loaded).0, "awaiting approval", "it still asks first");
    // "Enable" in Plugins.
    loaded.approve(ANALYZER).unwrap();
    loaded.reload_one(ANALYZER);
    assert!(loaded.enabled(ANALYZER) && loaded.update_healthy(ANALYZER, true), "it is no fault of its own, and its approval stays");
    loaded.load_all();
    loaded.restore_update(ANALYZER);
    loaded.reactivate(ANALYZER);
    loaded.grant_network(ANALYZER, "other.example.org").unwrap();
    loaded.natives.clone().network_changed_with(crate::source_catalog::Catalog::new(), |job| { job(); Ok(()) });
    assert_eq!(listed(&loaded), ("unavailable".into(), "Off in Settings › Moods".into()));
    assert_eq!(stage.starts(), 0);

    let system = System::new(root);
    system.attach(Arc::new(Mutex::new(loaded)));
    system.start().unwrap();
    assert_eq!((stage.starts(), system.call("analysis.status", json!({}), Duration::from_secs(5)).unwrap()["state"].clone()), (1, json!("disabled")));
    system.start().unwrap();
    assert_eq!(stage.starts(), 1, "one that runs is left alone");
    system.stop();
    assert_eq!(system.call("analysis.status", json!({}), Duration::from_secs(5)), Err(Fault::Gone));
    system.loaded().unwrap().lock().unwrap().load_all();
    assert_eq!(stage.starts(), 1);
}

/// Point 11: an update the listener asked for is tried and stays, with the
/// plugin held before and after.
#[test]
fn one_that_is_held_is_updated_and_does_not_go_on_running() {
    let folder = tempfile::tempdir().unwrap();
    let (root, stage) = (folder.path().join("plugins"), Stage::default());
    put(&root, "0.1.3");
    let mut loaded = plugins(&root, &stage);
    loaded.natives.hold(ANALYZER);
    loaded.load_all();
    loaded.approve(ANALYZER).unwrap();
    let update = |version: &str| {
        let bytes = package(version);
        let digest = chilpa_plugin::catalog::Digest { algorithm: "sha256".into(), value: format!("{:x}", sha2::Sha256::digest(&bytes)) };
        let entry = CatalogEntry { id: ANALYZER.into(), version: version.into(), digest: digest.clone(), adapter: "native".into(), ..Default::default() };
        (crate::StagedPackage::unpack(&folder.path().join("staging"), &bytes, &digest).unwrap(), entry)
    };
    let (newer, entry) = update("0.1.4");
    crate::plugin_updates::activate_native(&root, &mut loaded, &newer, &entry, "native", false, true).unwrap();
    let version = || crate::native_install::installed_version(&root, ANALYZER).unwrap();
    assert_eq!((version().as_str(), stage.starts()), ("0.1.4", 1), "it was tried");
    assert!(!loaded.natives.is_native(ANALYZER) && loaded.natives.holds(ANALYZER));
    // One that really does not start is not kept.
    stage.0.lock().unwrap().broken = true;
    let (broken, entry) = update("0.1.5");
    assert!(crate::plugin_updates::activate_native(&root, &mut loaded, &broken, &entry, "native", false, true).is_err());
    assert_eq!(version(), "0.1.4");
    assert!(!loaded.natives.is_native(ANALYZER) && loaded.natives.holds(ANALYZER));
    assert!(loaded.enabled(ANALYZER));
}

/// Point 9.
#[test]
fn only_an_explicit_off_holds_it() {
    if !in_own_profile("mood::system::tests::only_an_explicit_off_holds_it") { return }
    let folder = tempfile::tempdir().unwrap();
    let held = || Plugins::new(folder.path().into()).unwrap().natives.holds(ANALYZER);
    assert!(!held(), "they never chose");
    Kept.write(ON, "false").unwrap();
    assert!(held());
    Kept.write(ON, "true").unwrap();
    assert!(!held());
}

/// Point 13.
#[test]
fn a_folder_with_a_manifest_nobody_can_read_is_listed_and_can_be_removed() {
    if !in_own_profile("mood::system::tests::a_folder_with_a_manifest_nobody_can_read_is_listed_and_can_be_removed") { return }
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("plugins");
    for (name, manifest) in [("app.test.torn", &b"{\"id\": \"app.te"[..]), ("app.test.bytes", b"\xff\xfe"), ("app.test.nameless", b"{}")] {
        std::fs::create_dir_all(root.join(name)).unwrap();
        std::fs::write(root.join(name).join("manifest.json"), manifest).unwrap();
    }
    std::fs::create_dir_all(root.join("not-a-plugin")).unwrap();
    let mut loaded = plugins(&root, &Stage::default());
    loaded.load_all();
    let names = |loaded: &Plugins| loaded.list().into_iter().map(|plugin| { assert!(!plugin.problem.is_empty()); plugin.name }).collect::<Vec<_>>();
    assert_eq!(names(&loaded), ["app.test.bytes", "app.test.nameless", "app.test.torn"]);
    loaded.remove("app.test.torn", false).unwrap();
    assert_eq!(names(&loaded), ["app.test.bytes", "app.test.nameless"]);
    assert!(!root.join("app.test.torn").exists());
}

#[test]
fn a_package_is_put_in_place_and_waits_for_a_yes_to_exactly_what_it_asks() {
    let folder = tempfile::tempdir().unwrap();
    let (root, stage) = (folder.path().join("plugins"), Stage::default());
    put(&root, "0.1.3");
    let mut loaded = plugins(&root, &stage);
    loaded.load_all();
    loaded.approve(ANALYZER).unwrap();
    let system = System::new(root.clone());
    system.attach(Arc::new(Mutex::new(loaded)));
    let asked: Value = serde_json::from_str(&manifest("0.1.4")).unwrap();
    offered(&root, "0.1.4", package("0.1.4"), &asked);
    let offer = system.offer().unwrap();
    assert_eq!((offer.version.as_str(), offer.extra_bytes), ("0.1.4", Some(1000)));

    let mut come = 0;
    let old = system.installed().unwrap().unwrap().revision;
    let shown = offer.asks_for().unwrap();
    let word = chilpa_moods::Word { replaces: Some(&old), shown: &shown, stands: &|| true };
    let revision = system.install(&offer, &word, &mut |bytes| { come = come.max(bytes.unwrap_or(0)); true }).unwrap();
    assert_eq!(Some(come), offer.package_bytes);
    let installed = system.installed().unwrap().unwrap();
    assert_eq!((installed.manifest.version.as_str(), &installed.revision), ("0.1.4", &revision));
    assert_eq!(stage.starts(), 0, "not even with an approval from before");

    let asks = installed.manifest.asks_for();
    let mut less = asks.clone();
    less.capabilities.pop();
    assert_eq!(system.approve(&revision, &less), Err(Fault::Changed));
    assert_eq!(system.approve("another", &asks), Err(Fault::Changed));
    system.approve(&revision, &asks).unwrap();
    assert_eq!(stage.starts(), 0);
    system.start().unwrap();
    assert_eq!(stage.starts(), 1);
    // Its manifest is another one now, and asks for more.
    let mut more = asked;
    more["capabilities"].as_array_mut().unwrap().push(json!({"type": "library_read"}));
    std::fs::write(root.join(ANALYZER).join("manifest.json"), more.to_string()).unwrap();
    assert_eq!(system.start(), Err(Fault::Changed));
    assert_eq!(system.approve(&revision, &asks), Err(Fault::Changed));
    std::fs::write(root.join(ANALYZER).join("manifest.json"), "{").unwrap();
    assert!(matches!(system.installed(), Err(Fault::Said(_))), "one that cannot be read is not one that is not there");
    std::fs::remove_dir_all(root.join(ANALYZER)).unwrap();
    assert!(system.installed().unwrap().is_none());
}

/// Chilpa with that backend, its plugins loaded and a track of its own.
fn open(stage: &Stage) -> Chilpa {
    let mut api = Chilpa::new();
    let root = Chilpa::plugins_dir();
    std::fs::create_dir_all(&root).unwrap();
    let mut loaded = plugins(&root, stage);
    loaded.load_all();
    api.plugins = Some(api.lend(loaded));
    api
}

fn music(tracks: usize) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    for track in 0..tracks {
        crate::test_support::wave(&folder.path().join(format!("{track}.wav")), 44_100 * 12);
    }
    folder
}

fn until(api: &mut Chilpa, what: &str, done: impl Fn(&mut Chilpa, &Value) -> bool) -> Value {
    let limit = Instant::now() + Duration::from_secs(40);
    loop {
        api.poll();
        let document = api.moods().document();
        if done(api, &document) { return document; }
        assert!(Instant::now() < limit, "not {what}: {document}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn scan(api: &mut Chilpa, folder: &Path) {
    assert!(api.start_scan(folder), "{}", api.now.error);
    until(api, "scanned", |api, _| api.scan.is_none());
}

/// Tasks 5 to 7 through the facade: nothing installed, and every track heard.
#[test]
fn from_nothing_installed_to_heard_and_off() {
    if !in_own_profile("mood::system::tests::from_nothing_installed_to_heard_and_off") { return }
    let (stage, music) = (Stage::default(), music(2));
    let mut api = open(&stage);
    api.moods().opened();
    let asked: Value = serde_json::from_str(&manifest("0.1.4")).unwrap();
    offered(&Chilpa::plugins_dir(), "0.1.4", package("0.1.4"), &asked);
    scan(&mut api, music.path());
    assert_eq!(until(&mut api, "off", |_, seen| !seen["tracks"].is_null())["face"], "off");
    assert_eq!(api.preference("queue.infinite"), None);
    api.moods().ask();
    let question = until(&mut api, "asked", |_, seen| seen["face"] == "confirming");
    api.moods().accept(question["confirming"]["revision"].as_u64().unwrap());
    until(&mut api, "heard", |_, seen| seen["face"] == "finished" && seen["tracks"]["done"] == 2);
    assert_eq!(api.preference("queue.infinite").as_deref(), Some("true"), "they had not chosen");

    // More music, and nobody asks for anything.
    crate::test_support::wave(&music.path().join("new.wav"), 44_100 * 13);
    scan(&mut api, music.path());
    until(&mut api, "the new one too", |_, seen| seen["face"] == "finished" && seen["tracks"]["done"] == 3);

    api.set_infinite(false);
    api.moods().off();
    assert_eq!(api.moods().document()["face"], "off");
    until(&mut api, "stopped, and Plugins says why", |api, _| Kept.read(ON).as_deref() == Some("false") && !api.natives.is_native(ANALYZER)
        && api.plugins().iter().any(|plugin| plugin.id == ANALYZER && plugin.problem == "Off in Settings › Moods"));
    let starts = stage.starts();
    api.moods().ask();
    until(&mut api, "on again", |_, seen| seen["face"] == "finished");
    assert_eq!((api.preference("queue.infinite").as_deref(), stage.starts()), (Some("false"), starts + 1), "what they chose stays");

    // Taken back in Plugins, its yes went with it.
    api.revoke_plugin(ANALYZER);
    until(&mut api, "missing", |_, seen| seen["face"] == "missing");
    assert_eq!(stage.starts(), starts + 1);
}

/// Whoever had the plugin on before Moods had a switch finds Moods on; and
/// analyzing the library is no way to turn it on.
#[test]
fn who_had_it_on_finds_it_on_and_analyzing_the_library_starts_nothing() {
    if !in_own_profile("mood::system::tests::who_had_it_on_finds_it_on_and_analyzing_the_library_starts_nothing") { return }
    let (stage, music) = (Stage::default(), music(1));
    *stage.0.lock().unwrap() = Disk { enabled: true, models: true, ..Disk::default() };
    let root = Chilpa::plugins_dir();
    put(&root, "0.1.4");
    let parsed = Manifest::parse_for_runtime(&manifest("0.1.4"), Runtime::Process).unwrap();
    crate::approvals::Approvals::load(&root).approve(&parsed).unwrap();
    let mut api = open(&stage);
    assert_eq!(stage.starts(), 1);
    scan(&mut api, music.path());
    api.start_analysis();
    until(&mut api, "analyzed", |api, _| api.analysis.is_none());
    for _ in 0..20 {
        api.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    let library = Library::open(&Library::default_path()).unwrap();
    assert!(library.sonic_passes().unwrap().is_empty() && !api.moods.desk.busy(), "Moods was not asked for");
    api.moods().opened();
    until(&mut api, "on", |_, seen| seen["on"] == true && seen["face"] == "finished" && seen["tracks"]["done"] == 1);
    assert_eq!(api.preference("queue.infinite"), None, "only turning it on does that");
    assert_eq!(Kept.read(ON).as_deref(), Some("true"));
}

/// The same catalog, whose package stops before its last byte until it is let
/// go. It tells when it got there.
fn offered_slowly(root: &Path, version: &str, bytes: Vec<u8>, manifest: &Value) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
    let (tell, told) = std::sync::mpsc::channel();
    let (go, gone) = std::sync::mpsc::channel::<()>();
    offered(root, version, bytes.clone(), manifest);
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/package", server.local_addr().unwrap());
    let file = root.with_file_name("index.json");
    let mut index: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for package in index["plugins"][0]["packages"].as_object_mut().unwrap().values_mut() {
        package["package"] = address.clone().into();
    }
    std::fs::write(&file, index.to_string()).unwrap();
    crate::plugins::catalogs(root).unwrap().load_native_file(&file, "EN").unwrap();
    std::thread::spawn(move || {
        let (mut peer, _) = server.accept().unwrap();
        let _ = peer.read(&mut [0; 4096]);
        let (most, last) = bytes.split_at(bytes.len() - 1);
        peer.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", bytes.len()).as_bytes()).unwrap();
        peer.write_all(most).unwrap();
        tell.send(()).unwrap();
        let _ = gone.recv();
        let _ = peer.write_all(last);
        let _ = peer.read(&mut [0; 1]);
    });
    (told, go)
}

/// Chilpa with Moods on over 0.1.3, and the newer one on its way after a yes
/// to it. `manifest` is what the catalog says it asks for.
fn replacing(stage: &Stage, bytes: Vec<u8>) -> (Chilpa, std::sync::mpsc::Sender<()>) {
    *stage.0.lock().unwrap() = Disk { enabled: true, models: true, ..Disk::default() };
    let root = Chilpa::plugins_dir();
    put(&root, "0.1.3");
    let parsed = Manifest::parse_for_runtime(&manifest("0.1.3"), Runtime::Process).unwrap();
    crate::approvals::Approvals::load(&root).approve(&parsed).unwrap();
    drop(Library::open(&Library::default_path()).unwrap());
    let mut api = open(stage);
    let asked: Value = serde_json::from_str(&manifest("0.1.4")).unwrap();
    let (came, go) = offered_slowly(&root, "0.1.4", bytes, &asked);
    api.moods().opened();
    until(&mut api, "on", |_, seen| seen["face"] == "empty");
    api.moods().ask();
    let question = until(&mut api, "asked", |_, seen| seen["face"] == "confirming");
    assert_eq!(question["confirming"]["replaces"], "0.1.3");
    api.moods().accept(question["confirming"]["revision"].as_u64().unwrap());
    came.recv_timeout(Duration::from_secs(20)).unwrap();
    (api, go)
}

fn version_installed() -> Option<String> {
    crate::native_install::installed_version(&Chilpa::plugins_dir(), ANALYZER)
}

#[test]
fn one_turned_off_in_plugins_during_the_download_is_not_replaced() {
    if !in_own_profile("mood::system::tests::one_turned_off_in_plugins_during_the_download_is_not_replaced") { return }
    let stage = Stage::default();
    let (mut api, go) = replacing(&stage, package("0.1.4"));
    api.revoke_plugin(ANALYZER);
    let _ = go.send(());
    until(&mut api, "missing", |_, seen| seen["face"] == "missing");
    assert_eq!(version_installed().as_deref(), Some("0.1.3"));
}

#[test]
fn one_removed_in_plugins_during_the_download_is_not_put_back() {
    if !in_own_profile("mood::system::tests::one_removed_in_plugins_during_the_download_is_not_put_back") { return }
    let stage = Stage::default();
    let (mut api, go) = replacing(&stage, package("0.1.4"));
    api.plugins.clone().unwrap().lock().unwrap().remove(ANALYZER, false).unwrap();
    let _ = go.send(());
    until(&mut api, "missing", |_, seen| seen["face"] == "missing");
    assert_eq!(version_installed(), None);
}

/// A yes to take the place of 0.1.3 is not one to take that of another.
#[test]
fn one_updated_in_plugins_during_the_download_is_left_there() {
    if !in_own_profile("mood::system::tests::one_updated_in_plugins_during_the_download_is_left_there") { return }
    let stage = Stage::default();
    let (mut api, go) = replacing(&stage, package("0.1.4"));
    {
        let plugins = api.plugins.clone().unwrap();
        let mut plugins = plugins.lock().unwrap();
        put(&Chilpa::plugins_dir(), "0.1.9");
        plugins.reload_one(ANALYZER);
    }
    let _ = go.send(());
    until(&mut api, "ready with it", |_, seen| seen["face"] == "empty");
    assert_eq!(version_installed().as_deref(), Some("0.1.9"));
}

#[test]
fn a_package_that_asks_for_more_than_was_shown_takes_the_place_of_nothing() {
    if !in_own_profile("mood::system::tests::a_package_that_asks_for_more_than_was_shown_takes_the_place_of_nothing") { return }
    let mut more: Value = serde_json::from_str(&manifest("0.1.4")).unwrap();
    more["capabilities"].as_array_mut().unwrap().push(json!({"type": "library_read"}));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [("manifest.json", more.to_string().into_bytes()), ("plugin", b"never run".to_vec())] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    let stage = Stage::default();
    let (mut api, go) = replacing(&stage, zip.finish().unwrap().into_inner());
    let _ = go.send(());
    let question = until(&mut api, "asked again", |_, seen| seen["face"] == "confirming");
    assert_eq!(version_installed().as_deref(), Some("0.1.3"));
    assert!(api.natives.is_native(ANALYZER), "and it works on");
    assert_eq!((&question["confirming"]["changed"], &question["confirming"]["replaces"]), (&json!(true), &json!("0.1.3")));
    assert_eq!(question["confirming"]["permissions"].as_array().unwrap().len(), 3, "with what it really asks for");
}

/// Something was done in Plugins to a plugin that is not its own.
#[test]
fn what_is_done_to_another_plugin_is_nothing_to_moods() {
    if !in_own_profile("mood::system::tests::what_is_done_to_another_plugin_is_nothing_to_moods") { return }
    let (stage, music) = (Stage::default(), music(2));
    *stage.0.lock().unwrap() = Disk { enabled: true, models: true, ..Disk::default() };
    let root = Chilpa::plugins_dir();
    put(&root, "0.1.4");
    let parsed = Manifest::parse_for_runtime(&manifest("0.1.4"), Runtime::Process).unwrap();
    crate::approvals::Approvals::load(&root).approve(&parsed).unwrap();
    let mut api = open(&stage);
    scan(&mut api, music.path());
    // It is in the library and nothing of it can be read any more.
    std::fs::write(music.path().join("0.wav"), b"torn").unwrap();
    api.moods().opened();
    until(&mut api, "heard", |_, seen| seen["tracks"]["done"] == 1);
    let library = Library::open(&Library::default_path()).unwrap();
    let tries = || library.connection().query_row("SELECT max(attempts) FROM sonic_failures", [], |row| row.get::<_, Option<i64>>(0)).unwrap();
    let rests = |api: &mut Chilpa| for _ in 0..60 {
        api.poll();
        std::thread::sleep(Duration::from_millis(10));
    };
    rests(&mut api);
    assert_eq!(tries(), Some(1));
    for _ in 0..3 {
        api.plugins_were_changed();
        rests(&mut api);
    }
    api.revoke_plugin("app.test.another");
    rests(&mut api);
    assert_eq!(tries(), Some(1));
}
