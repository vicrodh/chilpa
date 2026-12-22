//! Tracks dropped on the queue panel land on the row they were dropped on. It
//! plays into a file, with its own folders, so nothing sounds.
use chilpa_api::Chilpa;
use chilpa_qt_drag::enqueue_at;
use std::path::Path;

const OUTPUT: &str = "file:capture";

/// A silent WAV long enough not to end while the test runs.
fn wave(dir: &Path, name: &str) -> String {
    let (path, data) = (dir.join(name), 4_410_000u32 * 4);
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    for half in [1u16, 2] { bytes.extend_from_slice(&half.to_le_bytes()); }
    for word in [44_100u32, 44_100 * 4] { bytes.extend_from_slice(&word.to_le_bytes()); }
    for half in [4u16, 16] { bytes.extend_from_slice(&half.to_le_bytes()); }
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    bytes.resize(44 + data as usize, 0);
    std::fs::write(&path, bytes).unwrap();
    path.display().to_string()
}

fn names(api: &Chilpa) -> Vec<String> {
    api.queue_order().into_iter().map(|index| Path::new(&api.queue_paths()[index]).file_stem().unwrap().to_string_lossy().into_owned()).collect()
}

// One test: the folders are the process's own.
#[test]
fn tracks_land_on_the_row_they_were_dropped_on() {
    let dir = std::env::temp_dir().join(format!("chilpa-drag-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (key, folder) in [("XDG_DATA_HOME", "data"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache")] {
        std::env::set_var(key, dir.join(folder));
    }
    let of = |name: &str| wave(&dir, &format!("{name}.wav"));
    {
        let mut api = Chilpa::new();
        api.play_tracks(&[of("1"), of("2"), of("3")], OUTPUT, true);
        api.set_paused(true);
        enqueue_at(&mut api, &[of("a"), of("b")], Some(2));
        assert_eq!(names(&api), ["1", "2", "a", "b", "3"]);
        enqueue_at(&mut api, &[of("c")], Some(0));
        assert_eq!(names(&api), ["1", "c", "2", "a", "b", "3"], "never before the one that plays");
        enqueue_at(&mut api, &[of("d")], None);
        enqueue_at(&mut api, &[of("e")], Some(99));
        assert_eq!(names(&api)[6..], ["d", "e"]);

        api.set_shuffle(true);
        let before = names(&api);
        enqueue_at(&mut api, &[of("f"), of("g")], Some(3));
        let after = names(&api);
        let mut dropped = after[3..5].to_vec();
        dropped.sort();
        assert_eq!(dropped, ["f", "g"], "shuffled too: {after:?}");
        assert_eq!(after.iter().filter(|name| !["f", "g"].contains(&name.as_str())).collect::<Vec<_>>(), before.iter().collect::<Vec<_>>());
        api.set_shuffle(false);
    }
    {
        // Opened again, the queue waits paused and nothing has sounded yet.
        let mut api = Chilpa::new();
        assert!(api.now_playing().playing && api.now_playing().paused);
        let before = names(&api);
        enqueue_at(&mut api, &[of("h")], Some(1));
        assert_eq!(names(&api)[..2], [before[0].clone(), "h".into()]);
        assert_eq!(names(&api)[2..], before[1..]);
        assert!(api.now_playing().paused, "it does not start by itself");
        api.clear_queue();
    }
    let _ = std::fs::remove_dir_all(dir);
}
