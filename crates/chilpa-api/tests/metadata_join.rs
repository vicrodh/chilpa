//! Two records of the library saved as the discs of one, end to end.
//!
//! One test on purpose: it points the library, the settings and the cache
//! at a temporary directory, and those belong to the whole process. Nothing
//! goes out to the network and nothing plays.

use chilpa_api::Chilpa;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn tagged(target: &Path, album: &str, title: &str, track: u32) {
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    let made = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=duration=0.2", "-c:a", "flac"])
        .args(["-metadata", &format!("title={title}"), "-metadata", &format!("album={album}")])
        .args(["-metadata", "artist=Someone", "-metadata", "album_artist=Someone", "-metadata", "disc=1/1"])
        .args(["-metadata", &format!("track={track}")])
        .arg(target).status().expect("ffmpeg is needed").success();
    assert!(made);
}

fn until(chilpa: &mut Chilpa, state: &str) {
    let limit = Instant::now() + Duration::from_secs(20);
    while Instant::now() < limit {
        if chilpa.metadata_poll().state == state { return; }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the editor never got to \"{state}\": {:?}", chilpa.metadata_view());
}

fn albums(chilpa: &mut Chilpa) -> Vec<(i64, String)> {
    chilpa.albums_sorted(chilpa_api::AlbumSort::Title, 100, 0).into_iter().map(|album| (album.id, album.title)).collect()
}

fn discs(chilpa: &mut Chilpa, album: i64) -> Vec<(u16, String)> {
    chilpa.album_track_rows(album).into_iter().map(|row| (row.disc, row.title)).collect()
}

