//! A pause that is over does not hold the queue: one the renderer never made,
//! and one it was taken out of from its own remote.
use chilpa_api::Chilpa;
use std::time::Duration;

#[path = "support/renderer.rs"]
#[allow(dead_code)]
mod renderer;
use renderer::{pump, silence, wait, Renderer};

#[test]
fn a_renderer_that_plays_on_after_a_pause_brings_the_next_track_sounding() {
    let dir = tempfile::tempdir().unwrap();
    for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.path().join(key)); }
    let tracks: Vec<String> = ["first", "second", "third"].iter().map(|name| { let path = dir.path().join(format!("{name}.wav")); silence(&path, 30); path.display().to_string() }).collect();
    let renderer = Renderer::new(30);
    let state = || renderer.state.lock().unwrap();
    state().position = 3;
    let mut api = Chilpa::new();
    api.cast_connect_device(renderer.device.clone());
    api.play_tracks(&tracks, "file:capture", false);
    let ends = |api: &mut Chilpa| {
        state().position = 27;
        wait(api, |now| now.seconds == 27.0);
        let mut state = state(); state.playing = false; state.position = 3;
    };
    let sounds = |api: &mut Chilpa, title: &str| {
        wait(api, |now| now.title == title && now.playing && !now.paused && state().playing);
        pump(api, Duration::from_millis(2500));
        assert!(!api.now_playing().paused && !state().paused, "{title} was left paused");
    };
    sounds(&mut api, "first");
    // It takes the pause and plays on.
    state().deaf = true;
    api.set_paused(true);
    pump(&mut api, Duration::from_secs(7));
    assert!(!api.now_playing().paused, "what the renderer does is shown");
    state().deaf = false;
    ends(&mut api);
    sounds(&mut api, "second");
    // Paused here, played again from its remote, opening the track on the way.
    api.set_paused(true);
    wait(&mut api, |now| now.paused && state().paused);
    pump(&mut api, Duration::from_millis(2500));
    { let mut state = state(); state.paused = false; state.opening = true; }
    pump(&mut api, Duration::from_millis(2500));
    state().opening = false;
    pump(&mut api, Duration::from_millis(3500));
    ends(&mut api);
    sounds(&mut api, "third");
}
