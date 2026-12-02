//! Two computers share one card through the facade: claims, approvals, covers and the device
//! view, on disposable libraries and a card in a temporary folder.
use chilpa_api::device_sync::Service;
use chilpa_library::{Library, PlaylistEntry};
use std::{path::{Path, PathBuf}, process::Command, time::{Duration, Instant}};

/// Each test runs in its own process and profile, and never looks for a real USB player.
fn isolated(name: &str, run: impl FnOnce()) {
    if std::env::var("CHILPA_DEVICE_TEST").as_deref() == Ok(name) { run(); return; }
    let profile = tempfile::tempdir().unwrap();
    let output = Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--nocapture"])
        .env("CHILPA_DEVICE_TEST", name).env("CHILPA_DEVICE_TEST_MOUNTED_ONLY", "1")
        .envs(chilpa_dirs::profile_environment(profile.path())).output().unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

/// One computer: its own library with two tracks of album "Record" and a playlist "Daily".
struct Computer { _directory: tempfile::TempDir, _library: Library, library_path: PathBuf, profiles: PathBuf }
impl Computer {
    fn new(contents: [&[u8]; 2]) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let library_path = directory.path().join("library.sqlite3");
        let library = Library::open(&library_path).unwrap();
        let source = library.source_id("local", "default").unwrap();
        library.connection().execute_batch("INSERT INTO albums(id,title,album_artist) VALUES (10,'Record','Artist')").unwrap();
        let mut tracks = Vec::new();
        for (index, bytes) in contents.into_iter().enumerate() {
            let path = directory.path().join(format!("track-{index}.flac"));
            std::fs::write(&path, bytes).unwrap();
            library.connection().execute("INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,disc_number,track_number,added_at) VALUES (?1,?2,?3,?4,'Artist',10,1,?1,1)",
                rusqlite::params![index as i64 + 1, source, path.to_str().unwrap(), format!("Track {index}")]).unwrap();
            tracks.push(path);
        }
        let playlist = library.create_playlist(source, "Daily", "").unwrap();
        let entries = [1i64, 2].map(|id| PlaylistEntry { track_id: Some(id), source_id: Some(source), external_id: tracks[id as usize - 1].to_str().unwrap().into() });
        library.set_playlist_entries(playlist, &entries).unwrap();
        let profiles = directory.path().join("profiles");
        Self { _directory: directory, _library: library, library_path, profiles }
    }
    fn service(&self, card: &Path) -> Service {
        let mut service = Service::new(self.library_path.clone(), self.profiles.clone());
        service.load().unwrap();
        wait(&mut service);
        service.select_destination("mounted").unwrap();
        service.add_profile("Card", card.to_str().unwrap()).unwrap();
        wait(&mut service);
        service.toggle(&daily(&service)).unwrap();
        service
    }
}
fn daily(service: &Service) -> String { service.options().iter().find(|row| row.name == "Daily").unwrap().id.clone() }
fn wait(service: &mut Service) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while service.status().busy { assert!(Instant::now() < deadline, "device task exceeded its deadline"); service.poll(); std::thread::sleep(Duration::from_millis(5)); }
    assert!(service.status().error.is_none(), "{:?}", service.status().error);
}
fn preview(service: &mut Service) -> String {
    service.preview(false).unwrap();
    wait(service);
    assert_eq!(service.status().phase, "review");
    service.status().plan.clone()
}
fn flac_files(card: &Path) -> usize {
    let (mut found, mut folders) = (0, vec![card.join("Music")]);
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() { folders.push(path); } else if path.extension().is_some_and(|e| e == "flac") { found += 1; }
        }
    }
    found
}

