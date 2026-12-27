//! A Next the player has not answered when something takes the player away:
//! another output, a device that comes, goes or fails, a receiver, an update
//! of a plugin. The music goes on at the track the Next goes to with the
//! queue as it is then, the one left is written as a Next leaves it, and
//! nothing nobody asked for is passed.

use super::*;
use chilpa_core::launch::LaunchSpec;
use std::time::{Duration, Instant};

/// Whether this is the run of `name` in a profile of its own: the tests
/// that count what was written share no history with the others.
fn own(name: &str) -> bool {
    crate::test_support::in_own_profile(&format!("handoff_tests::next_tests::{name}"))
}

/// Three tracks on disk with the first one heard, as `play`, and their
/// folder.
fn three_with_the_first_heard(play: u64) -> (tempfile::TempDir, Chilpa) {
    let (folder, mut api) = three(play);
    first_heard(&mut api, play);
    (folder, api)
}

/// Three tracks on disk with `play` asked for on them, from the first.
fn three(play: u64) -> (tempfile::TempDir, Chilpa) {
    let folder = tempfile::tempdir().unwrap();
    let mut api = facade();
    api.now.paused = false;
    api.queue = ["a.wav", "b.wav", "c.wav"].iter().map(|name| track_in(&folder, name, 5)).collect();
    api.removed = vec![false; 3];
    api.launched(play, 0, Relaunch::Track);
    (folder, api)
}

fn track_in(folder: &tempfile::TempDir, name: &str, length: u32) -> String {
    let path = folder.path().join(name);
    silence(&path, length);
    path.display().to_string()
}

fn first_heard(api: &mut Chilpa, play: u64) {
    let first = api.queue[0].clone();
    say(api, play, started_at(&first, 0));
    say(api, play, sounds(1));
}

/// That many seconds of the track in front went out.
fn sounds(count: u64) -> PlayerEvent {
    PlayerEvent::Progress { frames: seconds(count), played: seconds(count) }
}

fn started_at(path: &str, index: usize) -> PlayerEvent {
    use chilpa_core::output_evidence::{Delivery, Route, SampleFormat, StreamFormat};
    let opened = StreamFormat::new(SampleFormat::S16, RATE, 2);
    PlayerEvent::Started {
        path: path.into(), opened,
        route: Route { revision: 1, device: "file:capture".into(), delivery: Delivery { requested: opened, opened, transforms: Vec::new() },
            planned_processing: Vec::new(), exclusive_requested: false, observation: Default::default() },
        channels: 2, bits: Some(16), bit_perfect: false, total_frames: None, tags: None, artwork: None,
        attempt: index as u64 + 1, index, queue_len: 3, dsd_multiple: None, dsd_passthrough: false,
    }
}

/// The track at `index` is over, a second of it heard.
fn over(index: usize, how: How) -> PlayerEvent {
    PlayerEvent::Closed { attempt: index as u64 + 1, index, heard: seconds(1), how, processed: false }
}

/// The player passed over the track at `index`.
fn passed(api: &Chilpa, index: usize) -> PlayerEvent {
    PlayerEvent::Skipped { attempt: index as u64 + 1, index, path: PathBuf::from(&api.queue[index]), message: "it would not open".into() }
}

/// Where what plays was launched from, and the place the window shows.
fn moved(api: &mut Chilpa) -> (usize, usize) {
    api.move_output("file:capture", false);
    (api.plays.current().expect("a play goes on").from, api.now.index)
}

/// One track in the window: its name, its place and its queue row agree.
fn window_is_at(api: &Chilpa, index: usize, second: f64) {
    assert_eq!((api.now.index, api.now.path.as_str(), api.now.seconds), (index, api.queue[index].as_str(), second));
}

fn history(api: &mut Chilpa) -> ListenMetrics {
    api.listening_summary(&ListenFilter::default()).unwrap()
}

/// The listens written since `before`: how many, how many cut short, and
/// the milliseconds heard.
fn written_since(api: &mut Chilpa, before: &ListenMetrics) -> (i64, i64, i64) {
    let after = history(api);
    (after.events as i64 - before.events as i64, after.skips as i64 - before.skips as i64, after.listened_ms as i64 - before.listened_ms as i64)
}

