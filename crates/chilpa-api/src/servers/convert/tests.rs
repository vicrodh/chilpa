use super::*;
use chilpa_servers::{Client, Reply, Request};

/// A short Opus file, as a server's conversion of a track.
const CONVERTED: &[u8] = include_bytes!("../../../../chilpa-decode/tests/fixtures/offline/silence.opus");

struct Fake {
    asked: Mutex<Vec<Request>>,
    body: Vec<u8>,
}

impl Fake {
    fn answering(body: &[u8]) -> Self {
        Self { asked: Mutex::default(), body: body.to_vec() }
    }
    fn asked(&self) -> usize {
        lock(&self.asked).len()
    }
}

impl Net for Fake {
    fn send(&self, request: &Request) -> Result<Reply, String> {
        lock(&self.asked).push(request.clone());
        Ok(Reply { status: 200, headers: Default::default(), body: self.body.clone() })
    }
}

fn client() -> Client {
    Client { version: "0.0.0".into(), platform: "Linux".into(), device: "desk".into(), id: "c0ffee".into() }
}

fn subsonic(address: &str, connections: &[&str]) -> Server {
    let mut server = chilpa_servers::subsonic::server(address, client(), Vec::new(), Vec::new());
    server.details.connections = connections.iter().map(|address| address.to_string()).collect();
    server
}

fn key() -> Credential {
    Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false }
}

fn settings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
}

#[test]
fn the_settings_say_when_and_at_what_bitrate_and_away_is_the_address_that_is_not_home() {
    let read = settings(&[("servers.3.convert", "away"), ("servers.3.bitrate", "128"), ("servers.4.convert", "never"), ("servers.5.convert", "always"), ("servers.5.bitrate", "100")]);
    assert_eq!(Conversion::read(&read, 3), Conversion { when: When::Away, kbps: 128 });
    assert_eq!(Conversion::read(&read, 5), Conversion { when: When::Always, kbps: 192 }, "an odd bitrate is the default");
    assert_eq!(Conversion::read(&read, 9), Conversion::default());
    assert_eq!(Conversion::read_all(&read).into_keys().collect::<Vec<_>>(), [3, 5], "a server that never converts is not kept");
    assert!(Conversion::valid(CONVERT, "away") && Conversion::valid(BITRATE, "320"));
    assert!(!Conversion::valid(CONVERT, "sometimes") && !Conversion::valid(BITRATE, "100") && !Conversion::valid("other", "always"));

    let away = Conversion { when: When::Away, kbps: 192 };
    assert!(!away.applies(&subsonic("http://192.168.1.20:4533", &["http://192.168.1.20:4533", "https://music.example.org"])));
    assert!(away.applies(&subsonic("https://music.example.org", &["http://192.168.1.20:4533", "https://music.example.org"])));
    assert!(!away.applies(&subsonic("https://music.example.org", &[])), "one address is never away");
    assert!(Conversion { when: When::Always, kbps: 192 }.applies(&subsonic("http://192.168.1.20:4533", &[])));
}

#[test]
fn a_lossless_track_converted_once_plays_from_the_folder_and_anything_else_plays_its_original() {
    let folder = tempfile::tempdir().unwrap();
    let converter = Converter::new(folder.path().join("converted"));
    let server = subsonic("http://192.168.1.20:4533", &[]);
    let net = Fake::answering(CONVERTED);
    let entry = "server:subsonic:lab/t1";

    assert!(converter.converted(&net, 7, &server, &key(), entry, "t1", Some("flac"), Some("r1"), 180_000).is_none(), "not asked by its settings");
    assert_eq!(net.asked(), 0);

    converter.set(BTreeMap::from([(7, Conversion { when: When::Always, kbps: 128 })]));
    assert!(converter.converted(&net, 7, &server, &key(), entry, "t1", Some("mp3"), Some("r1"), 180_000).is_none(), "lossy plays as it is");
    assert!(converter.converted(&net, 8, &server, &key(), entry, "t1", Some("flac"), Some("r1"), 180_000).is_none(), "another server");
    assert_eq!(net.asked(), 0);

    assert!(converter.converted(&net, 7, &server, &key(), entry, "t1", Some("flac"), Some("r1"), 180_000).is_some());
    assert_eq!(net.asked(), 1);
    assert!(lock(&net.asked)[0].url.contains("format=opus&maxBitRate=128"));
    assert_eq!(converter.outcome(entry), Some(Outcome::Converted(128)));
    assert!(converter.converted(&net, 7, &server, &key(), entry, "t1", Some("flac"), Some("r1"), 180_000).is_some());
    assert_eq!(net.asked(), 1, "the second time it is in the folder");
    assert!(converter.converted(&net, 7, &server, &key(), entry, "t1", Some("flac"), Some("r2"), 180_000).is_some());
    assert_eq!(net.asked(), 2, "a file the server changed is converted again");

    let hours = 4 * 60 * 60 * 1000;
    assert!(converter.converted(&net, 7, &server, &key(), "server:subsonic:lab/t2", "t2", Some("flac"), None, hours).is_none());
    assert!(matches!(converter.outcome("server:subsonic:lab/t2"), Some(Outcome::Original(_))), "too long to take whole");
    assert_eq!(net.asked(), 2);

    let original = Fake::answering(b"fLaC\0the file as it is");
    assert!(converter.converted(&original, 7, &server, &key(), "server:subsonic:lab/t3", "t3", Some("flac"), None, 180_000).is_none());
    assert!(matches!(converter.outcome("server:subsonic:lab/t3"), Some(Outcome::Original(_))));
    let left: Vec<_> = std::fs::read_dir(folder.path().join("converted")).unwrap().flatten().map(|entry| entry.path()).collect();
    assert!(left.iter().all(|path| path.extension().is_some_and(|extension| extension == "opus")), "no part is left: {left:?}");
}

#[test]
fn the_folder_keeps_the_newest_and_starts_empty() {
    let folder = tempfile::tempdir().unwrap();
    for n in 0..9 {
        std::fs::write(folder.path().join(format!("{n}.opus")), b"x").unwrap();
        let at = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + n);
        std::fs::File::options().write(true).open(folder.path().join(format!("{n}.opus"))).unwrap().set_modified(at).unwrap();
    }
    std::fs::write(folder.path().join("other.txt"), b"x").unwrap();
    keep_newest(folder.path(), KEPT);
    let mut kept: Vec<String> = std::fs::read_dir(folder.path()).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    kept.sort();
    assert_eq!(kept, ["3.opus", "4.opus", "5.opus", "6.opus", "7.opus", "8.opus", "other.txt"]);
    std::fs::write(folder.path().join("a.part"), b"x").unwrap();
    empty(folder.path());
    let left: Vec<String> = std::fs::read_dir(folder.path()).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(left, ["other.txt"]);
}
