use super::*;
use chilpa_audio::{format::StreamFormat, sink::{AudioSink, SinkError}};
use chilpa_core::{launch::LaunchSpec, player::Player};
use std::{sync::{atomic::{AtomicU64, AtomicUsize, Ordering}, mpsc::{channel, Receiver}}, time::Instant};

#[derive(Default)]
struct Heard(AtomicU64);
impl chilpa_core::playback_events::Observer for Heard {
    fn update(&self, frames: u64, _: u32, _: &'static str, _: Option<&'static str>) {
        self.0.fetch_max(frames, Ordering::AcqRel);
    }
}

struct Output { format: StreamFormat, written: Arc<AtomicU64> }
impl AudioSink for Output {
    fn format(&self) -> StreamFormat { self.format }
    fn write(&mut self, bytes: &[u8]) -> Result<usize, SinkError> {
        let frames = bytes.len() / self.format.frame_bytes();
        self.written.fetch_add(frames as u64, Ordering::Release);
        Ok(frames)
    }
    fn close(&mut self) -> Result<(), SinkError> { Ok(()) }
}

pub(super) fn player(opened: Arc<Mutex<Vec<String>>>, written: Arc<AtomicU64>, gate: Option<Receiver<()>>) -> Player {
    Player::spawn(
        Box::new(move |_| {
            if let Some(gate) = &gate { gate.recv_timeout(Duration::from_secs(10)).unwrap(); }
            Ok(chilpa_audio::capture::capabilities())
        }),
        Box::new(move |device, format, _| {
            opened.lock().unwrap().push(device.to_string());
            Ok(Box::new(Output { format, written: written.clone() }) as Box<dyn AudioSink + Send>)
        }),
    )
}

