use super::*;
use mtp_rs::{register_virtual_device, unregister_virtual_device, VirtualDeviceConfig, VirtualStorageConfig};
use mtp_rs::transport::virtual_device::registry::{rekey_virtual_object, rescan_virtual_device};

struct Fixture { directory:tempfile::TempDir, location:u64, serial:String }
impl Fixture {
    fn new(partial:bool) -> Self {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(directory.path().join("Sync/Music/Artist/Album")).unwrap();
        std::fs::write(directory.path().join("Sync/Music/Artist/Album/a.flac"), b"first").unwrap();
        let serial = format!("fixture-{}", directory.path().display());
        let config = VirtualDeviceConfig {
            serial:serial.clone(), watch_backing_dirs:false, event_poll_interval:Duration::ZERO,
            supports_partial_object:partial, supports_partial_object_64:partial,
            storages:vec![VirtualStorageConfig { description:"Card".into(), capacity:1024*1024*1024,
                backing_dir:directory.path().to_path_buf(),read_only:false }],
            ..Default::default()
        };
        let info = register_virtual_device(&config);
        Self { directory, location:info.location_id, serial }
    }
    fn open(&self) -> Mtp {
        let volume = volumes(self.location).unwrap().remove(0).id;
        Mtp::open(self.location, volume, RelativePath::new("Sync").unwrap()).unwrap()
    }
    fn file(&self) -> std::path::PathBuf { self.directory.path().join("Sync/Music/Artist/Album/a.flac") }
}
impl Drop for Fixture { fn drop(&mut self) { unregister_virtual_device(self.location); } }
fn song() -> RelativePath { RelativePath::new("Music/Artist/Album/a.flac").unwrap() }

#[test]
fn cached_ancestors_do_not_hide_same_size_media_edits() {
    for partial in [true,false] {
        let fixture = Fixture::new(partial);
        let mut device = fixture.open();
        let first = device.fingerprint(&song(), &Cancellation::default()).unwrap();
        assert!(!device.folders.borrow().is_empty());
        std::fs::write(fixture.file(), b"other").unwrap();
        rescan_virtual_device(&fixture.serial).unwrap();
        let second = device.fingerprint(&song(), &Cancellation::default()).unwrap();
        assert_ne!(first, second);
        assert_eq!(second.unwrap().size, 5);
    }
}

#[test]
fn rekeyed_folder_handles_are_resolved_again_within_the_same_session() {
    let fixture = Fixture::new(true);
    let mut device = fixture.open();
    assert!(device.stat(&song()).unwrap().is_some());
    rekey_virtual_object(&fixture.serial, std::path::Path::new("Sync/Music/Artist")).unwrap();
    assert!(device.stat(&song()).unwrap().is_some());
}

#[test]
fn moving_a_cached_folder_never_recreates_the_original_path() {
    let fixture = Fixture::new(true);
    let mut device = fixture.open();
    assert!(device.stat(&song()).unwrap().is_some());
    let old = fixture.directory.path().join("Sync/Music/Artist");
    let moved = fixture.directory.path().join("Sync/Music/Moved");
    std::fs::rename(&old, &moved).unwrap();
    rescan_virtual_device(&fixture.serial).unwrap();
    assert!(!matches!(device.stat(&song()), Ok(Some(_))));
    assert!(!old.exists());
    assert_eq!(std::fs::read(moved.join("Album/a.flac")).unwrap(),b"first");
}

#[test]
fn a_cached_folder_is_revalidated_when_it_is_the_requested_path() {
    let fixture = Fixture::new(true);
    let device = fixture.open();
    let path = RelativePath::new("Sync/Music/Artist/Album").unwrap();
    assert!(device.locate(&path).unwrap().is_some());
    let original = fixture.directory.path().join(path.as_str());
    std::fs::rename(&original, original.with_file_name("Moved album")).unwrap();
    rescan_virtual_device(&fixture.serial).unwrap();
    assert!(!matches!(device.locate(&path), Ok(Some(_))));
    assert!(!original.exists());
}