#[test]
fn two_records_become_the_discs_of_one_and_stay_so() {
    let dir = std::env::temp_dir().join(format!("chilpa-api-metadata-join-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, at) in [("XDG_DATA_HOME", "data"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache")] {
        std::env::set_var(name, dir.join(at));
    }
    let music = dir.join("music");
    tagged(&music.join("Box/first/01.flac"), "Box: Disc 1 of 2", "One", 1);
    tagged(&music.join("Box/first/02.flac"), "Box: Disc 1 of 2", "Two", 2);
    tagged(&music.join("Box/second/01.flac"), "Box: Disc 2 of 2", "Three", 1);
    tagged(&music.join("Other/x/01.flac"), "Unrelated", "Four", 1);

    let mut chilpa = Chilpa::new();
    chilpa.scan(&music);
    let listed = albums(&mut chilpa);
    assert_eq!(listed.iter().map(|(_, title)| title.as_str()).collect::<Vec<_>>(), ["Box: Disc 1 of 2", "Box: Disc 2 of 2", "Unrelated"]);
    let (first, second, unrelated) = (listed[0].0, listed[1].0, listed[2].0);

    // records_in_unrelated_folders_are_refused_with_the_reason
    chilpa.metadata_open_set(&[first, unrelated], 0);
    let limit = Instant::now() + Duration::from_secs(20);
    while chilpa.metadata_view().error.is_empty() && Instant::now() < limit { chilpa.metadata_poll(); std::thread::sleep(Duration::from_millis(10)); }
    assert!(!chilpa.metadata_view().error.is_empty());
    assert_eq!(chilpa.metadata_view().state, "closed");

    // Picked in the other order, they are numbered by what they say.
    assert!(chilpa.metadata_open_set(&[second, first], 0));
    until(&mut chilpa, "ready");
    let view = chilpa.metadata_view().clone();
    assert_eq!(view.joined, [second, first]);
    assert_eq!(view.album.iter().find(|field| field.name == "title").unwrap().value, "Box");
    assert_eq!(view.tracks.len(), 3);
    assert!(view.dirty, "there is something to save without typing");
    assert!(chilpa.metadata_set_mode("sidecar"));
    assert!(chilpa.metadata_save(), "{}", chilpa.metadata_view().error);
    until(&mut chilpa, "closed");
    assert_eq!(chilpa.metadata_view().error, "");
    let whole = chilpa.metadata_view().album_id;

    let joined = [(1, "One".to_string()), (1, "Two".to_string()), (2, "Three".to_string())];
    assert_eq!(albums(&mut chilpa).iter().map(|(_, title)| title.as_str()).collect::<Vec<_>>(), ["Box", "Unrelated"]);
    assert_eq!(discs(&mut chilpa, whole), joined);

    // A scan reads the same from what the save left.
    chilpa.scan(&music);
    let listed = albums(&mut chilpa);
    assert_eq!(listed.iter().map(|(_, title)| title.as_str()).collect::<Vec<_>>(), ["Box", "Unrelated"]);
    assert_eq!(discs(&mut chilpa, listed[0].0), joined);

    // discs_given_one_number_stay_apart_and_the_editor_says_so
    for (folder, disc, title) in [("one", 1, "Five"), ("two", 2, "Six")] {
        tagged(&music.join(format!("Set/{folder}/01.flac")), &format!("Set: Disc {disc} of 2"), title, 1);
    }
    chilpa.scan(&music);
    let of = |chilpa: &mut Chilpa, title: &str| albums(chilpa).into_iter().find(|(_, name)| name == title).unwrap_or_else(|| panic!("no album {title}")).0;
    let (one, two) = (of(&mut chilpa, "Set: Disc 1 of 2"), of(&mut chilpa, "Set: Disc 2 of 2"));
    assert!(chilpa.metadata_open_set(&[one, two], 0));
    until(&mut chilpa, "ready");
    let last = chilpa.metadata_view().tracks.last().unwrap().id;
    assert!(chilpa.metadata_set_track(last, "disc_number", "1"));
    assert!(chilpa.metadata_set_mode("sidecar"));
    assert!(chilpa.metadata_save(), "{}", chilpa.metadata_view().error);
    until(&mut chilpa, "closed");
    // The list shows two records of one name as versions of each other, so
    // what tells them apart is what each holds.
    let set = of(&mut chilpa, "Set");
    assert_eq!(discs(&mut chilpa, set).len(), 1, "two discs one cannot be are apart");
    assert_ne!(chilpa.metadata_view().error, "", "and the editor says so");

    // a_join_that_is_refused_does_not_leave_another_record_s_form_open
    let unrelated = of(&mut chilpa, "Unrelated");
    assert!(chilpa.metadata_open(whole, 0));
    until(&mut chilpa, "ready");
    assert!(!chilpa.metadata_open_set(&[whole, unrelated], 0));
    let view = chilpa.metadata_view();
    assert_eq!((view.state, view.tracks.len(), view.error.is_empty()), ("closed", 0, false));

    // written_into_the_files_the_discs_are_one_without_any_sidecar
    for (folder, disc, title) in [("one", 1, "Seven"), ("two", 2, "Eight")] {
        tagged(&music.join(format!("Files/{folder}/01.flac")), &format!("Files: Disc {disc} of 2"), title, 1);
    }
    chilpa.scan(&music);
    let (one, two) = (of(&mut chilpa, "Files: Disc 1 of 2"), of(&mut chilpa, "Files: Disc 2 of 2"));
    assert!(chilpa.metadata_open_set(&[one, two], 0));
    until(&mut chilpa, "ready");
    assert!(chilpa.metadata_set_mode("files"));
    assert!(chilpa.metadata_save(), "{}", chilpa.metadata_view().error);
    until(&mut chilpa, "closed");
    assert_eq!(chilpa.metadata_view().error, "");
    let joined = [(1, "Seven".to_string()), (2, "Eight".to_string())];
    let whole = chilpa.metadata_view().album_id;
    assert_eq!(discs(&mut chilpa, whole), joined);
    assert!(!music.join("Files/one/.chilpa.json").exists() && !music.join("Files/two/.chilpa.json").exists());
    let files = of(&mut chilpa, "Files");
    chilpa.scan(&music);
    assert_eq!(discs(&mut chilpa, files), joined);

    // a_join_in_a_folder_with_another_album_leaves_that_one_as_it_was
    for (file, album, title, track) in [("1", "Flat: Disc 1", "Nine", 1), ("2", "Flat: Disc 2", "Ten", 1), ("3", "Neighbour", "Eleven", 1)] {
        tagged(&music.join(format!("Together/{file}.flac")), album, title, track);
    }
    chilpa.scan(&music);
    let (one, two) = (of(&mut chilpa, "Flat: Disc 1"), of(&mut chilpa, "Flat: Disc 2"));
    assert!(chilpa.metadata_open_set(&[one, two], 0));
    until(&mut chilpa, "ready");
    assert!(chilpa.metadata_set_mode("sidecar"));
    assert!(chilpa.metadata_save(), "{}", chilpa.metadata_view().error);
    until(&mut chilpa, "closed");
    assert_eq!(chilpa.metadata_view().error, "");
    for _ in 0..2 {
        let (flat, neighbor) = (of(&mut chilpa, "Flat"), of(&mut chilpa, "Neighbour"));
        assert_eq!(discs(&mut chilpa, flat), [(1, "Nine".to_string()), (2, "Ten".to_string())]);
        assert_eq!(discs(&mut chilpa, neighbor).len(), 1);
        chilpa.scan(&music);
    }

    // a_join_that_would_run_into_another_set_writes_nothing
    for (folder, disc) in [("three", 3), ("four", 4)] {
        tagged(&music.join(format!("Files/{folder}/01.flac")), &format!("Files: Disc {disc}"), folder, 1);
    }
    chilpa.scan(&music);
    let (three, four) = (of(&mut chilpa, "Files: Disc 3"), of(&mut chilpa, "Files: Disc 4"));
    assert!(chilpa.metadata_open_set(&[three, four], 0));
    until(&mut chilpa, "ready");
    assert!(chilpa.metadata_set_mode("sidecar"));
    assert!(!chilpa.metadata_save());
    assert!(chilpa.metadata_view().error.contains("Files"), "{}", chilpa.metadata_view().error);
    let files = of(&mut chilpa, "Files");
    assert_eq!(discs(&mut chilpa, files), joined, "the set beside is whole");
    assert!(!music.join("Files/three/.chilpa.json").exists());

    // nor_does_one_disc_saved_on_its_own_take_that_set_apart
    chilpa.metadata_close();
    assert!(chilpa.metadata_open(three, 0));
    until(&mut chilpa, "ready");
    let only = chilpa.metadata_view().tracks[0].id;
    assert!(chilpa.metadata_set_album("title", "Files") && chilpa.metadata_set_track(only, "disc_number", "3"));
    assert!(chilpa.metadata_set_mode("sidecar"));
    assert!(!chilpa.metadata_save());
    assert!(chilpa.metadata_view().error.contains("Files"));
    assert_eq!(discs(&mut chilpa, files), joined);
    let _ = std::fs::remove_dir_all(&dir);
}
