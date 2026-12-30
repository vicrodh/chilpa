//! A sync that goes on without the files it cannot copy, one that has to free room first, and
//! what each leaves on the storage and in the registry.
use super::{staging_left, Computer, ALL};
use crate::transport::memory::Memory;
use crate::{synchronize_with_approvals, Action, AssetKind, Cancellation, Error, Input, Playlist, Plan, Request, SkipReason, SPACE_RESERVE};
use std::io::ErrorKind;

fn review(desk: &Computer, card: &mut Memory, inputs: &[Input], lists: &[Playlist], covers: &[crate::Cover]) -> crate::Result<Plan> {
    let request = Request { instance: &desk.instance, inputs, playlists: lists, covers, removals: &[], kept: &[], remove_unselected: true, render: None };
    crate::review(&desk.state, card, &request, &Cancellation::default(), &mut |_| ())
}
fn list(inputs: &[&Input]) -> Playlist { Playlist { id: "list".into(), name: "List".into(), tracks: inputs.iter().map(|input| input.id.clone()).collect() } }
fn music(card: &Memory) -> Vec<Vec<u8>> { card.files.iter().filter(|(path, _)| path.ends_with(".flac")).map(|(_, bytes)| bytes.clone()).collect() }
fn playlist_entries(card: &Memory) -> Vec<String> {
    let text = card.files.iter().find(|(path, _)| path.ends_with(".m3u8")).map(|(_, bytes)| String::from_utf8(bytes.clone()).unwrap()).unwrap();
    text.lines().skip(1).map(|line| line.replacen("..", "Chilpa", 1)).collect()
}
fn registry(card: &mut Memory) -> Vec<String> {
    crate::read_registry(card, &Cancellation::default()).unwrap().unwrap().files.keys().map(|path| format!("Chilpa/{path}")).collect()
}
fn on_card(card: &Memory) -> Vec<String> {
    card.files.keys().filter(|path| !path.contains("/.chilpa-sync")).cloned().collect()
}
fn steps(plan: &Plan) -> Vec<String> {
    plan.actions().iter().map(|action| match action {
        Action::Copy { info, .. } => format!("+{}", info.title), Action::Remove { info, .. } => format!("-{}", info.title) }).collect()
}

/// One track the storage refuses: the others arrive, the playlist does not name it, the registry
/// matches the card, and the next review asks for that track alone.
#[test]
fn a_refused_file_is_skipped_and_the_rest_of_the_sync_goes_on() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let (one, bad, two) = (desk.input("one", b"first audio"), desk.input("bad", b"POISON audio"), desk.input("two", b"second audio"));
    let (inputs, lists) = ([one.clone(), bad.clone(), two.clone()], [list(&[&bad, &one, &two])]);
    card.fail_write = Some((b"POISON".to_vec(), ErrorKind::InvalidFilename));
    let plan = review(&desk, &mut card, &inputs, &lists, &[]).unwrap();
    let skipped = desk.sync(&mut card, &plan).unwrap();
    assert_eq!(skipped.iter().map(|file| (file.title.as_str(), file.reason)).collect::<Vec<_>>(), [("bad", SkipReason::Refused)]);
    assert!(!desk.state.interrupted().unwrap());
    assert_eq!(staging_left(&card), Vec::<String>::new());
    assert_eq!(music(&card).len(), 2);
    assert_eq!(playlist_entries(&card).len(), 2);
    assert!(playlist_entries(&card).iter().all(|entry| card.files.contains_key(entry)), "{:?}", playlist_entries(&card));
    assert_eq!(registry(&mut card), on_card(&card));
    card.fail_write = None;
    let again = review(&desk, &mut card, &inputs, &lists, &[]).unwrap();
    assert_eq!(steps(&again), ["+bad", "+List"]);
    assert!(desk.sync(&mut card, &again).unwrap().is_empty());
    assert_eq!(playlist_entries(&card).len(), 3);
    assert!(review(&desk, &mut card, &inputs, &lists, &[]).unwrap().actions().is_empty());
}

/// The end of a sync tells the updates it did not do from the copies: a new cover takes the
/// place of the one there, and a new track does not.
#[test]
fn a_skipped_file_says_whether_it_was_to_replace_another() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let one = desk.input("one", b"first audio");
    let cover = [desk.cover(b"picture")];
    let first = review(&desk, &mut card, std::slice::from_ref(&one), &[], &cover).unwrap();
    desk.sync(&mut card, &first).unwrap();
    let bad = desk.input("bad", b"POISON audio");
    let cover = [desk.cover(b"POISON picture")];
    card.fail_write = Some((b"POISON".to_vec(), ErrorKind::InvalidFilename));
    let plan = review(&desk, &mut card, &[one, bad], &[], &cover).unwrap();
    let mut skipped: Vec<_> = desk.sync(&mut card, &plan).unwrap().into_iter().map(|file| (file.kind == AssetKind::Cover, file.replaces)).collect();
    skipped.sort();
    assert_eq!(skipped, [(false, false), (true, true)]);
}

