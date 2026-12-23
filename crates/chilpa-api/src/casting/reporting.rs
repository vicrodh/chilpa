//! Receiver positions measure remote listening; serving bytes is only buffering.
use chilpa_cast::{State, Status};
use chilpa_core::playback_events::Observer;
use std::{sync::Arc, time::Instant};

/// How far ahead of the time since it last moved a receiver's position can
/// be and still have been played: a DLNA renderer says where it is in
/// whole seconds, so two reads a little over a second apart can be two
/// seconds apart. All told, what was heard is never more than the time
/// spent playing by this clock, plus this.
const GRANULARITY: f64 = 1.5;

/// How long a receiver that says it is playing can be seen standing still,
/// in seconds, before it is taken as stalled. A coarse receiver moves its
/// position a few seconds at a time, tens at the most, so a minute seen
/// standing still over several reads is not a step: a move after it -- its
/// own app or remote moving it, which this computer never hears of -- is
/// credited no more than `GRANULARITY`. Time between two reads is not seen
/// standing still: a gap between reads is credited as it went by.
const STALLED_AFTER: f64 = 60.0;

/// What the receiver played of one loaded track, from its own reports. The
/// facade logs it; a source that asked to hear how its track plays is told
/// too.
pub(super) struct Listening {
    observer: Option<Arc<dyn Observer>>,
    previous: Option<(Instant, f64, bool)>,
    /// How long the receiver was read playing with its position standing
    /// still since it last moved, by this clock. A receiver that says where
    /// it is in coarse steps moves a whole step at once, every few reads.
    still_for: f64,
    seconds: f64,
    /// How long the receiver said it was playing, by this clock.
    playing_for: f64,
    ended: bool,
    /// How the receiver said where it was, for stderr as the listen closes.
    positions: Positions,
}

/// How a receiver said where it was over one loaded track: counts and
/// seconds only, said on stderr once as it closes, so how a receiver moves
/// its position -- every read, in steps, or only when its state changes --
/// can be read from a report without anything of the track or the device.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Positions {
    /// The receiver's kind, "cast", "dlna" or "bluos".
    pub receiver: &'static str,
    /// Its answers.
    pub reads: u64,
    /// The answers, read playing, with its position further on.
    pub moved: u64,
    /// The longest of those moves, in seconds.
    pub largest_step_s: f64,
    /// How often it was read playing with its position standing still for
    /// longer than `STALLED_AFTER`.
    pub stalls: u64,
    /// What was taken as heard, in seconds.
    pub credited_s: f64,
    /// How long it said it was playing, by this clock, in seconds.
    pub played_s: f64,
}

