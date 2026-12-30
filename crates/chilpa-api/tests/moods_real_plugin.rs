//! From off to a first mood with the real plugin, its sandbox and its models,
//! which it downloads from where they are published: some 21 MB. The profile
//! is a scratch one and the music is made here.
//!
//! `CHILPA_MOOD_PACKAGE` names the plugin's ZIP. It is a single test because
//! the XDG folders belong to the whole process.
#![cfg(target_os = "linux")]

use chilpa_api::{Chilpa, PluginRepositories};
use chilpa_library::store::sonic::ANALYZER;
use chilpa_library::Library;
use serde_json::{json, Value};
use sha2::Digest;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// A mood takes less than a third of the library, and needs 20 tracks.
const TRACKS: usize = 120;

fn until(api: &mut Chilpa, what: &str, done: impl Fn(&mut Chilpa, &Value) -> bool) -> Value {
    let limit = Instant::now() + Duration::from_secs(60);
    loop {
        api.poll();
        let document = api.moods().document();
        if done(api, &document) { return document; }
        assert!(Instant::now() < limit, "not {what}: {document}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The catalog that offers it, in the profile's own copy. The package is
/// served once, from here.
fn offer(bytes: Vec<u8>) {
    let mut packed = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let name = packed.file_names().filter_map(Result::ok).filter(|name| name.ends_with("manifest.json")).min_by_key(|name| name.len()).unwrap().to_string();
    let mut text = String::new();
    packed.by_name(&name).unwrap().read_to_string(&mut text).unwrap();
    let manifest: Value = serde_json::from_str(&text).unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let package = format!("http://{}/package", server.local_addr().unwrap());
    let sha256 = format!("{:x}", sha2::Sha256::digest(&bytes));
    let index = json!({"version": 1, "plugins": [{"id": ANALYZER, "name": manifest["name"], "repository": "https://example.org/mood",
        "version": manifest["version"], "description": "Listens to your music.", "author": "", "package": package, "sha256": sha256,
        "api": {"min": 1, "max": 1}, "kind": manifest["kind"], "permissions": manifest["capabilities"], "package_bytes": bytes.len(),
        "extra_bytes": 21_112_394, "packages": {format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH):
            {"package": package, "sha256": sha256, "package_bytes": bytes.len()}}}]});
    let file = Chilpa::plugins_dir().with_file_name("index.json");
    std::fs::write(&file, index.to_string()).unwrap();
    PluginRepositories::load(Chilpa::plugins_dir().join(".repositories"), Default::default()).unwrap().load_native_file(&file, "EN").unwrap();
    std::thread::spawn(move || {
        let (mut peer, _) = server.accept().unwrap();
        let _ = peer.read(&mut [0; 4096]);
        let _ = peer.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).as_bytes())
            .and_then(|()| peer.write_all(&bytes));
    });
}

