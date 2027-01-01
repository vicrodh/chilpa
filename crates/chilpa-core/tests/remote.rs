//! A track on a server plays through the queue like a file (ADR-017).
//!
//! The server here is a socket on this machine that answers `Range`, and the
//! opener is a fake of the facade's: it says where each track is and what it
//! is called. Nothing leaves the machine.

use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::negotiate::DeviceCaps;
use chilpa_audio::sink::{AudioSink, SinkError};
use chilpa_core::player::{Player, PlayerEvent};
use chilpa_core::remote::{Described, Located, RemoteOpener};
use chilpa_models::{RemoteEntry, SourceId};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

struct NullSink {
    stream: StreamFormat,
    written: Arc<AtomicU64>,
}

impl AudioSink for NullSink {
    fn format(&self) -> StreamFormat {
        self.stream
    }
    fn write(&mut self, frames: &[u8]) -> Result<usize, SinkError> {
        let n = frames.len() / self.stream.frame_bytes();
        self.written.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
    fn close(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

fn wav(frames: u32) -> Vec<u8> {
    let data = frames * 4;
    let mut f = Vec::new();
    f.extend_from_slice(b"RIFF");
    f.extend_from_slice(&(36 + data).to_le_bytes());
    f.extend_from_slice(b"WAVEfmt ");
    f.extend_from_slice(&16u32.to_le_bytes());
    f.extend_from_slice(&1u16.to_le_bytes());
    f.extend_from_slice(&2u16.to_le_bytes());
    f.extend_from_slice(&44_100u32.to_le_bytes());
    f.extend_from_slice(&176_400u32.to_le_bytes());
    f.extend_from_slice(&4u16.to_le_bytes());
    f.extend_from_slice(&16u16.to_le_bytes());
    f.extend_from_slice(b"data");
    f.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        let v = (i % 1000) as i16;
        f.extend_from_slice(&v.to_le_bytes());
        f.extend_from_slice(&(-v).to_le_bytes());
    }
    f
}

/// Serves one file with `Range`, and counts the requests that carried the
/// header the opener asked for.
fn serve(file: Vec<u8>) -> (String, Arc<AtomicU64>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}/audio/file", listener.local_addr().unwrap().port());
    let authorized = Arc::new(AtomicU64::new(0));
    let seen = Arc::clone(&authorized);
    std::thread::spawn(move || {
        for peer in listener.incoming() {
            let Ok(mut peer) = peer else { break };
            let mut reader = BufReader::new(peer.try_clone().unwrap());
            let mut range = (0usize, file.len() - 1);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" { break; }
                let lower = line.to_ascii_lowercase();
                if lower.starts_with("x-token: letmein") {
                    seen.fetch_add(1, Ordering::Relaxed);
                }
                if let Some(v) = lower.strip_prefix("range: bytes=") {
                    let (a, b) = v.trim().split_once('-').unwrap();
                    range = (a.parse().unwrap(), b.parse::<usize>().unwrap().min(file.len() - 1));
                }
            }
            let (a, b) = range;
            let mut reply = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                file.len(), b + 1 - a
            ).into_bytes();
            reply.extend_from_slice(&file[a..=b]);
            let _ = peer.write_all(&reply);
        }
    });
    (url, authorized)
}

struct Fake {
    url: String,
    local: tempfile::NamedTempFile,
    failed: Mutex<Vec<String>>,
    located: Mutex<Vec<String>>,
}

