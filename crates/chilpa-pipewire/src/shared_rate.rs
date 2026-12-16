//! A shared stream that moves PipeWire's graph to the track's rate while
//! Chilpa plays: when the output is locked or the HiFi Wizard's per-app rule
//! is in place (`moves_graph`). Only a graph that nobody else has forced is
//! moved, and the rate goes back only while the graph still runs at the one
//! Chilpa set. The system default is held here too (`open_default`).

use super::{ask, forced_in, held_at, setup, AtRate, Clock, Graph, LOCKED};
use chilpa_audio::format::StreamFormat;
use chilpa_audio::sink::{AudioSink, SinkError};
use std::sync::atomic::Ordering;

/// The note of the rate Chilpa set the graph to for a shared stream, in the
/// session's runtime folder, taken away when the rate goes back. A rate left
/// forced after Chilpa was killed is then told from one another program
/// set: with the note it is Chilpa's own to move and to clear, and without
/// it, it reads as another program's and is left alone.
pub(crate) const NOTE: &str = "chilpa-shared-rate";

/// The rate in the clock's note, if there is one.
fn noted(clock: &dyn Clock) -> Option<u32> {
    let note = clock.note()?;
    std::fs::read_to_string(note).ok()?.trim().parse().ok()
}

/// Writes `rate` in the clock's note, or takes the note away.
fn mark(clock: &dyn Clock, rate: Option<u32>) {
    let Some(note) = clock.note() else { return };
    let _ = match rate {
        Some(rate) => std::fs::write(note, rate.to_string()),
        None => std::fs::remove_file(note),
    };
}

/// Whether the graph is moved to a stream's rate before the stream opens.
///
/// Alone, when DAC passthrough asks for it, and nothing else is read. Shared,
/// when the output is locked or the HiFi Wizard's per-app rule is in place:
/// with the rule PipeWire does not resample Chilpa, so a stream at another
/// rate than the graph's never starts. Then the graph runs at the track's
/// rate while Chilpa plays and PipeWire converts the other programs. Never to
/// a rate the device's card does not list. A card whose rates cannot be told
/// -- HDMI, a Bluetooth or filter sink, a server that did not answer -- is
/// never moved: with the lock alone PipeWire resamples, as with neither, and
/// with the rule the stream may stall and the stall says why.
fn moves_graph(
    exclusive: bool,
    passthrough: bool,
    locked: bool,
    rule: impl Fn() -> bool,
    rate: u32,
    device_rates: impl FnOnce() -> Option<Vec<u32>>,
) -> bool {
    if exclusive {
        return passthrough;
    }
    if !locked && !rule() {
        return false;
    }
    let rates = device_rates();
    let follows = match &rates {
        Some(rates) => rates.contains(&rate),
        // Rates that cannot be told (HDMI, a Bluetooth or filter sink, a
        // server that did not answer) never move the graph: with the rule
        // in place the stream may then stall, and the stall says why.
        None => false,
    };
    chilpa_audio::diagnostics::trace(
        "pipewire",
        "shared_rate",
        format_args!("rate={rate} locked={locked} rates={rates:?} follows={follows}"),
    );
    follows
}

/// [`moves_graph`], then [`held_at`] with what it decided. Carries what
/// `held_at` says and the card's rates when they were read, kept to decide
/// again when a paused stream takes the device back.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hold_for(
    clock: &dyn Clock,
    rate: u32,
    exclusive: bool,
    passthrough: bool,
    locked: bool,
    rule: impl Fn() -> bool,
    device_rates: impl FnOnce() -> Option<Vec<u32>>,
    sandboxed: bool,
) -> (Result<Option<u32>, String>, Option<Vec<u32>>) {
    let mut rates = None;
    let read = || {
        rates = device_rates();
        rates.clone()
    };
    let forcing = moves_graph(exclusive, passthrough, locked, rule, rate, read);
    (held_at(clock, rate, exclusive, forcing, sandboxed), rates)
}

