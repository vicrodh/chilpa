//! A track that moves while it plays -- from this computer to a renderer,
//! from that renderer to another, and back to this computer -- is one
//! listen, with the time heard everywhere it played.
//! Its own suite: the test sets the XDG variables and paces the capture,
//! and a second test in the same binary would race on them.
#[path = "support/renderer.rs"]
mod renderer;
use chilpa_api::listening::{ListenFilter, ListenMetrics};
use chilpa_api::Chilpa;
use renderer::{pump, silence, wait, Renderer};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn logged(api: &mut Chilpa) -> ListenMetrics {
    api.listening_summary(&ListenFilter::default()).unwrap()
}

/// The renderer goes from where it started one second at a time, as fast
/// as real time goes.
fn plays_for(api: &mut Chilpa, renderer: &Renderer, seconds: u32) {
    for second in 1..=seconds {
        pump(api, Duration::from_millis(1100));
        renderer.state.lock().unwrap().position = second;
        wait(api, |n| n.seconds == f64::from(second));
    }
}

#[test]
fn a_track_moved_while_it_plays_is_one_listen_with_the_time_heard_everywhere() {
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("chilpa-cast-handover-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.join(key)); }
    std::env::set_var("TMPDIR", &dir);
    // The track plays here as long as it would sound, not as fast as it decodes.
    std::env::set_var("CHILPA_CAPTURE_REALTIME", "1");
    let path = dir.join("listen.wav");
    silence(&path, 30);
    let (first, second) = (Renderer::new(30), Renderer::new(30));
    let mut api = Chilpa::new();
    // Where Play resumes it when it comes back to this computer.
    api.remember("file:capture", false);

    // Two seconds of it on this computer.
    api.play_tracks(&[path.display().to_string()], "file:capture", false);
    wait(&mut api, |n| n.playing && n.seconds >= 2.0);

    // A renderer is chosen with it playing, and takes the same track.
    api.cast_connect_device(first.device.clone());
    wait(&mut api, |n| n.playing && n.title == "listen");
    assert!(first.state.lock().unwrap().playing);
    assert_eq!(logged(&mut api).events, 0, "nothing is written as the track moves to the renderer");
    plays_for(&mut api, &first, 3);

    // Another renderer is chosen with it playing, and takes it too.
    let mut device = second.device.clone();
    device.id = "uuid:second-renderer".into();
    api.cast_connect_device(device);
    wait(&mut api, |n| n.playing && n.title == "listen");
    assert!(second.state.lock().unwrap().playing);
    assert_eq!(logged(&mut api).events, 0, "nothing is written as the track moves to another renderer");
    plays_for(&mut api, &second, 2);

    // This computer is chosen with it playing there, and Play resumes it
    // here from where the renderer was.
    api.cast_disconnect();
    assert_eq!(logged(&mut api).events, 0, "nothing is written as the renderer is let go of");
    api.set_paused(false);
    wait(&mut api, |n| n.playing && n.seconds > 2.0);
    assert_eq!(logged(&mut api).events, 0, "nothing is written as the track goes on here");
    pump(&mut api, Duration::from_secs(2));

    // Next, with nothing after it: the track was heard, not left.
    api.next_track();
    wait(&mut api, |n| !n.playing);
    let logged = logged(&mut api);
    assert_eq!(logged.events, 1, "one hearing is one listen: {logged:?}");
    assert_eq!(logged.skips, 0, "moved three times and left with Next, never cut short: {logged:?}");
    assert!((8_000..=12_500).contains(&logged.listened_ms), "about two seconds here, three and two on the renderers, two here again: {logged:?}");
    std::env::remove_var("CHILPA_CAPTURE_REALTIME");
    drop(api); drop(first); drop(second); let _ = std::fs::remove_dir_all(dir);
}
