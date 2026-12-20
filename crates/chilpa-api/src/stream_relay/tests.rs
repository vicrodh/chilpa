use super::*;
use base64::Engine as _;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;

/// The address the fake plugin resolved; it knows no other.
const SERVED: &str = "http://127.0.0.1:9/served";
const PLUGIN: &str = "app.example.source";

/// A stream several reads long, its length no multiple of one.
fn stream() -> Arc<Vec<u8>> {
    Arc::new(
        (0..3 * CHUNK + 12_345)
            .map(|index| (index % 251) as u8)
            .collect(),
    )
}

type Reads = Arc<Mutex<Vec<(u64, u64)>>>;

/// A reader from a closure, its signature the relay's.
fn reading(
    read: impl Fn(&str, &str, u64, u64) -> Result<Chunk, Refused> + Send + Sync + 'static,
) -> Reader {
    Arc::new(read)
}

/// A plugin that serves `bytes` at [`SERVED`] as WAV, and keeps every read.
fn plugin(bytes: Arc<Vec<u8>>, reads: Reads) -> Reader {
    reading(move |_, url, offset, length| {
        reads.lock().unwrap().push((offset, length));
        if url != SERVED {
            return Err(Refused::Status(404));
        }
        let total = bytes.len() as u64;
        let (from, to) = (
            offset.min(total) as usize,
            offset.saturating_add(length).min(total) as usize,
        );
        Ok(Chunk {
            total,
            data: bytes[from..to].to_vec(),
            kind: Some("audio/wav".into()),
        })
    })
}

/// What `answer` writes for a request at the one known address.
fn answered(method: &str, range: Option<&str>, read: &Reader) -> (String, Vec<u8>) {
    let request = Request {
        whole: true,
        method: method.into(),
        path: "/token".into(),
        range: range.map(str::to_string),
    };
    let mut out = Vec::new();
    answer(
        &request,
        |token| (token == "token").then(|| (PLUGIN.to_string(), SERVED.to_string())),
        &**read,
        &mut out,
    );
    split(out)
}

/// The head of an answer and its body.
fn split(out: Vec<u8>) -> (String, Vec<u8>) {
    match out.windows(4).position(|window| window == b"\r\n\r\n") {
        Some(at) => (
            String::from_utf8(out[..at].to_vec()).unwrap(),
            out[at + 4..].to_vec(),
        ),
        None => (String::from_utf8(out).unwrap(), Vec::new()),
    }
}

/// One request over the network, and everything that came back.
fn fetched(port: u16, path: &str, range: Option<&str>) -> (String, Vec<u8>) {
    let Ok(mut connection) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)) else {
        return (String::new(), Vec::new());
    };
    connection
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let range = range
        .map(|range| format!("Range: {range}\r\n"))
        .unwrap_or_default();
    let _ = write!(
        connection,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{range}Accept-Encoding: identity\r\n\r\n"
    );
    let mut out = Vec::new();
    let _ = connection.read_to_end(&mut out);
    split(out)
}

fn port_and_path(address: &str) -> (u16, String) {
    let parsed = url::Url::parse(address).unwrap();
    (parsed.port().unwrap(), parsed.path().to_string())
}

