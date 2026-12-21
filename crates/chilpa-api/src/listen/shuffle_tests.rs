use super::*;

/// A queue of `len` tracks, the second one playing, with no output.
fn queue(len: usize) -> (Chilpa, u64) {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    let paths: Vec<String> = (0..len).map(|n| format!("/nowhere/{n}.flac")).collect();
    let id = api.listen_create("", &paths);
    api.install_buffer(&api.buffer_snapshot(id).unwrap());
    api.now.index = 1;
    (api, id)
}

/// Drags the row of `from` onto the row of `onto`, as the side queue does.
fn drag(api: &mut Chilpa, id: u64, from: usize, onto: usize) {
    let b = api.buffer_snapshot(id).unwrap();
    assert!(api.listen_row_action(&b.key(from), "move", &b.key(onto)));
}

fn without(order: &[usize], gone: &[usize]) -> Vec<usize> {
    order.iter().copied().filter(|i| !gone.contains(i)).collect()
}

#[test]
fn shuffle_on_and_off_gives_back_the_order_dragged_by_hand() {
    let (mut api, id) = queue(6);
    drag(&mut api, id, 4, 2);
    let dragged = vec![0, 1, 4, 2, 3, 5];
    assert_eq!(api.full_queue_order(), dragged);

    api.set_shuffle(true);
    let shuffled = api.full_queue_order();
    assert_eq!(shuffled[..2], [0, 1], "what was walked up to the playing track stays behind it");
    let mut ahead = shuffled[2..].to_vec();
    ahead.sort_unstable();
    assert_eq!(ahead, [2, 3, 4, 5], "only what is still to play is shuffled");
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), dragged, "off gives back the dragged order");

    // A track reached while shuffled stays behind the one playing; what is
    // left goes back to the dragged order.
    api.set_shuffle(true);
    let reached = api.full_queue_order()[2];
    api.now.index = reached;
    api.set_shuffle(false);
    let walked = [0, 1, reached];
    assert_eq!(api.full_queue_order(), [walked.to_vec(), without(&dragged, &walked)].concat());
}

#[test]
fn a_drag_while_shuffled_moves_only_the_shuffle_and_what_is_queued_next_stays_next() {
    let (mut api, id) = queue(5);
    drag(&mut api, id, 3, 2);
    assert_eq!(api.full_queue_order(), [0, 1, 3, 2, 4]);
    api.set_shuffle(true);
    let shuffled = api.full_queue_order();
    drag(&mut api, id, shuffled[4], shuffled[2]);
    assert_ne!(api.full_queue_order(), shuffled);
    api.insert_queued(&[std::path::PathBuf::from("/nowhere/5.flac")], QueuePlacement::Next);
    assert_eq!(api.full_queue_order()[2], 5, "queued next while shuffled, it plays next");
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [0, 1, 5, 3, 2, 4], "the drag while shuffled is the shuffle's; the queue goes back to the dragged order, with what was queued next after the playing track");
}

/// The tracks in the order they are walked, by the number in their name.
fn numbers(api: &Chilpa) -> Vec<usize> {
    let paths = api.queue_paths();
    api.full_queue_order().iter()
        .map(|&i| paths[i].trim_start_matches("/nowhere/").trim_end_matches(".flac").parse().unwrap())
        .collect()
}

/// Puts the queue's tracks in a library of their own, read once, by
/// `artists`; with `tempo`, each with an analysed one.
fn in_library(api: &mut Chilpa, artists: &[&str], tempo: bool) {
    let lib = chilpa_library::Library::in_memory().unwrap();
    {
        let source = lib.source_id("local", "default").unwrap();
        let db = lib.connection();
        db.execute("INSERT INTO roots(source_id, path, last_scan) VALUES (?1, '/nowhere', 1)", [source]).unwrap();
        for (n, artist) in artists.iter().enumerate() {
            let id = n as i64 + 1;
            db.execute("INSERT INTO tracks(id, source_id, external_id, title, artist, added_at) VALUES (?1, ?2, ?3, 'Song', ?4, 1)",
                rusqlite::params![id, source, format!("/nowhere/{n}.flac"), artist]).unwrap();
            if tempo {
                use chilpa_core::analysis_job::{ANALYZER, VERSION};
                db.execute("INSERT INTO audio_features(track_id, analyzer, version, bpm, analyzed_at) VALUES (?1, ?2, ?3, ?4, 1)",
                    rusqlite::params![id, ANALYZER, VERSION, 90.0 + 7.0 * n as f64]).unwrap();
            }
        }
    }
    api.library = Some(lib);
}

