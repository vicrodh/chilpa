//! The queue on a simulated BluOS player, through the facade: what is sent,
//! how a track that ends brings the next one, and how the session goes when
//! another app takes the player.
use chilpa_api::Chilpa;
use chilpa_cast::bluos::{describe, simulated::{value, Simulated}};
use std::time::{Duration, Instant};

#[path = "support/renderer.rs"]
#[allow(dead_code)]
mod renderer;
use renderer::{silence, wait};

fn plays(player: &Simulated) -> Vec<String> { player.commands().iter().filter_map(|c| value(c, "url")).collect() }

#[test]
fn a_queue_goes_on_a_player_and_lets_go_of_it_when_another_app_takes_it() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.path().join(key)); }
    let tracks: Vec<String> = ["first", "second", "third"].iter().map(|name| {
        let path = dir.path().join(format!("{name}.wav"));
        silence(&path, 30);
        path.display().to_string()
    }).collect();
    let player = Simulated::new();
    let mut api = Chilpa::new();
    api.cast_connect_device(describe(player.address, Duration::from_secs(4)).unwrap());
    api.play_tracks(&tracks, "file:capture", false);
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