#[test]
fn folder_references_stay_bounded_across_many_albums() {
    let fixture = Fixture::new(true);
    for index in 0..FOLDER_CACHE_LIMIT {
        let folder = fixture.directory.path().join(format!("Sync/Music/Artist/Album-{index}"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a.flac"),b"file").unwrap();
    }
    let mut device = fixture.open();
    for index in 0..FOLDER_CACHE_LIMIT {
        let path = RelativePath::new(format!("Music/Artist/Album-{index}/a.flac")).unwrap();
        assert!(device.stat(&path).unwrap().is_some());
        assert!(device.folders.borrow().len() <= FOLDER_CACHE_LIMIT);
    }
}

#[test]
fn review_lists_each_folder_once_and_releases_its_snapshot() {
    let fixture = Fixture::new(true);
    for index in 0..64 {
        std::fs::write(fixture.file().with_file_name(format!("track-{index}.flac")), b"audio").unwrap();
    }
    let mut device = fixture.open();
    device.listing_calls.set(0);
    device.begin_review();
    let started = std::time::Instant::now();
    for index in 0..64 {
        let path = RelativePath::new(format!("Music/Artist/Album/track-{index}.flac")).unwrap();
        assert_eq!(device.stat(&path).unwrap().unwrap().size, 5);
    }
    let review_calls = device.listing_calls.get();
    let review_time = started.elapsed();
    assert_eq!(review_calls, 5);
    device.end_review();
    assert!(device.review.borrow().is_none());
    assert!(device.folders.borrow().is_empty());
    device.listing_calls.set(0);
    let started = std::time::Instant::now();
    for index in 0..64 {
        let path = RelativePath::new(format!("Music/Artist/Album/track-{index}.flac")).unwrap();
        assert_eq!(device.stat(&path).unwrap().unwrap().size, 5);
    }
    eprintln!("MTP review fixture: tracks=64 review_listings={review_calls} fresh_listings={} review_us={} fresh_us={}",
        device.listing_calls.get(), review_time.as_micros(), started.elapsed().as_micros());
    assert_eq!(device.listing_calls.get(), 68);
}

#[test]
fn a_walk_in_review_lists_each_folder_once() {
    let fixture = Fixture::new(true);
    for index in 0..100 {
        let album = fixture.directory.path().join(format!("Sync/Music/Artist {index}/Album"));
        std::fs::create_dir_all(&album).unwrap();
        std::fs::write(album.join("a.flac"), b"audio").unwrap();
    }
    let mut device = fixture.open();
    device.listing_calls.set(0);
    device.begin_review();
    let walked = chilpa_sync::walk(&mut device, &Cancellation::default()).unwrap();
    device.end_review();
    assert_eq!(walked.files.len(), 101);
    // The storage top to find the sync folder, then the sync folder, Music, 101 artists and their albums.
    assert_eq!(device.listing_calls.get(), 1 + 1 + 1 + 101 + 101);
}

/// One computer's side of a shared player: its journal, its library and its name for the artist.
struct Computer { _profile: tempfile::TempDir, sources: tempfile::TempDir, state: chilpa_sync::State, instance: chilpa_sync::Instance }
impl Computer {
    fn new(fixture: &Fixture, id: char, name: &str) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let mut state = chilpa_sync::State::open(&profile.path().join("sync.db")).unwrap();
        chilpa_sync::pair(&mut state, &mut fixture.open(), "Player", &Cancellation::default()).unwrap();
        Self { _profile: profile, sources: tempfile::tempdir().unwrap(), state, instance: chilpa_sync::Instance::new(&id.to_string().repeat(32), name).unwrap() }
    }
    fn track(&self, title: &str, artist: &str, bytes: &[u8]) -> chilpa_sync::Input {
        let source = self.sources.path().join(format!("{title}.flac"));
        std::fs::write(&source, bytes).unwrap();
        chilpa_sync::Input { id: title.into(), source, artist: artist.into(), album: "Help!".into(), title: title.into(), track_number: 1, position: None }
    }
    fn review(&self, device: &mut Mtp, inputs: &[chilpa_sync::Input]) -> chilpa_sync::Result<chilpa_sync::Plan> {
        let request = chilpa_sync::Request { instance: &self.instance, inputs, playlists: &[], covers: &[], removals: &[], kept: &[], remove_unselected: false, render: None };
        chilpa_sync::review(&self.state, device, &request, &Cancellation::default(), &mut |_| ())
    }
    fn sync(&mut self, device: &mut Mtp, plan: &chilpa_sync::Plan, cancel: &Cancellation, progress: &mut (dyn FnMut(chilpa_sync::Progress) + Send)) -> chilpa_sync::Result<()> {
        let all = chilpa_sync::Approvals { managed: true, other: true, foreign: true };
        chilpa_sync::synchronize_with_approvals(&mut self.state, device, plan, plan.id(), all, false, cancel, progress).map(|_| ())
    }
}

/// A player over USB refuses a name that matches another only without case. This computer's sync
/// stops before it creates `Music/THE BEATLES/`; another computer then creates `Music/The Beatles/`.
/// Recovery finds the step's path where the player spells it, and the next review and sync run.
#[test]
fn recovery_follows_a_folder_another_computer_created_in_other_case() {
    let fixture = Fixture::new(true);
    let mut desk = Computer::new(&fixture, 'a', "desk");
    let mut mini = Computer::new(&fixture, 'b', "mini");
    // Steps run in path order: the cut lands on the first artist, before the second one's folder.
    let mine = [desk.track("one", "A Band", b"desk band audio"), desk.track("two", "THE BEATLES", b"desk beatles audio")];
    let mut device = fixture.open();
    let plan = desk.review(&mut device, &mine).unwrap();
    let (stop, checks) = (Cancellation::default(), plan.actions().len());
    let mut reports = 0;
    let cut = desk.sync(&mut device, &plan, &stop, &mut |_| { reports += 1; if reports > checks { stop.cancel() } });
    assert!(cut.is_err() && desk.state.interrupted().unwrap());
    drop(device);
    let music = fixture.directory.path().join("Sync/Music");
    assert!(!music.join("THE BEATLES").exists());
    let mut device = fixture.open();
    let theirs = mini.review(&mut device, &[mini.track("three", "The Beatles", b"mini audio")]).unwrap();
    mini.sync(&mut device, &theirs, &Cancellation::default(), &mut |_| ()).unwrap();
    drop(device);
    let album = music.join("The Beatles/Help!");
    let placed: Vec<_> = std::fs::read_dir(&album).unwrap().flatten().map(|entry| entry.path()).collect();
    assert_eq!(placed.len(), 1);
    let mut device = fixture.open();
    assert_eq!(chilpa_sync::recover(&mut desk.state, &mut device, &Cancellation::default()).unwrap(), 2);
    assert!(!desk.state.interrupted().unwrap());
    let again = desk.review(&mut device, &mine).unwrap();
    desk.sync(&mut device, &again, &Cancellation::default(), &mut |_| ()).unwrap();
    drop(device);
    assert!(!music.join("THE BEATLES").exists());
    assert_eq!(std::fs::read(&placed[0]).unwrap(), b"mini audio", "the other computer's file is untouched");
    let mut names: Vec<String> = std::fs::read_dir(&album).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().all(|name| !name.starts_with(".chilpa-sync-")), "{names:?}");
}