/// A receiver that is chosen and never answers.
fn a_receiver() -> chilpa_cast::Device {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], 9));
    chilpa_cast::Device { id: "silent".into(), name: "Silent".into(), model: "Silent".into(), kind: chilpa_cast::Kind::Dlna, address, description: String::new() }
}

/// Waits until the play in front of the window said how it ended, and
/// reads none of it.
fn said_its_last(api: &Chilpa) {
    let launch = api.current_launch().expect("a play went out");
    let limit = Instant::now() + Duration::from_secs(10);
    while !launch.ended() {
        assert!(Instant::now() < limit, "it did not end in time");
        std::thread::sleep(Duration::from_millis(5));
    }
    // It counts as ended a moment before the word is on its way.
    std::thread::sleep(Duration::from_millis(50));
}

/// A queue really played on the capture until it ended, with nothing the
/// player said read.
fn ended_unread() -> (tempfile::TempDir, Chilpa) {
    let folder = tempfile::tempdir().unwrap();
    let only = track_in(&folder, "only.wav", 1);
    let mut api = facade();
    api.play_tracks(&[only], "file:capture", false);
    said_its_last(&api);
    (folder, api)
}

// Row 1.
#[test]
fn a_next_asked_before_the_output_changes_is_not_lost() {
    let (_folder, mut api) = three_with_the_first_heard(961);
    api.skip_awaited();
    assert_eq!(moved(&mut api), (1, 1), "the track the listener asked for, not the one they left");
    window_is_at(&api, 1, 0.0);
    assert!(!api.now.paused);
}

// Row 2.
#[test]
fn without_a_next_the_track_moves_at_its_second() {
    let (_folder, mut api) = three_with_the_first_heard(1002);
    assert_eq!(moved(&mut api), (0, 0));
    window_is_at(&api, 0, 1.0);
}

// Row 3.
#[test]
fn a_next_asked_twice_before_the_output_changes_counts_twice() {
    let (_folder, mut api) = three_with_the_first_heard(962);
    api.skip_awaited();
    api.skip_awaited();
    assert_eq!(moved(&mut api), (2, 2));
}

#[test]
fn a_next_asked_more_times_than_there_are_tracks_stays_at_the_last_one() {
    let (_folder, mut api) = three_with_the_first_heard(1003);
    for _ in 0..5 { api.skip_awaited(); }
    assert_eq!(moved(&mut api), (2, 2));
}

// Row 4.
#[test]
fn a_next_the_player_answered_is_not_asked_again_by_a_change_of_output() {
    let (_folder, mut api) = three_with_the_first_heard(963);
    api.skip_awaited();
    let next = api.queue[1].clone();
    say(&mut api, 963, started_at(&next, 1));
    assert_eq!(moved(&mut api), (1, 1), "started and not yet heard, it is the one that moves");
}

// Row 5.
#[test]
fn a_next_asked_twice_and_taken_once_leaves_none_pending_when_a_track_is_heard() {
    let (_folder, mut api) = three_with_the_first_heard(964);
    api.skip_awaited();
    api.skip_awaited();
    let next = api.queue[1].clone();
    say(&mut api, 964, started_at(&next, 1));
    say(&mut api, 964, sounds(1));
    assert_eq!(moved(&mut api), (1, 1));
    window_is_at(&api, 1, 1.0);
}

// Row 6.
#[test]
fn a_next_asked_while_paused_moves_without_starting_to_sound() {
    let (_folder, mut api) = three_with_the_first_heard(965);
    api.now.paused = true;
    api.skip_awaited();
    assert_eq!(moved(&mut api), (1, 1));
    assert!(api.now.paused, "the window still shows it paused");
    assert!(api.player.as_ref().unwrap().is_paused(), "and nothing sounds until they ask");
}

// Row 7.
#[test]
fn a_next_with_nowhere_to_go_moves_what_plays_where_it_is() {
    let (_folder, mut api) = three_with_the_first_heard(966);
    api.removed = vec![false, true, true];
    api.skip_awaited();
    assert_eq!(moved(&mut api), (0, 0));
    window_is_at(&api, 0, 1.0);
}