pub(super) fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready() {
        assert!(Instant::now() < deadline, "the controlled playback transition did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn an_address_resolved_late_is_consumed_by_the_recreated_player_without_marking_its_play() {
    let _opener = crate::test_support::remote_opener();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("resolved.wav");
    crate::test_support::wave(&file, 4_410);
    let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
    api.install_openers();
    let openers = api.installed_openers();
    let entry = RemoteEntry::new(SourceId::new(PROVIDER, "app.example.shows"), "ep-1");
    let path = entry.to_entry();
    let (entered, seen) = channel();
    let (release, released) = channel();
    let released = Mutex::new(released);
    let calls = Arc::new(AtomicUsize::new(0));
    let located_calls = calls.clone();
    let heard = Arc::new(Heard::default());
    let observed = heard.clone();
    let resolved = file.clone();
    let expected = entry.clone();
    *openers.locator.lock().unwrap() = Some(Arc::new(move |entry| {
        assert_eq!(entry, &expected);
        assert_eq!(located_calls.fetch_add(1, Ordering::AcqRel), 0, "the successor must consume the cached result");
        entered.send(()).unwrap();
        released.lock().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
        Ok(Located {
            normalization: None, playback: Some(observed.clone()), extension: Some("wav".into()), mime: None, server: String::new(),
            media: chilpa_core::remote::Media::File { file: std::fs::File::open(&resolved).unwrap(), lease: Arc::new(()) },
        })
    }));
    let opened = Arc::new(Mutex::new(Vec::new()));
    let written = Arc::new(AtomicU64::new(0));
    api.player = Some(player(opened.clone(), written.clone(), None));
    api.replace_queue(vec![file.display().to_string()]);
    api.launch(LaunchSpec { paths: vec![file], device: "file:before".into(), paused: true, ..Default::default() }, 0, crate::Relaunch::Track);
    until(|| api.read_player_events());
    let old = api.plays.current().unwrap().id;
    assert_eq!(api.audio_output.route.as_ref().unwrap().device, "file:before");
    openers.resolve_ahead(path.clone());
    seen.recv_timeout(Duration::from_secs(10)).unwrap();
    api.retire_player(crate::plays::Leaving::Drained);
    assert!(api.player.is_none() && api.plays.is_empty());

    let (start, started) = channel();
    api.player = Some(player(opened.clone(), written.clone(), Some(started)));
    api.replace_queue(vec![path.clone()]);
    api.launch(LaunchSpec { paths: vec![path.clone().into()], device: "file:after".into(), paused: true, ..Default::default() }, 0, crate::Relaunch::Track);
    let new = api.plays.current().unwrap().id;
    assert_ne!(new, old);
    api.poll();
    let before = api.now.clone();
    release.send(()).unwrap();
    until(|| openers.ahead.lock().unwrap().contains_key(&path));
    api.poll();
    assert_eq!(api.now, before, "a late resolution changes no window state");
    assert!(!api.marked_at(0));
    assert_eq!(api.plays.current().unwrap().id, new);
    assert!(!api.plays.current().unwrap().started);
    assert_eq!(opened.lock().unwrap().as_slice(), ["file:before"]);

    start.send(()).unwrap();
    until(|| api.read_player_events());
    assert!(api.plays.current().unwrap().started, "the successor emitted Started");
    assert_eq!(api.now.path, path);
    assert_eq!(api.audio_output.route.as_ref().unwrap().device, "file:after");
    api.player.as_ref().unwrap().set_paused(false);
    until(|| { api.read_player_events(); api.plays.is_empty() });
    assert_eq!(opened.lock().unwrap().as_slice(), ["file:before", "file:after"]);
    assert_eq!(written.load(Ordering::Acquire), 4_410, "only the successor delivered audio");
    assert_eq!(heard.0.load(Ordering::Acquire), 4_410, "the observer came from the cached resource");
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert!(openers.take_ahead(&entry).is_none(), "the real opener consumed it once");
    assert!(!api.marked_at(0) && api.now.error.is_empty());
    api.retire_player(crate::plays::Leaving::Drained);
    api.install_openers();
}

#[test]
fn a_source_track_handed_over_as_plain_pcm_plays_and_lists_as_the_codec_it_declared() {
    // A source that decodes before handing audio over: it lists FLAC and
    // serves a WAV, which the decoder opens as plain PCM.
    let _opener = crate::test_support::remote_opener();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("decoded.wav");
    crate::test_support::wave(&file, 4_410);
    let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
    let source = "test.decoding.source";
    let path = entry_of(source, "track:1");
    // Installing the openers starts the catalog thread, whose first read of
    // the disk replaces the store: the track is listed after it, and queued
    // first so that no later pruning drops it.
    api.install_openers();
    until(|| api.catalog.loaded());
    api.replace_queue(vec![path.clone()]);
    api.catalog.adopt(source, None, &crate::source_search::RemoteFound {
        source: source.into(), id: "track:1".into(), title: "Declared".into(), entity: "track".into(),
        item: Some(serde_json::json!({"kind": "track", "ref": "track:1", "title": "Declared", "quality": {"codec": "flac", "bits": 24, "rate": 96000}})),
        ..Default::default()
    });
    assert_eq!(api.catalog.declared_codec(&path).as_deref(), Some("flac"), "the listing is in the catalog");
    let openers = api.installed_openers();
    let served = file.clone();
    *openers.locator.lock().unwrap() = Some(Arc::new(move |_| Ok(Located {
        normalization: None, playback: None, extension: Some("wav".into()), mime: None, server: String::new(),
        media: chilpa_core::remote::Media::File { file: std::fs::File::open(&served).unwrap(), lease: Arc::new(()) },
    })));
    api.player = Some(player(Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicU64::new(0)), None));
    api.launch(LaunchSpec { paths: vec![path.clone().into()], device: "file:capture".into(), paused: true, ..Default::default() }, 0, crate::Relaunch::Track);
    until(|| { api.read_player_events(); api.plays.current().is_some_and(|play| play.started) });
    assert_eq!(chilpa_core::remote::opened_codec(&path), Some("pcm"), "the decoder opened plain PCM");
    assert_eq!(api.now.quality.long(), "FLAC · 16-bit / 44.1 kHz", "named as its source listed it, at the resolution measured");
    let format = api.catalog.track_by_path(&path).and_then(|(track, _)| track.format);
    assert_eq!(format.map(|format| format.quality().short()).as_deref(), Some("FLAC 16/44.1"), "its row keeps the codec and takes the measure");
    api.retire_player(crate::plays::Leaving::Drained);
    api.install_openers();
}

