use super::*;
const OURS: &str = "http://192.0.2.1/audio/a/1.flac";
const BEFORE: &str = "http://192.0.2.1/audio/a/0.flac";
const OTHER: &str = "http://192.0.2.9/radio";
fn at(word: Word, url: Option<&str>, seconds: f64) -> Status { Status { word, url: url.map(Into::into), seconds, ..Default::default() } }
fn ours(seconds: f64) -> Status { at(Word::Playing, Some(OURS), seconds) }
fn stop() -> Status { at(Word::Stopped, None, 0.0) }

/// A track and a clock: each answer is judged the moment it comes.
struct Bench { track: Track, start: Instant }
impl Bench {
    fn new(duration: f64, dropped: bool, before: Status) -> Self {
        let start = Instant::now();
        Self { track: Track::new(OURS, duration, dropped, &before, start), start }
    }
    fn time(&self, second: f64) -> Instant { self.start + Duration::from_secs_f64(second) }
    fn say(&mut self, second: f64, status: &Status) -> Phase { let now = self.time(second); self.track.look(status, now, now); self.track.phase }
    fn outcome(&mut self, second: f64, status: &Status) -> Option<Outcome> { match self.say(second, status) { Phase::Over { outcome, .. } => Some(outcome), _ => None } }
    /// A track of `duration` heard at `seconds` when the clock is at zero.
    fn heard(duration: f64, seconds: f64) -> Self {
        let mut bench = Self::new(duration, false, at(Word::Stopped, Some(BEFORE), 0.0));
        assert_eq!(bench.outcome(0.0, &ours(seconds)), None);
        bench
    }
    fn held(&self) -> bool { matches!(self.track.phase, Phase::Held { .. }) }
    fn sounding(&self) -> bool { matches!(self.track.phase, Phase::Sounding { .. }) }
}