/// With "remove unselected" off the older copy is nobody's to remove, and the playlist still names it.
#[test]
fn a_playlist_names_the_older_copy_that_stays_by_choice() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let one = desk.input("one", &[b'1'; 400]);
    let first = review(&desk, &mut card, std::slice::from_ref(&one), &[list(&[&one])], &[]).unwrap();
    desk.sync(&mut card, &first).unwrap();
    let older = playlist_entries(&card);
    let renamed = Input { album: "Album, remastered".into(), ..desk.input("one", b"POISON, and more of it") };
    card.fail_write = Some((b"POISON".to_vec(), ErrorKind::InvalidFilename));
    let lists = [list(&[&renamed])];
    let request = Request { instance: &desk.instance, inputs: std::slice::from_ref(&renamed), playlists: &lists, covers: &[], removals: &[], kept: &[], remove_unselected: false, render: None };
    let plan = crate::review(&desk.state, &mut card, &request, &Cancellation::default(), &mut |_| ()).unwrap();
    assert_eq!(desk.sync(&mut card, &plan).unwrap().len(), 1);
    assert_eq!(playlist_entries(&card), older);
    assert_eq!(registry(&mut card), on_card(&card));
}

/// A source that breaks while it is read, after the checks before the journal passed.
#[test]
fn a_source_that_fails_midway_is_skipped() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let (one, two) = (desk.input("one", b"first audio"), desk.input("two", b"second audio"));
    let plan = review(&desk, &mut card, &[one.clone(), two], &[], &[]).unwrap();
    let mut reports = 0;
    let skipped = synchronize_with_approvals(&mut desk.state, &mut card, &plan, plan.id(), ALL, false, &Cancellation::default(), &mut |_| {
        reports += 1;
        // The checks before the journal report each file once; the next report is the first copy.
        if reports == 3 { std::fs::remove_file(&one.source).unwrap(); }
    }).unwrap().skipped;
    assert_eq!(skipped.iter().map(|file| (file.title.as_str(), file.reason)).collect::<Vec<_>>(), [("one", SkipReason::Source)]);
    assert_eq!(music(&card), [b"second audio".to_vec()]);
    assert_eq!(registry(&mut card), on_card(&card));
}

/// A full or broken storage is not about one file: the sync stops and waits for recovery.
#[test]
fn a_full_or_broken_storage_stops_the_sync() {
    for kind in [ErrorKind::StorageFull, ErrorKind::NotConnected, ErrorKind::ReadOnlyFilesystem, ErrorKind::PermissionDenied, ErrorKind::Other] {
        let mut card = Memory::new("Chilpa");
        let mut desk = Computer::new(&mut card, 'a', "desk");
        let inputs = [desk.input("one", b"POISON audio"), desk.input("two", b"second audio")];
        card.fail_write = Some((b"POISON".to_vec(), kind));
        let plan = review(&desk, &mut card, &inputs, &[], &[]).unwrap();
        assert!(desk.sync(&mut card, &plan).is_err(), "{kind}");
        assert!(desk.state.interrupted().unwrap(), "{kind}");
        assert!(music(&card).is_empty(), "{kind}: nothing after it was copied");
    }
}

