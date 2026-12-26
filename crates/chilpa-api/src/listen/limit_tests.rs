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

fn over_one_queue(count: usize) -> String {
    left_out(count).replace("Queues hold 100,000 tracks in all.", "A queue holds 100,000 tracks.")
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
    let routes: [(&str, fn(&mut Chilpa, &[String])); 6] = [
        ("another queue", |api, paths| api.listen_add(2, paths)),
        ("the queue that plays", |api, paths| api.listen_add(1, paths)),
        ("a new queue", |api, paths| { api.listen_create("New", paths); }),
        ("at the end", |api, paths| { api.enqueue(paths, "", false); }),
        ("next", |api, paths| api.play_next(paths, "", false)),
        ("later", |api, paths| { api.play_later(paths, "Later", "", false); }),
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
    api.listen_replace(other, &tracks(0, 60_003));
    assert_eq!((held(&api), api.now.error.as_str()), (ALL, left_out(3).as_str()));
    leave(&mut api);
}

#[test]
fn a_replacement_none_of_which_fits_leaves_the_queue_as_it_was() {
    let (mut api, _) = session(0, 100_001);
    api.listen.buffers.push(holding(3, 1));
    api.listen_replace(3, &tracks(5, 2));
    assert_eq!((api.listen_paths(3), api.now.error.as_str()), (tracks(0, 1), left_out(2).as_str()));
    leave(&mut api);
}

#[test]
fn an_album_plays_whole_whatever_the_other_queues_hold() {
    let folder = tempfile::tempdir().unwrap();
    let library = chilpa_library::Library::in_memory().unwrap();
    let source = library.source_id("local", "default").unwrap();
    let album = library.source_edition(source, "record", "Record", "Band", None).unwrap();
    let paths: Vec<String> = (1..=3).map(|n| {
        let path = folder.path().join(format!("{n}.wav"));
        crate::test_support::wave(&path, 4_410);
        let path = path.display().to_string();
        library.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id, track_number, added_at) VALUES (?1, ?2, ?2, 'Band', ?3, ?4, 0)",
            rusqlite::params![source, path, album, n]).unwrap();
        path
    }).collect();
    let (mut api, other) = session(1, ALL);
    api.library = Some(library);
    assert_eq!(api.play_album(album, "file:capture", false).len(), 3);
    assert_eq!((&api.queue, api.now.playing, api.now.error.as_str()), (&paths, true, ""));
    api.stop();
    api.persist_buffers();
    leave(&mut api);
    assert!(api.restore_buffers());
    assert_eq!((&api.queue, api.listen_paths(other).len()), (&paths, ALL), "and the session comes back whole");
    leave(&mut api);
}

#[test]
fn what_goes_on_by_itself_is_held_only_by_its_own_queue() {
    let more = |api: &mut Chilpa, from| {
        api.infinite.on = true;
        api.take_infinite("/nowhere/0.flac".into(), false, tracks(from, 5));
    };
    let (mut api, _) = session(1, ALL);
    more(&mut api, 500_000);
    assert_eq!((api.queue.len(), api.now.error.as_str()), (6, ""));
    let (mut long, _) = session(99_998, 1);
    more(&mut long, 500_000);
    assert_eq!((long.queue.len(), long.now.error.as_str()), (ALL, over_one_queue(3).as_str()));
    leave(&mut long);
    leave(&mut api);
}

#[test]
fn a_list_longer_than_a_queue_keeps_the_track_asked_for() {
    let (mut api, _) = session(3, 1);
    let list = tracks(0, 250_000);
    for (asked, first) in [(60, 0), (99_999, 0), (120_000, 120_000), (249_990, 150_000)] {
        let start = api.replace_queue_from(list.clone(), Some(asked));
        assert_eq!((api.queue.len(), &api.queue[0], &api.queue[start]), (ALL, &list[first], &list[asked]));
    }
    leave(&mut api);
}

#[test]
fn what_was_left_out_is_still_said_once_the_queue_plays() {
    let folder = tempfile::tempdir().unwrap();
    let wave = folder.path().join("a.wav");
    crate::test_support::wave(&wave, 4_410);
    let (mut api, _) = session(1, 1);
    api.replace_queue_from(vec![wave.display().to_string(); ALL + 2], Some(0));
    api.spawn(0, "file:capture", false);
    assert_eq!((api.now.playing, api.now.error.as_str()), (true, over_one_queue(2).as_str()));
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