#[test]
fn a_track_that_never_begins_is_said_whatever_the_player_shows() {
    let queue = at(Word::Playing, None, 9.0);
    for (before, status, limit, outcome) in [
        (stop(), stop(), 20.0, Outcome::Silent),
        (at(Word::Playing, Some(BEFORE), 50.0), at(Word::Playing, Some(BEFORE), 99.0), 20.0, Outcome::Silent),
        (stop(), at(Word::Playing, Some(OTHER), 90.0), 20.0, Outcome::Taken),
        (stop(), at(Word::Paused, Some(OTHER), 9.0), 20.0, Outcome::Silent),
        (queue.clone(), queue.clone(), 20.0, Outcome::Silent),
        (stop(), queue, 20.0, Outcome::Taken),
        (stop(), at(Word::Connecting, Some(OURS), 0.0), 30.0, Outcome::Silent),
    ] {
        let mut bench = Bench::new(100.0, false, before);
        assert_eq!(bench.outcome(limit - 0.1, &status), None, "{status:?}");
        assert_eq!(bench.outcome(limit, &status), Some(outcome), "{status:?}");
        assert_eq!(bench.outcome(limit + 9.0, &status), Some(outcome), "it stays said");
    }
}
#[test]
fn a_track_too_short_to_be_seen_does_not_hold_the_queue() {
    assert_eq!(Bench::new(2.0, false, stop()).outcome(20.0, &stop()), Some(Outcome::Ended));
}
#[test]
fn an_address_written_another_way_is_still_the_track() {
    for given in ["https%3A%2F%2F192.0.2.1%2Faudio%2Fa%2F1.flac", "proxy:/audio/a/1.flac#x"] {
        let mut bench = Bench::new(100.0, false, stop());
        bench.say(1.0, &at(Word::Playing, Some(given), 1.0));
        assert!(bench.sounding(), "{given}");
    }
}
#[test]
fn an_unknown_address_is_taken_for_the_track_only_by_its_length_and_start() {
    let told = |url: Option<&str>, seconds: f64, total: Option<f64>| Status { total, ..at(Word::Playing, url, seconds) };
    for (status, known) in [
        (told(Some("opaque-0815"), 1.0, Some(101.0)), true),
        (told(None, 1.0, Some(101.0)), true),
        (told(None, 9.0, None), false),
        (told(Some("opaque-0815"), 9.0, None), false),
        (told(Some("opaque-0815"), 60.0, Some(100.0)), false),
        (told(Some("http://192.0.2.1/audio/a/11.flac"), 1.0, Some(300.0)), false),
        (told(Some(BEFORE), 9.5, Some(100.0)), false),
    ] {
        let mut bench = Bench::new(100.0, false, at(Word::Playing, Some(BEFORE), 0.5));
        bench.say(9.0, &status);
        assert_eq!(bench.sounding(), known, "{status:?}");
    }
}
#[test]
fn each_way_a_track_ends_ends_it() {
    for next in [stop(), ours(0.0), at(Word::Playing, None, 1.0), at(Word::Playing, Some(BEFORE), 1.0)] {
        assert_eq!(Bench::heard(100.0, 97.0).outcome(2.0, &next), Some(Outcome::Ended), "{next:?}");
        assert_eq!(Bench::heard(100.0, 50.0).outcome(2.0, &next), None, "{next:?}");
    }
}
#[test]
fn a_restart_seen_late_is_still_the_end() {
    assert_eq!(Bench::heard(100.0, 93.0).outcome(10.0, &ours(3.5)), Some(Outcome::Ended));
    assert_eq!(Bench::heard(100.0, 93.0).outcome(2.0, &ours(40.0)), None, "moved from the player's own app");
}
#[test]
fn near_the_end_its_own_queue_is_the_end_and_another_address_is_not() {
    let other = at(Word::Playing, Some(OTHER), 1.0);
    let mut bench = Bench::heard(100.0, 97.0);
    assert_eq!(bench.outcome(1.0, &other), None);
    assert_eq!(bench.outcome(2.5, &other), Some(Outcome::Taken));
}
#[test]
fn one_answer_judged_many_times_says_one_thing() {
    let mut bench = Bench::heard(100.0, 50.0);
    let (first, other) = (bench.time(1.0), at(Word::Playing, Some(OTHER), 1.0));
    for _ in 0..50 { bench.track.look(&other, first, bench.time(2.4)); }
    assert!(bench.sounding());
    bench.track.look(&other, first, bench.time(2.5));
    assert!(matches!(bench.track.phase, Phase::Over { outcome: Outcome::Taken, .. }));
    let mut bench = Bench::heard(100.0, 97.0);
    let still = ours(97.0);
    let same = bench.time(0.0);
    bench.track.look(&still, same, bench.time(60.0));
    assert!(bench.sounding(), "no new answer says nothing");
}
#[test]
fn a_stop_three_minutes_before_the_end_holds() {
    let mut bench = Bench::heard(1800.0, 1620.0);
    bench.say(1.0, &stop());
    assert!(bench.held());
    assert_eq!(bench.outcome(3600.0, &stop()), None);
    assert_eq!(bench.track.place(bench.time(3600.0)), 1621.0);
}
#[test]
fn a_held_track_played_from_the_player_goes_on() {
    let mut bench = Bench::heard(100.0, 50.0);
    bench.say(1.0, &stop());
    bench.say(2.0, &ours(51.0));
    assert!(bench.sounding());
}
#[test]
fn a_track_paused_near_its_end_never_ends_by_what_plays_next() {
    for (next, taken) in [(stop(), false), (at(Word::Playing, Some(OTHER), 1.0), true), (at(Word::Playing, None, 1.0), true)] {
        let mut bench = Bench::heard(100.0, 97.0);
        bench.say(0.0, &at(Word::Paused, Some(OURS), 97.0));
        bench.say(3600.0, &next);
        assert_eq!(bench.outcome(3602.0, &next), taken.then_some(Outcome::Taken));
        assert_eq!(bench.held(), !taken);
    }
}
#[test]
fn a_player_taken_while_resting_is_let_go() {
    let mut bench = Bench::heard(100.0, 40.0);
    bench.say(1.0, &stop());
    let other = at(Word::Playing, Some(OTHER), 1.0);
    assert_eq!(bench.outcome(60.0, &other), None);
    assert_eq!(bench.outcome(62.0, &other), Some(Outcome::Taken));
}
#[test]
fn a_long_pause_near_the_end_resumed_does_not_end_the_track() {
    let mut bench = Bench::heard(100.0, 97.0);
    bench.say(1.0, &at(Word::Paused, Some(OURS), 97.0));
    assert_eq!(bench.outcome(600.0, &ours(97.0)), None);
    assert_eq!(bench.outcome(601.0, &ours(97.0)), None);
    assert_eq!(bench.outcome(604.0, &stop()), Some(Outcome::Ended));
}
#[test]
fn a_position_that_stands_still_at_the_end_does_not_hold_the_queue() {
    let mut bench = Bench::heard(100.0, 97.0);
    for second in 1..10 { assert_eq!(bench.outcome(f64::from(second), &ours(97.0)), None); }
    assert_eq!(bench.outcome(10.0, &ours(97.0)), Some(Outcome::Ended));
}
#[test]
fn a_short_length_never_cuts_a_track_that_plays_on() {
    let mut bench = Bench::heard(100.0, 97.0);
    for second in 1..200 { assert_eq!(bench.outcome(f64::from(second), &ours(97.0 + f64::from(second))), None); }
    assert_eq!(bench.track.place(bench.time(199.0)), 296.0, "nor holds back where it is");
    assert_eq!(bench.outcome(200.0, &stop()), Some(Outcome::Ended), "every length was passed");
}
#[test]
fn the_player_s_own_length_ends_a_track_with_an_overstated_one() {
    let mut bench = Bench::heard(300.0, 100.0);
    bench.say(98.0, &Status { total: Some(200.0), ..ours(198.0) });
    assert_eq!(bench.outcome(100.0, &stop()), Some(Outcome::Ended));
}
#[test]
fn a_track_that_stops_twice_at_one_place_is_over() {
    let mut bench = Bench::heard(300.0, 200.0);
    bench.say(1.0, &stop());
    assert!(bench.held());
    let now = bench.time(10.0);
    bench.track = bench.track.again(&stop(), now);
    assert_eq!(bench.track.wish, Some(201.0));
    bench.say(11.0, &ours(0.0));
    bench.track.phase = Phase::Seeking { from: [0.0; 2], to: 201.0, sent: bench.time(11.0) };
    assert_eq!(bench.outcome(12.0, &stop()), Some(Outcome::Ended));
}
#[test]
fn a_track_heard_past_its_last_stop_is_held_again() {
    let mut bench = Bench::heard(300.0, 200.0);
    bench.say(1.0, &stop());
    let now = bench.time(10.0);
    bench.track = bench.track.again(&stop(), now);
    bench.say(11.0, &ours(201.0));
    bench.say(21.0, &ours(211.0));
    bench.say(22.0, &stop());
    assert!(bench.held());
}
#[test]
fn a_seek_close_to_the_end_ends_and_is_not_taken() {
    for next in [stop(), at(Word::Playing, None, 1.0), ours(0.5)] {
        let mut bench = Bench::heard(100.0, 50.0);
        bench.track.phase = Phase::Seeking { from: [50.0; 2], to: 98.0, sent: bench.time(0.0) };
        assert_eq!(bench.outcome(1.0, &ours(51.0)), None, "not there yet");
        assert_eq!(bench.outcome(3.0, &next), Some(Outcome::Ended), "{next:?}");
    }
    let mut bench = Bench::heard(100.0, 97.0);
    bench.track.phase = Phase::Seeking { from: [97.0; 2], to: 0.0, sent: bench.time(0.0) };
    assert_eq!(bench.outcome(1.0, &ours(1.0)), None, "the listener went back");
    assert!(bench.sounding());
}
#[test]
fn without_a_length_left_a_stop_ends_and_another_source_takes() {
    assert_eq!(Bench::heard(0.0, 50.0).outcome(1.0, &stop()), Some(Outcome::Ended));
    let mut bench = Bench::heard(0.0, 50.0);
    let queue = at(Word::Playing, None, 1.0);
    bench.say(1.0, &queue);
    assert_eq!(bench.outcome(3.0, &queue), Some(Outcome::Taken));
}
#[test]
fn a_player_that_gives_no_position_is_placed_by_the_clock() {
    let mut bench = Bench::heard(100.0, 0.0);
    for second in 1..98 { assert_eq!(bench.outcome(f64::from(second), &ours(0.0)), None); }
    assert_eq!(bench.outcome(99.0, &stop()), Some(Outcome::Ended));
}
#[test]
fn connecting_for_good_ends_near_the_end_and_is_said_before_it() {
    let connecting = at(Word::Connecting, Some(OURS), 0.0);
    for (seconds, limit, outcome) in [(97.0, 10.0, Outcome::Ended), (50.0, 30.0, Outcome::Stalled)] {
        let mut bench = Bench::heard(100.0, seconds);
        bench.say(0.5, &connecting);
        assert_eq!(bench.outcome(limit, &connecting), None);
        assert_eq!(bench.outcome(limit + 0.6, &connecting), Some(outcome));
    }
    let mut bench = Bench::heard(100.0, 50.0);
    bench.say(0.5, &connecting);
    assert_eq!(bench.track.place(bench.time(9.0)), 50.5, "nothing sounds meanwhile");
    bench.say(9.0, &ours(51.0));
    assert!(bench.sounding());
}
#[test]
fn a_wav_a_pair_drops_is_told_from_a_short_one_and_from_a_pause() {
    let mut bench = Bench::new(100.0, true, stop());
    bench.say(1.0, &ours(1.0));
    bench.say(2.0, &stop());
    assert_eq!(bench.outcome(5.9, &stop()), None);
    assert_eq!(bench.outcome(6.0, &stop()), Some(Outcome::PairedWav));
    let mut bench = Bench::new(4.0, true, stop());
    bench.say(1.0, &ours(1.0));
    assert_eq!(bench.outcome(4.0, &stop()), Some(Outcome::Ended));
    let mut bench = Bench::new(100.0, true, stop());
    bench.say(1.0, &ours(1.0));
    bench.say(2.0, &at(Word::Paused, Some(OURS), 2.0));
    bench.say(3.0, &stop());
    assert_eq!(bench.outcome(60.0, &stop()), None, "somebody paused it");
}
#[test]
fn a_player_that_names_everything_the_same_is_followed_once_it_begins_again() {
    let named = |seconds: f64| Status { total: Some(100.0), ..at(Word::Playing, Some("opaque"), seconds) };
    let mut bench = Bench::new(100.0, false, named(98.0));
    bench.say(1.0, &named(99.0));
    assert!(!bench.sounding(), "the track before");
    bench.say(4.0, &named(2.0));
    assert!(bench.sounding());
    bench.say(5.0, &at(Word::Stopped, Some("opaque"), 0.0));
    assert!(bench.held());
    let now = bench.time(60.0);
    bench.track = bench.track.again(&at(Word::Stopped, Some("opaque"), 0.0), now);
    bench.say(61.0, &at(Word::Playing, Some("opaque"), 1.0));
    assert!(bench.sounding(), "handed over again it has the name it had");
}
#[test]
fn a_track_moved_back_from_where_it_stopped_may_stop_there_again() {
    let again = || {
        let mut bench = Bench::heard(100.0, 50.0);
        bench.say(1.0, &stop());
        let now = bench.time(10.0);
        bench.track = bench.track.again(&stop(), now);
        bench.say(11.0, &ours(0.0));
        let now = bench.time(11.0);
        bench.track.sent(51.0, now);
        bench.say(12.0, &ours(52.0));
        bench
    };
    // Moved from here.
    let mut bench = again();
    let now = bench.time(13.0);
    bench.track.sent(10.0, now);
    bench.say(14.0, &ours(11.0));
    bench.say(53.0, &ours(50.0));
    bench.say(53.5, &stop());
    assert!(bench.held());
    // And from the player's own app.
    let mut bench = again();
    bench.say(13.0, &ours(10.0));
    bench.say(53.0, &ours(50.0));
    bench.say(53.5, &stop());
    assert!(bench.held());
}
#[test]
fn a_player_that_gives_no_position_is_placed_where_it_was_sent() {
    let mut bench = Bench::heard(100.0, 0.0);
    bench.say(5.0, &ours(0.0));
    let now = bench.time(5.0);
    bench.track.sent(94.0, now);
    assert_eq!(bench.outcome(6.0, &ours(0.0)), None, "it may be late to say where it is");
    assert_eq!(bench.outcome(9.0, &ours(0.0)), None);
    assert_eq!(bench.track.place(bench.time(9.0)), 98.0);
    assert_eq!(bench.outcome(11.0, &stop()), Some(Outcome::Ended));
}
#[test]
fn a_player_that_never_arrives_is_followed_where_it_is() {
    let mut bench = Bench::heard(200.0, 50.0);
    let now = bench.time(0.0);
    bench.track.sent(150.0, now);
    assert_eq!(bench.outcome(9.0, &ours(90.0)), None);
    assert!(!bench.sounding());
    bench.say(10.0, &ours(91.0));
    assert_eq!(bench.track.place(bench.time(10.0)), 91.0);
}
#[test]
fn an_answer_late_by_two_seeks_is_no_end() {
    // Where it was before both, and where the first one sent it: either is
    // near the start, as a track that began again would be.
    for (was, first, late) in [(1.0, 40.0, 2.0), (50.0, 0.5, 1.5)] {
        let mut bench = Bench::heard(100.0, was);
        let now = bench.time(0.5);
        bench.track.sent(first, now);
        let now = bench.time(1.0);
        bench.track.sent(97.0, now);
        assert_eq!(bench.outcome(1.5, &ours(late)), None, "from {was} by {first}");
        assert_eq!(bench.outcome(2.0, &ours(98.0)), None);
        assert!(bench.sounding());
    }
}
#[test]
fn a_track_that_begins_paused_forgets_it_was_to_be() {
    let mut bench = Bench::new(100.0, false, stop());
    bench.track.pause = true;
    bench.say(1.0, &at(Word::Paused, Some(OURS), 0.0));
    assert!(!bench.track.pause, "played later from the player, it is not paused again");
}
#[test]
fn a_track_that_falls_quiet_while_a_pause_waits_needs_no_pause() {
    for quiet in [stop(), at(Word::Paused, Some("http://192.0.2.9/radio"), 3.0), at(Word::Paused, Some(OURS), 50.0)] {
        let mut bench = Bench::heard(100.0, 50.0);
        bench.say(0.5, &at(Word::Playing, Some("http://192.0.2.9/radio"), 2.0));
        assert!(bench.track.doubtful());
        bench.track.pause = true;
        bench.say(1.0, &quiet);
        assert!(!bench.track.pause && !bench.track.doubtful(), "{quiet:?}");
    }
}