// Row 8.
#[test]
fn a_next_at_a_mark_to_stop_goes_nowhere_and_the_mark_stays() {
    let (_folder, mut api) = three_with_the_first_heard(1008);
    assert!(api.set_stop_after(Some(0)));
    api.skip_awaited();
    assert_eq!(moved(&mut api), (0, 0));
    window_is_at(&api, 0, 1.0);
    assert_eq!(api.stop_after(), Some(0));
}

#[test]
fn a_next_does_not_go_past_a_mark_on_a_row_taken_out() {
    let (_folder, mut api) = three_with_the_first_heard(1009);
    assert!(api.set_stop_after(Some(1)));
    api.removed[1] = true;
    api.skip_awaited();
    assert_eq!(moved(&mut api), (0, 0), "the player ends the queue there");
}

// Row 9.
/// What a device that comes or goes does to a play that sounds.
#[test]
fn a_next_asked_before_a_device_comes_or_goes_waits_paused_at_its_track() {
    let (_folder, mut api) = three_with_the_first_heard(969);
    api.player = Some(chilpa_core::spawn_player());
    api.skip_awaited();
    api.hold_for_switch(true);
    assert!(api.player.is_none(), "the old output is let go of");
    api.move_output("file:capture", false);
    window_is_at(&api, 1, 0.0);
    assert!(api.now.playing && api.now.paused);
    api.choose_output("file:capture");
    api.set_paused(false);
    assert_eq!(api.plays.current().expect("Play starts it").from, 1);
}

// Row 10.
#[test]
fn a_paused_play_let_go_of_after_a_next_waits_at_its_track() {
    let (_folder, mut api) = three_with_the_first_heard(1010);
    api.player = Some(chilpa_core::spawn_player());
    api.now.paused = true;
    api.skip_awaited();
    api.release_paused_play();
    window_is_at(&api, 1, 0.0);
    assert!(api.now.playing && api.now.paused);
    assert_eq!(api.restored_at, Some(0.0));
    assert!(api.player.is_none() && api.plays.is_empty());
}

// Row 11.
#[test]
fn a_paused_play_let_go_of_without_a_next_waits_where_it_was() {
    let (_folder, mut api) = three_with_the_first_heard(1011);
    api.player = Some(chilpa_core::spawn_player());
    api.now.paused = true;
    api.release_paused_play();
    window_is_at(&api, 0, 1.0);
    assert!(api.now.playing && api.now.paused);
    assert_eq!(api.restored_at, Some(1.0));
    assert!(api.player.is_none() && api.plays.is_empty());
}

