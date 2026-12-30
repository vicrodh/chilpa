//! Two computers, one card: the registry decides what is copied, claimed and removed.
use crate::case_blind::CaseBlind;
use crate::transport::{Mounted, Transport};
use chilpa_sync::*;
use std::path::{Path, PathBuf};

struct Computer { _profile: tempfile::TempDir, sources: tempfile::TempDir, state: State, instance: Instance, blind: bool }
impl Computer {
    fn new(card: &Path, id: char, name: &str) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let mut state = State::open(&profile.path().join("sync.db")).unwrap();
        pair(&mut state, &mut Mounted::open(card).unwrap(), "Card", &Cancellation::default()).unwrap();
        Self { _profile: profile, sources: tempfile::tempdir().unwrap(), state, instance: Instance::new(&id.to_string().repeat(32), name).unwrap(), blind: false }
    }
    /// The same card as a FAT or exFAT card reaches it: names match without ASCII case.
    fn case_blind(mut self) -> Self { self.blind = true; self }
    fn open(&self, card: &Path) -> Box<dyn Transport> {
        let device: Box<dyn Transport> = Box::new(Mounted::open(card).unwrap());
        if self.blind { Box::new(CaseBlind(device)) } else { device }
    }
    /// Another computer's library: its own path and key for the same bytes.
    fn input(&self, id: &str, bytes: &[u8]) -> Input {
        let source = self.sources.path().join(format!("{id}.flac"));
        std::fs::write(&source, bytes).unwrap();
        Input { id: format!("{}:{id}", self.instance.name), source, artist: "Artist".into(), album: "Album".into(), title: id.into(), track_number: 1, position: None }
    }
    fn track(&self, id: &str, bytes: &[u8], artist: &str, album: &str) -> Input {
        Input { artist: artist.into(), album: album.into(), ..self.input(id, bytes) }
    }
    fn plan(&self, card: &Path, inputs: &[Input], playlists: &[Playlist], removals: &[Removal], remove: bool) -> Plan {
        let request = Request { instance: &self.instance, inputs, playlists, covers: &[], removals, kept: &[], remove_unselected: remove, render: None };
        review(&self.state, self.open(card).as_mut(), &request, &Cancellation::default(), &mut |_| ()).unwrap()
    }
    fn plan_with(&self, card: &Path, inputs: &[Input], covers: &[Cover], remove: bool) -> Plan {
        let request = Request { instance: &self.instance, inputs, playlists: &[], covers, removals: &[], kept: &[], remove_unselected: remove, render: None };
        review(&self.state, self.open(card).as_mut(), &request, &Cancellation::default(), &mut |_| ()).unwrap()
    }
    fn sync(&mut self, card: &Path, plan: &Plan, approvals: Approvals) -> Result<()> {
        let mut device = self.open(card);
        synchronize_with_approvals(&mut self.state, device.as_mut(), plan, plan.id(), approvals, false, &Cancellation::default(), &mut |_| ()).map(|_| ())
    }
}
const ALL: Approvals = Approvals { managed: true, other: true, foreign: true };
fn music(card: &Path) -> Vec<PathBuf> {
    let (mut found, mut folders) = (Vec::new(), vec![card.join("Music")]);
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() { folders.push(path); } else if path.extension().is_some_and(|e| e == "flac") { found.push(path); }
        }
    }
    found.sort();
    found
}
fn registry(card: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(card.join(".chilpa-sync/manifest.json")).unwrap()).unwrap()
}
fn copies(plan: &Plan) -> usize { plan.actions().iter().filter(|action| matches!(action, Action::Copy { .. })).count() }

#[test]
fn a_second_computer_claims_music_the_first_one_copied_instead_of_copying_it_again() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mut mini = Computer::new(card.path(), 'b', "mini");
    let first = desk.plan(card.path(), &[desk.input("one", b"same audio")], &[], &[], false);
    assert_eq!(copies(&first), 1);
    desk.sync(card.path(), &first, ALL).unwrap();
    let theirs = mini.input("one", b"same audio");
    let second = mini.plan(card.path(), &[theirs.clone()], &[], &[], false);
    assert_eq!((copies(&second), second.adopted()), (0, 1));
    assert!(second.source_bytes_hashed() > 0, "a size already on the card is hashed to compare content");
    mini.sync(card.path(), &second, ALL).unwrap();
    assert_eq!(music(card.path()).len(), 1);
    let files = registry(card.path());
    let claims = files["files"].as_object().unwrap().values().next().unwrap()["claims"].as_array().unwrap().len();
    assert_eq!(claims, 2);
    let again = mini.plan(card.path(), &[theirs], &[], &[], false);
    assert_eq!((copies(&again), again.adopted(), again.source_bytes_hashed()), (0, 0, 0), "the claim and the hash are remembered");
}

