//! A PCM that takes no audio, written to without a device.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

/// S24In32, two channels: what the stalled track was opened at.
const FRAME: usize = 8;
/// The track's blocks, as the player hands them over.
const BLOCK: usize = 4_096;

/// A ring as alsa-lib drives one. Filled up to its start threshold, it
/// starts; running, it gets room back only when its consumer plays, which
/// here is everything at once from `plays_after` on, or never.
struct Ring {
    buffer: usize,
    threshold: usize,
    plays_after: Option<Duration>,
    state: Mutex<(usize, Option<Instant>)>,
    /// alsa-lib was handed more than a running ring had room for, and it
    /// waits for that room with no limit (pcm.c:7738-7749).
    waited_without_limit: AtomicBool,
    /// Lets such a wait go once the test is over, so a failing test ends.
    released: AtomicBool,
}

impl Ring {
    fn new(buffer: usize, threshold: usize, plays_after: Option<Duration>) -> Arc<Self> {
        Arc::new(Self {
            buffer,
            threshold,
            plays_after,
            state: Mutex::new((0, None)),
            waited_without_limit: AtomicBool::new(false),
            released: AtomicBool::new(false),
        })
    }

    /// Frames held and since when it runs, after the consumer has played.
    fn now(&self) -> (usize, Option<Instant>) {
        let mut state = self.state.lock().unwrap();
        if let (Some(started), Some(after)) = (state.1, self.plays_after) {
            if started.elapsed() >= after {
                state.0 = 0;
            }
        }
        *state
    }

    fn free(&self) -> usize {
        self.buffer - self.now().0
    }

    fn running(&self) -> bool {
        self.now().1.is_some()
    }
}