impl RemoteOpener for Fake {
    fn locate(&self, entry: &RemoteEntry) -> Result<Located, String> {
        self.located.lock().unwrap().push(entry.external_id.clone());
        if entry.external_id == "gone" {
            return Err("the server does not answer".into());
        }
        // Busy the first time it is asked for, as a source still preparing
        // the track before it.
        if entry.external_id.starts_with("busy-once-")
            && self.located.lock().unwrap().iter().filter(|id| **id == entry.external_id).count() == 1 {
            return Err("the server took too long to answer".into());
        }
        // The same, and slow to answer when asked again.
        if entry.external_id.starts_with("slow-once-") {
            if self.located.lock().unwrap().iter().filter(|id| **id == entry.external_id).count() == 1 {
                return Err("the server took too long to answer".into());
            }
            std::thread::sleep(Duration::from_secs(3));
        }
        // Nothing listens on port 1: the server went away after the queue
        // was built.
        let url = if entry.external_id == "closed" { "http://127.0.0.1:1/audio/file".to_string() } else { self.url.clone() };
        Ok(Located {
            normalization: None,
            playback: entry.external_id.starts_with("events-").then(|| Arc::new(Recorded(entry.external_id.clone())) as Arc<dyn chilpa_core::playback_events::Observer>),
            media: if entry.external_id.starts_with("offline-") {
                chilpa_core::remote::Media::File {file:self.local.reopen().map_err(|error| error.to_string())?,lease:Arc::new(())}
            } else {chilpa_core::remote::Media::Remote(chilpa_core::RangedRequest { url, headers: vec![("X-Token".into(), "letmein".into())] })},
            extension: Some("wav".into()), mime: None,
            server: "Lab".into(),
        })
    }
    fn describe(&self, entry: &RemoteEntry) -> Described {
        Described {
            tags: chilpa_tags::Tags { title: Some(format!("Song {}", entry.external_id)), ..Default::default() },
            artwork: None,
            ..Default::default()
        }
    }
    fn failed(&self, entry: &RemoteEntry, why: &str) {
        self.failed.lock().unwrap().push(format!("{}: {why}", entry.external_id));
    }
}

