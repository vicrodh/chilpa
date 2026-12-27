//! The listens of a play across a hand-off, driven by the events as the
//! player says them, each with its play.
//!
//! A play is set up as its launch leaves it and a listen as a track's start
//! leaves it: an event that starts a track carries the route of a real
//! delivery, which these have none of, so a start is the call that event
//! makes for the listen.

use chilpa_core::attempts::How;
use chilpa_core::player::PlayerEvent;
use std::path::{Path, PathBuf};

use crate::listening::{ListenFilter, ListenMetrics};
use crate::plays::{Fate, Replaced};
use crate::{Chilpa, InProgress, Relaunch, Repeat};

const RATE: u32 = 44_100;

/// A facade with a queue in front of it and nothing playing.
fn facade() -> Chilpa {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    // The tests of a process share a profile: the session an earlier one left
    // there is restored paused, and a paused play awaits no audio.
    api.listen = Default::default();
    api.listen.active = 1;
    api.queue = Vec::new();
    api.rows = Default::default();
    api.queue_origins = Vec::new();
    api.removed = Vec::new();
    api.queue_placement = Vec::new();
    api.queue_groups = Vec::new();
    api.next_queue_group = 1;
    api.shuffle = false;
    api.repeat = Repeat::Off;
    api.mix = false;
    api.stop_after = None;
    api.casting.order = Vec::new();
    api.now = Default::default();
    api.restored_at = None;
    api
}

/// A facade with `play` playing `path` as its first track, heard from
/// `started_at`: a moment no other test logs under.
fn playing(play: u64, path: &str, started_at: i64) -> Chilpa {
    let mut api = facade();
    api.launched(play, 0, Relaunch::Track);
    open(&mut api, play, path, started_at);
    api
}

/// The first track of `play` started at `started_at`, in front of the window.
fn open(api: &mut Chilpa, play: u64, path: &str, started_at: i64) {
    let listen = InProgress {
        context: Default::default(),
        path: PathBuf::from(path),
        carried_ms: 0,
        started_at,
        sample_rate_hz: RATE,
        bit_depth: Some(16),
        bit_perfect: false,
        duration_ms: 600_000,
        played_frames: 0,
        listen: None,
        scrobbled: false,
        server_mark: None,
        server_counted: false,
    };
    let play = api.plays.get_mut(play).unwrap();
    play.started = true;
    play.ledger.open(1, listen);
    api.now.playing = true;
}

/// The window asks for what plays to be replaced, and the launch goes out.
fn relaunch(api: &mut Chilpa, why: Relaunch, new: u64) {
    api.launched(new, 0, why);
}

/// A track starts in `play`, behind the window or in front of it alike: what
/// its start does to the listens.
fn start(api: &mut Chilpa, play: u64, path: &str) {
    let face = api.face_of(play, Path::new(path), None, None);
    api.listen_started(play, 1, Path::new(path), None, &face, RATE, Some(16), false, Some(seconds(600)), false);
}

fn say(api: &mut Chilpa, play: u64, event: PlayerEvent) {
    api.apply_player_event(play, event, &mut false);
}

fn seconds(count: u64) -> u64 {
    count * u64::from(RATE)
}

fn closed(heard: u64, how: How) -> PlayerEvent {
    PlayerEvent::Closed { attempt: 1, index: 0, heard, how, processed: false }
}

fn logged(api: &mut Chilpa, started_at: i64) -> ListenMetrics {
    api.listening_summary(&ListenFilter { from: Some(started_at), until: Some(started_at + 1), ..Default::default() }).unwrap()
}

/// The listen that waits in `play` to be picked up.
fn waiting(api: &mut Chilpa, play: u64) -> Option<u64> {
    api.plays.get_mut(play).and_then(|play| play.ledger.waiting_mut()).map(|listen| listen.played_frames)
}

#[test]
fn a_move_stopped_before_its_play_starts_keeps_what_was_heard() {
    let (a, b, at) = (11, 12, 1_000_000_011);
    let mut api = playing(a, "/music/moved-then-stopped.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    relaunch(&mut api, Relaunch::Output, b);
    // Stop, before the new output's play started: both end, in order.
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(3) });
    say(&mut api, b, PlayerEvent::Stopped { frames: 0 });
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "one listen, cut short: {logged:?}");
    assert_eq!(logged.listened_ms, 3_000, "with what was heard before the move");
    assert!(!api.now.playing, "and the window shows it stopped");
    assert!(api.plays.is_empty(), "both plays are settled");
}

#[test]
fn a_play_that_never_started_leaves_the_listen_of_another_alone() {
    let (never, heard, next, at) = (21, 22, 23, 1_000_000_021);
    let mut api = facade();
    // A play asked for and replaced before it was taken.
    api.launched(never, 0, Relaunch::Track);
    api.launched(heard, 0, Relaunch::Track);
    open(&mut api, heard, "/music/superseded.flac", at);
    say(&mut api, heard, PlayerEvent::Progress { frames: seconds(2), played: seconds(2) });
    relaunch(&mut api, Relaunch::Output, next);
    // The play that was never taken says it ended, with nothing played.
    say(&mut api, never, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(api.plays.get(heard).map(|play| play.fate), Some(Fate::Replaced(Replaced::Output { by: next })), "what became of the heard play is its own");
    say(&mut api, heard, PlayerEvent::Stopped { frames: seconds(2) });
    assert_eq!(waiting(&mut api, next), Some(seconds(2)), "the listen waits in the play that took the output over");
    assert!(api.now.playing, "and none of it stopped the window");
}

#[test]
fn two_moves_in_a_row_are_one_listen() {
    let (a, b, c, at) = (31, 32, 33, 1_000_000_031);
    let path = "/music/moved-twice.flac";
    let mut api = playing(a, path, at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    relaunch(&mut api, Relaunch::Output, b);
    // Moved again before anything of the first move was heard of.
    relaunch(&mut api, Relaunch::Output, c);
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(3) });
    assert_eq!(waiting(&mut api, b), Some(seconds(3)), "handed to the play that took the output");
    say(&mut api, b, PlayerEvent::Stopped { frames: 0 });
    assert_eq!(waiting(&mut api, c), Some(seconds(3)), "which never started and hands it on");
    start(&mut api, c, path);
    say(&mut api, c, PlayerEvent::Progress { frames: seconds(2), played: seconds(2) });
    say(&mut api, c, closed(seconds(2), How::Completed));
    say(&mut api, c, PlayerEvent::Finished { frames: seconds(2) });
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 0), "one listen, played to its end: {logged:?}");
    assert_eq!(logged.listened_ms, 5_000, "what was heard on both outputs");
}

#[test]
fn two_moves_with_the_first_ending_read_in_between_are_one_listen() {
    let (a, b, c, at) = (41, 42, 43, 1_000_000_041);
    let path = "/music/moved-twice-slowly.flac";
    let mut api = playing(a, path, at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    relaunch(&mut api, Relaunch::Output, b);
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(3) });
    relaunch(&mut api, Relaunch::Output, c);
    say(&mut api, b, PlayerEvent::Stopped { frames: 0 });
    start(&mut api, c, path);
    say(&mut api, c, PlayerEvent::Progress { frames: seconds(2), played: seconds(2) });
    say(&mut api, c, closed(seconds(2), How::Completed));
    say(&mut api, c, PlayerEvent::Finished { frames: seconds(2) });
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 0), "one listen, played to its end: {logged:?}");
    assert_eq!(logged.listened_ms, 5_000);
}

#[test]
fn a_move_followed_by_another_track_leaves_the_first_as_cut_short() {
    let (a, b, c, at) = (51, 52, 53, 1_000_000_051);
    let mut api = playing(a, "/music/moved-then-left.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    relaunch(&mut api, Relaunch::Output, b);
    // The listener picks another track before the move started playing.
    relaunch(&mut api, Relaunch::Track, c);
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(3) });
    say(&mut api, b, PlayerEvent::Stopped { frames: 0 });
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "left by choice: {logged:?}");
    assert_eq!(logged.listened_ms, 3_000);
    assert_eq!(waiting(&mut api, c), None, "nothing is left for the new track to pick up");
}

