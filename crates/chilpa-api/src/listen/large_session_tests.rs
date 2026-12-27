use super::*;

/// More tracks than a saved session was once let back in with.
const MANY: usize = 100_001;

fn tracks(from: usize, count: usize) -> Vec<String> {
    (from..from + count).map(|n| format!("/nowhere/{n}.flac")).collect()
}

fn holding(id: u64, paths: Vec<String>) -> Buffer {
    let mut b = Buffer::empty(id);
    b.origins = vec![None; paths.len()];
    b.order = (0..paths.len()).collect();
    b.removed = vec![false; paths.len()];
    b.placement = vec![QueuePlacement::Original; paths.len()];
    b.paths = paths;
    b
}

/// Queue 1 plays three tracks and queue 2 keeps many.
fn session() -> Chilpa {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    leave(&mut api);
    api.listen.buffers = vec![holding(1, tracks(500_000, 3)), holding(2, tracks(0, MANY))];
    api.listen.next = 3;
    api.install_buffer(&api.listen.buffers[0].clone());
    api
}

/// Dropped, the facade saves its session: none of this is left for the tests
/// after this one.
fn leave(api: &mut Chilpa) {
    api.shuffle = false;
    api.swap_rows(Vec::new());
    api.listen = Workspace::default();
    api.now = NowPlaying::default();
}

fn sizes(api: &Chilpa) -> Vec<usize> {
    api.listen.buffers.iter().map(|b| api.listen_paths(b.id).len()).collect()
}

#[test]
fn a_session_of_many_tracks_comes_back_as_it_was() {
    let state = |api: &Chilpa| [1, 2].map(|id| {
        let b = api.buffer_snapshot(id).unwrap();
        (b.paths, b.order, b.removed, b.cursor)
    });
    let mut api = session();
    let playing = &mut api.listen.buffers[0];
    (playing.order, playing.cursor, playing.removed[0]) = (vec![2, 1, 0], 1, true);
    let playing = playing.clone();
    api.install_buffer(&playing);
    let waiting = &mut api.listen.buffers[1];
    waiting.order.reverse();
    (waiting.cursor, waiting.removed[MANY - 1]) = (70_000, true);
    api.listen.selected = 2;
    let before = state(&api);
    assert_eq!((&before[0].1, before[0].3), (&vec![2, 1, 0], 1));
    api.persist_buffers();
    leave(&mut api);
    assert!(api.restore_buffers(), "the session is not thrown away");
    assert!(state(&api) == before, "tracks, order, removed tracks and place");
    assert_eq!((api.listen.active, api.listen.selected), (1, 2));
    leave(&mut api);
}

#[test]
fn every_way_in_takes_all_of_its_tracks_beside_many() {
    let folder = tempfile::tempdir().unwrap();
    let paths: Vec<String> = (0..5).map(|n| {
        let path = folder.path().join(format!("{n}.wav"));
        crate::test_support::wave(&path, 4_410);
        path.display().to_string()
    }).collect();
    type Route = (&'static str, fn(&mut Chilpa, &[String]), &'static [usize]);
    let routes: [Route; 8] = [
        ("at the end", |api, paths| { api.enqueue(paths, "", false); }, &[8, MANY]),
        ("next", |api, paths| api.play_next(paths, "", false), &[8, MANY]),
        ("later", |api, paths| { api.play_later(paths, "Later", "", false); }, &[8, MANY]),
        ("the queue that plays", |api, paths| api.listen_add(1, paths), &[8, MANY]),
        ("another queue", |api, paths| api.listen_add(2, paths), &[3, MANY + 5]),
        ("a new queue", |api, paths| { api.listen_create("New", paths); }, &[3, MANY, 5]),
        ("in the place of a queue", |api, paths| api.listen_replace(1, paths), &[5, MANY]),
        ("playing a list", |api, paths| { api.play_tracks(paths, "file:capture", false); }, &[5, MANY]),
    ];
    for (route, take, expected) in routes {
        let mut api = session();
        take(&mut api, &paths);
        assert_eq!((sizes(&api).as_slice(), api.now.error.as_str()), (expected, ""), "{route}");
        assert!(api.listen.buffers.iter().any(|b| api.listen_paths(b.id).windows(5).any(|run| run == paths)), "{route}: all of them, in order");
        api.stop();
        leave(&mut api);
    }
}

#[test]
fn a_queue_of_many_tracks_is_split() {
    let mut api = session();
    let key = api.buffer_snapshot(2).unwrap().key(40_000);
    assert!(api.listen_split(&key).is_some());
    assert_eq!((sizes(&api), api.now.error.as_str()), (vec![3, 40_000, MANY - 40_000], ""));
    leave(&mut api);
}

#[test]
fn queues_of_many_tracks_are_combined() {
    for (keep, expected) in [(true, vec![3, MANY, MANY + 3]), (false, vec![MANY + 3])] {
        let mut api = session();
        assert!(api.listen_merge(&[1, 2], "", keep).is_ok(), "kept: {keep}");
        assert_eq!((sizes(&api), api.now.error.as_str()), (expected, ""), "kept: {keep}");
        leave(&mut api);
    }
}

#[test]
fn a_shuffled_list_of_many_tracks_holds_all_of_them() {
    let mut api = session();
    api.shuffle = true;
    let first = api.replace_queue_from(tracks(0, MANY), None);
    let mut order = api.full_queue_order();
    assert_eq!((api.queue.len(), order[0]), (MANY, first));
    order.sort_unstable();
    assert!(order == (0..MANY).collect::<Vec<_>>(), "each of them once");
    leave(&mut api);
}

#[test]
fn an_older_queue_file_of_many_tracks_comes_back_whole() {
    let file = chilpa_dirs::data().join("queue.json");
    let paths = tracks(0, MANY);
    let entries: Vec<_> = paths.iter().map(|path| serde_json::json!({"path": path, "placement": "original", "group": null})).collect();
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    leave(&mut api);
    std::fs::create_dir_all(chilpa_dirs::data()).unwrap();
    std::fs::write(&file, serde_json::to_vec(&serde_json::json!({"entries": entries, "seconds": 12.0})).unwrap()).unwrap();
    api.restore_queue_session();
    let _ = std::fs::remove_file(&file);
    assert_eq!((api.queue.len(), api.now.seconds), (MANY, 12.0));
    assert!(api.queue == paths, "in its order");
    leave(&mut api);
}
