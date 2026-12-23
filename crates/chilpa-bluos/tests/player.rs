//! A session against a simulated player: what goes over the wire, and what
//! the session says of a player that behaves the way real ones were seen to.
use chilpa_bluos::{simulated::{value, Script, Simulated}, Error, Handed, Report, Session, Word};
use std::time::{Duration, Instant};

const URL: &str = "http://192.0.2.1:9876/audio/token/1.flac?a=1&b=2";
fn open(player: &Simulated) -> Session { Session::open_at_pace(player.address, Duration::from_millis(10)).unwrap() }
fn track(duration: f64) -> Handed { Handed { url: URL.into(), title: "Artist & Co – Title".into(), image: "http://192.0.2.1:9876/audio/token/1/cover".into(), duration, wav: false } }
#[track_caller]
fn until(session: &mut Session, done: impl Fn(&chilpa_bluos::Result<Report>) -> bool) -> chilpa_bluos::Result<Report> {
    let limit = Instant::now() + Duration::from_secs(6);
    loop {
        let report = session.report();
        if done(&report) { return report; }
        assert!(Instant::now() < limit, "the session did not get there: {report:?}");
        std::thread::sleep(Duration::from_millis(15));
    }
}
fn playing(report: &chilpa_bluos::Result<Report>) -> bool { report.as_ref().is_ok_and(|r| r.word == Word::Playing) }
/// A session with a track of 100 s under way.
fn under_way(script: Script) -> (Simulated, Session) {
    let player = Simulated::with(script);
    let mut session = open(&player);
    session.load(track(100.0)).unwrap();
    until(&mut session, playing).unwrap();
    (player, session)
}