#[test]
fn a_closed_track_is_written_at_once_with_what_left_the_device() {
    let (a, at) = (61, 1_000_000_061);
    let mut api = playing(a, "/music/closed.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    // The last progress read was short of what the device went on to play.
    say(&mut api, a, closed(seconds(5), How::Completed));
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 0), "written as it is closed, played through: {logged:?}");
    assert_eq!(logged.listened_ms, 5_000, "with the device's count");
    assert!(!api.plays.listening());
}

#[test]
fn a_track_closed_as_broken_is_cut_short_whatever_its_play_says_after() {
    let (a, at) = (71, 1_000_000_071);
    let mut api = playing(a, "/music/closed-broken.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    say(&mut api, a, closed(seconds(3), How::Broken));
    say(&mut api, a, PlayerEvent::Finished { frames: seconds(3) });
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "cut short, though the play ran to its end: {logged:?}");
}

#[test]
fn the_close_of_another_track_or_of_another_play_leaves_the_listen_open() {
    let (a, other, at) = (81, 82, 1_000_000_081);
    let mut api = playing(a, "/music/closed-other.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    say(&mut api, a, PlayerEvent::Closed { attempt: 2, index: 1, heard: seconds(9), how: How::Failed, processed: false });
    say(&mut api, other, closed(seconds(9), How::Failed));
    let listen = api.plays.get(a).and_then(|play| play.ledger.newest()).expect("still open");
    assert_eq!(listen.played_frames, seconds(3));
    assert_eq!(logged(&mut api, at).events, 0);
}

#[test]
fn a_track_stopped_for_a_move_is_kept_with_what_left_the_device() {
    let (a, b, at) = (91, 92, 1_000_000_091);
    let mut api = playing(a, "/music/closed-moved.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    relaunch(&mut api, Relaunch::Output, b);
    // Three seconds were handed to the device; the move threw one away.
    say(&mut api, a, closed(seconds(2), How::Stopped));
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(3) });
    assert_eq!(waiting(&mut api, b), Some(seconds(2)), "what was heard, not what was handed over, waits to be picked up");
    assert!(api.plays.get(a).is_none(), "and the old play is settled");
}

#[test]
fn a_track_stopped_by_the_listener_is_cut_short_as_it_is_closed() {
    let (a, at) = (101, 1_000_000_101);
    let mut api = playing(a, "/music/closed-stopped.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    say(&mut api, a, closed(seconds(2), How::Stopped));
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(3) });
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "{logged:?}");
    assert_eq!(logged.listened_ms, 2_000);
    assert!(!api.now.playing);
}

#[test]
fn what_a_play_says_after_nothing_was_left_to_play_does_not_reach_the_window() {
    let (a, at) = (111, 1_000_000_111);
    let mut api = playing(a, "/music/ran-out.flac", at);
    // Another queue was asked for and nothing of it could be played.
    api.end_unplayable(0);
    assert!(!api.now.playing);
    // What the old play had said before it was told to stop is read now.
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(5), played: seconds(5) });
    assert_eq!(api.now.frames, 0, "the window shows a queue that ran out, not where the old play was");
    say(&mut api, a, closed(seconds(5), How::Stopped));
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(5) });
    assert!(!api.now.playing);
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "its listen is its own all the same, cut short: {logged:?}");
}

#[test]
fn a_listen_moved_to_an_output_where_its_track_did_not_start_is_cut_short() {
    let (a, b, at) = (121, 122, 1_000_000_121);
    let mut api = playing(a, "/music/moved-and-lost.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    relaunch(&mut api, Relaunch::Output, b);
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(3) });
    // The track would not open on the new output and the queue went on:
    // what starts there is another track.
    start(&mut api, b, "/music/the-next-one.flac");
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "it never went on: {logged:?}");
    assert_eq!(logged.listened_ms, 3_000);
}

#[test]
fn a_track_of_a_disc_cut_by_a_bad_sector_says_so_and_the_disc_plays_on() {
    let (a, at) = (131, 1_000_000_131);
    let mut api = playing(a, "/music/disc-track.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    say(&mut api, a, PlayerEvent::Notice { attempt: 1, message: "a sector would not read".into() });
    assert!(api.now.playing, "the disc goes on: the window does not blink to stopped");
    assert_eq!(api.now.error, "a sector would not read");
    say(&mut api, a, closed(seconds(3), How::Completed));
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "the cut track is a listen cut short: {logged:?}");
}

#[test]
fn a_track_that_started_in_a_replaced_play_is_a_listen_of_that_play() {
    let (a, b, at) = (141, 142, 1_000_000_141);
    let mut api = playing(a, "/music/first-of-the-old.flac", at);
    relaunch(&mut api, Relaunch::Track, b);
    open(&mut api, b, "/music/first-of-the-new.flac", at + 100);
    // Read after the new play went out: the old one's track ended and its
    // next one started, was heard for a second and was cut by the new play.
    say(&mut api, a, closed(seconds(4), How::Completed));
    let first = logged(&mut api, at);
    assert_eq!((first.events, first.skips), (1, 0), "the track that ended played through: {first:?}");
    // The second one starts now: its listen is filed under this moment.
    let recent = ListenFilter { from: Some(crate::now_unix() - 1), ..Default::default() };
    let before = api.listening_summary(&recent).unwrap();
    start(&mut api, a, "/music/second-of-the-old.flac");
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(1), played: seconds(1) });
    say(&mut api, a, PlayerEvent::Closed { attempt: 1, index: 1, heard: seconds(1), how: How::Stopped, processed: false });
    say(&mut api, a, PlayerEvent::Stopped { frames: seconds(1) });
    let after = api.listening_summary(&recent).unwrap();
    assert_eq!((after.events - before.events, after.skips - before.skips), (1, 1), "the one cut off by the new play is the old play's too, cut short: {after:?}");
    let new = api.plays.get(b).and_then(|play| play.ledger.newest()).expect("the new play's listen is untouched");
    assert_eq!(new.played_frames, 0);
    assert!(api.now.playing, "and the window still shows the new play");
}

#[test]
fn a_failure_of_a_replaced_play_is_not_said_of_the_one_that_replaced_it() {
    let (a, b, at) = (151, 152, 1_000_000_151);
    let mut api = playing(a, "/music/failed-behind.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(2), played: seconds(2) });
    relaunch(&mut api, Relaunch::Track, b);
    say(&mut api, a, closed(seconds(2), How::Failed));
    say(&mut api, a, PlayerEvent::Failed { message: "the device failed".into() });
    assert!(api.now.playing && api.now.error.is_empty(), "the window is the new play's: {:?}", api.now.error);
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "{logged:?}");
}

#[test]
fn a_queue_replaced_under_a_play_takes_the_play_off_the_window_at_once() {
    let (a, at) = (161, 1_000_000_161);
    let mut api = playing(a, "/music/rows-replaced.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(2), played: seconds(2) });
    assert_eq!(api.now.frames, seconds(2));
    // Other rows take the queue's place, and the launch that should follow
    // is refused or has not gone out yet.
    api.replace_queue(vec!["/music/another-queue.flac".into()]);
    assert!(!api.now.playing, "nothing plays until a launch says so");
    // What the old play said before it was told to stop is read now: every
    // position it names is another row's.
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(5), played: seconds(5) });
    assert_eq!(api.now.frames, seconds(2), "the window does not follow it");
    say(&mut api, a, closed(seconds(5), How::Failed));
    say(&mut api, a, PlayerEvent::Failed { message: "the device failed".into() });
    assert!(api.now.error.is_empty(), "nor is its failure said of the new queue: {}", api.now.error);
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 1), "its listen is written all the same: {logged:?}");
}

/// A WAV of that many seconds of silence.
fn silence(path: &Path, seconds: u32) {
    let data = 44_100 * 4 * seconds;
    let mut wave = b"RIFF".to_vec();
    wave.extend((36 + data).to_le_bytes());
    wave.extend(b"WAVEfmt ");
    wave.extend(16u32.to_le_bytes());
    wave.extend(1u16.to_le_bytes());
    wave.extend(2u16.to_le_bytes());
    wave.extend(44_100u32.to_le_bytes());
    wave.extend(176_400u32.to_le_bytes());
    wave.extend(4u16.to_le_bytes());
    wave.extend(16u16.to_le_bytes());
    wave.extend(b"data");
    wave.extend(data.to_le_bytes());
    wave.resize(wave.len() + data as usize, 0);
    std::fs::write(path, wave).unwrap();
}