/// Moves the graph to `rate` for a shared stream and carries the rate to put
/// back: 0, the only one it is moved from.
///
/// A shared stream is promised nothing, so the graph is left as it is when
/// its settings cannot be read -- no `pw-metadata`, no PipeWire -- and when
/// another program has it forced. Moving it then left one of the two putting
/// back what the other had set, and the graph pinned after both had quit. A
/// forced rate that matches the note ([`NOTE`]) is Chilpa's own, left behind
/// when it was killed, and is moved like a graph nobody forced.
///
/// Inside a Flatpak (`sandboxed`) a write that the read-back shows dropped
/// holds nothing, as in [`held_at`].
pub(crate) fn shared_hold(clock: &dyn Clock, rate: u32, sandboxed: bool) -> Option<u32> {
    let now = forced_in(&clock.settings()?);
    if now != 0 && noted(clock) != Some(now) {
        chilpa_audio::diagnostics::trace(
            "pipewire",
            "force_rate",
            format_args!("asked={rate} forced_by_another={now}"),
        );
        mark(clock, None);
        return None;
    }
    // Noted before the write, so a kill right after it still leaves the note.
    mark(clock, Some(rate));
    clock.force(rate);
    let settings = clock.settings();
    let dropped = sandboxed && settings.as_deref().is_some_and(|s| forced_in(s) != rate);
    let read_back = settings.is_some();
    chilpa_audio::diagnostics::trace(
        "pipewire",
        "force_rate",
        format_args!("asked={rate} read_back={read_back} dropped={dropped}"),
    );
    if dropped {
        mark(clock, None);
        return None;
    }
    Some(0)
}

/// Gives the graph back after a shared stream held it at `rate`: `before`
/// goes back only while the graph still runs at `rate`. A program that forced
/// another rate since then -- or put its own back, 0 included -- keeps what
/// it set. A graph that cannot be read is left as it is, with the note, so
/// the next stream finds the rate Chilpa's own.
pub(crate) fn release(clock: &dyn Clock, rate: u32, before: u32) {
    let Some(now) = clock.settings().as_deref().map(forced_in) else {
        return;
    };
    if now == rate {
        clock.force(before);
    }
    if noted(clock) == Some(rate) {
        mark(clock, None);
    }
}

/// What a shared stream's hold needs after it opened.
pub(crate) struct Shared {
    /// Whether the graph still follows the stream, asked again when it takes
    /// the device back after a pause: the lock and the rule as they are
    /// then, with the card's rates as read when it opened.
    follows: Box<dyn Fn() -> bool + Send>,
    sandboxed: bool,
}

impl Shared {
    pub(crate) fn new(rate: u32, rates: Option<Vec<u32>>, sandboxed: bool) -> Self {
        let follows = move || {
            let locked = LOCKED.load(Ordering::Relaxed);
            let rule = chilpa_alsa::stall::wizard_rule;
            moves_graph(false, false, locked, rule, rate, || rates.clone())
        };
        Shared {
            follows: Box::new(follows),
            sandboxed,
        }
    }

    /// Holds `clock` at `rate` again after a pause, when the graph still
    /// follows the stream; carries the rate to put back, as [`shared_hold`].
    pub(crate) fn hold(&self, clock: &dyn Clock, rate: u32) -> Option<u32> {
        if !(self.follows)() {
            return None;
        }
        shared_hold(clock, rate, self.sandboxed)
    }
}

/// Where the system default plays, out of `pactl info`, when the server
/// answering is PipeWire: `None` for any other server or none, an empty
/// name when PipeWire names no default sink.
fn pipewire_default_sink(info: &str) -> Option<String> {
    let field = |name: &str| {
        let value = |line: &str| line.trim().strip_prefix(name).map(|v| v.trim().to_string());
        info.lines().find_map(value)
    };
    field("Server Name: ").filter(|server| server.to_lowercase().contains("pipewire"))?;
    Some(field("Default Sink: ").unwrap_or_default())
}