#[test]
fn a_file_leaves_the_card_only_when_no_computer_still_wants_it() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mut mini = Computer::new(card.path(), 'b', "mini");
    let first = desk.plan(card.path(), &[desk.input("one", b"same audio")], &[], &[], false);
    desk.sync(card.path(), &first, ALL).unwrap();
    let second = mini.plan(card.path(), &[mini.input("one", b"same audio")], &[], &[], false);
    mini.sync(card.path(), &second, ALL).unwrap();
    let released = desk.plan(card.path(), &[], &[], &[], true);
    assert_eq!((released.deletion_count(), released.released()), (0, 1));
    desk.sync(card.path(), &released, ALL).unwrap();
    assert_eq!(music(card.path()).len(), 1, "the other computer still wants it");
    let removed = mini.plan(card.path(), &[], &[], &[], true);
    assert_eq!(removed.removals(), Removals { managed: 1, other: 0, foreign: 0 });
    assert!(mini.sync(card.path(), &removed, Approvals::default()).is_err());
    mini.sync(card.path(), &removed, ALL).unwrap();
    assert!(music(card.path()).is_empty());
}

#[test]
fn new_copies_are_named_without_the_library_id() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mini = Computer::new(card.path(), 'b', "mini");
    let plan = desk.plan(card.path(), &[desk.input("one", b"first audio")], &[], &[], false);
    desk.sync(card.path(), &plan, ALL).unwrap();
    let name = music(card.path())[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with("01 - one--m") && name.len() == "01 - one--".len() + 16 + ".flac".len(), "{name}");
    // Same size, other content: the review reads it to compare, so it is named by content.
    let plan = mini.plan(card.path(), &[mini.input("two", b"other audio")], &[], &[], false);
    let Action::Copy { path, .. } = &plan.actions()[0] else { panic!("a copy") };
    use sha2::Digest;
    let digest = format!("{:x}", sha2::Sha256::digest(b"other audio"));
    assert!(path.as_str().ends_with(&format!("--{}.flac", &digest[..16])), "{path}");
}

#[test]
fn an_unregistered_chilpa_file_is_claimed_by_the_content_prefix_in_its_name() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    use sha2::Digest;
    let digest = format!("{:x}", sha2::Sha256::digest(b"legacy audio"));
    let legacy = card.path().join(format!("Music/Artist/Album/01 - one--1234567890abcdef-{}.flac", &digest[..16]));
    std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    std::fs::write(&legacy, b"legacy audio").unwrap();
    let plan = desk.plan(card.path(), &[desk.input("one", b"legacy audio")], &[], &[], false);
    assert_eq!((copies(&plan), plan.adopted()), (0, 1));
    desk.sync(card.path(), &plan, ALL).unwrap();
    let stored = &registry(card.path())["files"][format!("Music/Artist/Album/01 - one--1234567890abcdef-{}.flac", &digest[..16])];
    assert_eq!((stored["origin"].as_str(), stored["sha256"].as_str()), (Some(""), Some(digest.as_str())));
}

#[test]
fn music_a_legacy_sync_copied_keeps_its_names_and_is_not_copied_again() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let input = desk.input("one", b"legacy audio");
    let cancel = Cancellation::default();
    let legacy = prepare(&desk.state, &mut Mounted::open(card.path()).unwrap(), &[input.clone()], &[], false, &cancel).unwrap();
    synchronize(&mut desk.state, &mut Mounted::open(card.path()).unwrap(), &legacy, legacy.id(), false, &cancel, &mut |_| ()).unwrap();
    let before = music(card.path());
    assert!(!card.path().join(".chilpa-sync/manifest.json").exists());
    let plan = desk.plan(card.path(), &[input], &[], &[], false);
    assert!(plan.actions().is_empty());
    assert_eq!(plan.unchanged_files(), 1);
    assert!(card.path().join(".chilpa-sync/manifest.json").is_file(), "the first review writes the registry");
    desk.sync(card.path(), &plan, ALL).unwrap();
    assert_eq!(music(card.path()), before, "nothing on the card is renamed");
}

