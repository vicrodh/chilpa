//! What the index on what a server calls its records costs whoever writes
//! them. It only measures: `--ignored --nocapture`, on a quiet machine.

use chilpa_library::{scan_root, Library, NewServer, ServerTrack};
use std::path::Path;
use std::time::{Duration, Instant};

const INDEX: &str = "CREATE INDEX albums_version_key ON albums(version_key)";

/// A short silent file that names its track, its artist and its record.
fn wave(path: &Path, title: &str, record: &str) {
    let mut info = b"INFO".to_vec();
    for (id, text) in [(b"INAM", title), (b"IART", "Ana"), (b"IPRD", record)] {
        let mut text = text.as_bytes().to_vec();
        text.push(0);
        info.extend(id);
        info.extend((text.len() as u32).to_le_bytes());
        info.extend(&text);
        if text.len() % 2 == 1 { info.push(0); }
    }
    let mut chunks = b"WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    chunks.extend(8_000u32.to_le_bytes());
    chunks.extend(16_000u32.to_le_bytes());
    chunks.extend(b"\x02\0\x10\0LIST");
    chunks.extend((info.len() as u32).to_le_bytes());
    chunks.extend(&info);
    chunks.extend(b"data\x08\0\0\0\0\0\0\0\0\0\0\0");
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((chunks.len() as u32).to_le_bytes());
    bytes.extend(&chunks);
    std::fs::write(path, bytes).unwrap();
}

/// Runs it on a new library on disk, with the index and without it, turn and
/// turn about.
fn turns(what: &str, act: impl Fn(&Library) -> Duration) {
    for round in 1..=3 {
        for index in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let lib = Library::open(&dir.path().join("library.db")).unwrap();
            lib.connection().execute_batch(&format!("DROP INDEX IF EXISTS albums_version_key;{}", if index { INDEX } else { "" })).unwrap();
            let took = act(&lib);
            let records: i64 = lib.connection().query_row("SELECT count(*) FROM albums", [], |row| row.get(0)).unwrap();
            println!("{what}, round {round}, {}: {took:?} for {records} records", if index { "with the index" } else { "without it" });
        }
    }
}

#[test]
#[ignore = "it measures, and nothing else is checked here"]
fn a_scan_of_many_records() {
    let music = tempfile::tempdir().unwrap();
    for record in 0..2_000 {
        let folder = music.path().join(format!("Record {record}"));
        std::fs::create_dir(&folder).unwrap();
        for track in 1..=2 { wave(&folder.join(format!("{track}.wav")), &format!("Song {track}"), &format!("Record {record}")); }
    }
    // Once for the system to have the files at hand.
    scan_root(&Library::in_memory().unwrap(), music.path()).unwrap();
    turns("a scan", |lib| {
        let start = Instant::now();
        scan_root(lib, music.path()).unwrap();
        start.elapsed()
    });
    turns("a second scan", |lib| {
        scan_root(lib, music.path()).unwrap();
        let start = Instant::now();
        scan_root(lib, music.path()).unwrap();
        start.elapsed()
    });
}

#[test]
#[ignore = "it measures, and nothing else is checked here"]
fn a_server_of_ten_thousand_records() {
    let tracks: Vec<ServerTrack> = (0..20_000).map(|at| ServerTrack {
        external_id: format!("remote:server/one/tr-{at}"), title: format!("Song {at}"), artist: "Ana".into(), album: format!("Record {}", at / 2), album_artist: "Ana".into(),
        album_key: format!("al-{}", at / 2), ..ServerTrack::default()
    }).collect();
    turns("a server's sync", |lib| {
        let source = lib.add_server(&NewServer { provider: "server".into(), instance: "one".into(), label: "Home".into(), libraries: "[]".into(), details: "{}".into(), ..NewServer::default() }).unwrap();
        let start = Instant::now();
        let generation = lib.begin_server_sync(source).unwrap();
        for some in tracks.chunks(500) { lib.save_server_tracks(source, generation, some).unwrap(); }
        lib.finish_server_sync(source, generation).unwrap();
        start.elapsed()
    });
}