#[test]
fn a_range_is_answered_as_the_plugins_own_server_answers_it() {
    let bytes = stream();
    let total = bytes.len() as u64;
    let read = plugin(bytes.clone(), Reads::default());

    let (head, body) = answered("GET", Some("bytes=0-524287"), &read);
    assert!(
        head.starts_with("HTTP/1.1 206 Partial Content\r\n"),
        "{head}"
    );
    for line in [
        "Content-Type: audio/wav".to_string(),
        "Content-Length: 524288".into(),
        "Accept-Ranges: bytes".into(),
        format!("Content-Range: bytes 0-524287/{total}"),
    ] {
        assert!(head.contains(&line), "{line} in {head}");
    }
    assert_eq!(body, bytes[..524_288]);

    let (head, body) = answered("GET", Some("bytes=100-"), &read);
    assert!(
        head.contains(&format!("Content-Range: bytes 100-{}/{total}", total - 1)),
        "{head}"
    );
    assert_eq!(body, bytes[100..], "an open range runs to the end");

    let (head, body) = answered(
        "GET",
        Some(&format!("bytes={}-{}", total - 10, total + 500)),
        &read,
    );
    assert!(
        head.contains(&format!(
            "Content-Range: bytes {}-{}/{total}",
            total - 10,
            total - 1
        )),
        "{head}"
    );
    assert_eq!(
        body,
        bytes[bytes.len() - 10..],
        "a range past the end is cut to it"
    );

    let (head, body) = answered("GET", None, &read);
    assert!(
        head.starts_with("HTTP/1.1 200 OK\r\n")
            && head.contains(&format!("Content-Length: {total}")),
        "{head}"
    );
    assert!(!head.contains("Content-Range"), "{head}");
    assert_eq!(body, *bytes);
}

#[test]
fn a_head_request_reads_only_the_length() {
    let reads = Reads::default();
    let read = plugin(stream(), reads.clone());
    let (head, body) = answered("HEAD", Some("bytes=0-1"), &read);
    assert!(
        head.starts_with("HTTP/1.1 206") && head.contains("Content-Length: 2"),
        "{head}"
    );
    assert!(body.is_empty());
    assert_eq!(*reads.lock().unwrap(), [(0, 0)]);
}

#[test]
fn a_range_the_stream_cannot_satisfy_is_416() {
    let total = stream().len() as u64;
    for range in [
        format!("bytes={total}-"),
        format!("bytes={}-{}", total + 5, total + 9),
        "bytes=-500".into(),
        "bytes=9-3".into(),
        "items=0-1".into(),
        "bytes=x-1".into(),
        "bytes=5".into(),
    ] {
        let reads = Reads::default();
        let (head, body) = answered("GET", Some(&range), &plugin(stream(), reads.clone()));
        assert_eq!(
            head, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close",
            "{range}"
        );
        assert!(body.is_empty());
        // Only a range that could be inside the stream needs its length.
        assert!(reads.lock().unwrap().len() <= 1, "{range}");
    }
    let reads = Reads::default();
    answered("GET", Some("bytes=-500"), &plugin(stream(), reads.clone()));
    assert!(
        reads.lock().unwrap().is_empty(),
        "a range that is not one asks the plugin nothing"
    );
}

#[test]
fn a_long_range_is_read_a_chunk_at_a_time_in_order() {
    let bytes = stream();
    let reads = Reads::default();
    let last = 3 * CHUNK + 99;
    let (head, body) = answered(
        "GET",
        Some(&format!("bytes=0-{last}")),
        &plugin(bytes.clone(), reads.clone()),
    );
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(body, bytes[..=last as usize]);
    assert_eq!(
        *reads.lock().unwrap(),
        [
            (0, CHUNK),
            (CHUNK, CHUNK),
            (2 * CHUNK, CHUNK),
            (3 * CHUNK, 100)
        ]
    );
}

#[test]
fn only_a_known_address_and_a_read_are_answered() {
    let reads = Reads::default();
    let read = plugin(stream(), reads.clone());
    let mut out = Vec::new();
    let request = Request {
        whole: true,
        method: "GET".into(),
        path: "/other".into(),
        range: None,
    };
    answer(&request, |_| None, &*read, &mut out);
    assert_eq!(
        split(out).0,
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close"
    );
    assert_eq!(
        answered("POST", None, &read).0,
        "HTTP/1.1 501 Not Implemented\r\nContent-Length: 0\r\nConnection: close"
    );
    let mut out = Vec::new();
    let broken = Request {
        whole: false,
        method: String::new(),
        path: String::new(),
        range: None,
    };
    answer(
        &broken,
        |_| panic!("a broken request names nothing"),
        &*read,
        &mut out,
    );
    assert_eq!(
        split(out).0,
        "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close"
    );
    assert!(reads.lock().unwrap().is_empty(), "the plugin was not asked");
}