/// A retagged track goes to another folder. When its new copy fails, the older one, its cover and
/// the playlist entry stay, in both orders of steps.
#[test]
fn an_older_copy_stays_when_the_copy_that_replaces_it_is_skipped() {
    for tight in [false, true] {
        let mut card = Memory::new("Chilpa");
        let mut desk = Computer::new(&mut card, 'a', "desk");
        let (one, other) = (desk.input("one", &[b'1'; 400]), desk.input("other", &[b'2'; 400]));
        let covers = [desk.cover(b"picture")];
        let first = review(&desk, &mut card, &[one.clone(), other], &[list(&[&one])], &covers).unwrap();
        desk.sync(&mut card, &first).unwrap();
        let older = playlist_entries(&card);
        let mut bytes = b"POISON".to_vec();
        bytes.resize(500, b'3');
        let renamed = Input { album: "Album, remastered".into(), ..desk.input("one", &bytes) };
        if tight { card.capacity = card.files.values().map(|bytes| bytes.len() as u64).sum::<u64>() + SPACE_RESERVE + 300; }
        card.fail_write = Some((b"POISON".to_vec(), ErrorKind::InvalidFilename));
        let plan = review(&desk, &mut card, std::slice::from_ref(&renamed), &[list(&[&renamed])], &[]).unwrap();
        assert_eq!(plan.leaving(), (1, 2), "a track that changes its place does not leave");
        if tight {
            let order = steps(&plan);
            let at = |step: &str| order.iter().position(|found| found == step).unwrap();
            assert!(at("-other") < at("+one") && at("+one") < at("-one"), "{order:?}");
        }
        assert_eq!(desk.sync(&mut card, &plan).unwrap().len(), 1);
        assert_eq!(playlist_entries(&card), older, "tight: {tight}");
        assert!(card.files.contains_key(&older[0]) && card.files.contains_key(super::COVER), "tight: {tight}, {:?}", card.files.keys());
        assert_eq!(music(&card).len(), 1, "the unselected track left");
        assert_eq!(registry(&mut card), on_card(&card), "tight: {tight}");
        card.fail_write = None;
        let again = review(&desk, &mut card, std::slice::from_ref(&renamed), &[list(&[&renamed])], &[]).unwrap();
        desk.sync(&mut card, &again).unwrap();
        assert_eq!(music(&card), [bytes.clone()], "tight: {tight}");
        assert_eq!(registry(&mut card), on_card(&card));
        assert!(!card.files.contains_key(super::COVER));
    }
}

/// Ten for ten on a full card: what leaves makes the room. A cut anywhere in it recovers, and the
/// next review ends the work.
#[test]
fn a_full_card_swaps_its_music_and_survives_a_cut_at_any_step() {
    let audio = |mark: u8| vec![mark; 1000];
    let mut cuts = 0;
    for cut_at in 0.. {
        let mut card = Memory::new("Chilpa");
        let mut desk = Computer::new(&mut card, 'a', "desk");
        let old = [desk.input("a", &audio(1)), desk.input("b", &audio(2))];
        let plan = review(&desk, &mut card, &old, &[], &[]).unwrap();
        desk.sync(&mut card, &plan).unwrap();
        card.capacity = card.files.values().map(|bytes| bytes.len() as u64).sum::<u64>() + SPACE_RESERVE + 10;
        let new = [desk.input("c", &audio(3)), desk.input("d", &audio(4))];
        let plan = review(&desk, &mut card, &new, &[], &[]).unwrap();
        assert_eq!(steps(&plan), ["-a", "-b", "+c", "+d"]);
        let (stop, mut reports) = (Cancellation::default(), 0);
        let result = synchronize_with_approvals(&mut desk.state, &mut card, &plan, plan.id(), ALL, false, &stop,
            &mut |_| { if reports == cut_at { stop.cancel(); } reports += 1; });
        let finished = result.is_ok();
        if !finished {
            cuts += 1;
            crate::recover(&mut desk.state, &mut card, &Cancellation::default()).unwrap();
            let rest = review(&desk, &mut card, &new, &[], &[]).unwrap();
            desk.sync(&mut card, &rest).unwrap();
        }
        assert_eq!(music(&card), [audio(3), audio(4)], "cut at {cut_at}");
        assert_eq!(staging_left(&card), Vec::<String>::new());
        assert_eq!(registry(&mut card), on_card(&card));
        if finished { break; }
    }
    assert!(cuts > 6, "{cuts} cuts");
}

#[test]
fn a_card_with_room_copies_first_and_one_without_enough_says_what_is_missing() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let plan = review(&desk, &mut card, &[desk.input("a", &[1; 1000])], &[], &[]).unwrap();
    desk.sync(&mut card, &plan).unwrap();
    let new = [desk.input("b", &[2; 5000])];
    assert_eq!(steps(&review(&desk, &mut card, &new, &[], &[]).unwrap()), ["+b", "-a"]);
    card.capacity = card.files.values().map(|bytes| bytes.len() as u64).sum::<u64>() + SPACE_RESERVE;
    match review(&desk, &mut card, &new, &[], &[]) {
        // What the older track frees counts: 5,000 less its 1,000.
        Err(Error::Space { required, available }) => assert_eq!(required - available, 4000),
        other => panic!("{:?}", other.map(|plan| steps(&plan))),
    }
}