#[test]
fn the_open_a_launch_makes_is_the_listeners_and_one_once_it_sounds_is_read_ahead() {
    let _opener = crate::test_support::remote_opener();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("asked.wav");
    crate::test_support::wave(&file, 4_410);
    let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
    api.install_openers();
    let openers = api.installed_openers();
    let served = file.clone();
    *openers.locator.lock().unwrap() = Some(Arc::new(move |_| Ok(Located {
        normalization: None, playback: None, extension: Some("wav".into()), mime: None, server: String::new(),
        media: chilpa_core::remote::Media::File { file: std::fs::File::open(&served).unwrap(), lease: Arc::new(()) },
    })));
    let path = RemoteEntry::new(SourceId::new(PROVIDER, "app.example.shows"), "ep-1").to_entry();
    api.player = Some(player(Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicU64::new(0)), None));
    api.replace_queue(vec![path.clone()]);
    api.launch(LaunchSpec { paths: vec![path.clone().into()], device: "file:capture".into(), paused: true, ..Default::default() }, 0, crate::Relaunch::Track);
    assert!(api.plays.waiting(), "a launch waits for its first audio");
    until(|| { api.poll(); api.plays.current().is_some_and(|play| play.started) });
    assert!(!api.plays.waiting(), "a track that starts paused waits for the listener, not for audio");
    assert_eq!(*openers.asked_seen.lock().unwrap(), [true], "the launch's open was the listener's");
    let _ = openers.locate(&RemoteEntry::new(SourceId::new(PROVIDER, "app.example.shows"), "ep-2"));
    assert_eq!(*openers.asked_seen.lock().unwrap(), [true, false], "an open once it sounds is read ahead");
    api.retire_player(crate::plays::Leaving::Drained);
    api.install_openers();
}

/// A paused player may hold a Next until it resumes: nothing is shown on its
/// way meanwhile, and once it resumes the wait lasts until the track after
/// it sounds. The first track is read to its end ahead before the Next: the
/// Next is still its own, and the track after it sounds whole.
#[test]
fn a_next_asked_while_paused_is_shown_awaited_only_once_the_player_resumes() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("first.wav"), dir.path().join("second.wav"));
    crate::test_support::wave(&first, 44_100);
    crate::test_support::wave(&second, 4_410);
    let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
    let rows = vec![first.display().to_string(), second.display().to_string()];
    let written = Arc::new(AtomicU64::new(0));
    api.player = Some(player(Arc::new(Mutex::new(Vec::new())), written.clone(), None));
    api.replace_queue(rows.clone());
    api.launch(LaunchSpec { paths: rows.iter().map(Into::into).collect(), device: "file:capture".into(), paused: true, ..Default::default() }, 0, crate::Relaunch::Track);
    until(|| { api.poll(); api.plays.current().is_some_and(|play| play.started) });
    assert!(!api.awaiting_audio(), "the paused track started");
    api.next_track();
    assert!(api.plays.waiting() && !api.awaiting_audio(), "paused, nothing is shown on its way");
    api.set_paused(false);
    assert!(api.awaiting_audio(), "resumed, the track after it is awaited");
    until(|| { api.poll(); api.plays.is_empty() });
    // Of the first, at most the block the player held when it paused.
    let written = written.load(Ordering::Acquire);
    assert!((4_410..44_100).contains(&written), "the track after it sounded whole, the first did not: {written}");
    api.retire_player(crate::plays::Leaving::Drained);
}