fn fake() -> (&'static Fake, Arc<AtomicU64>) {
    static FAKE: OnceLock<(&'static Fake, Arc<AtomicU64>)> = OnceLock::new();
    let (fake, authorized) = FAKE.get_or_init(|| {
        let (url, authorized) = serve(wav(30_000));
        let mut local=tempfile::NamedTempFile::new().unwrap();
        let mut silent=wav(30_000);silent[44..].fill(0);local.write_all(&silent).unwrap();local.flush().unwrap();
        let fake: &'static Fake = Box::leak(Box::new(Fake { url, local, failed: Mutex::new(Vec::new()), located: Mutex::new(Vec::new()) }));
        struct Shared(&'static Fake);
        impl RemoteOpener for Shared {
            fn locate(&self, e: &RemoteEntry) -> Result<Located, String> { self.0.locate(e) }
            fn describe(&self, e: &RemoteEntry) -> Described { self.0.describe(e) }
            fn failed(&self, e: &RemoteEntry, why: &str) { self.0.failed(e, why) }
        }
        chilpa_core::remote::install(Arc::new(Shared(fake)));
        (fake, authorized)
    });
    (*fake, Arc::clone(authorized))
}

fn player(written: Arc<AtomicU64>) -> Player {
    Player::spawn(
        Box::new(|_| Ok(DeviceCaps { sample_rates: vec![44_100], formats: vec![SampleFormat::S16], channels: vec![2], probed: true })),
        Box::new(move |_, stream, _| Ok(Box::new(NullSink { stream, written: Arc::clone(&written) }) as Box<dyn AudioSink + Send>)),
    )
}

fn wait(p: &Player, done: impl Fn(&[PlayerEvent]) -> bool) -> Vec<PlayerEvent> {
    let limit = Instant::now() + Duration::from_secs(10);
    let mut all = Vec::new();
    while Instant::now() < limit {
        all.extend(p.poll());
        if done(&all) { break; }
        std::thread::sleep(Duration::from_millis(5));
    }
    all
}

fn entry(id: &str) -> PathBuf {
    PathBuf::from(RemoteEntry::new(SourceId::new("example-server", "one"), id).to_entry())
}

#[test]
fn a_remote_track_plays_whole_with_its_name_and_exact_length() {
    let (_, authorized) = fake();
    let written = Arc::new(AtomicU64::new(0));
    let p = player(Arc::clone(&written));

    p.play_all(&[entry("1"), entry("2")], "fake");
    let events = wait(&p, |e| e.iter().any(|x| matches!(x, PlayerEvent::Finished { .. } | PlayerEvent::Failed { .. })));

    let started: Vec<_> = events.iter().filter_map(|e| match e {
        PlayerEvent::Started { tags, total_frames, index, .. } => Some((tags.as_ref().and_then(|t| t.title.clone()), *total_frames, *index)),
        _ => None,
    }).collect();
    assert_eq!(started, vec![
        (Some("Song 1".into()), Some(30_000), 0),
        (Some("Song 2".into()), Some(30_000), 1),
    ], "each track named by the library and timed by the decoder");
    assert!(matches!(events.last(), Some(PlayerEvent::Finished { frames: 30_000 })));
    assert_eq!(written.load(Ordering::Relaxed), 60_000, "every frame of both, gapless");
    assert!(authorized.load(Ordering::Relaxed) >= 2, "the opener's header went with each request");
}

#[test]
fn a_remote_track_seeks() {
    fake();
    let written = Arc::new(AtomicU64::new(0));
    let p = player(Arc::clone(&written));
    p.play_all_from(&[entry("3")], "fake", Some(Duration::from_millis(500)));
    let events = wait(&p, |e| e.iter().any(|x| matches!(x, PlayerEvent::Finished { .. } | PlayerEvent::Failed { .. })));
    assert!(matches!(events.last(), Some(PlayerEvent::Finished { .. })), "{events:?}");
    assert_eq!(written.load(Ordering::Relaxed), 30_000 - 22_050, "it started half a second in");
}

#[test]
fn downloaded_files_keep_remote_names_exact_frames_seek_and_gapless_continuity() {
    fake();
    let written=Arc::new(AtomicU64::new(0));
    let player=player(written.clone());
    player.play_all(&[entry("offline-one"),entry("offline-two")],"fake");
    let events=wait(&player,|events| events.iter().any(|event| matches!(event,PlayerEvent::Finished {..}|PlayerEvent::Failed {..})));
    let started:Vec<_>=events.iter().filter_map(|event| match event {
        PlayerEvent::Started {tags,total_frames,index,..}=>Some((tags.as_ref().and_then(|tags| tags.title.clone()),*total_frames,*index)),_=>None,
    }).collect();
    assert_eq!(started,vec![(Some("Song offline-one".into()),Some(30_000),0),(Some("Song offline-two".into()),Some(30_000),1)]);
    assert!(matches!(events.last(),Some(PlayerEvent::Finished {..})),"{events:?}");
    assert_eq!(written.load(Ordering::Relaxed),60_000);
    written.store(0,Ordering::Relaxed);
    player.play_all_from(&[entry("offline-seek")],"fake",Some(Duration::from_millis(500)));
    let events=wait(&player,|events| events.iter().any(|event| matches!(event,PlayerEvent::Finished {..}|PlayerEvent::Failed {..})));
    assert!(matches!(events.last(),Some(PlayerEvent::Finished {..})),"{events:?}");
    assert_eq!(written.load(Ordering::Relaxed),30_000-22_050);
}

#[test]
fn a_track_whose_server_does_not_answer_is_passed_over() {
    let (fake, _) = fake();
    let written = Arc::new(AtomicU64::new(0));
    let p = player(Arc::clone(&written));
    p.play_all(&[entry("gone"), entry("4"), entry("gone")], "fake");
    let events = wait(&p, |e| e.iter().any(|x| matches!(x, PlayerEvent::Finished { .. } | PlayerEvent::Failed { .. })));
    let started: Vec<_> = events.iter().filter_map(|e| match e {
        PlayerEvent::Started { index, .. } => Some(*index),
        _ => None,
    }).collect();
    assert_eq!(started, vec![1], "the playable one plays, the others are passed over");
    assert!(matches!(events.last(), Some(PlayerEvent::Finished { .. })), "the queue ends as it would: {events:?}");
    assert_eq!(written.load(Ordering::Relaxed), 30_000);
    assert!(fake.failed.lock().unwrap().iter().filter(|f| f.starts_with("gone:")).count() >= 2, "the facade hears of each, to dim its server");
}

#[test]
fn a_queue_where_nothing_answers_stops_and_is_reported() {
    let (fake, _) = fake();
    let p = player(Arc::new(AtomicU64::new(0)));
    p.play_all(&[entry("gone")], "fake");
    let events = wait(&p, |e| e.iter().any(|x| matches!(x, PlayerEvent::Failed { .. })));
    assert!(matches!(events.last(), Some(PlayerEvent::Failed { message }) if message.contains("does not answer")), "{events:?}");
    assert!(fake.failed.lock().unwrap().iter().any(|f| f.starts_with("gone:")), "the facade is told which track, to mark its server");
}

#[test]
fn a_server_that_went_away_is_named_in_the_error() {
    fake();
    let p = player(Arc::new(AtomicU64::new(0)));
    p.play_all(&[entry("closed")], "fake");
    let events = wait(&p, |e| e.iter().any(|x| matches!(x, PlayerEvent::Failed { .. })));
    assert!(matches!(events.last(), Some(PlayerEvent::Failed { message }) if message.contains("Lab")), "{events:?}");
}


static REPORTS: Mutex<Vec<(String, u64, u32, String)>> = Mutex::new(Vec::new());
struct Recorded(String);
impl chilpa_core::playback_events::Observer for Recorded {
    fn update(&self, frames: u64, rate: u32, _: &'static str, ended: Option<&'static str>) {
        if let Some(reason) = ended {
            REPORTS.lock().unwrap().push((self.0.clone(), frames, rate, reason.into()));
        }
    }
}

#[test]
fn repeated_remote_resources_each_report_their_consumed_audio_once() {
    fake();
    let written = Arc::new(AtomicU64::new(0));
    let mut player = player(written);
    player.play_all(&[entry("events-repeat"), entry("events-repeat")], "fake");
    wait(&player, |events| events.iter().any(|e| matches!(e, PlayerEvent::Finished { .. } | PlayerEvent::Failed { .. })));
    player.shutdown();
    let reports = REPORTS.lock().unwrap();
    let reports: Vec<_> = reports.iter().filter(|r| r.0 == "events-repeat").collect();
    assert_eq!(reports.len(), 2);
    for report in reports {
        assert_eq!(report.1, 30_000);
        assert_eq!(report.2, 44_100);
        assert_eq!(report.3, "finished");
    }
}

#[test]
fn the_next_remote_track_opens_after_delivery_reaches_its_preload_point() {
    use chilpa_core::queue_playback::{play_queue_with, SharedQueue, Controls};
    let (fake, _) = fake();
    let written = Arc::new(AtomicU64::new(0));
    let caps = DeviceCaps { sample_rates: vec![44_100], formats: vec![SampleFormat::S16], channels: vec![2], probed: true };
    let mut opens = 0;
    let mut prepared = false;
    let results = play_queue_with(
        &SharedQueue::new(vec![entry("preload-first"), entry("preload-next")]),
        &caps, chilpa_audio::negotiate::Policy::BitPerfect, &Controls::default(),
        |stream| { opens += 1; Ok(NullSink { stream, written: written.clone() }) },
        &mut |index, _, _| {
            if index == 0 {
                assert!(!fake.located.lock().unwrap().iter().any(|id| id == "preload-next"),"remote preloading waits for delivered frames");
                assert_eq!(written.load(Ordering::Relaxed),0);
            }
        }, &mut |index,progress| {
            if index == 0 && progress.delivered >= 15_000 {
                let limit = Instant::now() + Duration::from_secs(3);
                while !fake.located.lock().unwrap().iter().any(|id| id == "preload-next") && Instant::now() < limit {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(fake.located.lock().unwrap().iter().any(|id| id == "preload-next"), "the next remote resource was not prepared during the current track");
                assert!(written.load(Ordering::Relaxed)>0);
                prepared = true;
            }
        },
    ).unwrap();
    assert_eq!(results.len(), 2);
    assert!(prepared,"the next remote track opened while the first was being delivered");
    assert_eq!(opens, 1);
    assert_eq!(written.load(Ordering::Relaxed), 60_000);
    assert_eq!(fake.located.lock().unwrap().iter().filter(|id| *id == "preload-next").count(), 1);
}

#[test]
fn remote_seeks_during_render_skip_or_repeat_only_the_requested_frames() {
    use chilpa_core::queue_playback::{play_queue_with, SharedQueue, Controls};
    use chilpa_audio::seek::SeekSignal;
    struct Seeking { inner: NullSink, seek: SeekSignal, target: Duration, first: Arc<AtomicU64> }
    impl AudioSink for Seeking {
        fn format(&self) -> StreamFormat { self.inner.format() }
        fn write(&mut self, bytes: &[u8]) -> Result<usize, SinkError> {
            let frames = self.inner.write(bytes)?;
            if self.first.load(Ordering::Relaxed) == 0 {
                self.first.store(frames as u64, Ordering::Relaxed);
                self.seek.request(self.target);
                // The source is read ahead on its own thread: it takes the
                // seek at its next read, and only what it read before then
                // and the loop had already taken goes out from the old
                // place. A moment is enough for it to take the seek first.
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(frames)
        }
        fn close(&mut self) -> Result<(), SinkError> { Ok(()) }
    }
    fake();
    let caps = DeviceCaps { sample_rates: vec![44_100], formats: vec![SampleFormat::S16], channels: vec![2], probed: true };
    for target in [Duration::ZERO, Duration::from_millis(500)] {
        let controls = Controls::default();
        let written = Arc::new(AtomicU64::new(0));
        let first = Arc::new(AtomicU64::new(0));
        let results = play_queue_with(&SharedQueue::new(vec![entry("seek-active")]), &caps,
            chilpa_audio::negotiate::Policy::BitPerfect, &controls,
            |stream| Ok(Seeking { inner: NullSink { stream, written: written.clone() }, seek: controls.seek.clone(), target, first: first.clone() }),
            &mut |_, _, _| {}, &mut |_, _| {}).unwrap();
        assert!(results[0].outcome.may_advance_queue());
        assert_eq!(written.load(Ordering::Relaxed), first.load(Ordering::Relaxed) + 30_000 - chilpa_audio::seek::frames_at(target, 44_100));
    }
}

/// A track its source could not open ahead, busy with the one before it, is
/// asked for again when its turn comes instead of being passed over.
#[test]
fn a_track_that_failed_to_open_ahead_is_opened_again_at_its_turn() {
    use chilpa_core::queue_playback::{play_queue_with, SharedQueue, Controls};
    let (fake, _) = fake();
    let written = Arc::new(AtomicU64::new(0));
    let caps = DeviceCaps { sample_rates: vec![44_100], formats: vec![SampleFormat::S16], channels: vec![2], probed: true };
    let asked = |fake: &Fake| fake.located.lock().unwrap().iter().filter(|id| *id == "busy-once-next").count();
    let mut started = Vec::new();
    play_queue_with(
        &SharedQueue::new(vec![entry("busy-first"), entry("busy-once-next")]),
        &caps, chilpa_audio::negotiate::Policy::BitPerfect, &Controls::default(),
        |stream| Ok(NullSink { stream, written: written.clone() }),
        &mut |index, _, _| started.push(index),
        &mut |index, progress| {
            if index == 0 && progress.delivered >= 15_000 {
                let limit = Instant::now() + Duration::from_secs(3);
                while asked(fake) == 0 && Instant::now() < limit {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        },
    ).unwrap();
    assert_eq!(asked(fake), 2, "opened ahead, refused, and asked again at its turn");
    assert_eq!(started, vec![0, 1], "the second track plays instead of being passed over");
    assert_eq!(written.load(Ordering::Relaxed), 60_000);
}

/// A Stop while that track is being opened again ends the play at once,
/// without waiting for its source to answer.
#[test]
fn a_stop_while_a_track_is_opened_again_does_not_wait_for_its_source() {
    use chilpa_core::queue_playback::{play_queue_with, SharedQueue, Controls};
    let (fake, _) = fake();
    let written = Arc::new(AtomicU64::new(0));
    let caps = DeviceCaps { sample_rates: vec![44_100], formats: vec![SampleFormat::S16], channels: vec![2], probed: true };
    let controls = Controls::default();
    let stop = controls.stop.clone();
    let asked = move || fake.located.lock().unwrap().iter().filter(|id| *id == "slow-once-next").count();
    let stopped = Arc::new(Mutex::new(None));
    let stopper = {
        let stopped = Arc::clone(&stopped);
        std::thread::spawn(move || {
            let limit = Instant::now() + Duration::from_secs(10);
            while asked() < 2 && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(100));
            *stopped.lock().unwrap() = Some(Instant::now());
            stop.stop();
        })
    };
    let _ = play_queue_with(
        &SharedQueue::new(vec![entry("slow-first"), entry("slow-once-next")]),
        &caps, chilpa_audio::negotiate::Policy::BitPerfect, &controls,
        |stream| Ok(NullSink { stream, written: written.clone() }),
        &mut |_, _, _| {},
        &mut |index, progress| {
            if index == 0 && progress.delivered >= 15_000 {
                let limit = Instant::now() + Duration::from_secs(3);
                while asked() == 0 && Instant::now() < limit {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        },
    );
    let ended = Instant::now();
    stopper.join().unwrap();
    let stopped = stopped.lock().unwrap().expect("the track was asked for again");
    assert!(ended.duration_since(stopped) < Duration::from_secs(1), "the play waited {:?} for the source after Stop", ended.duration_since(stopped));
}