impl Writable for Ring {
    fn current_state(&self) -> State {
        if self.running() { State::Running } else { State::Prepared }
    }
    fn room(&self) -> alsa::Result<Frames> {
        Ok(self.free() as Frames)
    }
    fn room_as_known(&self) -> alsa::Result<Frames> {
        Ok(self.free() as Frames)
    }
    fn wait_for_room(&self, timeout_ms: u32) -> alsa::Result<bool> {
        let until = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        while self.free() == 0 {
            if Instant::now() >= until {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(true)
    }
    /// `snd_pcm_write_areas`: what fits goes in, the stream starts at its
    /// threshold, and a running ring with no room is waited on for good.
    fn write_bytes(&self, bytes: &[u8]) -> alsa::Result<usize> {
        let (mut size, mut taken) = (bytes.len() / FRAME, 0);
        while size > 0 {
            if self.running() && self.free() == 0 {
                self.waited_without_limit.store(true, Ordering::Release);
                while self.free() == 0 {
                    if self.released.load(Ordering::Acquire) {
                        return Ok(taken);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            let fits = size.min(self.free());
            if fits == 0 {
                break;
            }
            let mut state = self.state.lock().unwrap();
            state.0 += fits;
            if state.1.is_none() && state.0 >= self.threshold {
                state.1 = Some(Instant::now());
            }
            size -= fits;
            taken += fits;
        }
        Ok(taken)
    }
}

/// Lets a write the ring holds for good go when the test ends, passing or not.
struct Release(Arc<Ring>);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.released.store(true, Ordering::Release);
    }
}

/// Writes block after block, as the player does, until one fails or
/// `blocks` have gone. What went in, and how it ended.
fn play(ring: &Arc<Ring>, blocks: usize, limit: Duration) -> mpsc::Receiver<(usize, Option<Fault>)> {
    let (to, from) = mpsc::channel();
    let ring = Arc::clone(ring);
    std::thread::spawn(move || {
        let block = vec![0u8; BLOCK * FRAME];
        let mut taken = 0;
        for _ in 0..blocks {
            let mut offset = 0;
            while offset < block.len() {
                match write_within(&*ring, &block[offset..], FRAME, limit) {
                    // Full and not waited on: the player's own limit, not
                    // this one's.
                    Ok(0) => {
                        let _ = to.send((taken, None));
                        return;
                    }
                    Ok(frames) => {
                        offset += frames * FRAME;
                        taken += frames;
                    }
                    Err(fault) => {
                        let _ = to.send((taken, Some(fault)));
                        return;
                    }
                }
            }
        }
        let _ = to.send((taken, None));
    });
    from
}

#[test]
fn a_pcm_that_never_plays_fails_the_write_once_the_limit_has_passed() {
    // 24/96 through PipeWire with resampling forbidden and the output held
    // at 48 kHz by another program: the stream starts at three quarters of
    // its half second, takes the last quarter, and nothing ever plays.
    let limit = Duration::from_millis(300);
    let ring = Ring::new(48_000, 36_000, None);
    let _release = Release(Arc::clone(&ring));
    let started = Instant::now();
    let (taken, fault) = play(&ring, 100, limit)
        .recv_timeout(limit + Duration::from_secs(3))
        .expect("the write waited for room that never came, with no limit");
    assert!(
        matches!(fault, Some(Fault::Stalled(waited)) if waited >= limit),
        "it fails as a stall once the limit has passed: {fault:?}"
    );
    assert!(started.elapsed() < limit + Duration::from_secs(1), "within the limit: {:?}", started.elapsed());
    assert_eq!(ring.now().0, 48_000, "the whole buffer went in, and none of it played");
    // Eleven blocks went in whole; the twelfth filled the ring and stalled,
    // and a write that stalls says only that.
    assert_eq!(taken, 11 * BLOCK);
    assert!(
        !ring.waited_without_limit.load(Ordering::Acquire),
        "alsa-lib was never handed more than the ring had room for"
    );
}

#[test]
fn a_pcm_slow_to_start_is_waited_for_and_takes_everything() {
    // A server that has to switch the output's rate, or a wireless output
    // that wakes first: the first room comes late, well inside the limit.
    let limit = Duration::from_secs(2);
    let late = Duration::from_millis(200);
    let ring = Ring::new(48_000, 36_000, Some(late));
    let _release = Release(Arc::clone(&ring));
    let started = Instant::now();
    let (taken, fault) = play(&ring, 30, limit)
        .recv_timeout(limit + Duration::from_secs(3))
        .expect("the write came back");
    assert!(fault.is_none(), "a late start is not a stall: {fault:?}");
    assert_eq!(taken, 30 * BLOCK, "every frame went in");
    assert!(started.elapsed() >= late, "it waited for the room: {:?}", started.elapsed());
    assert!(!ring.waited_without_limit.load(Ordering::Acquire));
}

#[test]
fn below_the_start_threshold_nothing_is_waited_for() {
    // A ring that cannot reach its threshold never starts, and alsa-lib does
    // not wait on one that has not: the write hands back what fitted, then
    // nothing, at once, and the player's own limit for a full sink applies.
    let ring = Ring::new(1_000, 2_000, None);
    let _release = Release(Arc::clone(&ring));
    let started = Instant::now();
    let block = vec![0u8; 1_500 * FRAME];
    assert_eq!(write_within(&*ring, &block, FRAME, LIMIT).unwrap(), 1_000);
    assert_eq!(write_within(&*ring, &block, FRAME, LIMIT).unwrap(), 0);
    assert!(started.elapsed() < Duration::from_millis(500), "nothing waited: {:?}", started.elapsed());
    assert!(!ring.waited_without_limit.load(Ordering::Acquire));
}

#[test]
fn the_reason_names_the_per_app_rule_only_where_it_is_in_place() {
    let waited = Duration::from_millis(5_004);
    let with_rule = reason(waited, true).to_string();
    assert!(with_rule.contains("99-chilpa-bitperfect"), "{with_rule}");
    assert!(with_rule.contains('5'), "{with_rule}");
    let without = reason(waited, false).to_string();
    assert!(!without.contains("99-chilpa-bitperfect"), "{without}");
    assert!(without.contains('5'), "{without}");
    // A device PipeWire does not carry never names it, rule or not.
    for device in ["plughw:1,0", "sysdefault:CARD=1"] {
        let said = stalled(device, waited).to_string();
        assert!(!said.contains("99-chilpa-bitperfect"), "{device}: {said}");
    }
}

#[test]
fn a_rule_is_found_only_by_the_wizard_s_own_name() {
    let folder = std::env::temp_dir().join(format!("chilpa-stall-rules-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    assert!(!rule_in(&folder.join("missing")), "no folder, no rule");
    std::fs::write(folder.join("50-other.conf"), b"").unwrap();
    assert!(!rule_in(&folder), "another rule is not the wizard's");
    std::fs::write(folder.join("99-chilpa-bitperfect-usb.conf"), b"").unwrap();
    assert!(rule_in(&folder));
    std::fs::remove_dir_all(&folder).unwrap();
}