/// FAT32 holds no file of 4 GiB: the track is left out by name and its older copy stays.
#[test]
fn a_track_too_large_for_the_format_is_left_out_and_its_older_copy_stays() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let (small, big) = (desk.input("small", &[1; 50]), desk.input("big", &[2; 90]));
    let plan = review(&desk, &mut card, &[big], &[], &[]).unwrap();
    desk.sync(&mut card, &plan).unwrap();
    card.max_file = Some(100);
    let grown = desk.input("big", &[3; 101]);
    let plan = review(&desk, &mut card, &[small.clone(), grown.clone()], &[list(&[&grown, &small])], &[]).unwrap();
    assert_eq!(plan.too_large().iter().map(|track| (track.title.as_str(), track.size)).collect::<Vec<_>>(), [("big", 101)]);
    assert_eq!(steps(&plan), ["+small", "+List"]);
    desk.sync(&mut card, &plan).unwrap();
    assert_eq!(music(&card).len(), 2);
    assert_eq!(playlist_entries(&card).len(), 2, "the older copy stays in the playlist");
    let fresh = desk.input("fresh", &[5; 101]);
    let plan = review(&desk, &mut card, &[small.clone(), grown.clone(), fresh.clone()], &[list(&[&fresh, &small])], &[]).unwrap();
    desk.sync(&mut card, &plan).unwrap();
    assert_eq!(playlist_entries(&card).len(), 1, "one with no copy there is not named");
    let exact = review(&desk, &mut card, &[small, desk.input("big", &[4; 100])], &[], &[]).unwrap();
    assert!(exact.too_large().is_empty(), "the limit itself fits");
}

/// Folders a sync took the last file from go, up to the top one; a folder that holds anything
/// Chilpa did not place stays, and so does an empty one it did not touch.
#[test]
fn folders_left_empty_by_a_removal_go_and_every_other_folder_stays() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let one = desk.input("one", b"first audio");
    let two = Input { artist: "Other".into(), ..desk.input("two", b"second audio") };
    let plan = review(&desk, &mut card, &[one, two], &[], &[desk.cover(b"picture")]).unwrap();
    desk.sync(&mut card, &plan).unwrap();
    card.put("Chilpa/Music/Other/Album/notes.txt", b"mine");
    card.folders.insert("Chilpa/Music/Mine".into());
    let plan = review(&desk, &mut card, &[], &[], &[]).unwrap();
    desk.sync(&mut card, &plan).unwrap();
    let folders: Vec<&str> = card.folders.iter().map(String::as_str).filter(|path| path.starts_with("Chilpa/Music")).collect();
    assert_eq!(folders, ["Chilpa/Music", "Chilpa/Music/Mine", "Chilpa/Music/Other", "Chilpa/Music/Other/Album"]);
    assert_eq!(card.files["Chilpa/Music/Other/Album/notes.txt"], b"mine");
}

/// The bytes done never go back, count a copy read back twice, and end at the total even when a
/// file was skipped.
#[test]
fn progress_counts_the_bytes_of_the_whole_sync() {
    for verify in [false, true] {
        let mut card = Memory::new("Chilpa");
        let mut desk = Computer::new(&mut card, 'a', "desk");
        let inputs = [desk.input("one", &[1; 300]), desk.input("bad", b"POISON"), desk.input("two", &[2; 700])];
        card.fail_write = Some((b"POISON".to_vec(), ErrorKind::InvalidFilename));
        let plan = review(&desk, &mut card, &inputs, &[], &[]).unwrap();
        let mut seen = Vec::new();
        synchronize_with_approvals(&mut desk.state, &mut card, &plan, plan.id(), ALL, verify, &Cancellation::default(),
            &mut |at| seen.push((at.done_bytes, at.total_bytes))).unwrap();
        let total = if verify { 2012 } else { 1006 };
        assert!(seen.iter().all(|(done, all)| *all == total && done <= all), "{seen:?}");
        assert!(seen.windows(2).all(|pair| pair[0].0 <= pair[1].0), "{seen:?}");
        assert_eq!(seen.last(), Some(&(total, total)));
    }
}

#[test]
fn only_music_that_really_goes_counts_as_leaving() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let tracks: Vec<Input> = (0..4).map(|n| desk.input(&format!("t{n}"), &[n; 40])).collect();
    let plan = review(&desk, &mut card, &tracks, &[], &[desk.cover(b"picture")]).unwrap();
    assert_eq!(plan.leaving(), (0, 0));
    desk.sync(&mut card, &plan).unwrap();
    let plan = review(&desk, &mut card, &tracks[..1], &[], &[]).unwrap();
    assert_eq!(plan.leaving(), (3, 4), "covers are not music");
    assert_eq!(plan.actions().iter().filter(|action| matches!(action, Action::Remove { info, .. } if info.kind == AssetKind::Media)).count(), 3);
}
