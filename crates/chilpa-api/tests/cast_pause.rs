//! A pause that crosses the end of a track: whichever of the two gets to the
//! other side first, nothing sounds until the listener plays again.
use chilpa_api::{Chilpa, Repeat};
use chilpa_cast::bluos::{describe, simulated::Simulated};
use std::time::Duration;

#[path = "support/renderer.rs"]
#[allow(dead_code)]
mod renderer;
use renderer::{pump, silence, wait, Renderer};

/// How long after the end the pause comes, with nothing read in between:
/// before the worker looked, and after.
const MOMENTS: [u64; 5] = [0, 300, 700, 1100, 2500];

#[test]
fn a_pause_that_crosses_the_end_loads_the_next_track_paused() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.path().join(key)); }
    let names: Vec<String> = (0..7).map(|n| format!("track {n}")).collect();
    let tracks: Vec<String> = names.iter().map(|name| { let path = dir.path().join(format!("{name}.wav")); silence(&path, 30); path.display().to_string() }).collect();

    let renderer = Renderer::new(30);
    let state = || renderer.state.lock().unwrap();
    let mut api = Chilpa::new();
    api.cast_connect_device(renderer.device.clone());
    api.play_tracks(&tracks, "file:capture", false);
    for (n, moment) in MOMENTS.into_iter().enumerate() {
        // The renderer has to be heard playing it: a position it is given only
        // then is read after its Play.
        wait(&mut api, |now| now.playing && !now.paused && now.title == names[n] && state().playing && !state().paused);
        state().position = 3;
        wait(&mut api, |now| now.seconds == 3.0);
        state().position = 27;
        wait(&mut api, |now| now.seconds == 27.0);
        state().playing = false;
        std::thread::sleep(Duration::from_millis(moment));
        api.set_paused(true);
        wait(&mut api, |now| now.title == names[n + 1] && now.paused && state().playing && state().paused);
        pump(&mut api, Duration::from_millis(2200));
        assert!(api.now_playing().paused && state().paused, "{moment} ms: the next one began");
        api.set_paused(false);
    }
    // One slow to say it is paused does not make the pause forgotten.
    wait(&mut api, |now| now.playing && !now.paused && state().playing && !state().paused);
    pump(&mut api, Duration::from_millis(1500));
    state().late = true;
    api.set_paused(true);
    pump(&mut api, Duration::from_millis(1500));
    { let mut state = state(); assert!(state.paused); state.playing = false; state.late = false; }
    wait(&mut api, |now| now.title == names[6] && now.paused && state().playing && state().paused);
    api.previous_track("file:capture", false);
    // Played again and left alone, a track brings the next one sounding.
    wait(&mut api, |now| now.playing && !now.paused && now.title == names[5] && state().playing && !state().paused);
    pump(&mut api, Duration::from_millis(1500));
    state().playing = false;
    wait(&mut api, |now| now.title == names[6] && now.playing && !now.paused && !state().paused);
    // The one repeated waits as well.
    api.set_repeat(Repeat::One);
    pump(&mut api, Duration::from_millis(1500));
    state().playing = false;
    api.set_paused(true);
    wait(&mut api, |now| now.title == names[6] && now.paused && state().playing && state().paused);
    drop(api);

    let player = Simulated::new();
    let mut api = Chilpa::new();
    api.cast_connect_device(describe(player.address, Duration::from_secs(4)).unwrap());
    api.play_tracks(&tracks, "file:capture", false);
    // The queue keeps the repeat it had, in this window too.
    api.set_repeat(Repeat::Off);
    for (n, moment) in MOMENTS.into_iter().enumerate() {
        wait(&mut api, |now| now.playing && !now.paused && now.title == names[n] && now.seconds > 0.0);
        let ends = |player: &Simulated| { let mut script = player.script(); script.state = "stop".into(); script.url = None; script.seconds = 0; };
        let near = |player: &Simulated| { let mut script = player.script(); script.seconds = 27; script.total = 30; };
        near(&player);
        wait(&mut api, |now| now.seconds >= 27.0);
        ends(&player);
        std::thread::sleep(Duration::from_millis(moment));
        api.set_paused(true);
        pump(&mut api, Duration::from_secs(4));
        assert!(api.now_playing().paused && player.script().state != "stream", "{moment} ms: something sounds");
        let passed = api.now_playing().title == names[n + 1];
        api.set_paused(false);
        if !passed {
            // The pause got there first: the last seconds are still to play.
            wait(&mut api, |now| now.playing && !now.paused && now.title == names[n] && player.script().state == "stream");
            pump(&mut api, Duration::from_secs(4));
            near(&player);
            wait(&mut api, |now| now.seconds >= 27.0);
            ends(&player);
        }
    }
}