#[test]
fn shuffle_over_a_mix_keeps_what_the_mix_walked_behind_the_playing_track() {
    let (mut api, id) = queue(6);
    api.listen.buffers.iter_mut().find(|b| b.id == id).unwrap().order = vec![0, 3, 1, 5, 4, 2];
    api.mix = true;
    api.now.index = 5;
    api.set_shuffle(true);
    assert_eq!(api.full_queue_order()[..4], [0, 3, 1, 5], "what the mix walked stays behind the playing track");
    assert!(!api.automix_on(), "the shuffle replaces the mix");
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [0, 3, 1, 5, 2, 4], "off, what is left goes in the order it was queued in");
}

/// Runs `test` of this file again in a child with a profile of its own:
/// it writes the smooth shuffle setting.
fn own_profile(test: &str) -> bool {
    crate::library_upgrade::tests::in_own_profile(&format!("listen::shuffle_tests::{test}"), "CHILPA_TEST_SHUFFLE_PROFILE")
}

#[test]
fn a_smooth_shuffle_chains_only_what_is_left_to_play() {
    if !own_profile("a_smooth_shuffle_chains_only_what_is_left_to_play") { return; }
    // Two heard by B, then one by A plays. Four by B and three by A are
    // left: they can go B, A, B, A... without an artist twice in a row.
    let artists = ["B", "B", "A", "B", "A", "B", "A", "B", "A", "B"];
    let (mut api, _) = queue(artists.len());
    in_library(&mut api, &artists, false);
    api.now.index = 2;
    api.remember_preference(crate::queue::shuffle::SMOOTH, "true");
    for _ in 0..10 {
        api.set_shuffle(true);
        let walk = api.full_queue_order();
        assert_eq!(walk[..3], [0, 1, 2]);
        let ahead: Vec<&str> = walk[2..].iter().map(|&i| artists[i]).collect();
        assert!(ahead.windows(2).all(|pair| pair[0] != pair[1]), "no seam where a heard track stood: {ahead:?}");
        api.set_shuffle(false);
    }
}

#[test]
fn a_smooth_shuffle_leaves_out_the_rows_taken_out_of_the_queue() {
    if !own_profile("a_smooth_shuffle_leaves_out_the_rows_taken_out_of_the_queue") { return; }
    // As above, with six by C taken out: chained between two by B, they
    // would leave the two together once skipped.
    let artists = ["B", "B", "A", "B", "A", "B", "A", "B", "A", "B", "C", "C", "C", "C", "C", "C"];
    let (mut api, _) = queue(artists.len());
    in_library(&mut api, &artists, false);
    api.now.index = 2;
    api.removed = (0..artists.len()).map(|i| artists[i] == "C").collect();
    api.remember_preference(crate::queue::shuffle::SMOOTH, "true");
    for _ in 0..10 {
        api.set_shuffle(true);
        let walk = api.full_queue_order();
        let heard: Vec<&str> = walk[2..].iter().filter(|&&i| !api.removed[i]).map(|&i| artists[i]).collect();
        assert!(heard.windows(2).all(|pair| pair[0] != pair[1]), "no seam where a row taken out stood: {heard:?}");
        api.set_shuffle(false);
    }
}

#[test]
fn a_queue_that_ran_out_is_shuffled_whole_from_the_track_play_starts() {
    let (mut api, _) = queue(6);
    api.now.index = 5;
    api.finish_queue();
    assert!(api.now.path.is_empty(), "it ran out");
    let mut varied = false;
    for _ in 0..10 {
        api.set_shuffle(true);
        let walk = api.full_queue_order();
        assert_eq!(walk[0], 5, "Play starts the last track again, and all the rest follows it");
        varied |= walk[1..] != [0, 1, 2, 3, 4];
        api.set_shuffle(false);
        assert_eq!(api.full_queue_order(), [0, 1, 2, 3, 4, 5], "off, it goes back to the order it was queued in");
    }
    assert!(varied, "nothing stays behind: all of it is shuffled");
}

#[test]
fn a_purge_while_shuffled_keeps_the_order_shuffle_goes_back_to() {
    let (mut api, id) = queue(8);
    drag(&mut api, id, 6, 2);
    assert_eq!(api.full_queue_order(), [0, 1, 6, 2, 3, 4, 5, 7]);
    api.set_shuffle(true);
    api.purge_queue(|path| path == "/nowhere/3.flac");
    assert!(api.shuffle());
    api.set_shuffle(false);
    assert_eq!(numbers(&api), [1, 6, 2, 4, 5, 7], "the playing track, then the rest in the dragged order");
}