#[test]
fn review_absence_is_not_reused_by_upload_or_removal() {
    let fixture = Fixture::new(true);
    let mut device = fixture.open();
    let path = RelativePath::new("Music/Artist/Album/new.flac").unwrap();
    device.begin_review();
    assert!(device.stat(&path).unwrap().is_none());
    let actual = fixture.file().with_file_name("new.flac");
    std::fs::write(&actual, b"foreign").unwrap();
    rescan_virtual_device(&fixture.serial).unwrap();
    assert!(device.write_new(&path, &mut b"ours".as_slice(), 4, &Cancellation::default(), &mut |_| ()).is_err());
    assert_eq!(std::fs::read(&actual).unwrap(), b"foreign");
    assert!(device.review.borrow().is_none());
    device.begin_review();
    assert!(device.stat(&song()).unwrap().is_some());
    device.end_review();
    std::fs::write(fixture.file(), b"other").unwrap();
    rescan_virtual_device(&fixture.serial).unwrap();
    let mut bytes = Vec::new();
    device.read(&song(), &mut bytes, &Cancellation::default()).unwrap();
    assert_eq!(bytes, b"other");
}

#[test]
fn discovery_matches_the_card_marker_without_picking_the_internal_volume() {
    let directory = tempfile::tempdir().unwrap();
    let internal = directory.path().join("internal");
    let card = directory.path().join("card");
    std::fs::create_dir(&internal).unwrap();
    std::fs::create_dir_all(card.join("Chilpa/.chilpa-sync")).unwrap();
    let target = "c".repeat(32);
    std::fs::write(card.join("Chilpa/.chilpa-sync/identity.json"), format!(r#"{{"version":1,"id":"{target}","name":"Card"}}"#)).unwrap();
    let config = VirtualDeviceConfig {
        serial:format!("discovery-{}", directory.path().display()), watch_backing_dirs:false, event_poll_interval:Duration::ZERO,
        storages:vec![VirtualStorageConfig { description:"Internal".into(), capacity:1024*1024, backing_dir:internal.clone(), read_only:false },
            VirtualStorageConfig { description:"MicroSD".into(), capacity:1024*1024, backing_dir:card.clone(), read_only:false }],
        ..Default::default()
    };
    let device = register_virtual_device(&config);
    let result = describe_identities(device.location_id, &[RelativePath::new("Chilpa").unwrap()], &Cancellation::default());
    unregister_virtual_device(device.location_id);
    let (description, identities) = result.unwrap();
    assert_eq!(description.volumes.len(), 2);
    assert_eq!(identities, vec![(description.volumes[1].id, "Chilpa".into(), target)]);
    assert!(!internal.join("Chilpa").exists());
    assert!(!card.join("Chilpa/.chilpa-sync/lock").exists());
}

#[test]
fn cancellation_stops_review_enumeration_and_a_new_job_can_reopen_the_snapshot() {
    let fixture = Fixture::new(true);
    let mut device = fixture.open();
    let cancel = Cancellation::default();
    device.set_cancellation(&cancel);
    device.begin_review();
    cancel.cancel();
    let before = device.listing_calls.get();
    assert!(matches!(device.stat(&song()), Err(crate::Error::Cancelled)));
    assert_eq!(device.listing_calls.get(), before);
    device.end_review();
    device.set_cancellation(&Cancellation::default());
    device.begin_review();
    assert!(device.stat(&song()).unwrap().is_some());
    device.end_review();
}

#[test]
fn a_player_finds_its_usb_node_by_vendor_product_and_serial() {
    let nodes = [
        UsbNode { vendor: 0x18d1, product: 0x4ee1, serial: Some("M21A".into()), bus: 3, address: 25 },
        UsbNode { vendor: 0x18d1, product: 0x4ee1, serial: Some("M21B".into()), bus: 3, address: 26 },
        UsbNode { vendor: 0x1234, product: 0x0001, serial: None, bus: 1, address: 4 },
        UsbNode { vendor: 0x1234, product: 0x0001, serial: None, bus: 1, address: 5 },
    ];
    assert_eq!(node_for(&nodes, 0x18d1, 0x4ee1, Some("M21B")), Some((3, 26)));
    assert_eq!(node_for(&nodes, 0x1234, 0x0001, None), None, "two players without serial are ambiguous");
    assert_eq!(node_for(&nodes[..3], 0x1234, 0x0001, None), Some((1, 4)));
    assert_eq!(node_for(&nodes, 0x9999, 0x0001, None), None);
}

#[test]
fn a_board_id_or_a_serial_is_never_a_player_name() {
    assert_eq!(label_for(Some(" M21 "), None), Some("M21".to_owned()));
    assert_eq!(label_for(Some("BOARD-ID_CID:0000_SN:00000000"), Some("1")), None);
    assert_eq!(label_for(Some("Player 0123ABCD"), Some("0123ABCD")), None);
    assert_eq!(label_for(Some("  "), None), None);
    assert_eq!(label_for(None, None), None);
}

#[test]
fn the_whole_storage_is_listed_in_the_same_session_and_the_root_stays_scoped() {
    let fixture = Fixture::new(true);
    let mut device = fixture.open();
    std::fs::create_dir_all(fixture.directory.path().join("Other")).unwrap();
    std::fs::write(fixture.directory.path().join("Other/old.mp3"), b"old").unwrap();
    rescan_virtual_device(&fixture.serial).unwrap();
    let cancel = Cancellation::default();
    let root = chilpa_sync::walk(&mut device, &cancel).unwrap();
    assert_eq!(root.files.keys().map(RelativePath::as_str).collect::<Vec<_>>(), ["Music/Artist/Album/a.flac"]);
    let whole = chilpa_sync::walk_storage(&mut device, &cancel).unwrap();
    assert_eq!(whole.prefix.as_ref().map(RelativePath::as_str), Some("Sync"));
    assert!(whole.files.contains_key(&RelativePath::new("Other/old.mp3").unwrap()));
    assert!(whole.files.contains_key(&RelativePath::new("Sync/Music/Artist/Album/a.flac").unwrap()));
    assert!(device.capacity_bytes().unwrap().is_some());
    assert!(device.stat(&song()).unwrap().is_some(), "the root scope returns after the storage walk");
}

/// Linux-written FAT32 can hold two names that differ only in accented-letter case. A lookup of an
/// exact name resolves to its own entry, a walk lists both, and only a spelling with no exact
/// entry and several case-blind matches is ambiguous.
#[test]
fn a_folder_with_case_twins_resolves_exact_names_and_lists_both() {
    let fixture = Fixture::new(true);
    let folder = fixture.directory.path().join("Sync/Music/Twins");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Ñá Ö.flac"), b"lower").unwrap();
    std::fs::write(folder.join("ÑÁ Ö.flac"), b"upper").unwrap();
    std::fs::write(folder.join("Solo Ö.flac"), b"single").unwrap();
    let at = |name: &str| RelativePath::new(format!("Music/Twins/{name}")).unwrap();
    for review in [false, true] {
        let mut device = fixture.open();
        if review { device.begin_review(); }
        assert_eq!(device.stat(&at("Ñá Ö.flac")).unwrap().unwrap().size, 5, "review={review}");
        assert_eq!(device.stat(&at("ÑÁ Ö.flac")).unwrap().unwrap().size, 5, "review={review}");
        let mut bytes = Vec::new();
        device.read(&at("ÑÁ Ö.flac"), &mut bytes, &Cancellation::default()).unwrap();
        assert_eq!(bytes, b"upper", "review={review}");
        assert!(device.stat(&at("ñÁ Ö.flac")).is_err(), "a third spelling is ambiguous, review={review}");
        assert_eq!(device.stat(&at("SOLO Ö.flac")).unwrap().unwrap().size, 6, "review={review}");
        let mut names: Vec<String> = device.list(Some(&RelativePath::new("Music/Twins").unwrap())).unwrap()
            .into_iter().map(|listed| listed.name).collect();
        names.sort();
        assert_eq!(names, ["Solo Ö.flac", "ÑÁ Ö.flac", "Ñá Ö.flac"], "review={review}");
        if review { device.end_review(); }
    }
    let mut device = fixture.open();
    device.begin_review();
    let walked = chilpa_sync::walk(&mut device, &Cancellation::default()).unwrap();
    device.end_review();
    assert_eq!(walked.files.iter().filter(|(path, _)| path.as_str().starts_with("Music/Twins/")).count(), 3);
}