#[test]
fn a_purge_reads_the_last_of_the_play_it_ends() {
    std::env::set_var("CHILPA_CAPTURE_REALTIME", "1");
    let folder = tempfile::tempdir().unwrap();
    let (kept, gone) = (folder.path().join("kept.wav"), folder.path().join("gone.wav"));
    silence(&kept, 10);
    silence(&gone, 10);
    let (kept, gone) = (kept.display().to_string(), gone.display().to_string());
    let mut api = facade();
    api.use_output("file:capture", false);
    api.play_tracks(&[kept, gone.clone()], "file:capture", false);
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while api.poll().seconds < 0.3 && std::time::Instant::now() < limit {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(api.now.seconds >= 0.3, "the first track plays");
    let recent = ListenFilter { from: Some(crate::now_unix() - 10), ..Default::default() };
    let before = api.listening_summary(&recent).unwrap();
    // The second track's source is removed: the queue is rebuilt without it
    // and the player made again. The play that was cut says so before it goes.
    api.purge_queue(|path| path == gone);
    let after = api.listening_summary(&recent).unwrap();
    assert_eq!((after.events - before.events, after.skips - before.skips), (1, 1), "the stretch that was cut is a listen cut short, written as the purge returns: {after:?}");
    assert!(api.plays.current().is_some(), "and the track that stayed plays on as a play of its own");
    api.stop();
    std::env::remove_var("CHILPA_CAPTURE_REALTIME");
}

/// Leaves the player as a hand-over to a renderer does, with `last` being
/// what the player had said and nobody had read, and a renderer that never
/// takes the track: what was carried to it is written as it was left.
fn abandon(api: &mut Chilpa, last: Vec<(u64, PlayerEvent)>) {
    hand_to_a_receiver(api, last);
    api.end_cast_listens();
}

/// Leaves the player as a hand-over to a renderer does.
fn hand_to_a_receiver(api: &mut Chilpa, last: Vec<(u64, PlayerEvent)>) {
    api.plays.retire(Fate::Abandoned);
    api.leave_plays(last);
    assert!(api.plays.is_empty(), "every play is settled as the player leaves");
}

fn broke(play_path: &str) -> PlayerEvent {
    PlayerEvent::Skipped { attempt: 1, index: 0, path: PathBuf::from(play_path), message: "it broke".into() }
}

#[test]
fn a_track_playing_as_its_player_leaves_is_a_transfer_with_or_without_its_close() {
    // The stop's close arrives after the cut: the last progress stands.
    let (a, at) = (171, 1_000_000_171);
    let mut api = playing(a, "/music/handed-over.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    abandon(&mut api, Vec::new());
    let late = logged(&mut api, at);
    assert_eq!((late.events, late.skips, late.listened_ms), (1, 0, 3_000), "{late:?}");
    // The close is read in the cut: the device's count stands.
    let (b, at) = (172, 1_000_000_172);
    let mut api = playing(b, "/music/handed-over-closed.flac", at);
    say(&mut api, b, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    abandon(&mut api, vec![(b, closed(seconds(2), How::Stopped)), (b, PlayerEvent::Stopped { frames: seconds(3) })]);
    let read = logged(&mut api, at);
    assert_eq!((read.events, read.skips, read.listened_ms), (1, 0, 2_000), "{read:?}");
}

#[test]
fn a_track_known_to_have_broken_before_its_player_leaves_is_cut_short_either_way() {
    for (play, at, close_in_the_cut) in [(181, 1_000_000_181, true), (182, 1_000_000_182, false)] {
        let path = "/music/broke-then-handed-over.flac";
        let mut api = playing(play, path, at);
        say(&mut api, play, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
        // The last track broke and said so; its last audio is still playing
        // out when the player is handed over, which cancels it.
        say(&mut api, play, broke(path));
        let last = if close_in_the_cut { vec![(play, closed(seconds(3), How::Broken))] } else { Vec::new() };
        abandon(&mut api, last);
        let logged = logged(&mut api, at);
        assert_eq!((logged.events, logged.skips), (1, 1), "close read in the cut: {close_in_the_cut}: {logged:?}");
    }
}

#[test]
fn what_a_player_says_after_it_left_is_lost_and_the_listen_is_a_transfer() {
    // The track breaks, or the device fails, in the moment after the cut.
    let (a, at) = (191, 1_000_000_191);
    let mut api = playing(a, "/music/broke-after-the-cut.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    abandon(&mut api, Vec::new());
    say(&mut api, a, closed(seconds(3), How::Failed));
    say(&mut api, a, PlayerEvent::Failed { message: "the device failed".into() });
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 0), "the declared loss: {logged:?}");
    assert!(api.now.error.is_empty(), "and nothing of it reaches the window");
}

#[test]
fn a_failure_or_a_stop_read_before_the_player_leaves_is_written_as_without_leaving() {
    let (a, at) = (201, 1_000_000_201);
    let mut api = playing(a, "/music/failed-then-handed-over.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    say(&mut api, a, closed(seconds(3), How::Failed));
    abandon(&mut api, vec![(a, PlayerEvent::Failed { message: "the device failed".into() })]);
    let failed = logged(&mut api, at);
    assert_eq!((failed.events, failed.skips), (1, 1), "{failed:?}");
    // Stopped by the listener, and its ending not read yet, when the player leaves.
    let (b, at) = (202, 1_000_000_202);
    let mut api = playing(b, "/music/stopped-then-handed-over.flac", at);
    say(&mut api, b, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    api.stop();
    abandon(&mut api, Vec::new());
    let stopped = logged(&mut api, at);
    assert_eq!((stopped.events, stopped.skips), (1, 1), "a stop asked for before is a stop: {stopped:?}");
}

#[test]
fn a_listen_on_its_way_to_another_output_as_the_player_leaves_is_a_transfer() {
    let (a, b, at) = (211, 212, 1_000_000_211);
    let mut api = playing(a, "/music/moving-then-handed-over.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(3), played: seconds(3) });
    relaunch(&mut api, Relaunch::Output, b);
    abandon(&mut api, Vec::new());
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips, logged.listened_ms), (1, 0, 3_000), "{logged:?}");
}

#[test]
fn a_track_handed_to_a_receiver_is_one_listen_with_the_time_heard_on_both_sides() {
    let (a, at) = (231, 1_000_000_231);
    let path = "/music/handed-to-a-receiver.flac";
    let mut api = playing(a, path, at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(60), played: seconds(60) });
    hand_to_a_receiver(&mut api, Vec::new());
    assert_eq!(logged(&mut api, at).events, 0, "nothing is written as the track moves");
    // The receiver takes the same track and plays two minutes of it, to its end.
    api.queue = vec![path.into()];
    api.cast_hand_over(0, 60.0);
    api.open_cast_listen();
    api.cast_heard(120_000, None);
    api.close_cast_listen(true);
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips, logged.listened_ms), (1, 0, 180_000), "one listen, heard here and there: {logged:?}");
}

#[test]
fn a_listen_handed_to_a_receiver_that_takes_another_track_is_written_as_a_transfer() {
    let (a, at) = (241, 1_000_000_241);
    let mut api = playing(a, "/music/handed-but-not-taken.flac", at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(60), played: seconds(60) });
    hand_to_a_receiver(&mut api, Vec::new());
    // The window was on another track by then, and that one goes.
    api.queue = vec!["/music/handed-but-not-taken.flac".into(), "/music/taken-instead.flac".into()];
    api.cast_hand_over(1, 0.0);
    api.open_cast_listen();
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips, logged.listened_ms), (1, 0, 60_000), "{logged:?}");
}

#[test]
fn a_track_moved_from_one_receiver_to_another_is_one_listen_not_cut_short() {
    let at = 1_000_000_251;
    let path = "/music/receiver-to-receiver.flac";
    let mut api = facade();
    api.queue = vec![path.into()];
    api.cast_load(0, 0.0, false);
    api.open_cast_listen();
    api.cast_listen_mut().unwrap().started_at = at;
    api.cast_heard(30_000, None);
    // Another receiver is chosen with the track playing, and takes it.
    api.carry_cast_listen();
    api.cast_hand_over(0, 30.0);
    api.open_cast_listen();
    api.cast_heard(20_000, None);
    assert_eq!(logged(&mut api, at).events, 0, "nothing is written as the track moves");
    // Next, with the track playing there.
    api.close_cast_listen(true);
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips, logged.listened_ms), (1, 0, 50_000), "{logged:?}");
}