#[test]
fn the_plugins_status_reaches_the_player_and_a_failed_read_answers_nothing_more() {
    let gone = reading(|_, _, _, _| Err(Refused::Status(404)));
    assert_eq!(
        answered("GET", Some("bytes=0-9"), &gone).0,
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close"
    );
    let failed = reading(|_, _, _, _| Err(Refused::Failed));
    assert_eq!(
        answered("GET", Some("bytes=0-9"), &failed),
        (String::new(), Vec::new()),
        "as a server whose read failed"
    );
    let short = reading(|_, _, offset, length| {
        Ok(Chunk {
            total: 100,
            data: vec![0; length.saturating_sub(1).min(100 - offset) as usize],
            kind: None,
        })
    });
    assert_eq!(
        answered("GET", Some("bytes=0-9"), &short),
        (String::new(), Vec::new()),
        "fewer bytes than asked are not passed off as the range"
    );
    // The second read fails: the answer ends short, as the plugin's server's does.
    let bytes = stream();
    let first_only = {
        let bytes = bytes.clone();
        reading(move |_, _, offset, length| {
            if offset > 0 {
                return Err(Refused::Failed);
            }
            Ok(Chunk {
                total: bytes.len() as u64,
                data: bytes[..length as usize].to_vec(),
                kind: None,
            })
        })
    };
    let (head, body) = answered(
        "GET",
        Some(&format!("bytes=0-{}", 2 * CHUNK - 1)),
        &first_only,
    );
    assert!(
        head.contains(&format!("Content-Length: {}", 2 * CHUNK))
            && head.contains("Content-Type: application/octet-stream"),
        "{head}"
    );
    assert_eq!(body.len() as u64, CHUNK);
}

#[test]
fn a_reply_is_read_with_its_limits() {
    let read = |reply: Result<Value, NativeError>| chunk(reply, 4);
    let found = read(Ok(
        json!({"total": 10, "data": STANDARD.encode([1u8, 2, 3]), "type": "audio/wav"}),
    ))
    .unwrap();
    assert_eq!(
        (found.total, found.data, found.kind.as_deref()),
        (10, vec![1, 2, 3], Some("audio/wav"))
    );
    assert_eq!(
        read(Ok(json!({"total": 10, "data": STANDARD.encode([0u8; 5])}))).unwrap_err(),
        Refused::Failed,
        "more than asked"
    );
    assert_eq!(
        read(Ok(json!({"total": 10, "data": "not base64!"}))).unwrap_err(),
        Refused::Failed
    );
    assert_eq!(
        read(Ok(json!({"data": ""}))).unwrap_err(),
        Refused::Failed,
        "no length"
    );
    assert_eq!(
        read(Ok(
            json!({"total": 10, "data": "", "type": "audio/wav\r\nX: y"})
        ))
        .unwrap()
        .kind,
        None,
        "no header goes through the type"
    );
    let error = |data: Option<Value>| NativeError::Rpc {
        code: -32000,
        message: "gone".into(),
        data,
    };
    assert_eq!(
        read(Err(error(Some(json!({"status": 404}))))).unwrap_err(),
        Refused::Status(404)
    );
    assert_eq!(
        read(Err(error(Some(json!({"status": 200}))))).unwrap_err(),
        Refused::Failed,
        "only an error status"
    );
    assert_eq!(read(Err(error(None))).unwrap_err(), Refused::Failed);
    assert_eq!(
        read(Err(NativeError::Timeout)).unwrap_err(),
        Refused::Failed
    );
}

