use super::*;

/// What the queues hold together.
const ALL: usize = 100_000;

fn tracks(from: usize, count: usize) -> Vec<String> {
    (from..from + count).map(|n| format!("/nowhere/{n}.flac")).collect()
}

/// A session with `playing` tracks in the queue that plays and `waiting` in
/// another, and that other one.
fn session(playing: usize, waiting: usize) -> (Chilpa, u64) {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    leave(&mut api);
    api.listen.buffers = vec![holding(1, playing), holding(2, waiting)];
    api.listen.next = 3;
    api.install_buffer(&api.listen.buffers[0].clone());
    (api, 2)
}

fn holding(id: u64, count: usize) -> Buffer {
    let mut b = Buffer::empty(id);
    b.paths = tracks(0, count);
    b.origins = vec![None; count];
    b.order = (0..count).collect();
    b.removed = vec![false; count];
    b.placement = vec![QueuePlacement::Original; count];
    b
}

/// Dropped, the facade saves its session: none of this is left for the tests
/// after this one.
fn leave(api: &mut Chilpa) {
    api.swap_rows(Vec::new());
    api.listen = Workspace::default();
    api.now = NowPlaying::default();
}

fn held(api: &Chilpa) -> usize {
    api.listen.buffers.iter().map(|b| api.listen_paths(b.id).len()).sum()
}

fn left_out(count: usize) -> String {
    format!("Queues hold 100,000 tracks in all. {count} {} left out.", if count == 1 { "was" } else { "were" })
}

#[test]
fn a_session_over_the_limit_comes_back_whole() {
    let (mut api, other) = session(60_000, 40_001);
    api.persist_buffers();
    leave(&mut api);
    assert!(api.restore_buffers(), "the session is not thrown away");
    assert_eq!((api.queue.len(), api.listen_paths(other).len()), (60_000, 40_001));
    leave(&mut api);
}

#[test]
fn what_does_not_fit_is_left_out_and_said() {
    let routes: [(&str, fn(&mut Chilpa, &[String])); 7] = [
        ("another queue", |api, paths| api.listen_add(2, paths)),
        ("the queue that plays", |api, paths| api.listen_add(1, paths)),
        ("a new queue", |api, paths| { api.listen_create("New", paths); }),
        ("at the end", |api, paths| { api.enqueue(paths, "", false); }),
        ("next", |api, paths| api.play_next(paths, "", false)),
        ("later", |api, paths| { api.play_later(paths, "Later", "", false); }),
        ("more of the same", |api, paths| { api.infinite.on = true; api.take_infinite("/nowhere/0.flac".into(), false, paths.to_vec()) }),
    ];
    for (route, add) in routes {
        let (mut api, _) = session(1, 99_998);
        add(&mut api, &tracks(500_000, 5));
        assert_eq!((held(&api), api.now.error.as_str()), (ALL, left_out(4).as_str()), "{route}");
        assert!(api.listen.buffers.iter().any(|b| api.listen_paths(b.id).last().is_some_and(|path| path == "/nowhere/500000.flac")), "{route}: the first of them");
        let groups = api.queue_groups.len();
        add(&mut api, &tracks(600_000, 1));
        assert_eq!((held(&api), api.now.error.as_str()), (ALL, left_out(1).as_str()), "{route}, full");
        assert_eq!(api.queue_groups.len(), groups, "{route}: no batch of nothing");
        leave(&mut api);
    }
}

#[test]
fn replacing_a_queue_does_not_count_what_goes() {
    let (mut api, other) = session(40_000, 60_000);
    api.listen_replace(other, &tracks(0, 60_000));
    assert_eq!((held(&api), api.now.error.as_str()), (ALL, ""));
    api.start_list(&tracks(100_000, 40_000), false);
    assert_eq!(held(&api), ALL);
    assert!(!api.now.error.contains("left out"), "{}", api.now.error);
    api.start_list(&tracks(200_000, 40_002), false);
    assert_eq!((held(&api), api.queue[0].as_str()), (ALL, "/nowhere/200000.flac"));
    assert!(api.now.error.contains(&left_out(2)), "{}", api.now.error);
    api.listen_replace(other, &tracks(0, 60_003));
    assert_eq!((held(&api), api.now.error.as_str()), (ALL, left_out(3).as_str()));
    leave(&mut api);
}

#[test]
fn a_list_none_of_which_fits_leaves_every_queue_as_it_was() {
    let (mut api, other) = session(0, 100_001);
    let before = api.listen_paths(other);
    api.start_list(&tracks(0, 2), true);
    assert_eq!((api.queue.len(), api.now.error.as_str(), api.shuffle), (0, left_out(2).as_str(), false));
    let next = api.listen_create("", &[]);
    api.listen.buffers.last_mut().unwrap().paths = vec!["/kept.flac".into()];
    api.listen_replace(next, &tracks(0, 2));
    assert_eq!((api.listen.buffers[2].paths.as_slice(), api.listen_paths(other)), (["/kept.flac".to_string()].as_slice(), before));
    leave(&mut api);
}

#[test]
fn a_list_started_far_down_keeps_the_track_asked_for() {
    let (mut api, _) = session(3, 99_990);
    api.play_from(&tracks(0, 100), 60);
    assert_eq!(api.queue, tracks(60, 10), "the track asked for and what follows it");
    api.play_from(&tracks(0, 100), 95);
    assert_eq!(api.queue, tracks(90, 10), "the end of the list, with the track asked for");
    leave(&mut api);
}

#[test]
fn what_was_left_out_is_still_said_once_the_queue_plays() {
    let folder = tempfile::tempdir().unwrap();
    let wave = folder.path().join("a.wav");
    crate::test_support::wave(&wave, 4_410);
    let (mut api, _) = session(1, 99_999);
    let titles = api.play_tracks(&vec![wave.display().to_string(); 3], "file:capture", false);
    assert_eq!((titles.len(), api.queue.len(), api.now.playing), (1, 1, true));
    assert_eq!(api.now.error, left_out(2));
    api.stop();
    leave(&mut api);
}

#[test]
fn combining_counts_the_queue_that_plays_as_it_is_now() {
    let (mut api, _) = session(2, 99_990);
    let small = api.listen_create("Small", &["/a.flac".into()]);
    let empty = api.listen_create("Empty", &[]);
    api.insert_queued(&vec![std::path::PathBuf::from("/b.flac"); 7], QueuePlacement::Original);
    assert_eq!(held(&api), ALL);
    assert!(api.listen_merge(&[small, empty], "", true).is_err());
    assert_eq!(held(&api), ALL);
    leave(&mut api);
}