impl Listening {
    pub fn new(observer: Option<Arc<dyn Observer>>) -> Self {
        Self { observer, previous: None, still_for: 0.0, seconds: 0.0, playing_for: 0.0, ended: false, positions: Positions { receiver: "unknown", ..Positions::default() } }
    }
    /// The kind of receiver it reads, for what it says on stderr.
    pub fn on(mut self, receiver: &'static str) -> Self {
        self.positions.receiver = receiver;
        self
    }
    /// How it said where it was, so far.
    pub fn positions(&self) -> Positions {
        Positions { credited_s: self.seconds, played_s: self.playing_for, ..self.positions }
    }
    pub fn seek(&mut self) { self.previous = None; self.still_for = 0.0; }
    /// What was heard so far. Never the position: a seek to the end adds
    /// nothing.
    pub fn heard_ms(&self) -> u64 { (self.seconds * 1000.0) as u64 }
    pub fn tick(&mut self, status: &Status, now: Instant) {
        self.positions.reads += 1;
        let Some(position) = status.position.filter(|p| p.is_finite() && *p >= 0.0) else { self.seek(); return; };
        let playing_now = status.state == State::Playing;
        // Standing still paused or buffering is no time towards a step, nor
        // a stall: a read that says so counts none.
        if !playing_now {
            self.still_for = 0.0;
        }
        if let Some((at, before, playing)) = self.previous {
            let delta = position - before;
            let elapsed = now.duration_since(at).as_secs_f64();
            if playing {
                self.playing_for += elapsed;
                if delta > 0.0 {
                    self.positions.moved += 1;
                    self.positions.largest_step_s = self.positions.largest_step_s.max(delta);
                }
                if delta == 0.0 && playing_now {
                    // Seen standing still: time towards a coarse step.
                    let before = self.still_for;
                    self.still_for += elapsed;
                    if before <= STALLED_AFTER && self.still_for > STALLED_AFTER {
                        self.positions.stalls += 1;
                        eprintln!("cast.stall receiver={} still_s={:.1} reads={}", self.positions.receiver, self.still_for, self.positions.reads);
                    }
                } else if delta > 0.0 && self.still_for > STALLED_AFTER {
                    // Stalled, then moved: not played, and it went on from
                    // there a moment ago at the most.
                    self.seconds += delta.min(GRANULARITY);
                } else if delta > 0.0 {
                    // A move is weighed against the time since the last one,
                    // not since the last read: a step of three seconds every
                    // third read was all played, and so was the time between
                    // two reads far apart.
                    let spent = self.still_for + elapsed;
                    if delta <= spent + GRANULARITY {
                        // Counted whole, the steps add up to how far the track went.
                        self.seconds += delta;
                    } else if delta <= spent + 2.0 {
                        // Moved there: at most the time since it last moved was played.
                        self.seconds += delta.min(spent);
                    }
                }
                // A position that runs ahead of time was not all heard.
                self.seconds = self.seconds.min(self.playing_for + GRANULARITY);
            }
            if delta != 0.0 {
                self.still_for = 0.0;
            }
        }
        self.previous = Some((now, position, playing_now));
        if let (true, Some(observer)) = (self.seconds > 0.0, &self.observer) {
            observer.update_at(self.heard_ms(), 1000,
                if status.state == State::Paused { "paused" } else { "playing" }, None, Some((position * 1000.0) as u64));
        }
    }
    pub fn finish(&mut self, reason: &'static str) {
        if let (false, true, Some(observer)) = (self.ended, self.seconds > 0.0, &self.observer) {
            observer.update_at(self.heard_ms(), 1000, "playing", Some(reason), self.previous.map(|(_, p, _)| (p * 1000.0) as u64));
        }
        if !self.ended && self.positions.reads > 0 {
            let p = self.positions();
            eprintln!(
                "cast.positions receiver={} reads={} moved={} largest_step_s={:.1} stalls={} credited_s={:.1} played_s={:.1} end={reason}",
                p.receiver, p.reads, p.moved, p.largest_step_s, p.stalls, p.credited_s, p.played_s
            );
        }
        self.ended = true;
    }
}
impl Drop for Listening { fn drop(&mut self) { self.finish("stopped"); } }

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Mutex, time::Duration};
    #[derive(Default)]
    struct Recorded(Mutex<Vec<(u64, Option<&'static str>)>>);
    impl Observer for Recorded {
        fn update(&self, frames: u64, rate: u32, _: &'static str, reason: Option<&'static str>) {
            assert_eq!(rate, 1000);
            self.0.lock().unwrap().push((frames, reason));
        }
    }
    #[test]
    fn receiver_reports_exclude_loads_seeks_pauses_and_buffering() {
        let recorded = Arc::new(Recorded::default());
        let mut listening = Listening::new(Some(recorded.clone()));
        let start = Instant::now();
        let status = |state, position| Status { state, position: Some(position), ..Default::default() };
        listening.tick(&status(State::Playing, 0.0), start);
        assert!(recorded.0.lock().unwrap().is_empty());
        listening.tick(&status(State::Playing, 1.0), start + Duration::from_secs(1));
        listening.seek();
        listening.tick(&status(State::Playing, 50.0), start + Duration::from_secs(2));
        listening.tick(&status(State::Paused, 51.0), start + Duration::from_secs(3));
        listening.tick(&status(State::Paused, 51.0), start + Duration::from_secs(10));
        listening.tick(&status(State::Buffering, 51.0), start + Duration::from_secs(11));
        listening.tick(&status(State::Playing, 51.0), start + Duration::from_secs(12));
        listening.tick(&status(State::Finished, 52.0), start + Duration::from_secs(13));
        assert_eq!(listening.heard_ms(), 3000);
        listening.finish("finished");
        drop(listening);
        let events = recorded.0.lock().unwrap();
        assert_eq!(events.last(), Some(&(3000, Some("finished"))));
        assert_eq!(events.iter().filter(|(_, end)| end.is_some()).count(), 1);
    }
    #[test]
    fn what_a_receiver_played_is_measured_with_nobody_observing() {
        let mut listening = Listening::new(None);
        let start = Instant::now();
        let playing = |position| Status { state: State::Playing, position: Some(position), ..Default::default() };
        for second in 0..=3u32 {
            listening.tick(&playing(f64::from(second)), start + Duration::from_secs(u64::from(second)));
        }
        // A position that moved far past the time between two reports was
        // not played: the receiver was moved there.
        listening.tick(&playing(50.0), start + Duration::from_secs(4));
        listening.tick(&playing(50.0), start + Duration::from_secs(5));
        assert_eq!(listening.heard_ms(), 3000);
        listening.finish("stopped");
    }
    #[test]
    fn whole_second_positions_read_a_little_over_a_second_apart_add_up_to_what_was_played() {
        // A DLNA renderer says where it is in whole seconds, and each read
        // comes a little over a second after the one before: now and then
        // two seconds tick over between two reads, and both were played.
        let mut listening = Listening::new(None);
        let start = Instant::now();
        let playing = |position| Status { state: State::Playing, position: Some(position), ..Default::default() };
        let mut at = 0u64;
        while at < 240_000 {
            listening.tick(&playing((at / 1000) as f64), start + Duration::from_millis(at));
            at += 1_100;
        }
        assert!(listening.heard_ms() >= 237_600, "a 240 s track played to its end is at least 99% heard: {} ms", listening.heard_ms());
        listening.finish("finished");
    }
    #[test]
    fn a_jump_forward_past_what_whole_seconds_explain_counts_at_most_the_time_between_reads() {
        let mut listening = Listening::new(None);
        let start = Instant::now();
        let playing = |position| Status { state: State::Playing, position: Some(position), ..Default::default() };
        listening.tick(&playing(10.0), start);
        // 2.8 s further on, 1.1 s later: more than rounding to whole seconds
        // can make of 1.1 s, so it was moved, and only the time between the
        // two reads can have been played.
        listening.tick(&playing(12.8), start + Duration::from_millis(1_100));
        assert_eq!(listening.heard_ms(), 1_100);
        // Far ahead: moved there, nothing of it played.
        listening.tick(&playing(52.8), start + Duration::from_millis(2_200));
        assert_eq!(listening.heard_ms(), 1_100);
        listening.finish("stopped");
    }
    #[test]
    fn a_receiver_that_moves_its_position_in_coarse_steps_counts_every_step_it_played() {
        // Read every second, it says three seconds further on every third
        // read, five every fifth, up to thirty every thirtieth: each step
        // was played, over the reads it stood still for.
        for step in [3u64, 5, 10, 15, 30] {
            let mut listening = Listening::new(None);
            let start = Instant::now();
            let playing = |position| Status { state: State::Playing, position: Some(position), ..Default::default() };
            for second in 0..=240u64 {
                listening.tick(&playing((second / step * step) as f64), start + Duration::from_secs(second));
            }
            assert!(listening.heard_ms() >= 237_000, "steps of {step} s over 240 s played: {} ms", listening.heard_ms());
            // A jump past what the time since the last step explains was
            // not played: the receiver was moved there.
            let before = listening.heard_ms();
            listening.tick(&playing(300.0), start + Duration::from_secs(241));
            assert_eq!(listening.heard_ms(), before, "steps of {step} s, then moved");
            listening.finish("stopped");
        }
    }
    #[test]
    fn a_gap_between_reads_counts_the_time_it_played_through() {
        let mut listening = Listening::new(None);
        let start = Instant::now();
        let playing = |position: u64| Status { state: State::Playing, position: Some(position as f64), ..Default::default() };
        for second in 0..=30 {
            listening.tick(&playing(second), start + Duration::from_secs(second));
        }
        // Ninety seconds with no answer -- failed reads, a slow command --
        // and the track ninety seconds further on: it played through them.
        listening.tick(&playing(120), start + Duration::from_secs(120));
        listening.tick(&playing(121), start + Duration::from_secs(121));
        assert_eq!(listening.heard_ms(), 121_000);
        listening.finish("stopped");
    }
    #[test]
    fn a_jump_after_a_stall_counts_only_the_slack() {
        let mut listening = Listening::new(None);
        let start = Instant::now();
        let playing = |position: u64| Status { state: State::Playing, position: Some(position as f64), ..Default::default() };
        for second in 0..=30 {
            listening.tick(&playing(second), start + Duration::from_secs(second));
        }
        // Ten minutes said to be playing, read standing still: stalled.
        // Then five minutes further on: moved there from its own app.
        for second in 31..=630 {
            listening.tick(&playing(30), start + Duration::from_secs(second));
        }
        listening.tick(&playing(330), start + Duration::from_secs(631));
        assert_eq!(listening.heard_ms(), 31_500, "thirty seconds played, and the slack");
        // It plays on from there.
        listening.tick(&playing(331), start + Duration::from_secs(632));
        assert_eq!(listening.heard_ms(), 32_500);
        listening.finish("stopped");
    }
    #[test]
    fn how_a_receiver_said_where_it_was_is_counted_for_its_report() {
        let start = Instant::now();
        let playing = |position: u64| Status { state: State::Playing, position: Some(position as f64), ..Default::default() };
        // Read every second for a minute, five seconds further on every
        // fifth read.
        let mut stepped = Listening::new(None).on("cast");
        for second in 0..=60u64 {
            stepped.tick(&playing(second / 5 * 5), start + Duration::from_secs(second));
        }
        assert_eq!(stepped.positions(), Positions { receiver: "cast", reads: 61, moved: 12, largest_step_s: 5.0, stalls: 0, credited_s: 60.0, played_s: 60.0 });
        stepped.finish("stopped");
        // Ten seconds played, then frozen for ninety while said to be
        // playing, then moved far on.
        let mut frozen = Listening::new(None).on("dlna");
        for second in 0..=10u64 {
            frozen.tick(&playing(second), start + Duration::from_secs(second));
        }
        for second in 11..=100u64 {
            frozen.tick(&playing(10), start + Duration::from_secs(second));
        }
        frozen.tick(&playing(300), start + Duration::from_secs(101));
        assert_eq!(frozen.positions(), Positions { receiver: "dlna", reads: 102, moved: 11, largest_step_s: 290.0, stalls: 1, credited_s: 11.5, played_s: 101.0 });
        frozen.finish("stopped");
        // A minute standing still said to be playing, then paused there:
        // the read that says paused is no time towards a stall.
        let mut paused = Listening::new(None).on("cast");
        for second in 0..=10u64 {
            paused.tick(&playing(second), start + Duration::from_secs(second));
        }
        for second in 11..=70u64 {
            paused.tick(&playing(10), start + Duration::from_secs(second));
        }
        paused.tick(&Status { state: State::Paused, position: Some(10.0), ..Default::default() }, start + Duration::from_secs(71));
        assert_eq!(paused.positions().stalls, 0);
        paused.finish("stopped");
    }
    #[test]
    fn standing_still_paused_is_no_time_towards_a_step() {
        let mut listening = Listening::new(None);
        let start = Instant::now();
        let at = |second: u64| start + Duration::from_secs(second);
        let status = |state, position: u64| Status { state, position: Some(position as f64), ..Default::default() };
        for second in 0..=30 {
            listening.tick(&status(State::Playing, second), at(second));
        }
        // Eight seconds standing still, then paused, then playing again: a
        // move of ten a second later was not played.
        for second in 31..=38 {
            listening.tick(&status(State::Playing, 30), at(second));
        }
        for second in 39..=68 {
            listening.tick(&status(State::Paused, 30), at(second));
        }
        listening.tick(&status(State::Playing, 30), at(69));
        listening.tick(&status(State::Playing, 40), at(70));
        assert_eq!(listening.heard_ms(), 30_000);
        listening.tick(&status(State::Playing, 41), at(71));
        assert_eq!(listening.heard_ms(), 31_000);
        listening.finish("stopped");
    }
    #[test]
    fn a_position_that_runs_ahead_of_time_counts_no_more_than_the_time_spent_playing() {
        let mut listening = Listening::new(None);
        let start = Instant::now();
        let playing = |position| Status { state: State::Playing, position: Some(position), ..Default::default() };
        // Twice as fast as time: 2.2 s further on every 1.1 s, for 110 s.
        for step in 0..=100u64 {
            listening.tick(&playing((2_200 * step) as f64 / 1000.0), start + Duration::from_millis(1_100 * step));
        }
        assert!(listening.heard_ms() <= 110_000 + 1_500, "110 s spent playing: {} ms", listening.heard_ms());
        listening.finish("stopped");
    }
}