/// The engine's own reader, through the relay, reads what the plugin serves.
#[test]
fn the_engines_reader_reads_a_relayed_stream_byte_for_byte() {
    let bytes = stream();
    let reads = Reads::default();
    let relay = Relay::default();
    let address = relay
        .address(PLUGIN, SERVED, || plugin(bytes.clone(), reads.clone()))
        .unwrap();
    assert!(
        address.starts_with("http://127.0.0.1:") && !address.contains("served"),
        "{address}"
    );
    let mut track = chilpa_stream::Ranged::open(chilpa_stream::RangedRequest {
        url: address,
        headers: Vec::new(),
    })
    .unwrap();
    assert_eq!(track.len(), bytes.len() as u64);
    let mut read = Vec::new();
    track.read_to_end(&mut read).unwrap();
    assert!(read == *bytes, "the same bytes");
    track.seek(SeekFrom::Start(2 * CHUNK + 7)).unwrap();
    let mut piece = vec![0; 4096];
    track.read_exact(&mut piece).unwrap();
    assert_eq!(
        piece,
        bytes[(2 * CHUNK + 7) as usize..(2 * CHUNK + 7) as usize + 4096]
    );
    assert!(reads
        .lock()
        .unwrap()
        .iter()
        .all(|(_, length)| *length <= CHUNK));
    relay.forget(PLUGIN);
}

#[test]
fn an_address_names_one_track_and_any_other_path_is_refused() {
    let reads = Reads::default();
    let relay = Relay::default();
    let address = relay
        .address(PLUGIN, SERVED, || plugin(stream(), reads.clone()))
        .unwrap();
    let (port, path) = port_and_path(&address);
    for other in [
        "/".to_string(),
        "/served".into(),
        format!("{path}x"),
        path[..path.len() - 1].to_string(),
    ] {
        assert!(
            fetched(port, &other, Some("bytes=0-9"))
                .0
                .starts_with("HTTP/1.1 404 Not Found\r\n"),
            "{other}"
        );
    }
    assert!(reads.lock().unwrap().is_empty(), "the plugin was not asked");
    let (head, body) = fetched(port, &path, Some("bytes=0-9"));
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(body, stream()[..10]);
    relay.forget(PLUGIN);
}

#[test]
fn addresses_are_kept_in_a_bounded_number_for_a_bounded_time() {
    let ticket = |token: &str, at: Instant| Ticket {
        token: token.into(),
        plugin: PLUGIN.into(),
        url: SERVED.into(),
        used: at,
    };
    let start = Instant::now();
    let mut tickets = Tickets::default();
    for index in 0..=TICKETS {
        tickets.insert(ticket(&index.to_string(), start), start);
    }
    assert_eq!(tickets.entries.len(), TICKETS);
    assert_eq!(tickets.find("0", start), None, "the oldest went");
    assert!(tickets.find("1", start).is_some());

    let mut tickets = Tickets::default();
    tickets.insert(ticket("kept", start), start);
    tickets.insert(ticket("idle", start), start);
    let later = start + TICKET_IDLE - Duration::from_secs(1);
    assert!(tickets.find("kept", later).is_some(), "a read keeps it");
    let much_later = later + TICKET_IDLE;
    assert!(
        tickets.find("kept", much_later).is_some(),
        "from its last read"
    );
    assert_eq!(
        tickets.find("idle", much_later),
        None,
        "an address unread for an hour is gone"
    );
    assert_eq!(tickets.entries.len(), 1);
}