#[test]
fn copies_of_the_same_content_converge_on_the_oldest_claimed_one() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mut mini = Computer::new(card.path(), 'b', "mini");
    let cancel = Cancellation::default();
    // Both computers synced with the old naming, each its own copy and its own playlist.
    let legacy = |computer: &mut Computer| {
        let input = computer.input("one", b"shared audio");
        let list = Playlist { id: format!("{}-list", computer.instance.name), name: format!("{} list", computer.instance.name), tracks: vec![input.id.clone()] };
        let plan = prepare(&computer.state, &mut Mounted::open(card.path()).unwrap(), &[input.clone()], &[list.clone()], false, &cancel).unwrap();
        synchronize(&mut computer.state, &mut Mounted::open(card.path()).unwrap(), &plan, plan.id(), false, &cancel, &mut |_| ()).unwrap();
        (input, list)
    };
    let (desk_input, desk_list) = legacy(&mut desk);
    let (mini_input, mini_list) = legacy(&mut mini);
    assert_eq!(music(card.path()).len(), 2);
    let plan = desk.plan(card.path(), &[desk_input.clone()], &[desk_list.clone()], &[], false);
    assert!(plan.actions().is_empty(), "the other computer's copy is not registered yet");
    desk.sync(card.path(), &plan, ALL).unwrap();
    // The second registration happens a later second, so its copy is the younger one.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let plan = mini.plan(card.path(), &[mini_input], &[mini_list], &[], false);
    assert_eq!(plan.removals(), Removals { managed: 1, other: 0, foreign: 0 });
    assert!(plan.actions().iter().any(|action| matches!(action, Action::Remove { info, .. } if info.reason == Reason::Duplicate)));
    assert!(plan.actions().iter().any(|action| matches!(action, Action::Copy { replaces: true, info, .. } if info.kind == AssetKind::Playlist)),
        "its playlist moves to the kept copy in the same plan");
    mini.sync(card.path(), &plan, ALL).unwrap();
    let left = music(card.path());
    assert_eq!(left.len(), 1);
    let list = std::fs::read_dir(card.path().join("Playlists")).unwrap().flatten().map(|entry| entry.path())
        .find(|path| path.to_string_lossy().contains("mini list")).unwrap();
    let text = std::fs::read_to_string(list).unwrap();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        assert_eq!(card.path().join("Playlists").join(line).canonicalize().unwrap(), left[0].canonicalize().unwrap());
    }
    let plan = desk.plan(card.path(), &[desk_input], &[desk_list], &[], false);
    assert!(plan.actions().is_empty(), "the kept copy was the first computer's");
}

/// Every file on the card with its bytes, registry and staging included.
fn snapshot(card: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let (mut found, mut folders) = (Vec::new(), vec![card.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(&folder).unwrap().flatten().map(|entry| entry.path()) {
            if path.is_dir() { folders.push(path); } else { let bytes = std::fs::read(&path).unwrap(); found.push((path, bytes)); }
        }
    }
    found.sort();
    found
}

#[test]
fn a_stale_review_cannot_remove_a_file_another_computer_claimed_since() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mut mini = Computer::new(card.path(), 'b', "mini");
    let first = desk.plan(card.path(), &[desk.input("one", b"same audio")], &[], &[], false);
    desk.sync(card.path(), &first, ALL).unwrap();
    // The desk reviews a plan that removes the file nobody else wants yet.
    let stale = desk.plan(card.path(), &[], &[], &[], true);
    assert_eq!(stale.removals(), Removals { managed: 1, other: 0, foreign: 0 });
    // The mini claims that file and commits before the desk applies its review.
    let claim = mini.plan(card.path(), &[mini.input("one", b"same audio")], &[], &[], false);
    assert_eq!((copies(&claim), claim.adopted()), (0, 1));
    mini.sync(card.path(), &claim, ALL).unwrap();
    let after_claim = snapshot(card.path());
    assert_eq!(music(card.path()).len(), 1);
    let refused = desk.sync(card.path(), &stale, ALL).expect_err("a review older than the registry must not apply");
    assert!(refused.to_string().contains("another Chilpa changed this storage after the review"), "unexpected error: {refused}");
    assert_eq!(snapshot(card.path()), after_claim, "the refused sync touched the card");
    assert_eq!(music(card.path()).len(), 1, "the claimed file is still there");
}