#[test]
fn a_listen_carried_to_a_receiver_is_picked_up_only_by_the_load_that_took_it_there() {
    let (a, at) = (261, 1_000_000_261);
    let path = "/music/handed-then-played-again.flac";
    let mut api = playing(a, path, at);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(60), played: seconds(60) });
    hand_to_a_receiver(&mut api, Vec::new());
    api.queue = vec![path.into(), "/music/the-next-one.flac".into()];
    api.cast_hand_over(0, 60.0);
    // Next and Previous before the receiver took it: the track starts over.
    api.cast_load(1, 0.0, false);
    api.cast_load(0, 0.0, false);
    api.open_cast_listen();
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips, logged.listened_ms), (1, 0, 60_000), "the carried listen is written as it was left: {logged:?}");
    api.cast_heard(5_000, None);
    let again = api.cast_listen_mut().unwrap();
    assert_ne!(again.started_at, at, "the track played again is a listen of its own");
    assert_eq!(again.heard_ms(), 5_000, "with only what was heard of it");
}

#[test]
fn a_length_the_receiver_still_says_of_the_track_before_does_not_count_a_handed_listen() {
    let (a, at) = (271, 1_000_000_271);
    let path = "/music/handed-with-no-length.flac";
    let mut api = playing(a, path, at);
    // Its length was not known here, and its server counts it at 90%.
    let here = api.plays.get_mut(a).unwrap().ledger.listen_mut(1).unwrap();
    here.duration_ms = 0;
    here.server_mark = Some(90);
    say(&mut api, a, PlayerEvent::Progress { frames: seconds(200), played: seconds(200) });
    hand_to_a_receiver(&mut api, Vec::new());
    api.queue = vec![path.into()];
    api.cast_hand_over(0, 200.0);
    api.open_cast_listen();
    // The first status after the load: nothing of it played yet, and the
    // length of the minute-long track the receiver played before.
    api.cast_heard(0, Some(60.0));
    let there = api.cast_listen_mut().unwrap();
    assert_eq!(there.duration_ms, 0, "a length the receiver may still have from before is not taken");
    assert!(!there.scrobbled, "nothing is scrobbled by it");
    assert!(!there.server_counted, "nor counted on its server");
    // Playing this track, the receiver says its own length twice.
    api.cast_heard(1_000, Some(600.0));
    api.cast_heard(2_000, Some(600.0));
    assert_eq!(api.cast_listen_mut().unwrap().duration_ms, 600_000, "and that one is taken");
}

/// A facade whose receiver has played `heard_ms` of the five-minute `path`,
/// heard from `started_at`.
fn cast_playing(path: &str, started_at: i64, heard_ms: u64) -> Chilpa {
    let mut api = facade();
    api.queue = vec![path.into(), "/music/the-one-after.flac".into()];
    api.cast_load(0, 0.0, false);
    api.open_cast_listen();
    let there = api.cast_listen_mut().unwrap();
    there.started_at = started_at;
    there.duration_ms = 300_000;
    api.cast_heard(heard_ms, None);
    api
}

#[test]
fn a_track_left_on_a_receiver_and_resumed_here_from_its_place_is_one_listen() {
    let (b, at) = (281, 1_000_000_281);
    let path = "/music/receiver-then-here.flac";
    let mut api = cast_playing(path, at, 100_000);
    // This computer is chosen with the track playing on the receiver.
    api.cast_disconnect();
    assert_eq!(logged(&mut api, at).events, 0, "the listen waits for the track to go on here");
    // Play resumes it here from where the receiver was.
    relaunch(&mut api, Relaunch::Track, b);
    api.listen_back_from_receiver(0, Some(std::time::Duration::from_secs(100)));
    start(&mut api, b, path);
    assert_eq!(logged(&mut api, at).events, 0, "picked up, not written");
    say(&mut api, b, PlayerEvent::Progress { frames: seconds(160), played: seconds(60) });
    let here = api.plays.get(b).unwrap().ledger.newest().unwrap();
    assert_eq!(here.started_at, at, "the listen that started on the receiver");
    assert!(here.scrobbled, "half of it heard, there and here, counts: neither half alone did");
    say(&mut api, b, closed(seconds(200), How::Completed));
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips, logged.listened_ms), (1, 0, 300_000), "one listen, heard there and here: {logged:?}");
}

#[test]
fn a_track_left_on_a_receiver_is_written_as_left_unless_this_computer_resumes_it() {
    let path = "/music/left-on-the-receiver.flac";
    // Played here from its start: a listen of its own.
    let (b, at) = (291, 1_000_000_291);
    let mut api = cast_playing(path, at, 100_000);
    api.cast_disconnect();
    assert_eq!(logged(&mut api, at).events, 0, "nothing is written as the receiver is let go of");
    relaunch(&mut api, Relaunch::Track, b);
    api.listen_back_from_receiver(0, None);
    let left = logged(&mut api, at);
    assert_eq!((left.events, left.skips, left.listened_ms), (1, 1, 100_000), "played again from its start: {left:?}");
    // Another track played here.
    let (c, at) = (292, 1_000_000_292);
    let mut api = cast_playing(path, at, 100_000);
    api.cast_disconnect();
    relaunch(&mut api, Relaunch::Track, c);
    api.listen_back_from_receiver(1, Some(std::time::Duration::from_secs(100)));
    let other = logged(&mut api, at);
    assert_eq!((other.events, other.skips, other.listened_ms), (1, 1, 100_000), "another track: {other:?}");
    // Stopped before anything played here.
    let at = 1_000_000_293;
    let mut api = cast_playing(path, at, 100_000);
    api.cast_disconnect();
    api.stop();
    let stopped = logged(&mut api, at);
    assert_eq!((stopped.events, stopped.skips, stopped.listened_ms), (1, 1, 100_000), "stopped: {stopped:?}");
}

#[test]
fn a_track_left_on_a_receiver_that_never_said_its_length_takes_the_one_known_here() {
    let (b, at) = (301, 1_000_000_301);
    let path = "/music/no-length-on-the-receiver.flac";
    let mut api = cast_playing(path, at, 100_000);
    api.cast_listen_mut().unwrap().duration_ms = 0;
    api.cast_disconnect();
    relaunch(&mut api, Relaunch::Track, b);
    api.listen_back_from_receiver(0, Some(std::time::Duration::from_secs(100)));
    start(&mut api, b, path);
    let here = api.plays.get(b).and_then(|play| play.ledger.newest()).unwrap();
    assert_eq!((here.started_at, here.duration_ms), (at, 600_000), "the listen from the receiver, as long as the decoder here says");
}

#[test]
fn a_receiver_lost_on_its_own_has_its_listen_written_once_nothing_here_went_on_with_it() {
    let path = "/music/receiver-gone-to-standby.flac";
    // Gone to standby, its status fails until its worker says it failed
    // and is gone; a track it refused says only that it failed; a session
    // that ended says only that it is gone.
    for (at, failed, gone) in [(1_000_000_321, Some("no answer"), true), (1_000_000_322, Some("refused"), false), (1_000_000_323, None, true)] {
        let mut api = cast_playing(path, at, 100_000);
        api.cast_receiver_lost(failed, gone);
        assert_eq!(logged(&mut api, at).events, 0, "it waits a moment for this computer: {failed:?} {gone}");
        let now = std::time::Instant::now();
        api.settle_left_cast_listen(now + crate::casting::LEFT_FOR / 2);
        assert_eq!(logged(&mut api, at).events, 0, "still waiting: {failed:?} {gone}");
        api.settle_left_cast_listen(now + crate::casting::LEFT_FOR + std::time::Duration::from_secs(1));
        let written = logged(&mut api, at);
        assert_eq!((written.events, written.skips, written.listened_ms), (1, 1, 100_000), "written as it was left once the wait is over: {written:?}");
        // Played here after that, the track is a listen of its own.
        let b = at as u64;
        relaunch(&mut api, Relaunch::Track, b);
        api.listen_back_from_receiver(0, Some(std::time::Duration::from_secs(100)));
        start(&mut api, b, path);
        assert_ne!(api.plays.get(b).and_then(|play| play.ledger.newest()).unwrap().started_at, at, "not dated to the receiver's start");
        assert_eq!(logged(&mut api, at).events, 1, "and the one written stands alone");
    }
}