#[test]
fn connections_past_the_bound_wait_their_turn() {
    let (entered, entries) = mpsc::channel::<()>();
    let entered = Mutex::new(entered);
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let (inside, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let read = {
        let (gate, inside, most) = (gate.clone(), inside.clone(), most.clone());
        reading(move |_, _, _, length| {
            let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            entered.lock().unwrap().send(()).unwrap();
            let (open, opened) = &*gate;
            let mut open = open.lock().unwrap();
            while !*open {
                open = opened.wait(open).unwrap();
            }
            inside.fetch_sub(1, Ordering::SeqCst);
            Ok(Chunk {
                total: 100,
                data: vec![7; length as usize],
                kind: None,
            })
        })
    };
    let relay = Relay::default();
    let address = relay.address(PLUGIN, SERVED, || read).unwrap();
    let (port, path) = port_and_path(&address);
    let players: Vec<_> = (0..CONNECTIONS + 2)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || fetched(port, &path, Some("bytes=0-9")))
        })
        .collect();
    for _ in 0..CONNECTIONS {
        entries
            .recv_timeout(Duration::from_secs(5))
            .expect("a connection inside the bound is served");
    }
    assert!(
        entries.recv_timeout(Duration::from_millis(300)).is_err(),
        "one past the bound waits"
    );
    {
        let (open, opened) = &*gate;
        *open.lock().unwrap() = true;
        opened.notify_all();
    }
    for player in players {
        let (head, body) = player.join().unwrap();
        assert!(head.starts_with("HTTP/1.1 206"), "{head}");
        assert_eq!(body, vec![7; 10]);
    }
    assert_eq!(most.load(Ordering::SeqCst), CONNECTIONS);
    relay.forget(PLUGIN);
}

#[test]
fn the_listener_closes_with_the_last_plugin_it_serves() {
    let relay = Relay::default();
    let first = relay
        .address(PLUGIN, SERVED, || plugin(stream(), Reads::default()))
        .unwrap();
    let other = relay
        .address("app.example.other", SERVED, || {
            unreachable!("one listener serves both")
        })
        .unwrap();
    let (port, path) = port_and_path(&other);
    relay.forget(PLUGIN);
    assert_eq!(
        fetched(port, &port_and_path(&first).1, Some("bytes=0-9")).0,
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close",
        "a stopped plugin's address is gone"
    );
    assert!(
        fetched(port, &path, Some("bytes=0-9"))
            .0
            .starts_with("HTTP/1.1 206"),
        "the other plugin's still plays"
    );
    relay.forget("app.example.other");
    assert!(relay.running.lock().unwrap().is_none());
    assert_eq!(
        fetched(port, &path, Some("bytes=0-9")),
        (String::new(), Vec::new()),
        "nothing answers there"
    );
    let again = relay
        .address(PLUGIN, SERVED, || plugin(stream(), Reads::default()))
        .unwrap();
    let (port, path) = port_and_path(&again);
    assert!(
        fetched(port, &path, Some("bytes=0-9"))
            .0
            .starts_with("HTTP/1.1 206"),
        "the next relayed track opens it again"
    );
    relay.forget(PLUGIN);
}

#[test]
fn an_address_goes_through_the_relay_only_where_the_engine_cannot_reach_it() {
    let loopback = "http://127.0.0.1:5001/ticket";
    assert_eq!(
        route(loopback, true, None, false),
        Route::Direct,
        "the engine reaches the plugin's port"
    );
    assert_eq!(
        route("https://cdn.example.org/a.flac", false, None, false),
        Route::Direct
    );
    assert_eq!(
        route("http://127.0.0.1:5000/audio/t", false, Some(5000), false),
        Route::Direct,
        "the companion runs outside the sandbox"
    );
    assert_eq!(route(loopback, false, Some(5000), true), Route::Relayed);
    assert_eq!(
        route(loopback, false, Some(5000), false),
        Route::Unreachable
    );
    for other in [
        "http://localhost:5001/t",
        "http://LOCALHOST.:5001/t",
        "http://[::1]:5001/t",
        "http://127.0.0.2:5001/t",
    ] {
        assert_eq!(route(other, false, None, true), Route::Relayed, "{other}");
    }
    assert_eq!(
        route("http://192.168.1.20:5001/t", false, None, false),
        Route::Direct,
        "a server on the network is not the plugin's"
    );
}

