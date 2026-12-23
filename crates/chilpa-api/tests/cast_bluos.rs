//! The queue on a simulated BluOS player, through the facade: what is sent,
//! how a track that ends brings the next one, and how the session goes when
//! another app takes the player.
use chilpa_api::Chilpa;
use chilpa_cast::bluos::{describe, simulated::{value, Simulated}};
use std::time::{Duration, Instant};

#[path = "support/renderer.rs"]
#[allow(dead_code)]
mod renderer;
use renderer::{pump, silence, wait};

fn plays(player: &Simulated) -> Vec<String> { player.commands().iter().filter_map(|c| value(c, "url")).collect() }

/// One profile and one window at a time: the variables are the process's.
fn alone() -> (std::sync::MutexGuard<'static, ()>, &'static std::path::Path) {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    static PROFILE: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = PROFILE.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.path().join(key)); }
        dir
    });
    (one, dir.path())
}
fn tracks(dir: &std::path::Path, seconds: u32, names: &[&str]) -> Vec<String> {
    names.iter().map(|name| { let path = dir.join(format!("{name}.wav")); silence(&path, seconds); path.display().to_string() }).collect()
}
fn casting(player: &Simulated, tracks: &[String]) -> Chilpa {
    let mut api = Chilpa::new();
    api.cast_connect_device(describe(player.address, Duration::from_secs(4)).unwrap());
    api.play_tracks(tracks, "file:capture", false);
    api
}
fn at(player: &Simulated, seconds: u32, total: u32) { let mut script = player.script(); script.seconds = seconds; script.total = total; }
fn stops(player: &Simulated) { let mut script = player.script(); script.state = "stop".into(); script.url = None; script.seconds = 0; }

#[test]
fn a_queue_goes_on_a_player_and_lets_go_of_it_when_another_app_takes_it() {
    let (_alone, dir) = alone();
    let player = Simulated::new();
    let mut api = casting(&player, &tracks(dir, 30, &["first", "second", "third"]));
    wait(&mut api, |n| n.playing && n.title == "first" && n.seconds > 0.0);
    assert!(!api.now_playing().bit_perfect);
    let shown: serde_json::Value = serde_json::from_str(&api.cast_json()).unwrap();
    assert_eq!((shown["icon"].as_str(), shown["name"].as_str()), (Some("bluos"), Some("Simulated player")));
    let sent = plays(&player);
    assert!(sent.len() == 1 && sent[0].ends_with(".wav"), "{sent:?}");

    api.set_player_volume(42);
    api.set_paused(true);
    wait(&mut api, |n| n.paused && player.script().state == "pause");
    api.set_paused(false);
    wait(&mut api, |n| !n.paused && n.playing && player.script().state == "stream");
    assert_eq!(player.script().volume, 42);
    api.seek(26.0);
    wait(&mut api, |n| n.seconds >= 26.0 && player.script().seconds == 26);

    // The end that says stop, then the one that goes back to the start.
    wait(&mut api, |n| n.seconds >= 27.0);
    player.script().state = "stop".into();
    wait(&mut api, |n| n.title == "second" && n.playing && n.seconds > 0.0);

    // Stopped from the player itself: nothing begins, and it goes on from there.
    { let mut script = player.script(); script.seconds = 12; script.total = 30; }
    wait(&mut api, |n| n.seconds >= 12.0);
    { let mut script = player.script(); script.state = "stop".into(); script.url = None; script.seconds = 0; }
    wait(&mut api, |n| n.paused);
    let limit = Instant::now() + Duration::from_secs(6);
    while Instant::now() < limit { api.poll(); std::thread::sleep(Duration::from_millis(40)); }
    assert_eq!((plays(&player).len(), api.now_playing().title.as_str(), api.now_playing().paused), (2, "second", true));
    api.set_paused(false);
    wait(&mut api, |n| n.playing && !n.paused && n.seconds >= 12.0 && player.script().seconds >= 12);
    assert_eq!((plays(&player).len(), api.now_playing().title.as_str()), (3, "second"));

    // Paused just as it ends: the next one waits for the listener.
    { let mut script = player.script(); script.seconds = 27; script.total = 30; }
    wait(&mut api, |n| n.seconds >= 27.0);
    { let mut script = player.script(); script.seconds = 0; script.total = 31; }
    std::thread::sleep(Duration::from_millis(2500));
    api.set_paused(true);
    wait(&mut api, |n| n.title == "third" && n.paused && player.script().state == "pause");
    api.set_paused(false);
    wait(&mut api, |n| n.playing && !n.paused && player.script().state == "stream");
    assert_eq!(plays(&player).len(), 4, "each track once, and the one that was stopped once more");

    let commands = player.commands().len();
    player.script().url = Some("http://192.0.2.9/radio".into());
    wait(&mut api, |n| !n.playing);
    let limit = Instant::now() + Duration::from_secs(3);
    while Instant::now() < limit { api.poll(); std::thread::sleep(Duration::from_millis(40)); }
    assert_eq!(api.cast_destination(), None);
    assert_eq!(api.now_playing().title, "third", "the queue stays where it was");
    assert_eq!(player.commands().len(), commands, "nothing is sent to a player somebody else took: {:?}", player.commands());
}