/// Each computer synced with the old naming: its own copy of the same bytes and its own playlist.
fn legacy_copy(card: &Path, computer: &mut Computer) -> (Input, Playlist) {
    let cancel = Cancellation::default();
    let input = computer.input("one", b"shared audio");
    let list = Playlist { id: format!("{}-list", computer.instance.name), name: format!("{} list", computer.instance.name), tracks: vec![input.id.clone()] };
    let plan = prepare(&computer.state, &mut Mounted::open(card).unwrap(), &[input.clone()], &[list.clone()], false, &cancel).unwrap();
    synchronize(&mut computer.state, &mut Mounted::open(card).unwrap(), &plan, plan.id(), false, &cancel, &mut |_| ()).unwrap();
    (input, list)
}

#[test]
fn a_duplicate_another_computer_claims_is_never_removed_by_this_one() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mut mini = Computer::new(card.path(), 'b', "mini");
    let (desk_input, desk_list) = legacy_copy(card.path(), &mut desk);
    let (mini_input, mini_list) = legacy_copy(card.path(), &mut mini);
    let first = desk.plan(card.path(), &[desk_input.clone()], &[desk_list.clone()], &[], false);
    desk.sync(card.path(), &first, ALL).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    // The mini reviews, which registers and claims its younger copy, but has not converged yet.
    let _ = mini.plan(card.path(), &[mini_input.clone()], &[mini_list.clone()], &[], false);
    assert_eq!(music(card.path()).len(), 2);
    let plan = desk.plan(card.path(), &[desk_input], &[desk_list], &[], true);
    assert_eq!(plan.removals(), Removals::default(), "a copy only the other computer claims is not this one's to remove");
    assert!(!plan.actions().iter().any(|action| matches!(action, Action::Remove { .. })));
    desk.sync(card.path(), &plan, ALL).unwrap();
    assert_eq!(music(card.path()).len(), 2, "the mini's playlist still names its own copy");
    // The mini then converges on the desk's older copy by itself.
    let plan = mini.plan(card.path(), &[mini_input], &[mini_list], &[], false);
    assert_eq!(plan.removals(), Removals { managed: 1, other: 0, foreign: 0 });
    mini.sync(card.path(), &plan, ALL).unwrap();
    assert_eq!(music(card.path()).len(), 1);
}

#[test]
fn a_duplicate_nobody_claims_leaves_with_the_next_sync() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mut mini = Computer::new(card.path(), 'b', "mini");
    let (desk_input, desk_list) = legacy_copy(card.path(), &mut desk);
    let (mini_input, mini_list) = legacy_copy(card.path(), &mut mini);
    let first = desk.plan(card.path(), &[desk_input.clone()], &[desk_list.clone()], &[], false);
    desk.sync(card.path(), &first, ALL).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let _ = mini.plan(card.path(), &[mini_input], &[mini_list], &[], false);
    // The same instance paired again from a fresh profile: its review drops the claims it cannot vouch for.
    let again = Computer::new(card.path(), 'b', "mini");
    let _ = again.plan(card.path(), &[], &[], &[], false);
    assert_eq!(music(card.path()).len(), 2);
    let plan = desk.plan(card.path(), &[desk_input], &[desk_list], &[], false);
    assert_eq!(plan.removals(), Removals { managed: 1, other: 0, foreign: 0 });
    assert!(plan.actions().iter().any(|action| matches!(action, Action::Remove { info, .. }
        if info.reason == Reason::Duplicate && info.origin == Origin::Other("b".repeat(32)))));
    desk.sync(card.path(), &plan, Approvals { managed: true, other: false, foreign: false }).unwrap();
    assert_eq!(music(card.path()).len(), 1);
}