#[test]
fn a_second_computer_syncing_the_same_music_copies_only_its_playlist() {
    isolated("a_second_computer_syncing_the_same_music_copies_only_its_playlist", || {
        let card = tempfile::tempdir().unwrap();
        let desk = Computer::new([b"first audio", b"second audio"]);
        let mini = Computer::new([b"first audio", b"second audio"]);
        let mut first = desk.service(card.path());
        let token = preview(&mut first);
        assert_eq!(first.status().copies, 3);
        first.apply(&token, false).unwrap();
        wait(&mut first);
        let mut second = mini.service(card.path());
        let token = preview(&mut second);
        assert_eq!((second.status().copies, second.status().adopted), (1, 2));
        assert!(second.change_page(0, 200).iter().all(|row| row.kind == "playlist" && row.origin == "this"));
        second.apply(&token, false).unwrap();
        wait(&mut second);
        assert_eq!(flac_files(card.path()), 2);
        assert_eq!(std::fs::read_dir(card.path().join("Playlists")).unwrap().count(), 2);
        let identity = |computer: &Computer| std::fs::read(computer.profiles.join("instance.json")).unwrap();
        assert_ne!(identity(&desk), identity(&mini));
        // The first computer lets go: the music stays, because the second one still wants it.
        first.toggle(&daily(&first)).unwrap();
        first.set_removals(true).unwrap();
        let token = preview(&mut first);
        assert_eq!((first.status().removals_managed, first.status().released), (1, 2));
        assert!(first.apply(&token, false).is_err());
        first.apply_with_approvals(&token, true, false, false, false).unwrap();
        wait(&mut first);
        assert_eq!(flac_files(card.path()), 2);
    });
}

#[test]
fn files_chosen_in_device_are_removed_only_with_their_own_approval() {
    isolated("files_chosen_in_device_are_removed_only_with_their_own_approval", || {
        let card = tempfile::tempdir().unwrap();
        std::fs::write(card.path().join("unmanaged.flac"), b"foreign file").unwrap();
        let desk = Computer::new([b"first audio", b"second audio"]);
        let mut service = desk.service(card.path());
        let token = preview(&mut service);
        service.apply(&token, false).unwrap();
        wait(&mut service);
        service.read_device().unwrap();
        wait(&mut service);
        service.device_view("songs").unwrap();
        service.device_origin("foreign").unwrap();
        let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        assert_eq!(device["kind"], "folder");
        assert!(device["space"]["this"].as_u64().unwrap() > 0);
        let rows = device["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0]["title"].as_str(), rows[0]["origin"].as_str()), (Some("unmanaged"), Some("foreign")));
        service.device_origin("this").unwrap();
        let mine: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        assert!(service.device_toggle(mine["rows"][0]["id"].as_str().unwrap()).is_err());
        service.device_origin("foreign").unwrap();
        service.device_toggle(rows[0]["id"].as_str().unwrap()).unwrap();
        service.stage_device_removals().unwrap();
        let token = preview(&mut service);
        assert_eq!((service.status().removals_foreign, service.status().removals_managed), (1, 0));
        assert!(service.change_page(0, 200).iter().any(|row| row.approval == "foreign" && row.reason == "staged"));
        assert!(service.apply_with_approvals(&token, true, true, false, false).is_err());
        assert!(card.path().join("unmanaged.flac").exists());
        service.apply_with_approvals(&token, true, true, true, false).unwrap();
        wait(&mut service);
        assert!(!card.path().join("unmanaged.flac").exists());
        let device: serde_json::Value = serde_json::from_str(&service.device_json()).unwrap();
        assert_eq!((device["staged_count"].as_u64(), device["loaded"].as_bool()), (Some(0), Some(false)), "a sync drops the old snapshot and the chosen removals");
    });
}

#[test]
fn an_album_whose_files_carry_no_picture_gets_the_library_cover_as_cover_jpg() {
    isolated("an_album_whose_files_carry_no_picture_gets_the_library_cover_as_cover_jpg", || {
        let card = tempfile::tempdir().unwrap();
        let desk = Computer::new([b"first audio", b"second audio"]);
        let art = desk._directory.path().join("art.jpg");
        std::fs::write(&art, [0xFF, 0xD8, 0xFF, 0xE0, 0, 16]).unwrap();
        desk._library.connection().execute("UPDATE albums SET artwork_path=?1 WHERE id=10", [art.to_str().unwrap()]).unwrap();
        let mut service = desk.service(card.path());
        let token = preview(&mut service);
        assert_eq!(service.status().covers, 1);
        assert!(service.change_page(0, 200).iter().any(|row| row.kind == "cover"));
        service.apply(&token, false).unwrap();
        wait(&mut service);
        assert_eq!(std::fs::read(card.path().join("Music/Artist/Record/cover.jpg")).unwrap(), std::fs::read(&art).unwrap());
        preview(&mut service);
        assert_eq!((service.status().covers, service.change_count()), (0, 0));
    });
}
