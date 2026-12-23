use super::*;
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// How a test server answers.
#[derive(Clone, Copy, PartialEq)]
enum Serves {
    /// `Range`, as Navidrome, Jellyfin's static stream and Plex do.
    Ranges,
    /// The whole file every time, with its length.
    Whole,
    /// No length: a conversion on the fly.
    Chunked,
    /// `Range`, but the window that starts at `at` gets `status` the first
    /// `times` it is asked for.
    Fails { at: usize, times: usize, status: u16 },
    /// `Range`, but a range that runs past the end of the file gets 416
    /// instead of being cut short, as a media server on the LAN does.
    NotPastTheEnd,
    /// `Range`, but the first window gets 416, and the rest of the file
    /// from byte 0 (`0-`) gets `status`: 200 with the whole file, 206 with
    /// all of it as one part, or 416 again.
    RefusesFirst(u16),
    /// `Range`, but the window that starts at `at` is answered with the
    /// bytes one further on, and says so in its `Content-Range`.
    Shifted { at: usize },
}

struct Server {
    url: String,
    asked: Arc<Mutex<Vec<String>>>,
    requests: Arc<AtomicUsize>,
}

fn serve(file: Vec<u8>, content_type: &'static str, how: Serves) -> Server {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}/rest/stream.view?id=1&t=secret", listener.local_addr().unwrap().port());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::new(AtomicUsize::new(0));
    let (log, count) = (Arc::clone(&asked), Arc::clone(&requests));
    std::thread::spawn(move || {
        let mut failed = 0;
        for peer in listener.incoming() {
            let Ok(mut peer) = peer else { break };
            let mut range = None;
            let mut reader = BufReader::new(peer.try_clone().unwrap());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" { break; }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    let (a, b) = value.trim().split_once('-').unwrap();
                    // "a-" asks for the rest of the file.
                    range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap_or(usize::MAX)));
                    log.lock().unwrap().push(value.trim().to_string());
                }
            }
            count.fetch_add(1, Ordering::Relaxed);
            let reply = match (how, range) {
                (Serves::Fails { at, times, status }, Some((a, _))) if a == at && failed < times => {
                    failed += 1;
                    format!("HTTP/1.1 {status} Failed\r\nContent-Type: text/html\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbad")
                        .into_bytes()
                }
                (Serves::NotPastTheEnd, Some((_, b))) if b != usize::MAX && b >= file.len() => {
                    "HTTP/1.1 416 Requested Range Not Satisfiable\r\nContent-Type: text/html\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbad"
                        .as_bytes()
                        .to_vec()
                }
                (Serves::RefusesFirst(_), Some((0, b))) if b != usize::MAX => {
                    "HTTP/1.1 416 Requested Range Not Satisfiable\r\nContent-Type: text/html\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbad"
                        .as_bytes()
                        .to_vec()
                }
                (Serves::RefusesFirst(416), Some((0, _))) => {
                    "HTTP/1.1 416 Requested Range Not Satisfiable\r\nContent-Type: text/html\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbad"
                        .as_bytes()
                        .to_vec()
                }
                (Serves::RefusesFirst(200), Some((0, _))) => {
                    let mut head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        file.len()
                    ).into_bytes();
                    head.extend_from_slice(&file);
                    head
                }
                (Serves::Shifted { at }, Some((a, b))) if a == at => {
                    let (a, b) = (a + 1, b.min(file.len() - 1));
                    let mut head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: {content_type}\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        file.len(), b + 1 - a
                    ).into_bytes();
                    head.extend_from_slice(&file[a..=b]);
                    head
                }
                (Serves::Ranges | Serves::Fails { .. } | Serves::NotPastTheEnd | Serves::RefusesFirst(_) | Serves::Shifted { .. }, Some((a, b))) => {
                    let b = b.min(file.len() - 1);
                    let mut head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: {content_type}\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        file.len(), b + 1 - a
                    ).into_bytes();
                    head.extend_from_slice(&file[a..=b]);
                    head
                }
                (Serves::Chunked, _) => format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n4\r\nabcd\r\n0\r\n\r\n"
                ).into_bytes(),
                _ => {
                    let mut head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        file.len()
                    ).into_bytes();
                    head.extend_from_slice(&file);
                    head
                }
            };
            let _ = peer.write_all(&reply);
        }
    });
    Server { url, asked, requests }
}

