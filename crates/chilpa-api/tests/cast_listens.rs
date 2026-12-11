//! A track cast to a renderer is logged by what the renderer says it played.
//! Its own suite: the test sets the XDG variables, and a second test in the
//! same binary would race on them.
#[path = "support/renderer.rs"]
mod renderer;
use chilpa_api::listening::ListenFilter;
use chilpa_api::Chilpa;
use renderer::{pump, silence, wait, Renderer};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[test]
fn a_cast_track_is_logged_by_what_the_renderer_played_not_by_its_position() {
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("chilpa-cast-listens-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.join(key)); }
    std::env::set_var("TMPDIR", &dir);
    let path = dir.join("listen.wav");
    silence(&path, 60);
    let renderer = Renderer::new(60);
    let mut api = Chilpa::new();
    api.cast_connect_device(renderer.device.clone());
    api.play_tracks(&[path.display().to_string()], "file:capture", false);
    wait(&mut api, |n| n.playing && n.title == "listen");
    assert!(renderer.state.lock().unwrap().playing);

    // Three seconds played, one at a time, as fast as real time goes.
    for second in 1..=3u32 {
        pump(&mut api, Duration::from_millis(1100));
        renderer.state.lock().unwrap().position = second;
        wait(&mut api, |n| n.seconds == f64::from(second));
    }
    // A jump nobody played is no listening time.
    renderer.state.lock().unwrap().position = 50;
    wait(&mut api, |n| n.seconds == 50.0);
    api.stop();
    assert!(!api.poll().bit_perfect);

    let logged = api.listening_summary(&ListenFilter::default()).unwrap();
    assert_eq!(logged.events, 1, "the cast track is one listen: {logged:?}");
    assert!((2_000..=4_500).contains(&logged.listened_ms), "the time played, not the position: {logged:?}");
    assert_eq!(logged.skips, 1, "a stopped track is cut short: {logged:?}");
    assert_eq!(logged.bit_perfect, 0, "a cast is never bit-perfect: {logged:?}");
    drop(api); drop(renderer); let _ = std::fs::remove_dir_all(dir);
}