#[test]
fn a_track_left_on_a_lost_receiver_and_played_here_from_its_place_goes_on_as_one_listen() {
    let folder = tempfile::tempdir().unwrap();
    let track = folder.path().join("lost-receiver.wav");
    silence(&track, 4);
    let path = track.display().to_string();
    let at = 1_000_000_331;
    let mut api = facade();
    api.use_output("file:capture", false);
    api.queue = vec![path.clone()];
    api.cast_load(0, 0.0, false);
    api.open_cast_listen();
    let there = api.cast_listen_mut().unwrap();
    there.started_at = at;
    there.duration_ms = 300_000;
    api.cast_heard(100_000, None);
    // Gone to standby.
    api.cast_receiver_lost(Some("no answer"), true);
    // Play here from where it was, inside the wait: the queue's own launch.
    api.spawn_from(0, "file:capture", false, Some(std::time::Duration::from_secs(1)), Relaunch::Track);
    let play = api.plays.current().expect("a play went out").id;
    let waiting = api.plays.get_mut(play).and_then(|play| play.ledger.waiting_mut()).map(|listen| listen.started_at);
    assert_eq!(waiting, Some(at), "the listen from the receiver waits for its track to start here");
    api.settle_left_cast_listen(std::time::Instant::now() + crate::casting::LEFT_FOR * 2);
    assert_eq!(logged(&mut api, at).events, 0, "taken over: the end of the wait writes nothing");
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while (api.poll().playing || !api.plays.is_empty()) && std::time::Instant::now() < limit {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let logged = logged(&mut api, at);
    assert_eq!((logged.events, logged.skips), (1, 0), "one listen, played there and here to its end: {logged:?}");
    assert!(logged.listened_ms > 100_000, "with what was heard here too: {logged:?}");
}

#[test]
fn a_track_whose_move_to_another_receiver_fails_is_one_listen_when_it_goes_on_here() {
    let path = "/music/second-receiver-failed.flac";
    // The second receiver never connects, or connects and refuses the track.
    for (b, at, gone) in [(341, 1_000_000_341, true), (342, 1_000_000_342, false)] {
        let mut api = cast_playing(path, at, 100_000);
        // Another receiver is chosen with the track playing on the first.
        api.carry_cast_listen();
        api.cast_hand_over(0, 100.0);
        api.cast_receiver_lost(Some("no answer"), gone);
        if !gone {
            // This computer is chosen instead.
            api.cast_disconnect();
        }
        assert_eq!(logged(&mut api, at).events, 0, "the listen waits for this computer: gone {gone}");
        // Play resumes it here from where it was.
        relaunch(&mut api, Relaunch::Track, b);
        api.listen_back_from_receiver(0, Some(std::time::Duration::from_secs(100)));
        start(&mut api, b, path);
        say(&mut api, b, closed(seconds(200), How::Completed));
        let logged = logged(&mut api, at);
        assert_eq!((logged.events, logged.skips, logged.listened_ms), (1, 0, 300_000), "one listen, on the first receiver and here: {logged:?}");
    }
}

/// What a server says of its tracks: their length, and nowhere to fetch
/// them from. It counts how often it is asked.
struct Lengths(u64, std::sync::atomic::AtomicUsize);
impl chilpa_core::remote::RemoteOpener for Lengths {
    fn locate(&self, _: &chilpa_models::RemoteEntry) -> Result<chilpa_core::remote::Located, String> {
        Err("not in this test".into())
    }
    fn describe(&self, _: &chilpa_models::RemoteEntry) -> chilpa_core::remote::Described {
        self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        chilpa_core::remote::Described { duration: std::time::Duration::from_millis(self.0), ..Default::default() }
    }
}

#[test]
fn a_stream_its_decoder_cannot_count_is_as_long_as_its_source_says() {
    use chilpa_core::remote::RemoteOpener as _;
    let a = 311;
    let mut api = facade();
    let lengths = std::sync::Arc::new(Lengths(245_000, Default::default()));
    let servers: std::sync::Arc<dyn chilpa_core::remote::RemoteOpener> = lengths.clone();
    let openers = std::sync::Arc::new(crate::source_opener::Openers::new(Some(servers), None, api.catalog.clone(), api.unavailable.reports()));
    api.sources.openers = Some(openers.clone());
    let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("example-server", "7"), "track-1");
    let address = entry.to_entry();
    // The player opens it and, as it starts, asks what it is.
    let _ = openers.locate(&entry);
    let _ = openers.describe(&entry);
    api.launched(a, 0, Relaunch::Track);
    let tags = chilpa_tags::Tags { title: Some("Song".into()), artists: vec!["Someone".into()], ..Default::default() };
    let face = api.face_of(a, Path::new(&address), Some(&tags), None);
    // The decoder gave no frame count.
    api.listen_started(a, 1, Path::new(&address), Some(&tags), &face, RATE, None, false, None, false);
    let listen = api.plays.get(a).and_then(|play| play.ledger.newest()).unwrap();
    assert_eq!(listen.duration_ms, 245_000, "the length its server described");
    assert_eq!(listen.listen.as_ref().map(|listen| listen.duration_ms), Some(245_000), "and so does what the services are sent");
    assert_eq!(lengths.1.load(std::sync::atomic::Ordering::SeqCst), 1, "the window asked the opener nothing: the player had");
    // A file's own count stands.
    let b = 312;
    api.launched(b, 0, Relaunch::Track);
    start(&mut api, b, "/music/counted.flac");
    assert_eq!(api.plays.get(b).and_then(|play| play.ledger.newest()).unwrap().duration_ms, 600_000);
}

/// The player is taken out of the facade in one place.
#[test]
fn nothing_else_empties_the_player() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut pending = vec![root.clone()];
    let mut found = Vec::new();
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let name = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name.ends_with("/tests.rs") || name == "plays.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap_or_default();
            if ["self.player.take()", "self.player = None", "mem::take(&mut self.player)"].iter().any(|taken| code.contains(taken)) {
                found.push(name);
            }
        }
    }
    assert!(found.is_empty(), "the player is emptied outside plays.rs: {found:?}");
}

#[test]
fn a_track_that_starts_behind_the_window_is_named_by_the_card_of_its_own_play() {
    let (a, b) = (221, 222);
    let mut api = facade();
    let address = "https://radio.example/a";
    let card = |title: &str, album: &str| crate::search::Hit { title: title.into(), artist: "Card artist".into(), album: album.into(), ..Default::default() };
    api.search.playing = Some((address.into(), card("Card of the first", "Its album")));
    api.launched(a, 0, Relaunch::Track);
    // The listener picks something else: the card in front is another one.
    api.search.playing = Some(("https://radio.example/b".into(), card("Card of the second", "Another album")));
    api.launched(b, 0, Relaunch::Track);
    // The first play's track had started before it was replaced; it is read now.
    let tags = chilpa_tags::Tags {
        title: Some("Tagged title".into()), artists: vec!["Tagged artist".into()], album: Some("Tagged album".into()),
        ..Default::default()
    };
    let face = api.face_of(a, Path::new(address), Some(&tags), None);
    api.listen_started(a, 1, Path::new(address), Some(&tags), &face, RATE, Some(16), false, None, false);
    let listen = api.plays.get(a).and_then(|play| play.ledger.newest()).and_then(|listen| listen.listen.clone()).expect("a listen the services can be told of");
    let at = 1_810_000_221;
    api.plays.get_mut(a).unwrap().ledger.listen_mut(1).unwrap().started_at = at;
    say(&mut api, a, closed(seconds(3), How::Stopped));
    let history = history_names(&mut api, at);
    assert_eq!((listen.track.as_str(), listen.artist.as_str(), listen.release.as_str()), ("Card of the first", "Card artist", "Its album"));
    assert_eq!(history, ["Card of the first", "Card artist", "Its album"], "the retired play persists the same identity");
}