#[test]
#[ignore = "needs the plugin's package, its sandbox and the network"]
fn a_first_mood_with_the_real_plugin() {
    let bytes = std::fs::read(std::env::var("CHILPA_MOOD_PACKAGE").expect("the plugin's ZIP")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    for (name, folder) in [("XDG_DATA_HOME", "data"), ("XDG_CACHE_HOME", "cache"), ("XDG_CONFIG_HOME", "config"), ("XDG_STATE_HOME", "state")] {
        std::env::set_var(name, profile.path().join(folder));
    }
    assert!(Chilpa::plugins_dir().starts_with(profile.path()) && Library::default_path().starts_with(profile.path()));
    let music = profile.path().join("music");
    std::fs::create_dir_all(&music).unwrap();
    for track in 0..TRACKS {
        std::fs::write(music.join(format!("{track}.wav")), song(track)).unwrap();
    }

    std::fs::create_dir_all(Chilpa::plugins_dir()).unwrap();
    let mut api = Chilpa::new();
    offer(bytes);
    api.start_plugins();
    assert!(api.start_scan(&music));
    until(&mut api, "scanned", |_, seen| seen["tracks"]["total"] == TRACKS);

    let began = Instant::now();
    let at = || format!("REAL {:7.2} s", began.elapsed().as_secs_f32());
    api.moods().ask();
    let (mut last, mut accepted, mut off_at, mut first) = (String::new(), false, None, None);
    loop {
        assert!(began.elapsed() < Duration::from_secs(900), "{last}");
        api.poll();
        let document = api.moods().document();
        let face = document["face"].as_str().unwrap().to_string();
        if face != last { eprintln!("{} {document}", at()); }
        match face.as_str() {
            "confirming" if !accepted => {
                accepted = true;
                api.moods().accept(document["confirming"]["revision"].as_u64().unwrap());
            }
            "stopped" | "unavailable" | "missing" | "offline" => panic!("{document}"),
            // Off and on again half way: the models stay and nothing is heard twice.
            "hearing" if off_at.is_none() && document["tracks"]["done"].as_u64().unwrap_or(0) >= 12 => {
                let pressed = Instant::now();
                off_at = Some(pressed);
                api.moods().off();
                until(&mut api, "stopped", |api, _| api.plugins().iter().any(|plugin| plugin.id == ANALYZER && !plugin.problem.is_empty()));
                eprintln!("{} off, and its process gone in {:.2} s", at(), pressed.elapsed().as_secs_f32());
                api.moods().ask();
            }
            "finished" => break eprintln!("{} {document}", at()),
            _ => {}
        }
        if first.is_none() && api.moods().revision() > 0 {
            let cards = chilpa_sonic::moods(&Library::open(&Library::default_path()).unwrap()).unwrap();
            if let Some(card) = cards.iter().find(|card| card.enough) {
                first = Some(began.elapsed());
                eprintln!("{} the first mood, {}, with {} tracks of {} heard", at(), card.key, card.tracks, document["tracks"]["done"]);
            }
        }
        last = face;
        std::thread::sleep(Duration::from_millis(20));
    }
    let library = Library::open(&Library::default_path()).unwrap();
    let cards = chilpa_sonic::moods(&library).unwrap();
    for card in &cards {
        eprintln!("REAL {}: {} tracks", card.key, card.tracks);
    }
    assert!(off_at.is_some() && first.is_some() && cards.iter().any(|card| card.enough));

    api.moods().forget();
    let gone = until(&mut api, "forgotten", |_, seen| seen["forgetting"] == false && seen["tracks"]["done"] == 0);
    eprintln!("{} forgotten {gone}", at());
    assert_eq!((&gone["face"], &gone["trouble"]), (&json!("off"), &json!("")));
    assert!(gone["bytes"].as_u64().unwrap() < 100_000, "{gone}");
}

/// Half a minute of made music, each its own: chords over a beat, slower or
/// faster, softer or harsher.
fn song(which: usize) -> Vec<u8> {
    const RATE: usize = 22_050;
    let seconds = 30;
    let root = 110.0 * 2f32.powf((which % 12) as f32 / 12.0);
    let beat = RATE * 60 / (60 + which * 2);
    let third = if which % 2 == 0 { 1.2 } else { 1.26 };
    let harsh = 1.0 + (which % 5) as f32 * 2.0;
    let mut noise = 1u32;
    let samples = (0..RATE * seconds).flat_map(|at| {
        let time = at as f32 / RATE as f32;
        let bar = [1.0, 1.335, 1.5, 0.89][at / (beat * 4) % 4];
        let chord: f32 = [1.0, third, 1.5].iter().map(|note| (std::f32::consts::TAU * root * bar * note * time).sin()).sum();
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let drum = (noise as f32 / u32::MAX as f32 - 0.5) * (-((at % beat) as f32) / (RATE as f32 * 0.05)).exp();
        // Pressed smoothly between -1 and 1, the harder the harsher.
        let pressed = 1.0 - 2.0 / ((2.0 * chord * harsh * 0.3).exp() + 1.0);
        (((pressed * 0.5 + drum * 0.4) * 20_000.0) as i16).to_le_bytes()
    }).collect::<Vec<u8>>();
    let mut bytes = Vec::new();
    for part in [&b"RIFF"[..], &(36 + samples.len() as u32).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(),
        &(RATE as u32).to_le_bytes(), &(RATE as u32 * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &(samples.len() as u32).to_le_bytes(), &samples] {
        bytes.extend_from_slice(part);
    }
    bytes
}