// Row 12.
/// The player had started the track, and the window had not read it, as the
/// output changed: it is one listen, and so is the track that was left.
#[test]
fn a_track_that_started_unread_as_the_output_changed_is_logged_once() {
    if !own("a_track_that_started_unread_as_the_output_changed_is_logged_once") { return; }
    let (_folder, mut api) = three_with_the_first_heard(974);
    let before = history(&mut api);
    let next = api.queue[1].clone();
    api.skip_awaited();
    assert_eq!(moved(&mut api), (1, 1));
    let new = api.plays.current().unwrap().id;
    say(&mut api, 974, over(0, How::Advanced));
    say(&mut api, 974, started_at(&next, 1));
    say(&mut api, 974, over(1, How::Stopped));
    say(&mut api, 974, PlayerEvent::Stopped { frames: 0 });
    say(&mut api, new, started_at(&next, 1));
    say(&mut api, new, over(1, How::Completed));
    say(&mut api, new, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(written_since(&mut api, &before), (2, 0, 3_000));
}

// Row 13.
#[test]
fn two_asked_while_the_first_track_opens_are_one_once_it_is_passed_over() {
    let (_folder, mut api) = three(1013);
    api.skip_awaited();
    api.skip_awaited();
    let first = passed(&api, 0);
    say(&mut api, 1013, first);
    assert_eq!(moved(&mut api), (1, 1), "the player dropped them with that track and opens the next");
}

// Row 14.
#[test]
fn a_next_survives_a_first_track_that_would_not_open_and_took_it() {
    let (_folder, mut api) = three_with_the_first_heard(967);
    relaunch(&mut api, Relaunch::Track, 968);
    api.skip_awaited();
    let (first, next) = (passed(&api, 0), api.queue[1].clone());
    say(&mut api, 968, first);
    say(&mut api, 968, started_at(&next, 1));
    assert_eq!(moved(&mut api), (1, 1), "it is where the listener asked to be: no track further on");
}

// Row 15.
#[test]
fn a_next_the_player_dropped_is_over_once_its_first_track_sounds() {
    let (_folder, mut api) = three(1015);
    api.skip_awaited();
    first_heard(&mut api, 1015);
    assert_eq!(moved(&mut api), (0, 0));
    window_is_at(&api, 0, 1.0);
}

// Row 16.
#[test]
fn a_next_pressed_as_a_track_ended_by_itself_goes_on_from_the_one_that_started() {
    if !own("a_next_pressed_as_a_track_ended_by_itself_goes_on_from_the_one_that_started") { return; }
    std::env::set_var("CHILPA_CAPTURE_REALTIME", "1");
    let folder = tempfile::tempdir().unwrap();
    let rows = [track_in(&folder, "short.wav", 1), track_in(&folder, "second.wav", 20), track_in(&folder, "third.wav", 20)];
    let mut api = facade();
    api.play_tracks(&rows, "file:capture", false);
    // Nothing is read meanwhile: the window still shows the first one.
    std::thread::sleep(Duration::from_millis(2_500));
    assert_eq!(api.now.index, 0);
    api.next_track();
    assert_eq!(moved(&mut api), (2, 2), "the second one was playing as they pressed");
    api.stop();
}

// Row 20.
#[test]
fn a_next_before_a_mark_ended_the_queue_loads_nothing_on_a_receiver() {
    let (_folder, mut api) = three_with_the_first_heard(1020);
    api.skip_awaited();
    assert!(api.set_stop_after(Some(0)));
    say(&mut api, 1020, PlayerEvent::Finished { frames: seconds(5) });
    api.cast_connect_device(a_receiver());
    assert_eq!(api.now.index, 0, "it stopped where the listener asked");
    assert!(!api.now.playing && !api.casting.loading());
}

// Row 21.
#[test]
fn a_play_that_stopped_takes_its_next_with_it() {
    let (_folder, mut api) = three_with_the_first_heard(1021);
    api.skip_awaited();
    say(&mut api, 1021, PlayerEvent::Stopped { frames: seconds(1) });
    api.hold_for_switch(true);
    assert_eq!(api.now.index, 0);
}

#[test]
fn a_next_asked_of_a_play_its_device_failed_stands_at_its_track() {
    let (_folder, mut api) = three_with_the_first_heard(970);
    api.skip_awaited();
    say(&mut api, 970, PlayerEvent::Failed { message: "the device failed".into() });
    window_is_at(&api, 1, 0.0);
    assert!(!api.now.playing);
    assert_eq!(api.now.error, "the device failed");
    // The device is gone: it waits there, paused, and says so on every tick.
    api.player = Some(chilpa_core::spawn_player());
    api.hold_for_switch(true);
    api.poll();
    window_is_at(&api, 1, 0.0);
    assert!(api.now.playing && api.now.paused);
}

/// An episode left with a Next keeps its place, though the window is at the
/// next one before its player says a word.
#[test]
fn an_episode_left_with_a_next_as_its_device_fails_keeps_its_place() {
    let (_folder, mut api) = three_with_the_first_heard(974);
    let episode = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", "app.next"), "episode-1").to_entry();
    let card = chilpa_library::store::progress::Heard { external_id: "episode-1".into(), ..Default::default() };
    api.library.as_ref().unwrap().remember_heard("app.next", &card).unwrap();
    (api.now.path, api.now.seconds) = (episode, 90.0);
    api.skip_awaited();
    say(&mut api, 974, PlayerEvent::Failed { message: "the device failed".into() });
    let limit = Instant::now() + Duration::from_secs(10);
    let place = |api: &Chilpa| api.library.as_ref().unwrap().heard("app.next", "episode-1").unwrap().unwrap().position_ms;
    while place(&api) != 90_000 {
        assert!(Instant::now() < limit, "its place was lost");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_stop_and_another_queue_forget_a_next() {
    let (_folder, mut api) = three_with_the_first_heard(971);
    api.skip_awaited();
    api.stop();
    api.hold_for_switch(true);
    assert_eq!(api.now.index, 0);
    let (_other, mut api) = three_with_the_first_heard(972);
    api.skip_awaited();
    let rows = api.queue.clone();
    api.swap_rows(rows);
    api.hold_for_switch(true);
    assert_eq!(api.now.index, 0);
}

// Row 22.
#[test]
fn a_track_put_next_after_the_press_is_the_one_a_next_goes_to() {
    let (folder, mut api) = three_with_the_first_heard(1022);
    api.player = Some(chilpa_core::spawn_player());
    api.skip_awaited();
    let put = track_in(&folder, "put.wav", 5);
    api.play_next(&[put], "file:capture", false);
    assert_eq!(moved(&mut api), (3, 3), "what the window shows as next");
}

// Row 23.
#[test]
fn an_order_set_after_the_press_is_the_one_a_next_goes_by() {
    let (_folder, mut api) = three_with_the_first_heard(1023);
    api.player = Some(chilpa_core::spawn_player());
    api.skip_awaited();
    assert!(api.set_walk_order(vec![0, 2, 1], 3));
    assert_eq!(moved(&mut api), (2, 2));
}

// Row 24.
#[test]
fn a_next_to_a_track_taken_out_since_goes_to_the_one_after_it() {
    let (_folder, mut api) = three_with_the_first_heard(973);
    api.skip_awaited();
    api.removed[1] = true;
    assert_eq!(moved(&mut api), (2, 2));
}

/// The same with one that could not be played: nothing waits at it.
#[test]
fn a_next_does_not_wait_at_a_track_that_could_not_be_played() {
    let (_folder, mut api) = three_with_the_first_heard(1024);
    let second = PathBuf::from(&api.queue[1]);
    api.player_skipped(1, &second, "it would not open".into());
    api.player = Some(chilpa_core::spawn_player());
    api.now.paused = true;
    api.skip_awaited();
    api.release_paused_play();
    window_is_at(&api, 2, 0.0);
}

// Row 25.
#[test]
fn a_queue_that_ended_unread_is_not_brought_back_by_letting_go_of_it() {
    for (paused, device) in [(true, false), (true, true), (false, true)] {
        let (_folder, mut api) = ended_unread();
        api.now.paused = paused;
        if device { api.hold_for_switch(true) } else { api.release_paused_play() }
        assert!(!api.now.playing, "paused={paused} device={device}");
        assert_eq!(api.now.path, "", "paused={paused} device={device}");
        assert!(api.queue_ended());
    }
}

#[test]
fn a_queue_that_ended_unread_does_not_go_on_at_another_output() {
    let (_folder, mut api) = ended_unread();
    api.move_output("file:capture", false);
    assert!(api.plays.current().is_none() && !api.now.playing);
}

#[test]
fn a_queue_that_ended_unread_does_not_go_on_at_a_receiver() {
    let (_folder, mut api) = ended_unread();
    api.cast_connect_device(a_receiver());
    assert!(!api.now.playing && !api.casting.loading());
}

// Row 26.
#[test]
fn a_track_that_started_and_was_not_heard_moves_from_its_start() {
    let (_folder, mut api) = three_with_the_first_heard(1026);
    say(&mut api, 1026, PlayerEvent::Progress { frames: seconds(4), played: seconds(4) });
    let next = api.queue[1].clone();
    say(&mut api, 1026, started_at(&next, 1));
    window_is_at(&api, 1, 0.0);
    assert_eq!(moved(&mut api), (1, 1));
    window_is_at(&api, 1, 0.0);
}

// Row 27.
#[test]
fn a_track_that_goes_on_elsewhere_keeps_its_second_as_it_starts() {
    let (_folder, mut api) = three_with_the_first_heard(1027);
    api.now.seconds = 40.0;
    api.now.paused = true;
    relaunch(&mut api, Relaunch::Output, 1127);
    let first = api.queue[0].clone();
    say(&mut api, 1127, started_at(&first, 0));
    window_is_at(&api, 0, 40.0);
}

#[test]
fn a_track_that_comes_round_again_is_shown_from_its_start() {
    let (_folder, mut api) = three_with_the_first_heard(1227);
    let first = api.queue[0].clone();
    say(&mut api, 1227, started_at(&first, 0));
    window_is_at(&api, 0, 0.0);
    assert_eq!(api.now.frames, 0);
}

/// An episode picked up at its place starts there, and so does the window.
#[test]
fn a_track_picked_up_at_its_place_keeps_it_as_it_starts() {
    let (_folder, mut api) = three(1028);
    api.stop();
    api.spawn_from(1, "file:capture", false, Some(Duration::from_secs(3)), Relaunch::Track);
    let (play, path) = (api.plays.current().unwrap().id, api.queue[1].clone());
    say(&mut api, play, started_at(&path, 1));
    window_is_at(&api, 1, 3.0);
}

// Row 28.
#[test]
fn two_copies_in_a_row_are_two_listens() {
    if !own("two_copies_in_a_row_are_two_listens") { return; }
    let (_folder, mut api) = three_with_the_first_heard(1128);
    api.queue[1] = api.queue[0].clone();
    let before = history(&mut api);
    api.skip_awaited();
    assert_eq!(moved(&mut api), (1, 1));
    let (new, copy) = (api.plays.current().unwrap().id, api.queue[1].clone());
    say(&mut api, 1128, over(0, How::Stopped));
    say(&mut api, 1128, PlayerEvent::Stopped { frames: 0 });
    say(&mut api, new, started_at(&copy, 1));
    say(&mut api, new, over(1, How::Completed));
    say(&mut api, new, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(written_since(&mut api, &before), (2, 0, 2_000));
}

// Row 29.
#[test]
fn the_only_track_repeated_by_a_next_is_two_listens() {
    if !own("the_only_track_repeated_by_a_next_is_two_listens") { return; }
    let (_folder, mut api) = three_with_the_first_heard(1029);
    api.queue.truncate(1);
    api.removed.truncate(1);
    api.repeat = Repeat::All;
    let before = history(&mut api);
    api.skip_awaited();
    assert_eq!(moved(&mut api), (0, 0));
    window_is_at(&api, 0, 0.0);
    let (new, only) = (api.plays.current().unwrap().id, api.queue[0].clone());
    say(&mut api, 1029, over(0, How::Stopped));
    say(&mut api, 1029, PlayerEvent::Stopped { frames: 0 });
    say(&mut api, new, started_at(&only, 0));
    say(&mut api, new, over(0, How::Completed));
    say(&mut api, new, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(written_since(&mut api, &before), (2, 0, 2_000));
}

// Row 30: the track left with a Next is written the same by every road.
#[test]
fn a_track_left_with_a_next_the_player_takes_is_not_cut_short() {
    if !own("a_track_left_with_a_next_the_player_takes_is_not_cut_short") { return; }
    let (_folder, mut api) = three_with_the_first_heard(1030);
    let before = history(&mut api);
    api.skip_awaited();
    say(&mut api, 1030, over(0, How::Advanced));
    assert_eq!(written_since(&mut api, &before), (1, 0, 1_000));
}

#[test]
fn a_track_left_with_a_next_as_the_output_changes_is_not_cut_short() {
    if !own("a_track_left_with_a_next_as_the_output_changes_is_not_cut_short") { return; }
    let (_folder, mut api) = three_with_the_first_heard(1130);
    let before = history(&mut api);
    api.skip_awaited();
    moved(&mut api);
    say(&mut api, 1130, over(0, How::Stopped));
    say(&mut api, 1130, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(written_since(&mut api, &before), (1, 0, 1_000));
}

#[test]
fn a_track_left_with_a_next_as_a_receiver_is_chosen_is_not_cut_short() {
    if !own("a_track_left_with_a_next_as_a_receiver_is_chosen_is_not_cut_short") { return; }
    let (_folder, mut api) = three_with_the_first_heard(1230);
    api.player = Some(chilpa_core::spawn_player());
    let before = history(&mut api);
    api.skip_awaited();
    api.cast_connect_device(a_receiver());
    assert_eq!(written_since(&mut api, &before), (1, 0, 1_000), "it is not on its way to the receiver");
    window_is_at(&api, 1, 0.0);
    api.end_cast_listens();
    assert_eq!(written_since(&mut api, &before), (1, 0, 1_000));
}

#[test]
fn a_track_left_with_a_next_and_let_go_of_is_not_cut_short() {
    if !own("a_track_left_with_a_next_and_let_go_of_is_not_cut_short") { return; }
    let (_folder, mut api) = three_with_the_first_heard(1330);
    api.player = Some(chilpa_core::spawn_player());
    api.now.paused = true;
    let before = history(&mut api);
    api.skip_awaited();
    api.release_paused_play();
    assert_eq!(written_since(&mut api, &before), (1, 0, 1_000));
}

/// A stop is still a stop, and a track that broke is still cut short.
#[test]
fn a_track_not_left_with_a_next_is_written_as_before() {
    if !own("a_track_not_left_with_a_next_is_written_as_before") { return; }
    let (_folder, mut api) = three_with_the_first_heard(1430);
    let before = history(&mut api);
    api.skip_awaited();
    api.stop();
    say(&mut api, 1430, over(0, How::Stopped));
    say(&mut api, 1430, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(written_since(&mut api, &before), (1, 1, 1_000), "stopped before the Next was answered");
    let (_other, mut api) = three_with_the_first_heard(1530);
    let before = history(&mut api);
    api.skip_awaited();
    moved(&mut api);
    say(&mut api, 1530, over(0, How::Broken));
    say(&mut api, 1530, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(written_since(&mut api, &before), (1, 1, 1_000), "it broke");
}

// Row 31.
#[test]
fn a_track_moved_and_left_before_it_sounded_there_is_one_listen_not_cut_short() {
    if !own("a_track_moved_and_left_before_it_sounded_there_is_one_listen_not_cut_short") { return; }
    // The end of the first play is read before the Next, or after the
    // second move.
    for (play, read_first) in [(1031, true), (1131, false)] {
        let (_folder, mut api) = three_with_the_first_heard(play);
        let before = history(&mut api);
        relaunch(&mut api, Relaunch::Output, play + 1);
        let ends = |api: &mut Chilpa| {
            say(api, play, over(0, How::Stopped));
            say(api, play, PlayerEvent::Stopped { frames: 0 });
        };
        if read_first { ends(&mut api); }
        api.skip_awaited();
        assert_eq!(moved(&mut api), (1, 1));
        if !read_first { ends(&mut api); }
        say(&mut api, play + 1, PlayerEvent::Stopped { frames: 0 });
        assert_eq!(written_since(&mut api, &before), (1, 0, 1_000), "read_first={read_first}");
    }
}

/// Another track was chosen before the Next: what that choice cut short is
/// no part of it.
#[test]
fn a_next_after_another_track_was_chosen_leaves_the_first_as_cut_short() {
    if !own("a_next_after_another_track_was_chosen_leaves_the_first_as_cut_short") { return; }
    let (_folder, mut api) = three_with_the_first_heard(1231);
    let before = history(&mut api);
    relaunch(&mut api, Relaunch::Track, 1232);
    api.skip_awaited();
    moved(&mut api);
    say(&mut api, 1231, over(0, How::Stopped));
    say(&mut api, 1231, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(written_since(&mut api, &before), (1, 1, 1_000));
}

// Row 32.
#[test]
fn a_next_paused_whose_track_would_not_open_goes_to_the_one_after_it() {
    let (_folder, mut api) = three_with_the_first_heard(1032);
    api.now.paused = true;
    api.skip_awaited();
    let second = passed(&api, 1);
    say(&mut api, 1032, second);
    assert_eq!(moved(&mut api), (2, 2));
    assert!(api.now.paused);
    assert!(api.marked_at(1), "it is still one that did not open");
}

// Row 33.
#[test]
fn what_the_player_dropped_while_paused_is_not_asked_for_again() {
    let (_folder, mut api) = three(1033);
    api.now.paused = true;
    api.skip_awaited();
    api.skip_awaited();
    let (first, next) = (passed(&api, 0), api.queue[1].clone());
    say(&mut api, 1033, first);
    say(&mut api, 1033, started_at(&next, 1));
    assert_eq!(moved(&mut api), (1, 1));
    assert!(api.now.paused);
}

// Row 34.
#[test]
fn a_paused_play_that_failed_unread_is_not_brought_back_by_letting_go_of_it() {
    let (_folder, mut api) = three(1034);
    api.stop();
    api.settle_plays();
    api.player = Some(chilpa_core::spawn_player());
    // An output no machine has: it does not open.
    let spec = LaunchSpec { paths: api.queue.iter().map(PathBuf::from).collect(), device: "coreaudio:uid:fixture-gone".into(), start_index: Some(0), paused: true, ..Default::default() };
    api.launch(spec, 0, Relaunch::Track);
    (api.now.playing, api.now.paused) = (true, true);
    said_its_last(&api);
    api.release_paused_play();
    assert!(api.plays.is_empty(), "nothing was asked of a player");
    assert!(!api.now.playing || api.now.paused, "nothing sounds");
    assert!(!api.plugin_playback_active(), "and the update is not held");
}

// Row 36.
#[test]
fn a_next_on_a_stream_or_a_disc_does_not_change_the_row() {
    // A station that takes the call and says nothing.
    let station = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (_folder, mut api) = three(1036);
    api.stop();
    api.queue[0] = format!("http://{}/stream", station.local_addr().unwrap());
    api.player = Some(chilpa_core::spawn_player());
    let spec = LaunchSpec { paths: api.queue.iter().map(PathBuf::from).collect(), device: "file:capture".into(), start_index: Some(0), ..Default::default() };
    api.launch(spec, 0, Relaunch::Track);
    api.now.playing = true;
    api.next_track();
    assert_eq!(moved(&mut api).0, 0);
    drop(station);
    api.stop();
    // A disc is one row, and counts its own tracks.
    for (track, repeat) in [(0, Repeat::All), (0, Repeat::Off), (2, Repeat::All)] {
        let (_folder, mut api) = three(1136);
        api.queue = vec!["cdda:/nowhere/drive".into()];
        api.removed = vec![false];
        api.repeat = repeat;
        say(&mut api, 1136, started_at("cdda:/nowhere/drive", track));
        say(&mut api, 1136, sounds(1));
        api.skip_awaited();
        api.move_output("file:capture", false);
        assert_eq!(api.plays.current().expect("a play goes on").from, 0);
        assert_eq!((api.now.index, api.now.seconds), (track, 1.0), "repeat={}", repeat == Repeat::All);
    }
}

/// Letting go of a paused play is no stop: the mark and the timer the
/// listener set are for what goes on after it.
#[test]
fn a_paused_play_let_go_of_keeps_its_mark_and_its_timer() {
    let folder = tempfile::tempdir().unwrap();
    let rows = [track_in(&folder, "a.wav", 5), track_in(&folder, "b.wav", 5)];
    let mut api = facade();
    api.queue = rows.to_vec();
    api.removed = vec![false; 2];
    api.player = Some(chilpa_core::spawn_player());
    let spec = LaunchSpec { paths: rows.iter().map(PathBuf::from).collect(), device: "file:capture".into(), start_index: Some(0), paused: true, ..Default::default() };
    api.launch(spec, 0, Relaunch::Track);
    (api.now.playing, api.now.paused) = (true, true);
    assert!(api.set_stop_after(Some(1)));
    api.set_sleep_timer(Some(Duration::from_secs(3_600)));
    api.release_paused_play();
    assert!(api.player.is_none());
    assert_eq!(api.stop_after(), Some(1));
    assert!(api.sleep_timer_remaining().is_some());
}