/// A sandbox that keeps its plugins off the loopback, and starts none here.
#[cfg(any(target_os = "linux", target_os = "macos"))]
struct OffLoopback(bool);

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl chilpa_bwrap::NativeLauncher for OffLoopback {
    fn availability(&self) -> Result<(), chilpa_bwrap::Unavailable> {
        Ok(())
    }

    fn launch(
        &self,
        _: &chilpa_bwrap::NativePaths,
        _: &str,
        _: usize,
        _: bool,
        _: chilpa_bwrap::Notice,
    ) -> Result<chilpa_bwrap::LaunchedNative, chilpa_plugin::bridge::BridgeError> {
        panic!("nothing is started")
    }

    fn reaches_loopback(&self) -> bool {
        !self.0
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn source(off_loopback: bool, capabilities: Value) -> Arc<Natives> {
    let natives = Arc::new(Natives::default());
    crate::natives::tests::with_launcher(&natives, Arc::new(OffLoopback(off_loopback)));
    let manifest: chilpa_plugin::Manifest = serde_json::from_value(
        json!({"id": "test.source", "name": "Fixture", "version": "1.0.0",
        "api_version": 1, "kind": "source", "runtime": "process"}),
    )
    .unwrap();
    crate::natives::tests::remember_source(&natives, manifest, capabilities);
    natives
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_plugin_without_stream_read_off_the_loopback_fails_at_once_and_says_why() {
    let natives = source(true, json!({}));
    let started = Instant::now();
    let refused = playable(&natives, "test.source", "http://127.0.0.1:41234/ticket").unwrap_err();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(refused, chilpa_i18n::t("this plugin serves the track from inside its sandbox, where Chilpa cannot read it on this system: update the plugin, or choose a quality in its settings that it does not serve that way"));
    assert!(
        natives.relay.running.lock().unwrap().is_none(),
        "nothing listens for it"
    );
    let direct = "https://cdn.example.org/a.flac";
    assert_eq!(
        playable(&natives, "test.source", direct).unwrap(),
        direct,
        "a quality served from the network still plays"
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_plugin_with_stream_read_off_the_loopback_is_relayed() {
    let natives = source(true, json!({"stream_read": 1}));
    let relayed = playable(&natives, "test.source", "http://127.0.0.1:41234/ticket").unwrap();
    assert!(
        relayed.starts_with("http://127.0.0.1:") && !relayed.contains("41234/ticket"),
        "{relayed}"
    );
    natives.stop("test.source");
    assert!(
        natives.relay.running.lock().unwrap().is_none(),
        "the listener closed with the plugin"
    );
}

#[test]
fn a_stream_of_the_channel_is_relayed_on_any_system_and_only_with_stream_read() {
    let served = "stream:track/42?quality=27";
    for (reaches_loopback, companion) in [(true, None), (false, None), (false, Some(5000))] {
        assert_eq!(route(served, reaches_loopback, companion, true), Route::Relayed);
        assert_eq!(
            route(served, reaches_loopback, companion, false),
            Route::Unanswered(ChannelFault::NoStreamRead),
            "a plugin that does not read streams cannot serve one"
        );
    }
    let long = format!("stream:{}", "a".repeat(1025));
    for (unusable, fault) in [
        ("stream:", ChannelFault::EmptyId),
        ("stream:a\nb", ChannelFault::ControlCharacter),
        ("stream:\u{7f}", ChannelFault::ControlCharacter),
        (long.as_str(), ChannelFault::LongId),
    ] {
        assert!(!through_channel(unusable), "{unusable:?}");
        assert_eq!(route(unusable, true, None, true), Route::Unanswered(fault), "{unusable:?}");
    }
    assert_eq!(
        route("stream:", true, None, false),
        Route::Unanswered(ChannelFault::NoStreamRead),
        "the missing capability is named before the id"
    );
    let reasons = [ChannelFault::NoStreamRead, ChannelFault::EmptyId, ChannelFault::LongId, ChannelFault::ControlCharacter]
        .map(ChannelFault::reason);
    assert_eq!(reasons, ["no-stream-read", "empty-id", "id-too-long", "control-character-in-id"]);
    assert!(through_channel(&format!("stream:{}", "a".repeat(1024))));
    assert!(!through_channel("http://127.0.0.1:9/stream:x"));
    assert!(!through_channel("streams:x"));
}

/// The engine's own reader reads a stream the plugin serves through its
/// channel alone, and the plugin is asked for it by the id it gave.
#[test]
fn the_engines_reader_reads_a_stream_of_the_channel_byte_for_byte() {
    const ID: &str = "stream:cmaf/7?segment=all";
    let bytes = stream();
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let relay = Relay::default();
    let address = {
        let (bytes, asked) = (bytes.clone(), asked.clone());
        relay
            .address(PLUGIN, ID, move || {
                reading(move |plugin, url, offset, length| {
                    asked.lock().unwrap().push(format!("{plugin} {url}"));
                    let total = bytes.len() as u64;
                    let (from, to) = (
                        offset.min(total) as usize,
                        offset.saturating_add(length).min(total) as usize,
                    );
                    Ok(Chunk { total, data: bytes[from..to].to_vec(), kind: Some("audio/flac".into()) })
                })
            })
            .unwrap()
    };
    assert!(address.starts_with("http://127.0.0.1:") && !address.contains("cmaf"), "{address}");
    let mut track = chilpa_stream::Ranged::open(chilpa_stream::RangedRequest { url: address, headers: Vec::new() }).unwrap();
    assert_eq!(track.len(), bytes.len() as u64);
    // A seek past what was read, then back: each is read where it lands.
    track.seek(SeekFrom::Start(3 * CHUNK)).unwrap();
    let mut piece = vec![0; 4096];
    track.read_exact(&mut piece).unwrap();
    assert_eq!(piece, bytes[(3 * CHUNK) as usize..(3 * CHUNK) as usize + 4096]);
    track.seek(SeekFrom::Start(0)).unwrap();
    let mut read = Vec::new();
    track.read_to_end(&mut read).unwrap();
    assert!(read == *bytes, "the same bytes");
    let asked = asked.lock().unwrap();
    assert!(!asked.is_empty());
    assert!(asked.iter().all(|asked| asked == &format!("{PLUGIN} {ID}")), "{asked:?}");
    relay.forget(PLUGIN);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn where_the_engine_reaches_the_loopback_a_stream_of_the_channel_is_still_relayed() {
    let natives = source(false, json!({"stream_read": 1}));
    let relayed = playable(&natives, "test.source", "stream:t1").unwrap();
    assert!(relayed.starts_with("http://127.0.0.1:") && !relayed.contains("t1"), "{relayed}");
    natives.stop("test.source");
    assert!(natives.relay.running.lock().unwrap().is_none());
    let without = source(false, json!({}));
    assert_eq!(
        playable(&without, "test.source", "stream:t1").unwrap_err(),
        chilpa_i18n::t("the source gave no address to play")
    );
    assert!(without.relay.running.lock().unwrap().is_none(), "nothing listens for it");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn where_the_engine_reaches_the_loopback_an_address_is_handed_over_as_it_came() {
    let loopback = "http://127.0.0.1:41234/ticket";
    for capabilities in [json!({}), json!({"stream_read": 1})] {
        let natives = source(false, capabilities);
        assert_eq!(
            playable(&natives, "test.source", loopback).unwrap(),
            loopback
        );
        assert!(natives.relay.running.lock().unwrap().is_none());
    }
}

#[test]
fn a_request_sent_a_byte_at_a_time_ends_at_its_deadline() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = std::thread::spawn(move || {
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        // Each byte comes well inside any per-read timeout, never a whole line.
        for _ in 0..40 {
            if client.write_all(b"G").is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let (stream, _) = listener.accept().unwrap();
    let started = Instant::now();
    let deadline = started + Duration::from_millis(300);
    let request = read_request(&mut BufReader::new(Until { stream, deadline }));
    assert!(request.is_none(), "no request came whole");
    assert!(started.elapsed() < Duration::from_millis(1_000), "it ended at its deadline: {:?}", started.elapsed());
    client.join().unwrap();
}