#[test]
fn files_chosen_in_device_leave_only_with_their_own_approval() {
    let card = tempfile::tempdir().unwrap();
    let root = card.path().join("Chilpa");
    std::fs::create_dir_all(root.join("Music/Old")).unwrap();
    std::fs::create_dir_all(card.path().join("Podcasts")).unwrap();
    std::fs::write(card.path().join("Podcasts/old.mp3"), b"outside").unwrap();
    std::fs::write(root.join("Music/Old/stray.mp3"), b"inside").unwrap();
    let mut desk = Computer::new(&root, 'a', "desk");
    let mine = desk.input("one", b"mine");
    let plan = desk.plan(&root, &[mine.clone()], &[], &[], false);
    desk.sync(&root, &plan, ALL).unwrap();
    let owned = music(&root).remove(0).strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
    let open = || Mounted::open_in(&root, Some(card.path())).unwrap();
    let removals = [
        Removal { path: RelativePath::new("Podcasts/old.mp3").unwrap(), storage: true, size: 7, from_chilpa: false },
        Removal { path: RelativePath::new("Music/Old/stray.mp3").unwrap(), storage: false, size: 6, from_chilpa: false },
        Removal { path: RelativePath::new(owned).unwrap(), storage: false, size: 4, from_chilpa: false },
    ];
    let request = Request { instance: &desk.instance, inputs: &[mine], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
    let plan = review(&desk.state, &mut open(), &request, &Cancellation::default(), &mut |_| ()).unwrap();
    assert_eq!((plan.removals(), plan.kept_staged()), (Removals { managed: 0, other: 0, foreign: 2 }, 1), "this computer's music leaves by deselecting it");
    let managed = Approvals { managed: true, ..Approvals::default() };
    assert!(synchronize_with_approvals(&mut desk.state, &mut open(), &plan, plan.id(), managed, false, &Cancellation::default(), &mut |_| ()).is_err());
    assert!(card.path().join("Podcasts/old.mp3").exists());
    synchronize_with_approvals(&mut desk.state, &mut open(), &plan, plan.id(), ALL, false, &Cancellation::default(), &mut |_| ()).unwrap();
    assert!(!card.path().join("Podcasts/old.mp3").exists() && !root.join("Music/Old/stray.mp3").exists());
    assert_eq!(music(&root).len(), 1);
}

#[test]
fn a_file_chosen_at_the_top_of_the_sync_folder_is_removed_by_an_approved_sync() {
    let card = tempfile::tempdir().unwrap();
    let root = card.path().join("Chilpa");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("notes.txt"), b"top").unwrap();
    let mut desk = Computer::new(&root, 'a', "desk");
    let open = || Mounted::open_in(&root, Some(card.path())).unwrap();
    let removals = [Removal { path: RelativePath::new("notes.txt").unwrap(), storage: false, size: 3, from_chilpa: false }];
    let request = Request { instance: &desk.instance, inputs: &[], playlists: &[], covers: &[], removals: &removals, kept: &[], remove_unselected: false, render: None };
    let plan = review(&desk.state, &mut open(), &request, &Cancellation::default(), &mut |_| ()).unwrap();
    assert_eq!(plan.removals(), Removals { managed: 0, other: 0, foreign: 1 });
    synchronize_with_approvals(&mut desk.state, &mut open(), &plan, plan.id(), ALL, false, &Cancellation::default(), &mut |_| ()).unwrap();
    assert!(!root.join("notes.txt").exists());
    assert!(std::fs::read_dir(&root).unwrap().all(|entry| !entry.unwrap().file_name().to_string_lossy().starts_with(".chilpa-sync-")), "no stage or backup is left behind");
}

fn cover_copies(plan: &Plan) -> usize {
    plan.actions().iter().filter(|action| matches!(action, Action::Copy { info, .. } if info.kind == AssetKind::Cover)).count()
}

#[test]
fn an_album_without_embedded_art_gets_one_cover_that_leaves_with_its_music() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let one = desk.input("one", b"audio one");
    let mut two = desk.input("two", b"audio two!");
    two.track_number = 2;
    let art = desk.sources.path().join("art.jpg");
    std::fs::write(&art, [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]).unwrap();
    let covers = [Cover { artist: "Artist".into(), album: "Album".into(), source: art.clone() }];
    let plan = desk.plan_with(card.path(), &[one.clone(), two.clone()], &covers, false);
    assert_eq!(cover_copies(&plan), 1);
    desk.sync(card.path(), &plan, ALL).unwrap();
    assert_eq!(std::fs::read(card.path().join("Music/Artist/Album/cover.jpg")).unwrap(), std::fs::read(&art).unwrap());
    assert!(desk.plan_with(card.path(), &[one, two], &covers, false).actions().is_empty());
    let gone = desk.plan_with(card.path(), &[], &[], true);
    assert_eq!(gone.deletion_count(), 3);
    desk.sync(card.path(), &gone, ALL).unwrap();
    assert!(!card.path().join("Music/Artist/Album/cover.jpg").exists());
}