#[test]
fn a_close_that_crosses_the_scrobble_threshold_is_counted_before_parking() {
    let mut api = playing(801, "/carried.wav", 1_810_000_801);
    say(&mut api, 801, PlayerEvent::Progress { frames: seconds(239), played: seconds(239) });
    assert!(!api.plays.get(801).unwrap().ledger.newest().unwrap().scrobbled);
    relaunch(&mut api, Relaunch::Output, 802);
    say(&mut api, 801, closed(seconds(240), How::Stopped));
    let parked = api.plays.get_mut(801).unwrap().ledger.waiting_mut().unwrap();
    assert_eq!(parked.heard_ms(), 240_000);
    assert!(parked.scrobbled, "the final count must scrobble before any successor event arrives");
    say(&mut api, 801, PlayerEvent::Stopped { frames: seconds(240) });
    assert!(api.plays.get_mut(802).unwrap().ledger.waiting_mut().unwrap().scrobbled);
    start(&mut api, 802, "/carried.wav");
    assert!(api.plays.get(802).unwrap().ledger.newest().unwrap().scrobbled, "resuming must retain the once-only marker");
}

fn history_names(api: &mut Chilpa, started_at: i64) -> Vec<String> {
    use crate::listening::{ListenDimension, ListenOrder};
    let filter = ListenFilter { from: Some(started_at), until: Some(started_at + 1), ..Default::default() };
    [ListenDimension::Track, ListenDimension::Artist, ListenDimension::Album].into_iter().map(|dimension| {
        let buckets = api.listening_buckets(&filter, dimension, ListenOrder::Key, 10).unwrap();
        assert_eq!(buckets.len(), 1, "one persisted listen per dimension: {buckets:?}");
        buckets[0].label.clone()
    }).collect()
}

#[test]
fn a_url_without_a_station_name_logs_the_identity_shown_in_the_window() {
    use chilpa_core::output_evidence::{Delivery, Route, SampleFormat, StreamFormat};
    let mut api = facade();
    let path = "https://radio.example/unnamed";
    api.search.playing = Some((path.into(), crate::search::Hit {
        title: "Named by its card".into(), artist: "Card artist".into(), album: "Card album".into(), ..Default::default()
    }));
    api.launched(811, 0, Relaunch::Track);
    let opened = StreamFormat::new(SampleFormat::S16, RATE, 2);
    let tags = chilpa_tags::Tags { title: Some(path.into()), album: Some("Radio".into()), ..Default::default() };
    say(&mut api, 811, PlayerEvent::Started {
        path: path.into(), opened,
        route: Route { revision: 1, device: "file:capture".into(), delivery: Delivery { requested: opened, opened, transforms: Vec::new() },
            planned_processing: Vec::new(), exclusive_requested: false, observation: Default::default() },
        channels: 2, bits: Some(16), bit_perfect: false, total_frames: None, tags: Some(tags), artwork: None,
        attempt: 1, index: 0, queue_len: 1, dsd_multiple: None, dsd_passthrough: false,
    });
    let visible = [api.now.title.clone(), api.now.artist.clone(), api.now.album.clone()];
    assert_eq!(visible, ["Named by its card", "Card artist", "Card album"]);
    let at = 1_810_000_811;
    let listen = api.plays.get_mut(811).unwrap().ledger.listen_mut(1).unwrap();
    listen.started_at = at;
    let scrobble = listen.listen.clone();
    say(&mut api, 811, closed(seconds(3), How::Completed));
    assert_eq!(history_names(&mut api, at), visible, "the saved row must not fall back to URL/Radio");
    let scrobble = scrobble.expect("a card with an artist supplies the scrobble identity without tag artists");
    assert_eq!([scrobble.track, scrobble.artist, scrobble.release], visible);
}

fn station_history(play: u64, name: Option<&str>) {
    let mut api = facade();
    let address = "https://radio.example/stream";
    let title = name.unwrap_or(address);
    let tags = chilpa_tags::Tags { title: Some(title.into()), album: Some("Radio".into()), ..Default::default() };
    api.launched(play, 0, Relaunch::Track);
    let face = api.face_of(play, Path::new(address), Some(&tags), None);
    assert_eq!([face.title.as_str(), face.artist.as_str(), face.album.as_str()], [title, "", "Radio"]);
    api.listen_started(play, 1, Path::new(address), Some(&tags), &face, RATE, Some(16), false, None, false);
    let at = 1_810_001_000 + play as i64;
    let listen = api.plays.get_mut(play).unwrap().ledger.listen_mut(1).unwrap();
    listen.started_at = at;
    assert!(listen.listen.is_none(), "a station without an artist is not a scrobble");
    assert_eq!([listen.context.title.as_str(), listen.context.artist.as_str(), listen.context.album.as_str()], [title, "", "Radio"]);
    say(&mut api, play, closed(seconds(3), How::Completed));
    let filter = ListenFilter { from: Some(at), until: Some(at + 1), ..Default::default() };
    let (rows, _) = api.library().unwrap().listening_history(&filter, "", true, 0, 10).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!([rows[0].title.as_str(), rows[0].artist.as_str(), rows[0].album.as_str()], [title, "", "Radio"]);
}

#[test]
fn a_url_with_a_station_name_keeps_that_name_in_history() {
    station_history(812, Some("The station"));
}

#[test]
fn a_url_without_a_station_name_or_card_keeps_its_current_identity() {
    station_history(813, None);
}

fn local_identity(play: u64, tags: Option<chilpa_tags::Tags>, card: Option<crate::search::Hit>, visible: [&str; 3], expected: [&str; 3]) {
    let mut api = facade();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(format!("history-{play}.wav")).display().to_string();
    let lib = api.library().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let db = lib.connection();
    db.execute("INSERT INTO albums(title, album_artist) VALUES ('Library album', 'Library artist')", []).unwrap();
    let album = db.last_insert_rowid();
    db.execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id, added_at) VALUES (?1, ?2, 'Library title', 'Library artist', ?3, 0)",
        rusqlite::params![source, path, album]).unwrap();
    api.search.playing = card.map(|card| (path.clone(), card));
    api.launched(play, 0, Relaunch::Track);
    let face = api.face_of(play, Path::new(&path), tags.as_ref(), None);
    assert_eq!([face.title.as_str(), face.artist.as_str(), face.album.as_str()], visible, "what the window shows");
    api.listen_started(play, 1, Path::new(&path), tags.as_ref(), &face, RATE, Some(16), false, None, false);
    let at = 1_810_002_000 + play as i64;
    let listen = api.plays.get_mut(play).unwrap().ledger.listen_mut(1).unwrap();
    listen.started_at = at;
    let scrobble = listen.listen.as_ref().expect("the captured identity names the scrobble");
    assert_eq!([scrobble.track.as_str(), scrobble.artist.as_str(), scrobble.release.as_str()], expected);
    assert_eq!([listen.context.title.as_str(), listen.context.artist.as_str(), listen.context.album.as_str()], expected);
    say(&mut api, play, closed(seconds(3), How::Completed));
    assert_eq!(history_names(&mut api, at), expected);
}

#[test]
fn a_file_without_tags_is_named_by_its_library_row_everywhere() {
    local_identity(814, None, None, ["Library title", "Library artist", "Library album"], ["Library title", "Library artist", "Library album"]);
}

#[test]
fn empty_face_fields_keep_the_library_snapshot_per_field() {
    let tags = chilpa_tags::Tags { title: Some("Tagged title".into()), artists: vec!["Tagged artist".into()], album: Some("Tagged album".into()), ..Default::default() };
    let card = crate::search::Hit { artist: "Card artist".into(), ..Default::default() };
    local_identity(815, Some(tags), Some(card), ["", "Card artist", ""], ["Library title", "Card artist", "Library album"]);
}

#[test]
fn the_library_row_names_a_held_file_over_its_tags() {
    // The row carries what a sidecar lays over the file, as the lists show it.
    let tags = chilpa_tags::Tags { title: Some("Tagged title".into()), artists: vec!["Tagged artist".into()], album: Some("Tagged album".into()), ..Default::default() };
    local_identity(816, Some(tags), None, ["Library title", "Library artist", "Library album"], ["Library title", "Library artist", "Library album"]);
}