#[test]
fn a_track_is_handed_over_whole_with_its_name_and_cover() {
    let (player, session) = under_way(Script::default());
    let commands = player.commands();
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert_eq!(value(&commands[0], "url").as_deref(), Some(URL));
    assert_eq!(value(&commands[0], "title1").as_deref(), Some("Artist & Co – Title"));
    assert_eq!(value(&commands[0], "image").as_deref(), Some("http://192.0.2.1:9876/audio/token/1/cover"));
    assert!(session.loaded());
}
#[test]
fn an_old_firmware_is_sent_the_address_alone() {
    let (player, _session) = under_way(Script { version: "4.12.11".into(), ..Default::default() });
    assert_eq!(player.commands()[0].matches('=').count(), 1, "{:?}", player.commands());
}
#[test]
fn a_seek_waits_until_the_player_can_and_goes_out_once_though_it_hangs_up() {
    let (player, mut session) = under_way(Script { can_seek: false, drops_seeks: true, ..Default::default() });
    session.seek(42.0).unwrap();
    for _ in 0..10 { assert!(session.report().unwrap().position >= 42.0, "the position asked for shows at once"); std::thread::sleep(Duration::from_millis(15)); }
    assert_eq!(player.commands().len(), 1, "nothing is sent while the player cannot seek");
    player.script().can_seek = true;
    let limit = Instant::now() + Duration::from_secs(3);
    while player.commands().len() < 2 { session.report().unwrap(); assert!(Instant::now() < limit); std::thread::sleep(Duration::from_millis(15)); }
    for _ in 0..40 { let report = session.report().unwrap(); assert!(report.position >= 42.0 && !report.ended, "{report:?}"); std::thread::sleep(Duration::from_millis(15)); }
    assert_eq!(player.commands()[1..], ["/Play?seek=42"]);
}
#[test]
fn a_track_paused_and_moved_goes_on_from_there() {
    let (player, mut session) = under_way(Script::default());
    session.pause().unwrap();
    assert_eq!(session.report().unwrap().word, Word::Paused);
    session.seek(30.0).unwrap();
    until(&mut session, |r| r.as_ref().is_ok_and(|r| r.position == 30.0 && r.word == Word::Paused)).unwrap();
    assert_eq!(player.commands()[1..], ["/Pause"], "a seek would set a paused player going");
    session.play().unwrap();
    until(&mut session, |_| player.commands().len() == 4).unwrap();
    assert_eq!(player.commands()[1..], ["/Pause", "/Play", "/Play?seek=30"]);
}
#[test]
fn a_player_that_lets_go_of_a_paused_track_gets_it_again() {
    let (player, mut session) = under_way(Script::default());
    player.script().seconds = 50; player.script().total = 100;
    until(&mut session, |r| r.as_ref().is_ok_and(|r| r.position >= 50.0)).unwrap();
    session.pause().unwrap();
    until(&mut session, |r| r.as_ref().is_ok_and(|r| r.word == Word::Paused)).unwrap();
    { let mut script = player.script(); script.state = "stop".into(); script.url = None; script.seconds = 0; }
    for _ in 0..20 { assert_eq!(session.report().map(|r| (r.word, r.ended)), Ok((Word::Paused, false))); std::thread::sleep(Duration::from_millis(15)); }
    session.play().unwrap();
    until(&mut session, |_| player.commands().len() == 4).unwrap();
    let commands = player.commands();
    assert_eq!(value(&commands[2], "url").as_deref(), Some(URL));
    assert_eq!(commands[3], "/Play?seek=50");
}
#[test]
fn each_way_a_track_ends_ends_it_once() {
    let near = |script: &mut Script| { script.seconds = 97; script.total = 100; };
    let ends: [fn(&mut Script); 3] = [
        |s| { s.state = "stop".into(); s.url = None; s.seconds = 0; },
        |s| { s.seconds = 0; s.volume += 1; },
        |s| { s.state = "play".into(); s.url = None; s.seconds = 1; },
    ];
    for (way, end) in ends.into_iter().enumerate() {
        let (player, mut session) = under_way(Script::default());
        near(&mut player.script());
        until(&mut session, |r| r.as_ref().is_ok_and(|r| r.position >= 97.0)).unwrap();
        end(&mut player.script());
        let report = until(&mut session, |r| r.as_ref().is_ok_and(|r| r.ended)).unwrap();
        assert_eq!(report.word, Word::Stopped, "way {way}");
        assert!(!session.report().unwrap().ended && !session.loaded(), "way {way}: reported once");
    }
}
#[test]
fn a_player_somebody_else_took_is_let_go_and_never_stopped() {
    let (player, mut session) = under_way(Script::default());
    { let mut script = player.script(); script.url = Some("http://192.0.2.9/radio".into()); script.seconds = 3; }
    assert_eq!(until(&mut session, |r| r.is_err()), Err(Error::Taken));
    session.stop().unwrap();
    assert_eq!(player.commands().len(), 1, "what somebody else plays was stopped: {:?}", player.commands());
}
#[test]
fn a_wav_a_paired_player_drops_says_why() {
    let player = Simulated::with(Script { paired: true, ..Default::default() });
    let mut session = open(&player);
    session.load(Handed { wav: true, ..track(100.0) }).unwrap();
    until(&mut session, playing).unwrap();
    player.script().state = "stop".into();
    assert_eq!(until(&mut session, |r| r.is_err()), Err(Error::PairedWav));
}
#[test]
fn volume_goes_to_this_player_alone_and_a_mute_keeps_the_level() {
    let player = Simulated::new();
    let mut session = open(&player);
    session.set_level(55).unwrap();
    session.mute(true).unwrap();
    let level = session.report().unwrap().level;
    assert_eq!((level.percent, level.muted), (Some(55), true));
    // The third request goes out once the second told of the mute.
    until(&mut session, |_| player.script().asked.len() >= 3).unwrap();
    let level = session.report().unwrap().level;
    assert_eq!((level.percent, level.muted), (Some(55), true), "once the player says it itself");
    assert_eq!(player.commands(), ["/Volume?level=55&tell_slaves=0", "/Volume?mute=1&tell_slaves=0"]);
    let fixed = Simulated::with(Script { volume: -1, ..Default::default() });
    let mut session = open(&fixed);
    assert_eq!(session.report().unwrap().level.percent, None);
    assert_eq!(session.set_level(10), Err(Error::Unsupported));
}
#[test]
fn a_player_that_stops_answering_is_said_and_one_that_comes_back_too() {
    let (player, mut session) = under_way(Script::default());
    player.script().refuses = Some(503);
    assert_eq!(until(&mut session, |r| r.is_err()), Err(Error::Network));
    player.script().refuses = None;
    until(&mut session, playing).unwrap();
}
#[test]
fn an_idle_player_is_asked_by_long_requests_at_least_a_second_apart() {
    let player = Simulated::new();
    let _session = Session::open(player.address).unwrap();
    std::thread::sleep(Duration::from_millis(2600));
    let asked = player.script().asked.clone();
    assert_eq!(asked.len(), 2, "one to connect and one waiting: {asked:?}");
    assert!(asked[1].0 - asked[0].0 >= Duration::from_millis(990));
    assert_eq!(value(&asked[1].1, "timeout").as_deref(), Some("10"));
}
#[test]
fn a_track_handed_over_paused_is_paused_once_it_begins() {
    let player = Simulated::new();
    let mut session = open(&player);
    session.load(track(100.0)).unwrap();
    player.script().state = "connecting".into();
    session.pause().unwrap();
    session.seek(20.0).unwrap();
    for _ in 0..10 { assert_eq!(session.report().map(|r| (r.word, r.position)), Ok((Word::Paused, 20.0))); std::thread::sleep(Duration::from_millis(15)); }
    assert_eq!(player.commands().len(), 1, "there is nothing to pause yet");
    player.script().state = "stream".into();
    until(&mut session, |_| player.commands().len() == 2).unwrap();
    assert_eq!(player.commands()[1], "/Pause");
    assert_eq!(session.report().map(|r| (r.word, r.position)), Ok((Word::Paused, 20.0)));
}