fn file(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

fn open(server: &Server) -> Result<Ranged, RangedError> {
    Ranged::open(RangedRequest { url: server.url.clone(), headers: vec![("X-Test".into(), "1".into())] })
}

#[test]
fn a_file_is_read_whole_across_windows_byte_for_byte() {
    let original = file(2 * WINDOW as usize + 12_345);
    let server = serve(original.clone(), "audio/flac", Serves::Ranges);
    let mut ranged = open(&server).unwrap();
    assert_eq!(ranged.len(), original.len() as u64);
    assert_eq!(ranged.content_type(), Some("audio/flac"));

    let mut read = Vec::new();
    ranged.read_to_end(&mut read).unwrap();

    assert!(read == original, "the original bytes, all of them");
    // 512 KiB first, then twice the last, up to the most a window asks for.
    let (mut at, mut size, mut windows) = (0u64, FIRST, 0);
    while at < original.len() as u64 {
        windows += 1;
        at += size;
        size = (size * 2).min(WINDOW);
    }
    assert_eq!(server.requests.load(Ordering::Relaxed), windows, "one request per window, none twice");
    assert!(server.asked.lock().unwrap()[0].starts_with(&format!("0-{}", FIRST - 1)), "playing starts on a small first window");
}

#[test]
fn a_window_takes_the_room_it_asked_for_and_no_more() {
    let original = file(3 * WINDOW as usize + 777);
    let server = serve(original.clone(), "audio/flac", Serves::Ranges);
    let mut ranged = open(&server).unwrap();
    let (mut piece, mut widest) = (vec![0; 64 * 1024], 0);
    while ranged.read(&mut piece).unwrap() > 0 {
        assert!(ranged.bytes.capacity() as u64 <= WINDOW, "{} bytes held for a window of {}", ranged.bytes.capacity(), ranged.bytes.len());
        widest = widest.max(ranged.bytes.len() as u64);
    }
    assert_eq!(widest, WINDOW, "a whole window was read");
}

#[test]
fn a_server_that_refuses_a_range_past_the_end_gives_every_byte_all_the_same() {
    // A media server answered 416 to the last window of every track, which
    // asks past the end, and to the first window of a file shorter than it
    // (2026-12-08).
    for len in [20_000, FIRST as usize + 12_345, 2 * WINDOW as usize + 777] {
        let original = file(len);
        let server = serve(original.clone(), "audio/x-dsd", Serves::NotPastTheEnd);
        let mut ranged = open(&server).unwrap_or_else(|e| panic!("{len} bytes: {e}"));
        assert_eq!(ranged.len(), len as u64);
        let mut read = Vec::new();
        ranged.read_to_end(&mut read).unwrap_or_else(|e| panic!("{len} bytes: {e}"));
        assert!(read == original, "{len} bytes: all of them");
        ranged.seek(SeekFrom::End(-100)).unwrap();
        let mut tail = Vec::new();
        ranged.read_to_end(&mut tail).unwrap_or_else(|e| panic!("{len} bytes, the last 100: {e}"));
        assert!(tail == original[len - 100..], "{len} bytes: the last 100");
        assert!(
            server.asked.lock().unwrap().iter().skip(1).all(|r| r.split_once('-').unwrap().1.parse::<usize>().map_or(true, |b| b < len)),
            "{len} bytes: no range runs past the end after the first: {:?}",
            server.asked.lock().unwrap()
        );
    }
}

#[test]
fn a_server_that_refuses_the_first_window_is_asked_for_the_file_from_its_start() {
    // Whole with 200, or all of it as one part: either way the file reads
    // whole, and an open-ended part longer than a window is not refused
    // for being longer.
    for status in [200, 206] {
        let original = file(2 * WINDOW as usize + 777);
        let server = serve(original.clone(), "audio/x-dsd", Serves::RefusesFirst(status));
        let mut ranged = open(&server).unwrap_or_else(|e| panic!("{status}: {e}"));
        assert_eq!(ranged.len(), original.len() as u64);
        let mut read = Vec::new();
        ranged.read_to_end(&mut read).unwrap_or_else(|e| panic!("{status}: {e}"));
        assert!(read == original, "{status}: all of the bytes");
    }
    let server = serve(file(20_000), "audio/x-dsd", Serves::RefusesFirst(416));
    let Err(RangedError::Refused(why)) = open(&server) else { panic!("a file refused twice opened") };
    assert!(why.contains("416"), "{why}");
}

#[test]
fn a_part_that_starts_elsewhere_than_asked_is_refused_not_played() {
    let original = file(FIRST as usize + 12_345);
    let server = serve(original.clone(), "audio/x-dsd", Serves::Shifted { at: FIRST as usize });
    let mut ranged = open(&server).unwrap();
    let mut read = Vec::new();
    let failed = ranged.read_to_end(&mut read);
    assert!(failed.is_err(), "bytes from the wrong place were read as the file");
    assert!(read == original[..read.len()], "what was read is the file's own bytes");
}

fn asked_at(server: &Server, at: u64) -> usize {
    server.asked.lock().unwrap().iter().filter(|r| r.starts_with(&format!("{at}-"))).count()
}

#[test]
fn a_window_the_server_failed_once_is_asked_again_and_the_file_reads_whole() {
    // A track's second window answered 502 once, and the track ended there
    // as unreadable (2026-11-29).
    let original = file(2 * WINDOW as usize);
    let server = serve(original.clone(), "audio/flac", Serves::Fails { at: FIRST as usize, times: 1, status: 502 });
    let mut ranged = open(&server).unwrap();
    let mut read = Vec::new();
    ranged.read_to_end(&mut read).unwrap();
    assert!(read == original, "the original bytes, all of them");
    assert_eq!(asked_at(&server, FIRST), 2, "asked again once");
    let asked = server.asked.lock().unwrap();
    assert!(asked.contains(&format!("{FIRST}-{}", 2 * FIRST - 1)), "the retry asks for less: {asked:?}");
}

#[test]
fn a_window_a_seek_lands_in_is_asked_again_when_the_server_failed() {
    // The read waits on this window itself here, not on one fetched ahead.
    let original = file(3 * WINDOW as usize);
    let at = 2 * WINDOW;
    let server = serve(original.clone(), "audio/flac", Serves::Fails { at: at as usize, times: 1, status: 502 });
    let mut ranged = open(&server).unwrap();
    ranged.seek(SeekFrom::Start(at)).unwrap();
    let mut some = [0u8; 100];
    ranged.read_exact(&mut some).unwrap();
    assert_eq!(&some[..], &original[at as usize..at as usize + 100]);
    assert_eq!(asked_at(&server, at), 2);
}

#[test]
fn a_dropped_connection_is_asked_again_and_a_timeout_or_an_unknown_name_is_not() {
    // A timeout already waited its full time: asking again would hold the
    // player three times as long.
    assert!(!Failed::of(&ureq::Error::Timeout(ureq::Timeout::Global)).again);
    assert!(Failed::of(&ureq::Error::ConnectionFailed).again);
    assert!(!Failed::of(&ureq::Error::HostNotFound).again);
}

#[test]
fn a_window_that_keeps_failing_ends_the_read_after_two_retries() {
    let original = file(2 * WINDOW as usize);
    let server = serve(original, "audio/flac", Serves::Fails { at: FIRST as usize, times: usize::MAX, status: 503 });
    let mut ranged = open(&server).unwrap();
    let error = ranged.read_to_end(&mut Vec::new()).unwrap_err();
    assert!(error.to_string().contains("503"), "{error}");
    assert_eq!(asked_at(&server, FIRST), 3);
}

#[test]
fn a_refused_window_is_not_asked_again() {
    let original = file(2 * WINDOW as usize);
    let server = serve(original, "audio/flac", Serves::Fails { at: FIRST as usize, times: usize::MAX, status: 403 });
    let mut ranged = open(&server).unwrap();
    assert!(ranged.read_to_end(&mut Vec::new()).is_err());
    assert_eq!(asked_at(&server, FIRST), 1);
}

#[test]
fn a_seek_asks_only_for_the_window_it_lands_in() {
    let original = file(3 * WINDOW as usize);
    let server = serve(original.clone(), "audio/flac", Serves::Ranges);
    let mut ranged = open(&server).unwrap();

    let at = 2 * WINDOW + 1000;
    assert_eq!(ranged.seek(SeekFrom::Start(at)).unwrap(), at);
    let mut some = [0u8; 100];
    ranged.read_exact(&mut some).unwrap();
    assert_eq!(&some[..], &original[at as usize..at as usize + 100]);
    assert!(server.asked.lock().unwrap().iter().any(|r| r.starts_with(&format!("{at}-"))), "{:?}", server.asked.lock().unwrap());

    assert_eq!(ranged.seek(SeekFrom::End(-10)).unwrap(), original.len() as u64 - 10);
    let mut tail = Vec::new();
    ranged.read_to_end(&mut tail).unwrap();
    assert_eq!(tail, original[original.len() - 10..]);
}

#[test]
fn a_server_without_ranges_is_read_whole_once() {
    let original = file(WINDOW as usize + 500);
    let server = serve(original.clone(), "audio/mpeg", Serves::Whole);
    let mut ranged = open(&server).unwrap();
    let mut read = Vec::new();
    ranged.read_to_end(&mut read).unwrap();
    ranged.seek(SeekFrom::Start(10)).unwrap();
    let mut again = [0u8; 10];
    ranged.read_exact(&mut again).unwrap();
    assert!(read == original);
    assert_eq!(&again[..], &original[10..20]);
    assert_eq!(server.requests.load(Ordering::Relaxed), 1, "held whole: nothing is asked twice");
}

#[test]
fn a_message_in_place_of_the_file_is_refused_before_it_reaches_a_decoder() {
    for (body, kind) in [
        (&br#"{"subsonic-response":{"status":"failed","error":{"code":70}}}"#[..], "audio/flac"),
        (&b"<?xml version=\"1.0\"?><subsonic-response status=\"failed\"/>"[..], "audio/mpeg"),
        (&b"not found"[..], "text/plain"),
        (&br#"{"error":1}"#[..], "application/json"),
    ] {
        let server = serve(body.to_vec(), kind, Serves::Whole);
        assert!(matches!(open(&server), Err(RangedError::NotAudio(_))), "{kind}");
    }
}

#[test]
fn a_conversion_on_the_fly_is_refused() {
    let server = serve(Vec::new(), "audio/mpeg", Serves::Chunked);
    let Err(RangedError::NotAudio(why)) = open(&server) else { panic!("a stream without a length is not the file") };
    assert!(why.contains("convert"), "{why}");
}

#[test]
fn the_decoder_is_told_it_can_seek_and_how_long_the_file_is() {
    use symphonia::core::io::MediaSource;
    let server = serve(file(1000), "audio/flac", Serves::Ranges);
    let ranged = open(&server).unwrap();
    assert!(ranged.is_seekable());
    assert_eq!(ranged.byte_len(), Some(1000));
}

#[test]
fn a_window_the_program_holds_back_is_never_sent_nor_asked_again_and_says_why() {
    crate::network::test_gate::install();
    let original = file(2 * FIRST as usize);
    let server = serve(original.clone(), "audio/flac", Serves::Ranges);
    let url = server.url.replace("/rest/stream.view", "/gated/stream.view");
    let mut ranged = Ranged::open(RangedRequest { url, headers: Vec::new() }).expect("the first window goes");

    let (mut read, mut chunk) = (Vec::new(), vec![0; 64 * 1024]);
    let failed = loop {
        match ranged.read(&mut chunk) {
            Ok(0) => panic!("the second window was read"),
            Ok(n) => read.extend_from_slice(&chunk[..n]),
            Err(failed) => break failed,
        }
    };

    assert_eq!(failed.to_string(), "another network", "the gate's words reach the track's error");
    assert!(read == original[..FIRST as usize], "the first window was read, and nothing after it");
    assert_eq!(server.requests.load(Ordering::Relaxed), 1, "only the first window reached the server: {:?}", server.asked.lock().unwrap());
    assert_eq!(crate::network::test_gate::ASKED.load(Ordering::SeqCst), 2, "the window held back was not asked again");
}

#[test]
fn a_window_held_back_until_the_server_answers_is_asked_again_and_plays() {
    crate::network::test_gate::install();
    let original = file(2 * FIRST as usize);
    let server = serve(original.clone(), "audio/flac", Serves::Ranges);
    let url = server.url.replace("/rest/stream.view", "/waking/stream.view");
    let mut ranged = Ranged::open(RangedRequest { url, headers: Vec::new() }).expect("the first window goes");
    let mut read = Vec::new();
    ranged.read_to_end(&mut read).expect("the window after it goes once the server answers");
    assert!(read == original, "the whole file, in order");
    assert_eq!(server.requests.load(Ordering::Relaxed), 2, "each window reached the server once: {:?}", server.asked.lock().unwrap());
    assert_eq!(crate::network::test_gate::WAKING.load(Ordering::SeqCst), 3, "the window held back was asked again once");
}