#[test]
fn a_track_whose_samples_changed_after_it_started_is_logged_as_processed() {
    // Its start said untouched; its close says what reached the device.
    for (play, at, processed, logged_perfect) in [(941, 1_000_000_941, false, 1), (942, 1_000_000_942, true, 0)] {
        let mut api = playing(play, "/music/moved-volume.flac", at);
        api.plays.get_mut(play).unwrap().ledger.listen_mut(1).unwrap().bit_perfect = true;
        say(&mut api, play, PlayerEvent::Closed { attempt: 1, index: 0, heard: seconds(30), how: How::Completed, processed });
        let logged = logged(&mut api, at);
        assert_eq!(logged.events, 1, "{logged:?}");
        assert_eq!(logged.bit_perfect, logged_perfect, "processed: {processed}");
    }
}

/// Turns the DSP on once it has been handed its first block, as a listener
/// does halfway through a track.
struct DspLater {
    format: chilpa_audio::format::StreamFormat,
    dsp: std::sync::Arc<std::sync::OnceLock<chilpa_audio::dsp::Control>>,
    written: bool,
}

impl chilpa_audio::sink::AudioSink for DspLater {
    fn format(&self) -> chilpa_audio::format::StreamFormat { self.format }
    fn write(&mut self, bytes: &[u8]) -> Result<usize, chilpa_audio::sink::SinkError> {
        if !std::mem::replace(&mut self.written, true) {
            if let Some(dsp) = self.dsp.get() {
                dsp.set(Some(chilpa_audio::dsp::Preset { preamp_db: -6.0, ..Default::default() })).unwrap();
            }
        }
        Ok(bytes.len() / self.format.frame_bytes())
    }
    fn close(&mut self) -> Result<(), chilpa_audio::sink::SinkError> { Ok(()) }
}