#[test]
fn a_mix_replaces_the_shuffle_and_what_it_would_go_back_to() {
    let (mut api, id) = queue(4);
    in_library(&mut api, &["A", "B", "C", "D"], true);
    api.set_shuffle(true);
    assert!(!api.buffer_snapshot(id).unwrap().linear.is_empty());
    assert!(api.automix() > 0);
    assert!(!api.shuffle());
    assert!(api.buffer_snapshot(id).unwrap().linear.is_empty(), "nothing is left to go back to");
}

#[test]
fn queued_next_and_later_while_shuffled_keep_their_places_once_off() {
    let (mut api, _) = queue(5);
    api.set_shuffle(true);
    let mut queued = |n: usize, placement| api.insert_queued(&[std::path::PathBuf::from(format!("/nowhere/{n}.flac"))], placement);
    queued(5, QueuePlacement::Later);
    queued(6, QueuePlacement::Later);
    queued(7, QueuePlacement::Next);
    assert_eq!(api.full_queue_order()[..5], [0, 1, 7, 5, 6], "next first, then later in the order queued");
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [0, 1, 7, 5, 6, 2, 3, 4], "off, they stay where they were");
}

#[test]
fn a_session_saved_shuffled_before_this_goes_back_to_the_queued_order() {
    let (mut api, id) = queue(4);
    let b = api.listen.buffers.iter_mut().find(|b| b.id == id).unwrap();
    b.order = vec![2, 0, 3, 1];
    b.shuffle = true;
    b.cursor = 0;
    let saved = serde_json::to_value(&api.listen).unwrap();
    let row = saved["buffers"].as_array().unwrap().iter().find(|row| row["id"] == id).unwrap();
    assert!(row.get("linear").is_none(), "as an older session wrote it");
    api.listen = serde_json::from_value(saved).unwrap();
    let b = api.listen.buffers.iter().find(|b| b.id == id).unwrap().clone();
    api.install_buffer(&b);
    assert!(api.shuffle());
    assert_eq!(api.full_queue_order(), [2, 0, 3, 1]);
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [2, 0, 1, 3], "what was walked stays; the rest goes in the order it was queued in");
}

#[test]
fn play_on_a_list_leaves_shuffle_on_and_starts_at_its_first_track() {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    let paths: Vec<String> = (0..8).map(|n| format!("/nowhere/{n}.flac")).collect();
    api.set_shuffle(true);
    let mut varied = false;
    for _ in 0..10 {
        api.play_list(&paths, false);
        assert!(api.shuffle(), "Play leaves shuffle as it was");
        let walk = api.full_queue_order();
        assert_eq!(walk[0], 0, "the list starts at its first track");
        varied |= walk[1..] != [1, 2, 3, 4, 5, 6, 7];
    }
    assert!(varied, "and the rest of it is shuffled");
    api.set_shuffle(false);
    api.play_list(&paths, false);
    assert!(!api.shuffle());
    assert_eq!(api.full_queue_order(), (0..8).collect::<Vec<_>>(), "with shuffle off it plays in order");
}

#[test]
fn play_on_a_playlist_or_on_tags_leaves_shuffle_on() {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    in_library(&mut api, &["A"; 6], false);
    let paths: Vec<String> = (0..6).map(|n| format!("/nowhere/{n}.flac")).collect();
    let list = api.create_playlist("Mine").unwrap();
    assert_eq!(api.add_to_playlist(list, &paths), 6);
    let lib = api.library.as_ref().unwrap();
    let tag = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(tag, &[1, 2, 3, 4, 5, 6], true, "hand").unwrap();
    api.set_shuffle(true);
    let mut varied = false;
    for _ in 0..10 {
        api.play_playlist_rows(list, false);
        assert_eq!(api.queue_paths().len(), 6, "the playlist is the queue");
        assert!(api.shuffle(), "Play on a playlist leaves shuffle as it was");
        let walk = api.full_queue_order();
        assert_eq!(walk[0], 0, "the playlist starts at its first track");
        varied |= walk[1..] != [1, 2, 3, 4, 5];
        assert!(api.tags_play(&format!("[{tag}]"), false));
        assert!(api.shuffle(), "Play on tags leaves shuffle as it was");
        assert_eq!(api.queue_paths().len(), 6);
    }
    assert!(varied, "and the rest of it is shuffled");
}
