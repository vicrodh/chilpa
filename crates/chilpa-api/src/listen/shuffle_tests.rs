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
    let paths: Vec<String> = (0..artists.len()).map(|n| format!("/nowhere/{n}.flac")).collect();
    let bpms: Vec<f64> = (0..artists.len()).map(|n| 90.0 + 7.0 * n as f64).collect();
    library_of(api, &paths, artists, tempo.then_some(&bpms[..]));
}

/// Puts `paths` in a library of their own, read once, by `artists`, each
/// with the analysed tempo `bpms` gives it, if any.
fn library_of(api: &mut Chilpa, paths: &[String], artists: &[&str], bpms: Option<&[f64]>) {
    let lib = chilpa_library::Library::in_memory().unwrap();
    {
        let source = lib.source_id("local", "default").unwrap();
        let db = lib.connection();
        db.execute("INSERT INTO roots(source_id, path, last_scan) VALUES (?1, '/nowhere', 1)", [source]).unwrap();
        for (n, (path, artist)) in paths.iter().zip(artists).enumerate() {
            let id = n as i64 + 1;
            db.execute("INSERT INTO tracks(id, source_id, external_id, title, artist, added_at) VALUES (?1, ?2, ?3, 'Song', ?4, 1)",
                rusqlite::params![id, source, path, artist]).unwrap();
            if let Some(bpm) = bpms.and_then(|bpms| bpms.get(n)) {
                use chilpa_core::analysis_job::{ANALYZER, VERSION};
                db.execute("INSERT INTO audio_features(track_id, analyzer, version, bpm, analyzed_at) VALUES (?1, ?2, ?3, ?4, 1)",
                    rusqlite::params![id, ANALYZER, VERSION, bpm]).unwrap();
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

/// The queue of `queue(len)` played to its end, as the player leaves it.
fn ran_out(len: usize) -> (Chilpa, u64) {
    let (mut api, id) = queue(len);
    api.now.index = len - 1;
    api.finish_queue();
    assert!(api.queue_ended());
    (api, id)
}

/// What a queue that ran out looks like once shuffled whole: the track
/// that played `last` stays behind, heard, and the queue waits at the
/// first of the rest, which is where Play starts. Returns that one.
fn waits_past(api: &Chilpa, last: usize) -> usize {
    let walk = api.full_queue_order();
    assert_eq!(walk[0], last, "the track that played last stays behind: {walk:?}");
    assert_ne!(api.now.index, last, "Play never starts the track that just played");
    assert_eq!(walk[1], api.now.index, "Play starts where the shuffle begins: {walk:?}");
    assert_eq!(api.now.path, api.queue_paths()[api.now.index], "the queue waits there, as a restored one does");
    assert!(!api.queue_ran_out());
    api.now.index
}

/// The tests after this one restore what a dropped facade saved: no queue
/// is left behind for them, shuffled, mixed or ended.
fn leave_nothing_behind(api: &mut Chilpa) {
    api.shuffle = false;
    api.mix = false;
    api.listen = Workspace::default();
    api.queue = Vec::new(); api.queue_origins.clear(); api.removed.clear();
    api.now = NowPlaying::default();
}

/// A saved workspace read back by a facade started again.
fn restarted(api: &Chilpa) -> Chilpa {
    let saved = serde_json::to_vec(&api.workspace_view(&Buffer::empty(99))).unwrap();
    let mut again = Chilpa::with_listed(Vec::new(), Vec::new());
    again.listen = serde_json::from_slice(&saved).unwrap();
    let b = again.listen.buffers.iter().find(|b| b.id == again.listen.active).unwrap().clone();
    again.install_buffer(&b);
    again
}

#[test]
fn a_queue_that_ran_out_is_shuffled_whole_and_play_never_starts_the_track_that_just_played() {
    let mut firsts = std::collections::HashSet::new();
    for _ in 0..20 {
        let (mut api, id) = ran_out(6);
        api.set_shuffle(true);
        let first = waits_past(&api, 5);
        firsts.insert(first);
        assert_eq!(api.listen_history("").1, [api.buffer_snapshot(id).unwrap().key(5)], "History holds the track that played last");
        api.set_shuffle(false);
        assert_eq!(api.full_queue_order(), [vec![5, first], without(&[0, 1, 2, 3, 4], &[first])].concat(),
            "off, the rest goes back to the order it was queued in");
        leave_nothing_behind(&mut api);
    }
    assert!(firsts.len() > 1, "the shuffle starts anywhere: {firsts:?}");
}

#[test]
fn a_short_queue_that_ran_out_never_waits_at_the_track_that_just_played() {
    let (mut api, _) = ran_out(1);
    api.set_shuffle(true);
    assert!(api.queue_ended(), "one track: nothing else to wait at, and Play starts it again");
    leave_nothing_behind(&mut api);
    let (mut api, _) = ran_out(2);
    api.set_shuffle(true);
    assert_eq!(waits_past(&api, 1), 0);
    leave_nothing_behind(&mut api);
}

#[test]
fn a_queue_that_ran_out_waits_at_a_track_that_can_play() {
    for _ in 0..10 {
        let (mut api, _) = ran_out(6);
        api.removed[2] = true;
        let row = api.queue[3].clone();
        api.player_skipped(3, std::path::Path::new(&row), "gone".into());
        api.set_shuffle(true);
        let first = waits_past(&api, 5);
        assert!(first != 2 && first != 3, "not a row taken out, nor one found unavailable: {first}");
        assert_eq!(api.full_queue_order().last(), Some(&2), "the row taken out goes last");
        leave_nothing_behind(&mut api);
    }
}

#[test]
fn a_mark_on_the_last_track_keeps_it_in_view() {
    let (mut api, _) = queue(6);
    api.now.index = 5;
    api.now.path = api.queue[5].clone();
    api.stop_after = Some(5);
    api.finish_queue();
    assert!(!api.queue_ended(), "the track the mark stopped on stays on the face");
    assert_eq!(api.now.path, api.queue[5]);
    assert_eq!(api.stop_after, None);
    leave_nothing_behind(&mut api);
    let (mut api, _) = queue(6);
    api.now.index = 2;
    api.stop_after = Some(2);
    api.finish_queue();
    assert!(!api.queue_ran_out(), "a mark before the end is not the queue running out");
    leave_nothing_behind(&mut api);
}

#[test]
fn a_queue_with_nothing_in_front_that_never_ran_out_keeps_every_track_ahead() {
    // Tracks added to an empty queue nothing plays: the first waits on the bar.
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    let id = api.listen_create("", &[]);
    api.install_buffer(&api.buffer_snapshot(id).unwrap());
    let paths: Vec<String> = (0..6).map(|n| format!("/nowhere/{n}.flac")).collect();
    api.listen_add(id, &paths);
    assert_eq!(api.now.path, paths[0], "the first track waits on the bar");
    api.set_shuffle(true);
    assert_eq!(api.full_queue_order()[0], 0, "it opens the shuffle");
    assert!(api.listen_history("").1.is_empty(), "nothing was heard");
    leave_nothing_behind(&mut api);
    // Merged into an empty queue, nothing is in front and nothing was heard.
    let mut firsts = std::collections::HashSet::new();
    for _ in 0..20 {
        let (mut api, _) = queue(6);
        api.now = NowPlaying { queue_len: 6, ..NowPlaying::default() };
        api.set_shuffle(true);
        let walk = api.full_queue_order();
        assert_eq!(walk[0], api.now.index, "the queue waits at the first of the shuffle: {walk:?}");
        assert_eq!(api.now.path, api.queue_paths()[api.now.index]);
        assert!(api.listen_history("").1.is_empty(), "no track goes to History unheard");
        firsts.insert(walk[0]);
        leave_nothing_behind(&mut api);
    }
    assert!(firsts.len() > 1, "the shuffle starts anywhere: {firsts:?}");
}

#[test]
fn a_queue_that_ran_out_comes_back_ran_out_after_a_restart() {
    let (mut api, _) = ran_out(6);
    let mut again = restarted(&api);
    assert!(again.queue_ended(), "nothing plays, as before the restart");
    assert_eq!(again.now.index, 5);
    again.set_shuffle(true);
    waits_past(&again, 5);
    leave_nothing_behind(&mut again);
    // Played but not to its end, it comes back waiting where it was.
    api.now = NowPlaying { path: api.queue[3].clone(), index: 3, queue_len: 6, playing: true, paused: true, ..NowPlaying::default() };
    let mut again = restarted(&api);
    assert!(!again.queue_ran_out());
    assert_eq!(again.now.path, again.queue_paths()[3]);
    leave_nothing_behind(&mut again);
    leave_nothing_behind(&mut api);
}

#[test]
fn a_queue_cast_to_its_end_is_shuffled_whole_and_play_starts_the_shuffle() {
    let (mut api, _) = queue(6);
    api.cast_to_a_receiver_for_tests();
    api.casting.order = (0..6).collect();
    api.cast_load(5, 0.0, false);
    api.cast_next(true);
    assert!(api.queue_ended(), "the receiver played the queue to its end");
    api.set_shuffle(true);
    let first = waits_past(&api, 5);
    assert_eq!(api.casting.order[..2], [5, first], "the receiver walks the same order");
    api.set_paused(false);
    assert_eq!(api.now.index, first, "Play sends the first of the shuffle");
    assert!(api.now.playing && !api.now.paused);
    assert_eq!(api.restored_at, None, "the place kept for Play is spent");
    leave_nothing_behind(&mut api);
}

#[test]
fn next_on_the_last_cast_track_ends_the_queue_and_a_mark_on_it_keeps_it_in_view() {
    let (mut api, _) = queue(6);
    api.cast_to_a_receiver_for_tests();
    api.casting.order = (0..6).collect();
    api.cast_load(5, 0.0, false);
    api.cast_next(false);
    assert!(api.queue_ended(), "Next on the last track");
    api.cast_load(5, 0.0, false);
    api.stop_after = Some(5);
    api.cast_next(true);
    assert!(!api.queue_ended(), "a mark on the last track keeps it in view, as in local playback");
    assert_eq!(api.now.path, api.queue[5]);
    assert_eq!(api.stop_after, None);
    leave_nothing_behind(&mut api);
}

#[test]
fn a_cast_queue_shuffled_again_keeps_what_was_walked_behind_the_track_that_plays() {
    let (mut api, id) = queue(8);
    let walk = vec![3, 0, 2, 1, 4, 5, 6, 7];
    api.listen.buffers.iter_mut().find(|b| b.id == id).unwrap().order = walk.clone();
    api.cast_to_a_receiver_for_tests();
    api.shuffle = true;
    api.casting.order = walk;
    api.cast_load(2, 0.0, false);
    let mut varied = false;
    for _ in 0..10 {
        // Its length no longer matches the queue's, as after a purge.
        api.casting.order.clear();
        api.cast_order();
        let order = api.casting.order.clone();
        assert_eq!(order[..3], [3, 0, 2], "what was walked stays behind the track that plays: {order:?}");
        let mut each = order.clone();
        each.sort_unstable();
        assert_eq!(each, (0..8).collect::<Vec<_>>(), "each track once: {order:?}");
        varied |= order[3..] != [1, 4, 5, 6, 7];
    }
    assert!(varied, "the rest is shuffled");
    leave_nothing_behind(&mut api);
}

#[test]
fn a_mix_survives_its_queue_installed_again_and_a_restart() {
    let (mut api, id) = queue(5);
    api.listen.buffers.iter_mut().find(|b| b.id == id).unwrap().order = vec![0, 1, 3, 2, 4];
    api.mix = true;
    // As a row clicked does before it plays.
    let b = api.buffer_snapshot(id).unwrap();
    api.install_buffer(&b);
    assert!(api.automix_on(), "the queue still walks in the mix's order");
    let mut again = restarted(&api);
    api.set_shuffle(true);
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [0, 1, 2, 3, 4], "off, the queued order, not the mix's");
    assert!(again.automix_on(), "and after a restart");
    assert_eq!(again.full_queue_order(), [0, 1, 3, 2, 4]);
    // With nothing playing yet, the mix turned off goes back to the queued order.
    again.set_automix(false);
    assert_eq!(again.full_queue_order(), [0, 1, 2, 3, 4]);
    leave_nothing_behind(&mut again);
    leave_nothing_behind(&mut api);
}

#[test]
fn a_mix_made_with_nothing_playing_is_the_order_the_queue_walks() {
    let (mut api, _) = queue(5);
    let paths: Vec<String> = (0..5).map(|n| format!("/nowhere/{n}.flac")).collect();
    library_of(&mut api, &paths, &["A"; 5], Some(&[100.0, 140.0, 102.0, 138.0, 104.0]));
    api.now.index = 0;
    api.set_automix(true);
    assert!(api.automix_on());
    assert_eq!(api.full_queue_order(), [0, 2, 4, 3, 1], "by tempo from the first");
    api.set_automix(false);
    assert_eq!(api.full_queue_order(), [0, 1, 2, 3, 4]);
    leave_nothing_behind(&mut api);
}

#[test]
fn a_mix_survives_a_relaunch_and_a_row_clicked() {
    if !own_profile("a_mix_survives_a_relaunch_and_a_row_clicked") { return; }
    // Ten seconds each, as they would sound: the queue does not run out
    // while the row clicked waits for the play in front to stop.
    std::env::set_var("CHILPA_CAPTURE_REALTIME", "1");
    let music = tempfile::tempdir().unwrap();
    let rows: Vec<String> = (0..5).map(|n| {
        let path = music.path().join(format!("{n}.wav"));
        crate::test_support::wave(&path, 441_000);
        path.display().to_string()
    }).collect();
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    api.use_output("file:capture", false);
    library_of(&mut api, &rows, &["A"; 5], Some(&[100.0, 140.0, 102.0, 138.0, 104.0]));
    api.replace_queue(rows);
    api.spawn(0, "file:capture", false);
    api.set_automix(true);
    assert!(api.automix_on());
    assert_eq!(api.full_queue_order(), [0, 2, 4, 3, 1], "by tempo from the first");
    // A relaunch, as Next or Previous makes one, at the second of the mix.
    api.spawn(2, "file:capture", false);
    assert!(api.automix_on(), "the order is still the mix's");
    // A row clicked switches to it once the play in front has stopped.
    let b = api.buffer_snapshot(api.listen.active).unwrap();
    assert!(api.listen_row_action(&b.key(4), "play", ""));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while api.listen.pending.is_some() && std::time::Instant::now() < deadline { api.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    assert_eq!(api.now.index, 4, "the row clicked plays");
    assert!(api.automix_on(), "and the order is still the mix's");
    api.set_shuffle(true);
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [0, 2, 4, 1, 3], "off, what is left goes in the order it was queued in");
    api.stop();
}

/// Four short waves played to their end through the capture, in a profile
/// of the test `name`'s own; `None` where that profile is not this one.
fn played_to_its_end(name: &str) -> Option<(Chilpa, Vec<String>, tempfile::TempDir)> {
    if !own_profile(name) { return None; }
    let music = tempfile::tempdir().unwrap();
    let rows: Vec<String> = (0..4).map(|n| {
        let path = music.path().join(format!("{n}.wav"));
        crate::test_support::wave(&path, 4_410);
        path.display().to_string()
    }).collect();
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    api.use_output("file:capture", false);
    api.replace_queue(rows.clone());
    api.spawn(3, "file:capture", false);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !api.queue_ended() && std::time::Instant::now() < deadline { api.poll(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    assert!(api.queue_ended(), "the last track played to its end");
    Some((api, rows, music))
}

#[test]
fn play_on_a_queue_that_ran_out_and_was_shuffled_starts_the_shuffle() {
    let Some((mut api, rows, _music)) = played_to_its_end("play_on_a_queue_that_ran_out_and_was_shuffled_starts_the_shuffle") else { return };
    api.set_shuffle(true);
    let first = waits_past(&api, 3);
    api.poll();
    assert!(api.now.playing && api.now.paused, "the queue waits paused, with the player that played it to its end still there");
    api.set_paused(false);
    assert_eq!(api.now.index, first, "Play starts the first of the shuffle");
    assert_eq!(api.now.path, rows[first]);
    assert!(api.now.playing && !api.now.paused);
    assert!(api.plays.current().is_some(), "and launches it");
    api.stop();
}

#[test]
fn a_purge_after_the_queue_ran_out_starts_nothing() {
    let Some((mut api, rows, _music)) = played_to_its_end("a_purge_after_the_queue_ran_out_starts_nothing") else { return };
    api.purge_queue(|path| path == rows[0]);
    assert!(api.plays.current().is_none(), "the track heard last does not play again on its own");
    api.stop();
}

#[test]
fn tracks_added_after_clear_wait_at_the_first_from_its_start() {
    let (mut api, _) = queue(6);
    api.now.index = 4;
    api.now.path = api.queue[4].clone();
    api.now.playing = true;
    api.now.seconds = 123.0;
    api.clear_queue();
    let paths: Vec<String> = (0..3).map(|n| format!("/nowhere/{n}.flac")).collect();
    api.listen_add(api.listen.active, &paths);
    assert_eq!((api.now.index, api.now.seconds), (0, 0.0), "the first track added waits at its start");
    leave_nothing_behind(&mut api);
}

#[test]
fn a_launch_none_of_whose_tracks_could_play_heard_nothing() {
    let (mut api, _) = queue(6);
    for i in 3..6 {
        let row = api.queue[i].clone();
        api.player_skipped(i, std::path::Path::new(&row), "gone".into());
    }
    api.now.index = 3;
    api.player_failed("gone".into(), 3, false);
    assert!(api.queue_ran_out() && !api.queue_ended(), "the queue is over, and nothing of it was heard");
    api.set_shuffle(true);
    assert!(api.listen_history("").1.is_empty(), "nothing shows as heard");
    leave_nothing_behind(&mut api);
}

#[test]
fn a_queue_cleared_after_it_ran_out_comes_back_with_nothing_heard() {
    let (mut api, _) = ran_out(6);
    api.clear_queue();
    let paths: Vec<String> = (0..3).map(|n| format!("/nowhere/{n}.flac")).collect();
    api.listen_add(api.listen.active, &paths);
    assert!(!api.queue_ended(), "the tracks added never played");
    api.set_shuffle(true);
    assert!(api.listen_history("").1.is_empty(), "nothing shows as heard");
    leave_nothing_behind(&mut api);
}

#[test]
fn a_queue_that_could_not_play_heard_nothing_and_keeps_every_track_ahead() {
    let (mut api, _) = queue(6);
    api.end_unplayable(2);
    assert!(api.queue_ran_out() && !api.queue_ended(), "nothing from the track asked for could play");
    api.set_shuffle(true);
    assert!(api.listen_history("").1.is_empty(), "nothing shows as heard");
    leave_nothing_behind(&mut api);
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
    // QBZ puts each one right after the playing track in the order it goes
    // back to (`add_track_later`, `add_track_next`): the last queued first.
    assert_eq!(api.full_queue_order(), [0, 1, 7, 6, 5, 2, 3, 4], "off, as QBZ gives them back");
}

#[test]
fn a_batch_queued_later_while_shuffled_plays_in_order_and_comes_back_last_first() {
    let (mut api, _) = queue(5);
    api.set_shuffle(true);
    let batch: Vec<std::path::PathBuf> = (5..8).map(|n| std::path::PathBuf::from(format!("/nowhere/{n}.flac"))).collect();
    api.insert_queued(&batch, QueuePlacement::Later);
    assert_eq!(api.full_queue_order()[..5], [0, 1, 5, 6, 7], "while shuffled it plays in the order queued");
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [0, 1, 7, 6, 5, 2, 3, 4], "off, last first, as QBZ gives it back");

    // A batch queued next keeps its order either way.
    let (mut api, _) = queue(5);
    api.set_shuffle(true);
    api.insert_queued(&batch, QueuePlacement::Next);
    assert_eq!(api.full_queue_order()[..5], [0, 1, 5, 6, 7]);
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [0, 1, 5, 6, 7, 2, 3, 4]);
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
fn a_track_queued_later_on_a_queue_that_started_shuffled_comes_back_after_the_playing_one() {
    let (mut api, id) = queue(5);
    let b = api.listen.buffers.iter_mut().find(|b| b.id == id).unwrap();
    b.order = vec![2, 0, 3, 1, 4];
    b.shuffle = true;
    b.cursor = 0;
    b.linear.clear();
    let b = b.clone();
    api.install_buffer(&b);
    assert!(api.shuffle());
    assert_eq!(api.now.index, 0, "the row the cursor names plays, second in the walk");
    api.insert_queued(&[std::path::PathBuf::from("/nowhere/5.flac")], QueuePlacement::Later);
    assert_eq!(api.buffer_snapshot(id).unwrap().linear, [0, 5, 1, 2, 3, 4], "the queued order, with it after the playing track");
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [2, 0, 5, 1, 3, 4], "what was walked stays; the rest in the queued order");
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