#[test]
fn a_cover_picture_already_in_the_folder_is_left_alone() {
    let card = tempfile::tempdir().unwrap();
    let desk = Computer::new(card.path(), 'a', "desk");
    std::fs::create_dir_all(card.path().join("Music/Artist/Album")).unwrap();
    std::fs::write(card.path().join("Music/Artist/Album/Folder.JPG"), b"mine").unwrap();
    let art = desk.sources.path().join("art.jpg");
    std::fs::write(&art, [0xFF, 0xD8, 0xFF, 0xE0]).unwrap();
    let covers = [Cover { artist: "Artist".into(), album: "Album".into(), source: art }];
    let plan = desk.plan_with(card.path(), &[desk.input("one", b"audio")], &covers, false);
    assert_eq!((plan.kept_covers(), cover_copies(&plan)), (1, 0));
}

#[test]
fn a_hand_placed_cover_jpg_is_never_replaced_or_removed() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let folder = card.path().join("Music/Artist/Album");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("cover.jpg"), b"mine").unwrap();
    let art = desk.sources.path().join("art.jpg");
    std::fs::write(&art, [0xFF, 0xD8, 0xFF, 0xE0, 9]).unwrap();
    let covers = [Cover { artist: "Artist".into(), album: "Album".into(), source: art }];
    let one = desk.input("one", b"audio");
    let plan = desk.plan_with(card.path(), &[one.clone()], &covers, false);
    assert_eq!((plan.kept_covers(), cover_copies(&plan)), (1, 0));
    desk.sync(card.path(), &plan, ALL).unwrap();
    let gone = desk.plan_with(card.path(), &[], &[], true);
    desk.sync(card.path(), &gone, ALL).unwrap();
    assert_eq!(std::fs::read(folder.join("cover.jpg")).unwrap(), b"mine");
}

fn card_cover(desk: &Computer) -> (PathBuf, [Cover; 1]) {
    let art = desk.sources.path().join("art.jpg");
    std::fs::write(&art, [0xFF, 0xD8, 0xFF, 0xE0, 1]).unwrap();
    (art.clone(), [Cover { artist: "Artist".into(), album: "Album".into(), source: art }])
}

#[test]
fn a_cover_changed_on_the_device_is_left_alone_and_unclaimed() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let one = desk.input("one", b"audio one");
    let (_, covers) = card_cover(&desk);
    let plan = desk.plan_with(card.path(), &[one.clone()], &covers, false);
    desk.sync(card.path(), &plan, ALL).unwrap();
    let cover = card.path().join("Music/Artist/Album/cover.jpg");
    std::fs::write(&cover, b"edited by hand, another size").unwrap();
    let again = desk.plan_with(card.path(), &[one], &covers, false);
    assert_eq!((again.kept_covers(), cover_copies(&again)), (1, 0));
    desk.sync(card.path(), &again, ALL).unwrap();
    let gone = desk.plan_with(card.path(), &[], &[], true);
    assert_eq!(gone.deletion_count(), 1);
    desk.sync(card.path(), &gone, ALL).unwrap();
    assert_eq!(std::fs::read(&cover).unwrap(), b"edited by hand, another size");
}

#[test]
fn a_cover_another_computer_placed_is_claimed_not_copied_again() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mini = Computer::new(card.path(), 'b', "mini");
    let (_, covers) = card_cover(&desk);
    let first = desk.plan_with(card.path(), &[desk.input("one", b"audio one")], &covers, false);
    desk.sync(card.path(), &first, ALL).unwrap();
    // Art of another size: only the claims rule keeps the mini from replacing the desk's cover.
    let art = mini.sources.path().join("art.jpg");
    std::fs::write(&art, [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]).unwrap();
    let theirs = [Cover { artist: "Artist".into(), album: "Album".into(), source: art }];
    let second = mini.plan_with(card.path(), &[mini.input("one", b"audio one")], &theirs, false);
    assert_eq!((copies(&second), cover_copies(&second), second.kept_covers()), (0, 0, 0));
    assert_eq!(second.adopted(), 2, "the track and the cover are claimed");
}

#[test]
fn a_cover_stays_while_its_folders_music_stays() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let one = desk.input("one", b"audio one");
    let mut two = desk.input("two", b"audio two!");
    two.track_number = 2;
    let (_, covers) = card_cover(&desk);
    let plan = desk.plan_with(card.path(), &[one.clone(), two], &covers, false);
    desk.sync(card.path(), &plan, ALL).unwrap();
    let fewer = desk.plan_with(card.path(), &[one], &[], true);
    assert_eq!(fewer.deletion_count(), 1);
    desk.sync(card.path(), &fewer, ALL).unwrap();
    assert!(card.path().join("Music/Artist/Album/cover.jpg").exists());
}

