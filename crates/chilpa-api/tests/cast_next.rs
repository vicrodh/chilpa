//! A track asked for with Next just before a receiver is chosen is the one
//! the receiver plays. Its own suite: it sets the XDG variables.
#[path = "support/renderer.rs"]
mod renderer;
use chilpa_api::Chilpa;
use renderer::{silence, wait, Renderer};

#[test]
fn a_next_asked_before_a_receiver_is_chosen_goes_to_the_receiver() {
    let dir = std::env::temp_dir().join(format!("chilpa-cast-next-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for key in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] { std::env::set_var(key, dir.join(key)); }
    std::env::set_var("TMPDIR", &dir);
    std::env::set_var("CHILPA_CAPTURE_REALTIME", "1");
    let paths: Vec<String> = ["left", "asked"].iter().map(|name| {
        let path = dir.join(format!("{name}.wav"));
        silence(&path, 60);
        path.display().to_string()
    }).collect();
    let renderer = Renderer::new(60);
    let mut api = Chilpa::new();
    api.play_tracks(&paths, "file:capture", false);
    wait(&mut api, |n| n.playing && n.title == "left" && n.seconds > 0.0);
    // Chosen before the window hears of the track the Next went to.
    api.next_track();
    api.cast_connect_device(renderer.device.clone());
    assert_eq!(api.now_playing().index, 1, "the track asked for, not the one left");
    wait(&mut api, |n| n.playing && n.title == "asked");
    assert!(renderer.state.lock().unwrap().playing);
    api.stop();
    drop(api); drop(renderer); let _ = std::fs::remove_dir_all(dir);
}
