//! Temporary media never imports tracks and closing it releases its queue.
#[path = "support/sacd.rs"]
mod sacd;
use chilpa_api::navigation::{Route, Screen, Tabs};
use chilpa_api::{open_media, Chilpa, TrackEntry};
use std::time::{Duration, Instant};

#[test]
fn temporary_media_owns_its_queue_and_does_not_survive_closing() {
    let dir = tempfile::tempdir().unwrap();
    for (key, folder) in [("XDG_DATA_HOME", "data"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache")] {
        std::env::set_var(key, dir.path().join(folder));
    }
    let image = dir.path().join("Album.ISO");
    sacd::image(&image);
    let media = open_media::read("sacd", image.to_str().unwrap()).unwrap();
    assert_eq!(media.tracks.len(), 2);
    assert!(media.tracks.iter().all(|t| t.available));
    let mut api = Chilpa::new();
    api.use_output("file:capture", false);
    let paths: Vec<_> = media.tracks.iter().map(|t| t.path.clone()).collect();
    api.open_media(media);
    let (rows, keys) = api.media_rows("");
    assert_eq!(rows.len(), 2);
    assert!(matches!(&rows[0], TrackEntry::Track(row) if row.number == 1));
    assert!(api.queue_paths().is_empty(), "opening does not start playback");
    let saved = std::fs::read_to_string(chilpa_dirs::data().join("listenlist.json")).unwrap();
    assert!(!saved.contains("Album.ISO"), "temporary media is not restored");
    assert!(api.listen_row_action(&keys[0], "play", ""));
    assert_eq!(api.queue_paths().len(), 2);
    api.close_media();
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until { api.poll(); std::thread::sleep(Duration::from_millis(10)); }
    assert!(api.queue_paths().is_empty());
    assert!(api.now_playing().path.is_empty(), "the player bar must forget the closed media");
    assert!(!api.now_playing().playing);
    assert_eq!(api.media_json(), "{}");
    assert!(!api.listen_row_action(&keys[0], "play", ""), "closed rows cannot restart playback");
    api.listen_undo();
    assert_eq!(api.media_json(), "{}");
    assert!(!api.listen_row_action(&keys[0], "play", ""));
    assert_eq!(api.reader().unwrap().folder("").total, 0, "opening is not importing");
    assert!(open_media::read("sacd", dir.path().join("missing.iso").to_str().unwrap()).is_err());
    assert!(open_media::read("cd", "").is_err());
    api.open_media(open_media::read("sacd", image.to_str().unwrap()).unwrap());
    let (_, keys) = api.media_rows("");
    assert!(api.listen_row_action(&keys[0], "play", ""));
    let other = api.listen_create("Other", &[image.display().to_string()]);
    api.listen_select(other);
    api.play_tracks(&paths, "file:capture", false);
    api.close_media();
    assert_eq!(api.queue_paths(), paths, "closing media preserves later playback from elsewhere");
    let state: serde_json::Value = serde_json::from_str(&api.listen_json()).unwrap();
    assert!(state["tabs"].as_array().unwrap().iter().any(|t| t["id"] == other.to_string()));
    assert_eq!(state["tabs"].as_array().unwrap().len(), 2, "playing over the media's queue goes to the queue in view, not a new one");
    api.open_media(open_media::read("sacd", image.to_str().unwrap()).unwrap());
    let mut tabs = Tabs::at(Route::of(Screen::OpenMedia));
    tabs.open(Route::of(Screen::OpenMedia));
    api.close_tab(&mut tabs, 1);
    assert_ne!(api.media_json(), "{}", "another tab still shows the media");
    tabs.open(Route::of(Screen::Home));
    api.close_tab(&mut tabs, 0);
    assert_eq!(api.media_json(), "{}", "closing the last tab on the media closes it");
}

fn silent_wave(path: &std::path::Path) {
    let frames: u32 = 44_100 * 3;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + frames * 2).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&44_100u32.to_le_bytes());
    bytes.extend_from_slice(&88_200u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(frames * 2).to_le_bytes());
    bytes.resize(bytes.len() + (frames * 2) as usize, 0);
    std::fs::write(path, bytes).unwrap();
}

fn wait_for_path(api: &mut Chilpa, expected: &str) {
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        api.poll();
        if api.now_playing().path == expected && api.now_playing().playing {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("expected playing path {expected}, got {:?}", api.now_playing());
}

#[test]
fn launched_media_starts_playing_immediately_and_replaces_current_track() {
    let dir = tempfile::tempdir().unwrap();
    for (key, folder) in [("XDG_DATA_HOME", "data"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache")] {
        std::env::set_var(key, dir.path().join(folder));
    }
    let first = dir.path().join("first.wav");
    let second = dir.path().join("second.wav");
    let third = dir.path().join("third.wav");
    for path in [&first, &second, &third] { silent_wave(path); }

    let mut api = Chilpa::new();
    api.use_output("file:capture", false);

    // 1. Launching a file when nothing is playing starts playback immediately.
    let first_media = open_media::read("launch", first.to_str().unwrap()).unwrap();
    assert!(api.open_media_and_play(first_media));
    wait_for_path(&mut api, first.to_str().unwrap());

    // 2. Launching a second file while a previous launched file is playing replaces it immediately.
    let second_media = open_media::read("launch", second.to_str().unwrap()).unwrap();
    assert!(api.open_media_and_play(second_media));
    wait_for_path(&mut api, second.to_str().unwrap());

    // 3. Launching a third file while a normal queue track is playing replaces it immediately.
    let other = api.listen_create("Queue", &[first.to_string_lossy().into_owned()]);
    api.listen_select(other);
    api.play_tracks(&[first.to_string_lossy().into_owned()], "file:capture", false);
    wait_for_path(&mut api, first.to_str().unwrap());

    let third_media = open_media::read("launch", third.to_str().unwrap()).unwrap();
    assert!(api.open_media_and_play(third_media));
    wait_for_path(&mut api, third.to_str().unwrap());
    api.stop();
}