/// A second of stereo 16-bit sound at 44.1 kHz.
fn sound(path: &Path) {
    let frames = 44_100u32;
    let data = frames * 4;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    for field in [16u32.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec(), 2u16.to_le_bytes().to_vec(),
        44_100u32.to_le_bytes().to_vec(), 176_400u32.to_le_bytes().to_vec(), 4u16.to_le_bytes().to_vec(), 16u16.to_le_bytes().to_vec()] {
        bytes.extend_from_slice(&field);
    }
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        let sample = ((i % 400) as i16 - 200) * 50;
        bytes.extend_from_slice(&sample.to_le_bytes());
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn a_track_the_dsp_reached_after_its_start_is_kept_in_the_history_as_processed() {
    // A real player, a real file and an output that takes it untouched: the
    // start says bit-perfect, and the DSP comes on after the first block.
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("dsp-later.wav");
    sound(&path);
    let mut api = facade();
    let before = api.listening_summary(&ListenFilter::default()).unwrap();
    let dsp = std::sync::Arc::new(std::sync::OnceLock::new());
    let held = dsp.clone();
    let player = chilpa_core::player::Player::spawn(
        Box::new(|_| Ok(chilpa_audio::capture::capabilities())),
        Box::new(move |_, format, _| Ok(Box::new(DspLater { format, dsp: held.clone(), written: false }) as Box<dyn chilpa_audio::sink::AudioSink + Send>)),
    );
    assert!(dsp.set(player.dsp()).is_ok());
    api.player = Some(player);
    api.launch(chilpa_core::launch::LaunchSpec { paths: vec![path.clone()], device: "file:capture".into(), ..Default::default() }, 0, Relaunch::Track);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !api.plays.is_empty() {
        assert!(std::time::Instant::now() < deadline, "the play did not settle");
        api.read_player_events();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let after = api.listening_summary(&ListenFilter::default()).unwrap();
    assert_eq!(after.events, before.events + 1, "one listen: {after:?}");
    assert_eq!(after.bit_perfect, before.bit_perfect, "the history keeps what reached the device, not what its start said");
}

#[test]
fn a_track_asked_for_is_awaited_until_it_sounds_and_a_skip_awaits_again() {
    use chilpa_core::output_evidence::{Delivery, Route, SampleFormat, StreamFormat};
    let mut api = facade();
    // Playing, as a poll reads it from the player: a restored queue says paused.
    api.now.paused = false;
    assert!(!api.awaiting_audio(), "nothing was asked for");
    api.launched(911, 0, Relaunch::Track);
    assert!(api.awaiting_audio(), "a launch waits for its first audio");
    let opened = StreamFormat::new(SampleFormat::S16, RATE, 2);
    let started = |path: &str| PlayerEvent::Started {
        path: path.into(), opened,
        route: Route { revision: 1, device: "file:capture".into(), delivery: Delivery { requested: opened, opened, transforms: Vec::new() },
            planned_processing: Vec::new(), exclusive_requested: false, observation: Default::default() },
        channels: 2, bits: Some(16), bit_perfect: false, total_frames: None, tags: None, artwork: None,
        attempt: 1, index: 0, queue_len: 2, dsd_multiple: None, dsd_passthrough: false,
    };
    say(&mut api, 911, started("/music/awaited.flac"));
    assert!(api.awaiting_audio(), "a start is not audio yet");
    say(&mut api, 911, PlayerEvent::Progress { frames: 4_410, played: 4_410 });
    assert!(!api.awaiting_audio(), "its first audio ends the wait");
    api.plays.skipped();
    assert!(api.awaiting_audio(), "a skip waits for the next track");
    say(&mut api, 911, PlayerEvent::Progress { frames: 8_820, played: 8_820 });
    assert!(api.awaiting_audio(), "audio of the track left, before the next one started, ends nothing");
    say(&mut api, 911, started("/music/next.flac"));
    say(&mut api, 911, PlayerEvent::Progress { frames: 4_410, played: 4_410 });
    assert!(!api.awaiting_audio());
    api.plays.skipped();
    relaunch(&mut api, Relaunch::Track, 912);
    say(&mut api, 911, started("/music/behind.flac"));
    assert!(api.awaiting_audio(), "a start of the play behind the window is not the one awaited");
    say(&mut api, 912, PlayerEvent::Stopped { frames: 0 });
    assert!(!api.awaiting_audio(), "a play that ended waits for nothing");
}

/// A Next asked while a track opens is taken by the player only once that
/// track started, before it sounds: the wait goes on to the track after it.
#[test]
fn a_skip_taken_after_its_track_started_awaits_the_track_after_it() {
    use chilpa_core::attempts::How;
    use chilpa_core::output_evidence::{Delivery, Route, SampleFormat, StreamFormat};
    let mut api = facade();
    api.launched(921, 0, Relaunch::Track);
    let opened = StreamFormat::new(SampleFormat::S16, RATE, 2);
    let started = |path: &str, attempt: u64| PlayerEvent::Started {
        path: path.into(), opened,
        route: Route { revision: 1, device: "file:capture".into(), delivery: Delivery { requested: opened, opened, transforms: Vec::new() },
            planned_processing: Vec::new(), exclusive_requested: false, observation: Default::default() },
        channels: 2, bits: Some(16), bit_perfect: false, total_frames: None, tags: None, artwork: None,
        attempt, index: attempt as usize - 1, queue_len: 3, dsd_multiple: None, dsd_passthrough: false,
    };
    let closed = |attempt: u64, how: How| PlayerEvent::Closed { attempt, index: attempt as usize - 1, heard: 0, how, processed: false };
    api.plays.skipped();
    say(&mut api, 921, started("/music/opening.flac", 1));
    say(&mut api, 921, PlayerEvent::Progress { frames: 0, played: 0 });
    assert!(api.awaiting_audio(), "a track skipped before it sounded ends no wait");
    say(&mut api, 921, closed(1, How::Advanced));
    assert!(api.awaiting_audio());
    assert!(!api.plays.settled(), "nothing the listener asked for sounded");
    say(&mut api, 921, started("/music/awaited.flac", 2));
    assert!(api.awaiting_audio(), "a start is not audio");
    say(&mut api, 921, PlayerEvent::Progress { frames: 4_410, played: 4_410 });
    assert!(!api.awaiting_audio(), "its audio ends the wait");
    assert!(api.plays.settled(), "its audio went out");
    say(&mut api, 921, closed(2, How::Completed));
    assert!(!api.awaiting_audio());
}

/// A stream from an address takes no skip: a Next waits for nothing there.
#[test]
fn a_stream_from_an_address_is_not_skipped() {
    let mut api = facade();
    api.queue = vec!["https://radio.example/stream".into()];
    api.launched(931, 0, Relaunch::Track);
    assert!(api.plays_a_stream());
    api.queue = vec!["/music/a.flac".into()];
    assert!(!api.plays_a_stream());
}

/// A Next goes to the next track that stands in the order it is heard in:
/// only that track's read-ahead is hurried.
#[test]
fn a_skip_goes_to_the_next_track_that_stands() {
    let mut api = facade();
    api.queue = vec!["/music/a.flac".into(), "/music/b.flac".into(), "/music/c.flac".into()];
    api.removed = vec![false; 3];
    api.now.index = 0;
    assert_eq!(api.skip_target(), Some("/music/b.flac"));
    api.removed[1] = true;
    assert_eq!(api.skip_target(), Some("/music/c.flac"), "a removed track is passed");
    api.now.index = 2;
    assert_eq!(api.skip_target(), None, "nothing stands after the last");
}

/// Three tracks on disk with the first one heard, as `play`, and their
/// folder.
fn three_with_the_first_heard(play: u64) -> (tempfile::TempDir, Chilpa) {
    let folder = tempfile::tempdir().unwrap();
    let mut api = facade();
    api.now.paused = false;
    api.queue = ["a.wav", "b.wav", "c.wav"].iter().map(|name| {
        let path = folder.path().join(name);
        silence(&path, 5);
        path.display().to_string()
    }).collect();
    api.removed = vec![false; 3];
    api.launched(play, 0, Relaunch::Track);
    let first = api.queue[0].clone();
    say(&mut api, play, started_at(&first, 0));
    say(&mut api, play, PlayerEvent::Progress { frames: seconds(1), played: seconds(1) });
    (folder, api)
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

/// Where what plays was launched from, and the place the window shows.
fn moved(api: &mut Chilpa) -> (usize, usize) {
    api.move_output("file:capture", false);
    (api.plays.current().expect("a play goes on").from, api.now.index)
}

#[test]
fn a_next_asked_before_the_output_changes_is_not_lost() {
    let (_folder, mut api) = three_with_the_first_heard(961);
    api.skip_awaited();
    assert_eq!(moved(&mut api), (1, 1), "the track the listener asked for, not the one they left");
    assert_eq!(api.now.seconds, 0.0, "from its beginning");
    assert!(!api.now.paused);
}

#[test]
fn a_next_asked_twice_before_the_output_changes_counts_twice() {
    let (_folder, mut api) = three_with_the_first_heard(962);
    api.skip_awaited();
    api.skip_awaited();
    assert_eq!(moved(&mut api), (2, 2));
}

#[test]
fn a_next_the_player_answered_is_not_asked_again_by_a_change_of_output() {
    let (_folder, mut api) = three_with_the_first_heard(963);
    api.skip_awaited();
    let next = api.queue[1].clone();
    say(&mut api, 963, started_at(&next, 1));
    assert_eq!(moved(&mut api), (1, 1), "started and not yet heard, it is the one that moves");
}

#[test]
fn a_next_asked_twice_and_taken_once_leaves_none_pending_when_a_track_is_heard() {
    let (_folder, mut api) = three_with_the_first_heard(964);
    api.skip_awaited();
    api.skip_awaited();
    let next = api.queue[1].clone();
    say(&mut api, 964, started_at(&next, 1));
    say(&mut api, 964, PlayerEvent::Progress { frames: seconds(1), played: seconds(1) });
    assert_eq!(moved(&mut api), (1, 1));
}

#[test]
fn a_next_asked_while_paused_moves_without_starting_to_sound() {
    let (_folder, mut api) = three_with_the_first_heard(965);
    api.now.paused = true;
    api.skip_awaited();
    assert_eq!(moved(&mut api), (1, 1));
    assert!(api.now.paused, "the window still shows it paused");
    assert!(api.player.as_ref().unwrap().is_paused(), "and nothing sounds until they ask");
}

#[test]
fn a_next_with_nowhere_to_go_moves_what_plays_where_it_is() {
    let (_folder, mut api) = three_with_the_first_heard(966);
    api.removed = vec![false, true, true];
    api.skip_awaited();
    assert_eq!(moved(&mut api), (0, 0));
    assert_eq!(api.now.seconds, 1.0);
}

#[test]
fn a_next_survives_a_first_track_that_would_not_open_and_took_it() {
    let (_folder, mut api) = three_with_the_first_heard(967);
    relaunch(&mut api, Relaunch::Track, 968);
    api.skip_awaited();
    let (first, next) = (api.queue[0].clone(), api.queue[1].clone());
    say(&mut api, 968, broke(&first));
    say(&mut api, 968, started_at(&next, 1));
    assert_eq!(moved(&mut api), (1, 1), "it is where the listener asked to be: no track further on");
}

/// What a device that comes or goes does to a play that sounds.
#[test]
fn a_next_asked_before_a_device_comes_or_goes_waits_paused_at_its_track() {
    let (_folder, mut api) = three_with_the_first_heard(969);
    api.player = Some(chilpa_core::spawn_player());
    api.skip_awaited();
    api.hold_for_switch(true);
    assert!(api.player.is_none(), "the old output is let go of");
    api.move_output("file:capture", false);
    assert_eq!((api.now.index, api.now.path.clone(), api.now.seconds), (1, api.queue[1].clone(), 0.0));
    assert!(api.now.playing && api.now.paused);
    api.choose_output("file:capture");
    api.set_paused(false);
    assert_eq!(api.plays.current().expect("Play starts it").from, 1);
}

#[test]
fn a_next_asked_of_a_play_its_device_failed_waits_at_its_track() {
    let (_folder, mut api) = three_with_the_first_heard(970);
    api.skip_awaited();
    api.plays.retire(Fate::Stopped);
    api.now.playing = false;
    api.hold_for_switch(true);
    assert_eq!((api.now.index, api.now.seconds, api.now.paused), (1, 0.0, true));
}

#[test]
fn a_stop_and_another_queue_forget_a_next() {
    let (_folder, mut api) = three_with_the_first_heard(971);
    api.skip_awaited();
    api.stop();
    assert_eq!(api.track_asked_ahead(), None);
    let (_other, mut api) = three_with_the_first_heard(972);
    api.skip_awaited();
    let rows = api.queue.clone();
    api.swap_rows(rows);
    assert_eq!(api.track_asked_ahead(), None);
}

#[test]
fn a_next_to_a_track_taken_out_since_goes_to_the_one_after_it() {
    let (_folder, mut api) = three_with_the_first_heard(973);
    api.skip_awaited();
    api.removed[1] = true;
    assert_eq!(moved(&mut api), (2, 2));
}

/// The player had started the track, and the window had not read it, as the
/// output changed: it is one listen, and so is the track that was left.
#[test]
fn a_track_that_started_unread_as_the_output_changed_is_logged_once() {
    let (_folder, mut api) = three_with_the_first_heard(974);
    let before = api.listening_summary(&ListenFilter::default()).unwrap();
    let next = api.queue[1].clone();
    api.skip_awaited();
    assert_eq!(moved(&mut api), (1, 1));
    let new = api.plays.current().unwrap().id;
    let end = |attempt: u64, how: How| PlayerEvent::Closed { attempt, index: attempt as usize - 1, heard: seconds(1), how, processed: false };
    say(&mut api, 974, end(1, How::Advanced));
    say(&mut api, 974, started_at(&next, 1));
    say(&mut api, 974, end(2, How::Stopped));
    say(&mut api, 974, PlayerEvent::Stopped { frames: 0 });
    say(&mut api, new, started_at(&next, 1));
    say(&mut api, new, end(2, How::Completed));
    say(&mut api, new, PlayerEvent::Stopped { frames: 0 });
    let after = api.listening_summary(&ListenFilter::default()).unwrap();
    assert_eq!(after.events - before.events, 2, "{after:?}");
}
