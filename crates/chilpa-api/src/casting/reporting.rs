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

/// The longest a receiver that is playing goes without moving its position,
/// in seconds: the coarse ones move it a few seconds at a time. One that
/// stood still longer while it said it was playing was stalled, and a move
/// after that -- its own app or remote moving it, which this computer never
/// hears of -- is credited no more than a step this long.
const COARSEST_STEP: f64 = 10.0;

/// What the receiver played of one loaded track, from its own reports. The
/// facade logs it; a source that asked to hear how its track plays is told
/// too.
pub(super) struct Listening {
    observer: Option<Arc<dyn Observer>>,
    previous: Option<(Instant, f64, bool)>,
    /// How long the receiver said it was playing since its position last
    /// moved, by this clock. A receiver that says where it is in coarse
    /// steps moves a whole step at once, every few reads.
    still_for: f64,
    seconds: f64,
    /// How long the receiver said it was playing, by this clock.
    playing_for: f64,
    ended: bool,
}
impl Listening {
    pub fn new(observer: Option<Arc<dyn Observer>>) -> Self { Self { observer, previous: None, still_for: 0.0, seconds: 0.0, playing_for: 0.0, ended: false } }
    pub fn seek(&mut self) { self.previous = None; self.still_for = 0.0; }
    /// What was heard so far. Never the position: a seek to the end adds
    /// nothing.
    pub fn heard_ms(&self) -> u64 { (self.seconds * 1000.0) as u64 }
    pub fn tick(&mut self, status: &Status, now: Instant) {
        let Some(position) = status.position.filter(|p| p.is_finite() && *p >= 0.0) else { self.seek(); return; };
        if let Some((at, before, playing)) = self.previous {
            let delta = position - before;
            let elapsed = now.duration_since(at).as_secs_f64();
            if playing {
                self.playing_for += elapsed;
                // A move is weighed against the time since the last one, not
                // since the last read: a step of three seconds every third
                // read was all played. A stall is not a step.
                self.still_for += elapsed;
                let spent = self.still_for.min(COARSEST_STEP);
                if delta > 0.0 && delta <= spent + GRANULARITY {
                    // Counted whole, the steps add up to how far the track went.
                    self.seconds += delta;
                } else if delta > 0.0 && delta <= spent + 2.0 {
                    // Moved there: at most the time since it last moved was played.
                    self.seconds += delta.min(spent);
                }
                // A position that runs ahead of time was not all heard.
                self.seconds = self.seconds.min(self.playing_for + GRANULARITY);
            }
            if delta != 0.0 {
                self.still_for = 0.0;
            }
        }
        // Standing still paused or buffering is no time towards a step.
        if status.state != State::Playing {
            self.still_for = 0.0;
        }
        self.previous = Some((now, position, status.state == State::Playing));
        if let (true, Some(observer)) = (self.seconds > 0.0, &self.observer) {
            observer.update_at(self.heard_ms(), 1000,
                if status.state == State::Paused { "paused" } else { "playing" }, None, Some((position * 1000.0) as u64));
        }
    }
    pub fn finish(&mut self, reason: &'static str) {
        if let (false, true, Some(observer)) = (self.ended, self.seconds > 0.0, &self.observer) {
            observer.update_at(self.heard_ms(), 1000, "playing", Some(reason), self.previous.map(|(_, p, _)| (p * 1000.0) as u64));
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
        // read, five every fifth, or ten every tenth: each step was played,
        // over the reads it stood still for.
        for step in [3u64, 5, 10] {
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
    fn a_move_after_a_stall_counts_no_more_than_a_step() {
        let mut listening = Listening::new(None);
        let start = Instant::now();
        let at = |second: u64| start + Duration::from_secs(second);
        let status = |state, position: u64| Status { state, position: Some(position as f64), ..Default::default() };
        for second in 0..=30 {
            listening.tick(&status(State::Playing, second), at(second));
        }
        let played = listening.heard_ms();
        assert!(played >= 29_000, "thirty seconds played: {played} ms");
        // A minute said to be playing, standing still: stalled. Then forty
        // seconds further on: moved there from the receiver's own app.
        for second in 31..=90 {
            listening.tick(&status(State::Playing, 30), at(second));
        }
        listening.tick(&status(State::Playing, 70), at(91));
        assert_eq!(listening.heard_ms(), played, "a move after a stall was not played");
        // Eight seconds standing still, then paused, then playing again: a
        // move of ten a second later was not played either.
        for second in 92..=99 {
            listening.tick(&status(State::Playing, 70), at(second));
        }
        for second in 100..=129 {
            listening.tick(&status(State::Paused, 70), at(second));
        }
        listening.tick(&status(State::Playing, 70), at(130));
        listening.tick(&status(State::Playing, 80), at(131));
        assert_eq!(listening.heard_ms(), played, "standing still paused is no time towards a step");
        // It plays on from there.
        listening.tick(&status(State::Playing, 81), at(132));
        assert_eq!(listening.heard_ms(), played + 1_000);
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