/// Every registry key names a file the card holds under exactly that spelling.
fn keys_on_card(card: &Path) -> bool {
    registry(card)["files"].as_object().unwrap().keys().all(|key| card.join(key).is_file())
}

#[test]
fn a_picture_in_a_folder_that_differs_in_case_is_left_alone() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk").case_blind();
    std::fs::create_dir_all(card.path().join("Music/ARTIST/album")).unwrap();
    std::fs::write(card.path().join("Music/ARTIST/album/Cover.JPG"), b"mine").unwrap();
    let (_, covers) = card_cover(&desk);
    let one = desk.input("one", b"audio");
    let plan = desk.plan_with(card.path(), &[one.clone()], &covers, false);
    assert_eq!((plan.kept_covers(), cover_copies(&plan)), (1, 0));
    desk.sync(card.path(), &plan, ALL).unwrap();
    let again = desk.plan_with(card.path(), &[one], &covers, false);
    assert!(again.actions().is_empty(), "the track stays where the card filed it: {:?}", again.actions());
    assert_eq!(music(card.path()).len(), 1);
    assert_eq!(std::fs::read(card.path().join("Music/ARTIST/album/Cover.JPG")).unwrap(), b"mine");
    assert!(keys_on_card(card.path()));
}

#[test]
fn music_filed_under_another_spelling_of_its_folder_is_not_copied_again() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk").case_blind();
    let mut mini = Computer::new(card.path(), 'b', "mini").case_blind();
    let plan = mini.plan(card.path(), &[mini.track("one", b"mini audio", "The Beatles", "Help!")], &[], &[], false);
    mini.sync(card.path(), &plan, ALL).unwrap();
    // The desk's tags spell the artist in capitals; the card files the copy in the folder it has.
    let mine = desk.track("two", b"desk audio!", "THE BEATLES", "Help!");
    let plan = desk.plan(card.path(), &[mine.clone()], &[], &[], false);
    assert_eq!(copies(&plan), 1);
    desk.sync(card.path(), &plan, ALL).unwrap();
    let again = desk.plan(card.path(), &[mine], &[], &[], false);
    assert!(again.actions().is_empty(), "{:?}", again.actions());
    assert_eq!(music(card.path()).len(), 2);
    assert!(keys_on_card(card.path()), "the registry names each file as the card spells it");
}

#[test]
fn music_under_an_accented_folder_spelled_in_other_case_is_not_copied_again() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk").case_blind();
    let mut mini = Computer::new(card.path(), 'b', "mini").case_blind();
    let plan = mini.plan(card.path(), &[mini.track("one", b"mini audio", "Ñá Ö", "Éx Ü")], &[], &[], false);
    mini.sync(card.path(), &plan, ALL).unwrap();
    // The card folds accented letters too: `ÑÁ Ö/ÉX Ü` is the folder it already has.
    let mine = desk.track("two", b"desk audio!", "ÑÁ Ö", "ÉX Ü");
    let plan = desk.plan(card.path(), &[mine.clone()], &[], &[], false);
    let Action::Copy { path, .. } = &plan.actions()[0] else { panic!("a copy") };
    // As the card holds it: macOS lists names on FAT and exFAT decomposed, Chilpa composes them.
    let only = |folder: &Path| {
        let names: Vec<String> = std::fs::read_dir(folder).unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap()).filter(|name| !name.starts_with("._")).collect();
        assert_eq!(names.len(), 1, "{names:?}");
        chilpa_sync::compose(&names[0]).into_owned()
    };
    let artist = only(&card.path().join("Music"));
    let album = only(&card.path().join("Music").join(&artist));
    assert_eq!(chilpa_sync::fold_case(&artist), chilpa_sync::fold_case("Ñá Ö"));
    assert!(path.as_str().starts_with(&format!("Music/{artist}/{album}/")), "{path}");
    desk.sync(card.path(), &plan, ALL).unwrap();
    let again = desk.plan(card.path(), &[mine], &[], &[], false);
    assert!(again.actions().is_empty(), "{:?}", again.actions());
    assert_eq!(music(card.path()).len(), 2);
    assert!(keys_on_card(card.path()), "the registry names each file as the card spells it");
}