#[test]
fn a_length_that_is_wrong_neither_cuts_a_track_nor_holds_the_queue() {
    let (_alone, dir) = alone();
    let player = Simulated::new();
    let mut api = casting(&player, &tracks(dir, 30, &["longer", "shorter", "last"]));
    // It plays on past the length its file claims.
    wait(&mut api, |n| n.title == "longer" && n.seconds > 0.0);
    at(&player, 40, 0);
    wait(&mut api, |n| n.seconds >= 40.0);
    for second in 41..49 { player.script().seconds = second; pump(&mut api, Duration::from_secs(1)); }
    assert_eq!((api.now_playing().title.as_str(), plays(&player).len()), ("longer", 1));
    stops(&player);
    // It is over well before, where the player says it ends.
    wait(&mut api, |n| n.title == "shorter" && n.playing && n.seconds > 0.0);
    at(&player, 17, 20);
    wait(&mut api, |n| n.seconds >= 17.0);
    stops(&player);
    wait(&mut api, |n| n.title == "last" && n.playing && n.seconds > 0.0);
    // Nothing of the player's own goes on after the last one.
    at(&player, 28, 30);
    wait(&mut api, |n| n.seconds >= 28.0);
    { let mut script = player.script(); script.url = None; script.seconds = 1; }
    wait(&mut api, |n| !n.playing);
    wait(&mut api, |_| player.script().state == "stop");
}
#[test]
fn a_play_the_player_refuses_can_be_asked_again_and_a_tiny_track_is_passed() {
    let (_alone, dir) = alone();
    let player = Simulated::new();
    let mut names = tracks(dir, 30, &["stopped"]);
    names.extend(tracks(dir, 2, &["tiny"]));
    names.extend(tracks(dir, 30, &["after"]));
    let mut api = casting(&player, &names);
    wait(&mut api, |n| n.title == "stopped" && n.seconds > 0.0);
    at(&player, 12, 30);
    wait(&mut api, |n| n.seconds >= 12.0);
    stops(&player);
    wait(&mut api, |n| n.paused);
    player.script().rejects = Some(("url=", 500));
    api.set_paused(false);
    wait(&mut api, |n| !n.error.is_empty());
    pump(&mut api, Duration::from_secs(2));
    assert!(api.now_playing().paused && api.now_playing().seconds >= 12.0 && api.cast_destination().is_some());
    player.script().rejects = None;
    api.set_paused(false);
    wait(&mut api, |n| n.playing && !n.paused && n.seconds >= 12.0 && player.script().seconds >= 12);
    // Over before anybody saw it begin.
    player.script().mute_to_urls = true;
    at(&player, 28, 30);
    wait(&mut api, |n| n.seconds >= 28.0);
    stops(&player);
    wait(&mut api, |n| n.title == "tiny");
    pump(&mut api, Duration::from_secs(12));
    player.script().mute_to_urls = false;
    wait(&mut api, |n| n.title == "after" && n.playing && n.seconds > 0.0);
}