/// Opens the system default with `open`. Shared with every other program:
/// when PipeWire is the server and the graph follows the track
/// ([`default_hold`]), the graph is moved to the track's rate first and given
/// back when the stream lets go, as on PipeWire's own outputs. Anything else,
/// and a stream asked for alone, opens as it did before.
pub fn open_default(
    format: StreamFormat,
    exclusive: bool,
    open: impl FnOnce() -> Result<Box<dyn AudioSink + Send>, SinkError>,
) -> Result<Box<dyn AudioSink + Send>, SinkError> {
    let rate = format.sample_rate_hz;
    let locked = LOCKED.load(Ordering::Relaxed);
    let rule = chilpa_alsa::stall::wizard_rule;
    let sandboxed = chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Flatpak;
    let info = || ask(&["info"]);
    let (before, rates) = default_hold(&Graph, rate, exclusive, locked, rule, info, sandboxed);
    match (open(), before) {
        (Ok(inner), Some(before)) => {
            let shared = Shared::new(rate, rates, sandboxed);
            Ok(Box::new(AtRate::new(inner, rate, before, Some(shared))))
        }
        (Err(e), Some(before)) => {
            release(&Graph, rate, before);
            Err(e)
        }
        (opened, None) => opened,
    }
}

/// [`hold_for`] for the system default, which is never refused. Asked for
/// alone it is opened as it always was, and nothing is read or moved. Only
/// PipeWire's graph is moved, and the server is asked (`info`, `pactl info`)
/// only once the graph would follow: a play that moves nothing asks nobody
/// anything.
fn default_hold(
    clock: &dyn Clock,
    rate: u32,
    exclusive: bool,
    locked: bool,
    rule: impl Fn() -> bool,
    info: impl FnOnce() -> Option<String>,
    sandboxed: bool,
) -> (Option<u32>, Option<Vec<u32>>) {
    if exclusive {
        return (None, None);
    }
    let mut sink = None;
    let mut rates = None;
    let read = || {
        sink = info().as_deref().and_then(pipewire_default_sink);
        let named = sink.as_deref().filter(|name| !name.is_empty());
        rates = named.and_then(setup::sink_rates);
        rates.clone()
    };
    let follows = moves_graph(false, false, locked, rule, rate, read);
    let forcing = follows && sink.is_some();
    chilpa_audio::diagnostics::trace(
        "pipewire",
        "shared_default",
        format_args!("sink={sink:?} forcing={forcing}"),
    );
    let before = held_at(clock, rate, false, forcing, sandboxed)
        .ok()
        .flatten();
    (before, rates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{unasked, Fake, NoGraph, SETTINGS};
    use std::sync::atomic::AtomicBool;

    /// The rates a DAC's card lists, 176.4 kHz not among them.
    fn dac_rates() -> Option<Vec<u32>> {
        Some(vec![44_100, 48_000, 96_000, 192_000])
    }

    #[test]
    fn the_wizard_s_rule_moves_the_graph_for_a_shared_stream() {
        assert!(moves_graph(false, false, false, || true, 96_000, dac_rates));
        // Rates that cannot be told move nothing, rule or not: the stall
        // that may follow says why.
        assert!(!moves_graph(false, false, false, || true, 96_000, || None));
    }

    #[test]
    fn a_locked_output_moves_the_graph_only_to_a_rate_its_card_lists() {
        // A card that lists the rate: the rule is not looked for.
        assert!(moves_graph(false, false, true, unasked, 96_000, dac_rates));
        // HDMI, a Bluetooth or filter sink, a server that did not answer:
        // the lock alone leaves the graph to PipeWire.
        assert!(!moves_graph(false, false, true, || false, 96_000, || None));
        // With the rule as well: still nothing on rates that cannot be told.
        assert!(!moves_graph(false, false, true, || true, 96_000, || None));
    }

    #[test]
    fn without_the_rule_or_the_lock_a_shared_stream_moves_nothing() {
        // As before: PipeWire resamples Chilpa to the graph's rate, DAC
        // passthrough or not, and the device is not asked anything.
        for passthrough in [false, true] {
            let moves = moves_graph(false, passthrough, false, || false, 96_000, unasked);
            assert!(!moves);
        }
        let clock = Fake::new(true);
        assert_eq!(held_at(&clock, 96_000, false, false, false), Ok(None));
        assert!(clock.written.borrow().is_empty(), "untouched");
    }

    #[test]
    fn exclusive_is_decided_by_dac_passthrough_alone() {
        // Neither the lock nor the rule is read for a stream asked for alone.
        for passthrough in [false, true] {
            for locked in [false, true] {
                let moves = moves_graph(true, passthrough, locked, unasked, 176_400, unasked);
                assert_eq!(moves, passthrough);
            }
        }
    }

    #[test]
    fn a_rate_the_device_does_not_take_is_left_to_pipewire() {
        let locked = moves_graph(false, false, true, unasked, 176_400, dac_rates);
        let rule = moves_graph(false, false, false, || true, 176_400, dac_rates);
        let both = moves_graph(false, false, true, || true, 176_400, dac_rates);
        assert!(!locked && !rule && !both);
        assert!(moves_graph(false, false, true, unasked, 192_000, dac_rates));
    }

    #[test]
    fn what_moves_a_shared_graph_is_the_decision_not_dac_passthrough() {
        // DAC passthrough is for a stream asked for alone. Passed straight to
        // `held_at`, it would move the graph for every shared stream.
        let clock = Fake::new(true);
        let held = hold_for(&clock, 96_000, false, true, false, || false, unasked, false);
        assert_eq!(held, (Ok(None), None));
        // Locked, a card whose rates cannot be told, no rule: nothing.
        let held = hold_for(&clock, 96_000, false, true, true, || false, || None, false);
        assert_eq!(held, (Ok(None), None));
        assert!(clock.written.borrow().is_empty(), "untouched");
        // Locked, a card that lists the rate: moved, its rates kept.
        let held = hold_for(
            &clock, 96_000, false, false, true, unasked, dac_rates, false,
        );
        assert_eq!(held, (Ok(Some(0)), dac_rates()));
        assert_eq!(*clock.written.borrow(), [96_000]);
    }

    #[test]
    fn the_system_default_asked_for_alone_moves_nothing() {
        // PipeWire answering with no default sink named: rates unknown.
        let pipewire = || Some("Server Name: PulseAudio (on PipeWire 1.4.9)\n".to_string());
        let clock = Fake::new(true);
        // Asked for alone, nothing is read or moved, lock and rule or not.
        let alone = default_hold(&clock, 96_000, true, true, || true, unasked, false);
        assert_eq!(alone, (None, None));
        // Shared and locked, without the rule and the rates unknown: nothing.
        let locked = default_hold(&clock, 96_000, false, true, || false, pipewire, false);
        assert_eq!(locked, (None, None));
        // Another server than PipeWire has no graph to move.
        let pulse = || Some("Server Name: pulseaudio\nDefault Sink: card\n".to_string());
        let other = default_hold(&clock, 96_000, false, true, || true, pulse, false);
        assert_eq!(other, (None, None));
        assert!(clock.written.borrow().is_empty(), "untouched");
        // With the rule and the rates unknown: still nothing.
        let rule = default_hold(&clock, 96_000, false, false, || true, pipewire, false);
        assert_eq!(rule, (None, None));
        assert!(clock.written.borrow().is_empty(), "untouched");
    }

    /// The graph's settings with `rate` forced.
    fn forced_at(rate: u32) -> String {
        SETTINGS.replace(
            "force-rate' value:'0'",
            &format!("force-rate' value:'{rate}'"),
        )
    }

    #[test]
    fn a_rate_another_program_forced_is_left_alone() {
        // Another program held the graph at 48 kHz and Chilpa moved it to 96:
        // the other put its 0 back under Chilpa's stream, Chilpa then put back
        // 48000, and the graph stayed pinned after both had quit.
        let clock = Fake::new(true);
        *clock.settings.borrow_mut() = forced_at(48_000);
        assert_eq!(held_at(&clock, 96_000, false, true, false), Ok(None));
        assert!(clock.written.borrow().is_empty(), "untouched");
        // Inside a Flatpak the write is dropped: nothing was set, nothing
        // goes back, and the stream plays as before.
        let sandbox = Fake::new(false);
        assert_eq!(held_at(&sandbox, 96_000, false, true, true), Ok(None));
        let written = sandbox.written.borrow().clone();
        assert_eq!(written, [96_000], "only the write that was dropped");
        // No graph to read: nothing is written and nothing goes back.
        let none = NoGraph(Vec::new().into());
        assert_eq!(held_at(&none, 96_000, false, true, false), Ok(None));
        assert!(none.0.borrow().is_empty());
    }

    #[test]
    fn a_rate_chilpa_left_behind_is_its_own_to_move_and_clear() {
        // Killed, or out of memory, while a shared stream held 96 kHz: the
        // graph still runs at it, and the note says it is Chilpa's.
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join(NOTE);
        let clock = Fake {
            note: Some(note.clone()),
            ..Fake::new(true)
        };
        std::fs::write(&note, "96000").unwrap();
        *clock.settings.borrow_mut() = forced_at(96_000);
        let held = held_at(&clock, 44_100, false, true, false);
        assert_eq!(held, Ok(Some(0)), "0 goes back, not the rate left behind");
        assert_eq!(noted(&clock), Some(44_100));
        release(&clock, 44_100, 0);
        assert_eq!(*clock.written.borrow(), [44_100, 0]);
        assert!(!note.exists(), "the note goes with the rate");
        // Without the note the same 96 kHz is another program's.
        let other = Fake {
            note: Some(note.clone()),
            ..Fake::new(true)
        };
        *other.settings.borrow_mut() = forced_at(96_000);
        assert_eq!(held_at(&other, 44_100, false, true, false), Ok(None));
        assert!(other.written.borrow().is_empty(), "left alone");
        // A note of a rate the graph no longer runs at is taken away.
        std::fs::write(&note, "88200").unwrap();
        assert_eq!(held_at(&other, 44_100, false, true, false), Ok(None));
        assert!(!note.exists());
        // A graph that cannot be read when the stream lets go is not written
        // blind, and the note stays for the next stream to find.
        let deaf = Fake {
            deaf_after_write: true,
            note: Some(note.clone()),
            ..Fake::new(true)
        };
        assert_eq!(held_at(&deaf, 96_000, false, true, false), Ok(Some(0)));
        release(&deaf, 96_000, 0);
        assert_eq!(*deaf.written.borrow(), [96_000]);
        assert_eq!(noted(&deaf), Some(96_000));
    }

    impl Clock for &Fake {
        fn settings(&self) -> Option<String> {
            (**self).settings()
        }

        fn force(&self, rate: u32) {
            (**self).force(rate)
        }

        fn note(&self) -> Option<std::path::PathBuf> {
            (**self).note()
        }
    }

    /// A device that takes whatever it is handed.
    struct Silent;

    impl AudioSink for Silent {
        fn format(&self) -> StreamFormat {
            StreamFormat::new(chilpa_audio::format::SampleFormat::S16, 96_000, 2)
        }

        fn write(&mut self, frames: &[u8]) -> Result<usize, SinkError> {
            Ok(frames.len())
        }

        fn close(&mut self) -> Result<(), SinkError> {
            Ok(())
        }
    }

    /// A shared stream holding `clock` at 96 kHz, followed while `follows`.
    fn shared_at_96(clock: &Fake, follows: std::sync::Arc<AtomicBool>) -> AtRate<Silent, &Fake> {
        let before = held_at(clock, 96_000, false, true, false)
            .unwrap()
            .expect("held");
        let follows: Box<dyn Fn() -> bool + Send> =
            Box::new(move || follows.load(Ordering::Relaxed));
        let shared = Shared {
            follows,
            sandboxed: false,
        };
        let inner = Some(Silent);
        AtRate {
            inner,
            clock,
            rate: 96_000,
            before,
            holding: true,
            shared: Some(shared),
        }
    }

    #[test]
    fn a_shared_stream_gives_back_only_the_rate_it_still_holds() {
        let follows = std::sync::Arc::new(AtomicBool::new(true));
        let clock = Fake::new(true);
        drop(shared_at_96(&clock, follows.clone()));
        assert_eq!(
            *clock.written.borrow(),
            [96_000, 0],
            "what was there goes back"
        );
        // Another program forced 192 kHz since, or put back its own 0: what
        // it set stays, through a pause and on close.
        for since in [192_000, 0] {
            for paused in [false, true] {
                let clock = Fake::new(true);
                let mut held = shared_at_96(&clock, follows.clone());
                *clock.settings.borrow_mut() = forced_at(since);
                if paused {
                    held.suspend().unwrap();
                }
                drop(held);
                assert_eq!(
                    *clock.written.borrow(),
                    [96_000],
                    "since={since} paused={paused}"
                );
                assert_eq!(forced_in(&clock.settings().unwrap()), since);
            }
        }
    }

    #[test]
    fn a_paused_shared_stream_decides_again_when_it_takes_the_device_back() {
        let follows = std::sync::Arc::new(AtomicBool::new(true));
        let clock = Fake::new(true);
        let mut held = shared_at_96(&clock, follows.clone());
        held.suspend().unwrap();
        assert_eq!(
            forced_in(&clock.settings().unwrap()),
            0,
            "given back in the pause"
        );
        // The lock was turned off in the pause: the resume moves nothing.
        follows.store(false, Ordering::Relaxed);
        held.wake().unwrap();
        drop(held);
        assert_eq!(*clock.written.borrow(), [96_000, 0]);
        // Still followed: held again, and given back on close.
        follows.store(true, Ordering::Relaxed);
        let clock = Fake::new(true);
        let mut held = shared_at_96(&clock, follows.clone());
        held.suspend().unwrap();
        held.wake().unwrap();
        drop(held);
        assert_eq!(*clock.written.borrow(), [96_000, 0, 96_000, 0]);
        // Another program forced 48 kHz in the pause: it keeps it.
        let clock = Fake::new(true);
        let mut held = shared_at_96(&clock, follows);
        held.suspend().unwrap();
        *clock.settings.borrow_mut() = forced_at(48_000);
        held.wake().unwrap();
        drop(held);
        assert_eq!(*clock.written.borrow(), [96_000, 0]);
        assert_eq!(forced_in(&clock.settings().unwrap()), 48_000);
    }

    #[test]
    fn a_stream_asked_for_alone_holds_and_gives_back_as_before() {
        // Exclusive is untouched: it puts back what was there whatever the
        // graph reads, on a pause and on close, and takes it on a resume.
        let clock = Fake::new(true);
        let before = held_at(&clock, 96_000, true, true, false)
            .unwrap()
            .expect("held");
        let inner = Some(Silent);
        let mut held = AtRate {
            inner,
            clock: &clock,
            rate: 96_000,
            before,
            holding: true,
            shared: None,
        };
        held.suspend().unwrap();
        held.wake().unwrap();
        *clock.settings.borrow_mut() = forced_at(48_000);
        drop(held);
        assert_eq!(*clock.written.borrow(), [96_000, 0, 96_000, 0]);
    }

    #[test]
    fn the_system_default_follows_only_on_pipewire() {
        let dac = "alsa_output.usb-Fosi_Audio_ZH3-00.analog-stereo";
        let server = "Server Name: PulseAudio (on PipeWire 1.4.9)\n";
        let socket = "Server String: /run/user/1000/pulse/native\n";
        let info = format!("{socket}{server}Default Sink: {dac}\n");
        assert_eq!(pipewire_default_sink(&info).as_deref(), Some(dac));
        assert_eq!(pipewire_default_sink(server).as_deref(), Some(""));
        let pulse = "Server Name: pulseaudio\nDefault Sink: card\n";
        assert_eq!(pipewire_default_sink(pulse), None);
        assert_eq!(pipewire_default_sink(""), None);
    }
}