#[test]
fn a_registry_and_history_spelled_unlike_the_card_follow_the_card() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let mine = desk.track("one", b"audio", "THE BEATLES", "Help!");
    let plan = desk.plan(card.path(), &[mine.clone()], &[], &[], false);
    desk.sync(card.path(), &plan, ALL).unwrap();
    // As an earlier sync left a FAT card: the copy sits in the folder the card already had.
    std::fs::rename(card.path().join("Music/THE BEATLES"), card.path().join("Music/The Beatles")).unwrap();
    let mut desk = desk.case_blind();
    let again = desk.plan(card.path(), &[mine.clone()], &[], &[], false);
    assert!(again.actions().is_empty(), "{:?}", again.actions());
    desk.sync(card.path(), &again, ALL).unwrap();
    assert!(keys_on_card(card.path()));
    let settled = desk.plan(card.path(), &[mine], &[], &[], false);
    assert!(settled.actions().is_empty() && settled.adopted() == 0);
    assert_eq!(music(card.path()).len(), 1);
}

#[test]
fn an_unselected_track_kept_on_the_card_stays_claimed_when_its_history_spells_the_folder_otherwise() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk");
    let plan = desk.plan(card.path(), &[desk.track("one", b"audio", "THE BEATLES", "Help!")], &[], &[], false);
    desk.sync(card.path(), &plan, ALL).unwrap();
    std::fs::rename(card.path().join("Music/THE BEATLES"), card.path().join("Music/The Beatles")).unwrap();
    let mut desk = desk.case_blind();
    // Out of the selection with "remove unselected" off: the track stays on the card, and stays this computer's.
    for _ in 0..2 {
        let kept = desk.plan(card.path(), &[], &[], &[], false);
        assert_eq!(kept.deletion_count(), 0);
        desk.sync(card.path(), &kept, ALL).unwrap();
    }
    let files = registry(card.path());
    let claims: Vec<&str> = files["files"].as_object().unwrap().values().next().unwrap()["claims"].as_array().unwrap()
        .iter().filter_map(|claim| claim.as_str()).collect();
    assert_eq!(claims, ["a".repeat(32)], "no unclaimed leftover");
    assert!(keys_on_card(card.path()));
    let gone = desk.plan(card.path(), &[], &[], &[], true);
    assert_eq!(gone.deletion_count(), 1, "remove unselected still reaches it");
    desk.sync(card.path(), &gone, ALL).unwrap();
    assert!(music(card.path()).is_empty());
}

#[test]
fn music_and_playlists_folders_the_card_spells_in_capitals_do_not_fail_a_sync() {
    let card = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(card.path().join("MUSIC")).unwrap();
    std::fs::create_dir_all(card.path().join("PLAYLISTS")).unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk").case_blind();
    let one = desk.input("one", b"audio");
    let list = Playlist { id: "list".into(), name: "List".into(), tracks: vec![one.id.clone()] };
    let first = desk.plan(card.path(), &[one.clone()], &[list.clone()], &[], false);
    desk.sync(card.path(), &first, ALL).unwrap();
    let again = desk.plan(card.path(), &[one], &[list], &[], false);
    assert!(again.actions().is_empty(), "{:?}", again.actions());
    desk.sync(card.path(), &again, ALL).unwrap();
    assert!(!card.path().join("Music").exists() && !card.path().join("Playlists").exists());
    assert_eq!(std::fs::read_dir(card.path().join("PLAYLISTS")).unwrap().count(), 1);
    assert!(keys_on_card(card.path()));
}

#[test]
fn two_album_folders_that_differ_only_in_case_get_one_cover() {
    let card = tempfile::tempdir().unwrap();
    let mut desk = Computer::new(card.path(), 'a', "desk").case_blind();
    let tracks = [desk.track("one", b"audio one", "Artist", "Abbey Road"), desk.track("two", b"audio two!", "Artist", "Abbey road")];
    let art = |name: &str, bytes: &[u8], album: &str| {
        let source = desk.sources.path().join(name);
        std::fs::write(&source, bytes).unwrap();
        Cover { artist: "Artist".into(), album: album.into(), source }
    };
    let covers = [art("a.jpg", &[0xFF, 0xD8, 1], "Abbey Road"), art("b.jpg", &[0xFF, 0xD8, 2, 2], "Abbey road")];
    let plan = desk.plan_with(card.path(), &tracks, &covers, false);
    assert_eq!(cover_copies(&plan), 1, "one folder on the card, one cover");
    desk.sync(card.path(), &plan, ALL).unwrap();
    let again = desk.plan_with(card.path(), &tracks, &covers, false);
    assert!(again.actions().is_empty(), "{:?}", again.actions());
    assert_eq!(music(card.path()).len(), 2);
    assert!(keys_on_card(card.path()));
}
