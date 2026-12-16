//! PipeWire: PCM through its ALSA plugin, native DSD through an owned stream.
//!
//! PCM takes the same road `chilpa-alsa` already drives. Native DSD uses
//! `audio/dsd` with exact format and destination checks in this crate.
//!
//! **A sink is named per stream, and nothing global is touched.** The plugin
//! takes arguments -- `pipewire:NODE=<name>,EXCLUSIVE=1` -- so the stream
//! goes where it was told without setting an environment variable and
//! without repointing the machine's default. QBZ did both: it wrote
//! `PIPEWIRE_NODE`, which is one variable shared by every stream in the
//! process, and it ran `pactl set-default-sink` and deliberately never put
//! it back, so choosing an output in the player moved the whole desktop's
//! sound. Neither is here.
//!
//! **`EXCLUSIVE=1` is what makes bit-perfect possible.** With it the node is
//! this stream's alone and the graph hands the samples over; without it they
//! are mixed with everything else and resampled to the graph's rate. So the
//! stack promises `Depends` and means it: it is exact when asked for
//! exclusively and not otherwise.

use chilpa_audio::backend::{BackendInfo, BackendKind, BackendOutput, Fidelity, OutputBackend};
use chilpa_audio::format::StreamFormat;
use chilpa_audio::sink::{AudioSink, SinkError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod busy;
pub mod setup;
#[cfg(target_os = "linux")]
mod dsd;
mod shared_rate;

pub use shared_rate::open_default;
use shared_rate::{hold_for, release, shared_hold, Shared, NOTE};

static FORCING: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicBool = AtomicBool::new(false);

/// Whether the graph is set to each track's rate while Chilpa has a sink
/// alone, instead of refusing a rate the graph does not allow: the DAC then
/// receives what the file holds. Off, the settings of the machine are left
/// as they are.
pub fn set_forcing_rate(on: bool) {
    FORCING.store(on, Ordering::Relaxed);
}

/// Whether the output is locked. A shared stream then moves the graph to
/// its rate as well, as it does with the HiFi Wizard's per-app rule in
/// place (`moves_graph`).
pub fn set_output_locked(on: bool) {
    LOCKED.store(on, Ordering::Relaxed);
}

/// How long a question to the server may take before it is given up on.
///
/// QBZ asked `pactl` with no limit, so a wedged daemon froze the refresh --
/// and the refresh runs while somebody is looking at the window. A server
/// that cannot answer in two seconds is not going to.
const PATIENCE: Duration = Duration::from_secs(2);

/// The PipeWire graph.
pub struct PipeWire;

/// One sink, as the server describes it.
struct Sink {
    /// `node.name`, which is what the plugin is given.
    name: String,
    /// What a person reads: "Fosi Audio ZH3 Analog Stereo".
    description: String,
}

/// Asks the server what sinks it has.
///
/// Through `pactl`, which is the one interface that answers whether PipeWire
/// or PulseAudio is behind it. Empty when it is not there or does not answer
/// in time, and that is not an error here: `info` is what says whether the
/// stack exists, and it asks the same question.
fn sinks() -> Vec<Sink> {
    let Some(text) = ask(&["list", "sinks"]) else { return Vec::new() };
    let mut out = Vec::new();
    let mut name = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("Name: ") {
            name = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Description: ") {
            if !name.is_empty() {
                out.push(Sink { name: std::mem::take(&mut name), description: v.trim().to_string() });
            }
        }
    }
    out
}

/// Runs `pactl` and gives back what it said, or nothing.
fn ask(args: &[&str]) -> Option<String> {
    run("pactl", args)
}

/// Runs a PipeWire or PulseAudio tool and gives back what it said, or
/// nothing.
///
/// It is killed when it runs past `PATIENCE`. A child that is waited on
/// forever is the difference between a window that is slow and a window that
/// is stuck.
fn run(program: &str, args: &[&str]) -> Option<String> {
    run_for(program, args, PATIENCE)
}

/// [`run`] with a patience of its own, for a question asked where waiting
/// costs more than two seconds can.
fn run_for(program: &str, args: &[&str], patience: Duration) -> Option<String> {
    let mut child = std::process::Command::new(program)
        .args(args)
        // In C, because the field names are what gets read and `pactl`
        // translates them into whatever the desktop speaks. Without this,
        // the parser finds nothing anywhere but an English machine and the
        // stack reports itself missing -- on the machine where it is plainly
        // running, with the window falling back to the one that resamples.
        // Nothing read here is shown to anybody, so pinning the language of
        // what gets parsed costs nothing.
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // Read while it runs. An answer longer than the pipe holds -- 64 KiB,
    // a score of outputs in `pactl list sinks` -- waits to be read, and
    // waiting for the program to end first waited until the patience ran
    // out and the stack said it was missing.
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || read_capped(&mut stdout));
    let deadline = std::time::Instant::now() + patience;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Err(_) => return None,
        }
    }
    reader.join().ok()?
}

/// The most of a tool's answer that is kept. A server with a runaway list of
/// sinks does not get to grow this process with it: `pactl list sinks` says
/// about two kilobytes per sink, so this holds hundreds of them.
const MOST_BYTES: u64 = 1 << 20;

/// What the tool said, up to [`MOST_BYTES`] of it. The rest is read and
/// dropped so the tool can finish instead of blocking on a full pipe, and
/// a cut that falls inside a character keeps what was whole before it.
fn read_capped(stdout: &mut impl std::io::Read) -> Option<String> {
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(&mut *stdout, MOST_BYTES), &mut bytes).ok()?;
    let _ = std::io::copy(stdout, &mut std::io::sink());
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// One key out of `pw-metadata`'s account of the settings.
fn setting(settings: &str, key: &str) -> Option<String> {
    settings.lines().find_map(|line| {
        let after = line.split_once(&format!("key:'{key}'"))?.1;
        let value = after.split_once("value:'")?.1;
        value.split_once('\'').map(|(v, _)| v.to_string())
    })
}

/// `clock.force-rate` in `pw-metadata`'s account of the settings; 0 is not
/// forced.
fn forced_in(settings: &str) -> u32 {
    setting(settings, "clock.force-rate").and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

/// Sets `clock.force-rate`. Whether it took is read back where it matters
/// ([`held_at`]), not assumed.
fn force_rate(rate: u32) {
    let _ = run("pw-metadata", &["-n", "settings", "0", "clock.force-rate", &rate.to_string()]);
}

/// The graph's clock settings, as they are read and written.
trait Clock {
    /// What `pw-metadata -n settings` prints now, if it answers.
    fn settings(&self) -> Option<String>;
    /// Writes `clock.force-rate`.
    fn force(&self, rate: u32);
    /// Where the rate set for a shared stream is noted ([`NOTE`]); `None`
    /// keeps no note.
    fn note(&self) -> Option<std::path::PathBuf> {
        None
    }
}

/// The running graph's clock, through `pw-metadata`.
struct Graph;

impl Clock for Graph {
    fn settings(&self) -> Option<String> {
        run("pw-metadata", &["-n", "settings"])
    }

    fn force(&self, rate: u32) {
        force_rate(rate)
    }

    fn note(&self) -> Option<std::path::PathBuf> {
        chilpa_dirs::runtime().map(|dir| dir.join(NOTE))
    }
}

/// Holds the graph at `rate` when `forcing` (`moves_graph`), and says
/// whether a stream asked for alone reaches the device untouched. `Ok`
/// carries the rate to put back when the stream closes, if one was set;
/// `Err` says why the stream would be resampled, with whatever was set
/// already put back.
///
/// A shared stream is never refused, and is held by [`shared_hold`].
///
/// A stream asked for alone passes through untouched only if the graph can
/// run at the stream's rate, and the graph switches only to the rates in
/// `clock.allowed-rates` -- and to none when `clock.force-rate` is set. Any
/// other rate is resampled, exclusive or not.
///
/// Inside a Flatpak (`sandboxed`), what was set is read back before
/// anything is promised. WirePlumber lets a program in a Flatpak read the
/// graph's settings and not change them (`find-flatpak-access.lua` grants it
/// `rx`), and `pw-metadata` writes without saying it was refused: the rate
/// stayed where it was, the check found the graph unable to switch, and the
/// reason given was a rate missing from `default.clock.allowed-rates`, for
/// a rate that was never set. Only a read-back that names another rate says
/// the write was dropped; one that failed says nothing about it, so what
/// was there before is given back as it is elsewhere. Outside a Flatpak
/// nothing is read into the write: what was there goes back on every
/// refusal and when the stream closes.
fn held_at(
    clock: &dyn Clock,
    rate: u32,
    exclusive: bool,
    forcing: bool,
    sandboxed: bool,
) -> Result<Option<u32>, String> {
    if !exclusive {
        return Ok(if forcing {
            shared_hold(clock, rate, sandboxed)
        } else {
            None
        });
    }
    let was = forcing.then(|| clock.settings().as_deref().map(forced_in).unwrap_or(0));
    if was.is_some() {
        clock.force(rate);
    }
    let settings = clock.settings();
    let dropped = sandboxed && was.is_some() && settings.as_deref().is_some_and(|s| forced_in(s) != rate);
    if was.is_some() {
        chilpa_audio::diagnostics::trace(
            "pipewire",
            "force_rate",
            format_args!("asked={rate} read_back={} dropped={dropped}", settings.is_some()),
        );
    }
    let before = if dropped { None } else { was };
    let rates = settings.as_deref().and_then(rates_in);
    match untouched_at(rate, rates.as_deref()) {
        Ok(()) => Ok(before),
        Err(why) => {
            if let Some(before) = before {
                clock.force(before);
            }
            Err(match rates {
                Some(rates) if dropped => not_set(rate, &rates),
                _ => why,
            })
        }
    }
}

/// Why a rate the graph refused to be set to would be resampled.
fn not_set(rate: u32, rates: &[u32]) -> String {
    let rates: Vec<String> = rates.iter().map(u32::to_string).collect();
    chilpa_i18n::t_args(
        "Chilpa could not set PipeWire's graph to {} Hz: its settings can be read from here but \
         not changed, which is all a sandboxed program is allowed. The graph only runs at {} Hz, \
         so this track would be resampled; add its rate to default.clock.allowed-rates, or \
         choose the card itself",
        &[&rate.to_string(), &rates.join(", ")],
    )
}

/// Why nothing in this stack can be opened: what it opens -- the ALSA
/// plugin's `pipewire:` PCM and the native DSD stream -- connects to
/// PipeWire's own socket, and that socket is not here.
fn no_native_socket() -> String {
    chilpa_i18n::t(
        "PipeWire's own socket, which Chilpa plays through, cannot be reached from here; inside a \
         Flatpak, allow it with: flatpak override --user --filesystem=xdg-run/pipewire-0 \
         app.chilpa.Chilpa",
    )
}

/// A sink with the graph held at its rate. The rate that was set before
/// goes back when the stream closes, and while it lets go of the device in
/// a long pause.
struct AtRate<S, C: Clock = Graph> {
    // Option so Drop can close the PCM before giving the graph clock back.
    // Rust otherwise runs this type's Drop body before dropping its fields.
    inner: Option<S>,
    clock: C,
    rate: u32,
    before: u32,
    holding: bool,
    /// A shared stream's; `None` for one asked for alone, which holds the
    /// graph as it always has.
    shared: Option<Shared>,
}

impl<S> AtRate<S> {
    fn new(inner: S, rate: u32, before: u32, shared: Option<Shared>) -> Self {
        AtRate {
            inner: Some(inner),
            clock: Graph,
            rate,
            before,
            holding: true,
            shared,
        }
    }
}

impl<S, C: Clock> AtRate<S, C> {
    fn inner(&self) -> &S {
        self.inner.as_ref().expect("the sink exists until drop")
    }

    fn inner_mut(&mut self) -> &mut S {
        self.inner.as_mut().expect("the sink exists until drop")
    }

    /// Gives the graph back: what was there, for a stream asked for alone;
    /// for a shared one, only while it holds the graph, and by [`release`].
    fn let_go(&mut self) {
        match self.shared {
            None => self.clock.force(self.before),
            Some(_) if self.holding => release(&self.clock, self.rate, self.before),
            Some(_) => {}
        }
        self.holding = false;
    }

    /// Takes the graph again after a pause. A shared stream decides again
    /// and holds it as it did when it opened ([`Shared::hold`]).
    fn hold_again(&mut self) {
        let Some(shared) = &self.shared else {
            self.clock.force(self.rate);
            self.holding = true;
            return;
        };
        let held = shared.hold(&self.clock, self.rate);
        self.holding = held.is_some();
        self.before = held.unwrap_or(self.before);
    }
}

impl<S: AudioSink, C: Clock> AudioSink for AtRate<S, C> {
    fn format(&self) -> StreamFormat {
        self.inner().format()
    }
    fn write(&mut self, frames: &[u8]) -> Result<usize, SinkError> {
        self.inner_mut().write(frames)
    }
    fn close(&mut self) -> Result<(), SinkError> {
        self.inner_mut().close()
    }
    fn drain(&mut self, give_up: &dyn Fn() -> bool) -> Result<(), SinkError> {
        self.inner_mut().drain(give_up)
    }
    fn drain_observed(&mut self, give_up: &dyn Fn() -> bool, held: &dyn Fn(u64)) -> Result<(), SinkError> {
        self.inner_mut().drain_observed(give_up, held)
    }
    fn held(&self) -> u64 {
        self.inner().held()
    }
    fn flush(&mut self) -> Result<(), SinkError> {
        self.inner_mut().flush()
    }
    fn set_paused(&mut self, paused: bool) -> Result<(), SinkError> {
        self.inner_mut().set_paused(paused)
    }
    fn suspend(&mut self) -> Result<(), SinkError> {
        self.inner_mut().suspend()?;
        self.let_go();
        Ok(())
    }
    fn wake(&mut self) -> Result<(), SinkError> {
        self.hold_again();
        self.inner_mut().wake()
    }
}

impl<S, C: Clock> Drop for AtRate<S, C> {
    fn drop(&mut self) {
        // The card must no longer be running on this graph before its forced
        // rate is removed.  Resetting first leaves a live 176.4 kHz PCM on a
        // graph that is already free to switch back to 48 kHz.
        drop(self.inner.take());
        if self.holding {
            self.let_go();
        }
    }
}

/// The rates in `pw-metadata`'s account of the settings.
fn rates_in(settings: &str) -> Option<Vec<u32>> {
    let value = |key: &str| setting(settings, key);
    let forced = value("clock.force-rate").and_then(|v| v.trim().parse::<u32>().ok());
    if let Some(rate) = forced.filter(|r| *r > 0) {
        return Some(vec![rate]);
    }
    let allowed: Vec<u32> = value("clock.allowed-rates")
        .unwrap_or_default()
        .split(|c: char| c == ',' || c == '[' || c == ']' || c.is_whitespace())
        .filter_map(|r| r.parse().ok())
        .collect();
    if !allowed.is_empty() {
        return Some(allowed);
    }
    value("clock.rate").and_then(|v| v.trim().parse().ok()).map(|r| vec![r])
}

/// Whether a stream at `rate`, asked for alone, reaches the device untouched,
/// and if not, what to tell somebody.
///
/// `EXCLUSIVE=1` keeps other programs off the node; it does not stop the
/// graph resampling a rate it cannot switch to. So a 176.4 kHz track -- or
/// DSD64 over DoP, which travels at 176.4 kHz and turns into noise when
/// resampled -- went through a graph allowed only up to 96 and 192, and the
/// verdict said bit-perfect because the output had been asked for alone.
fn untouched_at(rate: u32, rates: Option<&[u32]>) -> Result<(), String> {
    match rates {
        Some(rates) if rates.contains(&rate) => Ok(()),
        Some(rates) => {
            let rates: Vec<String> = rates.iter().map(u32::to_string).collect();
            Err(chilpa_i18n::t_args(
                "PipeWire's graph only runs at {} Hz, so {} Hz would be resampled; add it to \
                 default.clock.allowed-rates, or choose the card itself",
                &[&rates.join(", "), &rate.to_string()],
            ))
        }
        None => Err(chilpa_i18n::t(
            "the rates PipeWire's graph may run at could not be read, so nothing can be \
             promised untouched",
        )),
    }
}

/// What the stack says about itself, out of who answers `pactl` and whether
/// PipeWire's own socket is here.
///
/// What this stack needs is a server that answers and a PCM that reaches it.
/// Asking for what it actually needs, rather than looking for a daemon by
/// name, is what stops a stack being called missing when something else is
/// providing it. And `pactl` alone does not prove the second half: it
/// answers through the PulseAudio socket, so inside a Flatpak given only
/// that one it says "PulseAudio (on PipeWire ...)" while the `pipewire:` PCM
/// and the native DSD stream, which connect to PipeWire's own socket, cannot
/// open. The stack was offered there and failed on every track.
fn stack_info(name: &str, native_socket: bool) -> BackendInfo {
    if name.is_empty() {
        return BackendInfo::missing(
            BackendKind::PipeWire,
            chilpa_i18n::t("no sound server answered; install pipewire and pipewire-pulse"),
        );
    }
    if !name.to_lowercase().contains("pipewire") {
        return BackendInfo::missing(
            BackendKind::PipeWire,
            chilpa_i18n::t_args("the server answering is {}, not PipeWire", &[name]),
        );
    }
    if !native_socket {
        return BackendInfo::missing(BackendKind::PipeWire, no_native_socket());
    }
    BackendInfo {
        kind: BackendKind::PipeWire,
        present: true,
        missing: String::new(),
        provider: String::new(),
        fidelity: Fidelity::Depends,
        caveat: chilpa_i18n::t(
            "PipeWire passes the samples through untouched only when it hands the output over \
             to one program at a time. Chilpa asks for that whenever bit-perfect or exclusive \
             mode is on. With both off the graph mixes this with everything else and resamples \
             the result to whatever rate it is running at.",
        ),
    }
}

/// Whoever is answering the protocol, out of `pactl info`.
///
/// Worth saying: on a machine where PipeWire answers for PulseAudio and for
/// JACK as well, choosing one of those is not a shorter path, and only this
/// line can tell somebody that.
fn server() -> String {
    let Some(text) = ask(&["info"]) else { return String::new() };
    for line in text.lines() {
        if let Some(v) = line.trim().strip_prefix("Server Name: ") {
            return v.trim().to_string();
        }
    }
    String::new()
}

impl OutputBackend for PipeWire {
    fn inspect(&self, id: &str) -> chilpa_audio::evidence::Inspection {
        chilpa_audio::evidence::Inspection::convertible(self.kind().key(),id,self.generation(),&chilpa_audio::capture::capabilities())
    }
    fn kind(&self) -> BackendKind {
        BackendKind::PipeWire
    }

    fn info(&self) -> BackendInfo {
        // Asked of a Flatpak only: elsewhere the library finds its socket
        // through settings this crate does not read.
        stack_info(&server(), !chilpa_dirs::pipewire_out_of_reach())
    }

    /// A server takes whatever it is handed and makes it fit, so there is
    /// nothing here that would refuse a format. What it does to the samples
    /// on the way is the stack's fidelity, said where an output is chosen
    /// rather than smuggled in as a capability.
    ///
    /// Measuring for real would mean opening the sink, and opening one to
    /// measure it takes it from whoever is using it -- which is exactly what
    /// a listing must never do.
    fn caps(&self, _id: &str) -> Result<chilpa_audio::negotiate::DeviceCaps, SinkError> {
        Ok(chilpa_audio::capture::capabilities())
    }

    #[cfg(target_os = "linux")]
    fn untouched_caps(&self, id: &str) -> Option<chilpa_audio::negotiate::DeviceCaps> {
        dsd::capabilities(id)
    }

    fn outputs(&self) -> Vec<BackendOutput> {
        sinks()
            .into_iter()
            .map(|s| BackendOutput {
                label: if s.description.is_empty() { s.name.clone() } else { s.description },
                detail: s.name.clone(),
                id: s.name,
                // The path can be exact, and whether it is comes down to
                // asking for the output exclusively. Saying it flatly cannot
                // be would be as wrong as saying it always is.
                bit_perfect: true,
            })
            .collect()
    }

    fn open(
        &self,
        id: &str,
        format: StreamFormat,
        exclusive: bool,
    ) -> Result<Box<dyn AudioSink + Send>, SinkError> {
        self.open_following(id, format, exclusive, true)
    }

    /// The default check, through a sink that leaves a shared graph alone
    /// whatever the lock and the rule say: checking every format an output
    /// takes moved the desktop's rate once for each.
    fn check(
        &self,
        id: &str,
        format: StreamFormat,
        exclusive: bool,
    ) -> Result<(StreamFormat, chilpa_audio::evidence::Observation), SinkError> {
        let mut sink = self.open_following(id, format, exclusive, false)?;
        let opened = sink.format();
        let observation = self.observation(id);
        sink.close()?;
        Ok((opened, observation))
    }
}

impl PipeWire {
    /// [`OutputBackend::open`]; with `follow` false a shared stream never
    /// moves the graph. A stream asked for alone is the same either way.
    fn open_following(
        &self,
        id: &str,
        format: StreamFormat,
        exclusive: bool,
        follow: bool,
    ) -> Result<Box<dyn AudioSink + Send>, SinkError> {
        // What `info` checks inside a Flatpak, checked again for an output
        // remembered from before: without PipeWire's own socket the PCM
        // fails, and its error reads as another program holding the output.
        if chilpa_dirs::pipewire_out_of_reach() {
            return Err(SinkError::Backend(no_native_socket()));
        }
        #[cfg(target_os = "linux")]
        if format.sample_format.is_dsd() {
            return dsd::DsdSink::open(id, format, exclusive)
                .map(|sink| Box::new(sink) as Box<dyn AudioSink + Send>);
        }
        // A sink that is gone has to be caught here. The plugin does not
        // fail on a name it cannot find: it quietly plays to the default
        // instead, so an unplugged DAC would come out of the laptop speakers
        // with the window still naming the DAC.
        if !sinks().iter().any(|s| s.name == id) {
            return Err(SinkError::Backend(chilpa_i18n::t_args(
                "PipeWire has no output called \"{}\" any more",
                &[id],
            )));
        }
        // Held at the track's rate, when asked to: set before the check, so
        // the check reads what the graph really took. Shared, when the graph
        // follows the track.
        let rate = format.sample_rate_hz;
        let sandboxed = chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Flatpak;
        let passthrough = FORCING.load(Ordering::Relaxed);
        let locked = follow && LOCKED.load(Ordering::Relaxed);
        let rule = || follow && chilpa_alsa::stall::wizard_rule();
        let rates = || setup::sink_rates(id);
        let (held, rates) = hold_for(
            &Graph,
            rate,
            exclusive,
            passthrough,
            locked,
            rule,
            rates,
            sandboxed,
        );
        let before = held.map_err(SinkError::Backend)?;
        let give_back = || match before {
            Some(before) if exclusive => force_rate(before),
            Some(before) => release(&Graph, rate, before),
            None => {}
        };
        let pcm = if exclusive {
            format!("pipewire:NODE={id},EXCLUSIVE=1")
        } else {
            format!("pipewire:NODE={id}")
        };
        let opened = chilpa_alsa::AlsaSink::open_pcm(&pcm, format);
        if opened.is_err() {
            give_back();
        }
        match opened {
            Ok(inner) => Ok(match before {
                Some(before) => {
                    let shared = (!exclusive).then(|| Shared::new(rate, rates, sandboxed));
                    Box::new(AtRate::new(inner, rate, before, shared))
                }
                None => Box::new(inner),
            }),
            // The sink is still listed and it would not open, which on an
            // exclusive ask means somebody else has it. ALSA says that as
            // "snd_pcm_hw_params failed with error 'No such file or
            // directory'", and nobody can act on that. What somebody can act
            // on is knowing which program is holding the output, by name
            // when the server can say it. ALSA's words go to the trace.
            Err(e) if exclusive => {
                chilpa_audio::diagnostics::trace("pipewire", "refused", format_args!("reason={e}"));
                Err(busy::refused(
                    id,
                    0,
                    chilpa_i18n::t_args(
                        "another program is using \"{}\"; close it, or turn bit-perfect and exclusive mode off to share it ({})",
                        &[id, &e.to_string()],
                    ),
                ))
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "changes the running graph's clock.force-rate and sets it back; plays nothing"]
    fn the_forced_rate_is_set_and_given_back() {
        let forced = || Graph.settings().as_deref().map(forced_in).unwrap_or(0);
        let before = forced();
        force_rate(176_400);
        assert_eq!(forced(), 176_400);
        assert_eq!(Graph.settings().as_deref().and_then(rates_in), Some(vec![176_400]), "the check reads the forced rate");
        force_rate(before);
        assert_eq!(forced(), before, "what was there goes back");
    }

    /// A graph's clock kept in memory: `writable` false is a Flatpak's
    /// program, whose writes WirePlumber drops without a word.
    /// `deaf_after_write` is a `pw-metadata` that fails or runs out of time
    /// on every read after the first write. `note` is where its note goes.
    pub(crate) struct Fake {
        pub(crate) settings: std::cell::RefCell<String>,
        pub(crate) writable: bool,
        pub(crate) deaf_after_write: bool,
        pub(crate) written: std::cell::RefCell<Vec<u32>>,
        pub(crate) note: Option<std::path::PathBuf>,
    }

    impl Fake {
        pub(crate) fn new(writable: bool) -> Self {
            Fake {
                settings: SETTINGS.to_string().into(),
                writable,
                deaf_after_write: false,
                written: Vec::new().into(),
                note: None,
            }
        }
    }

    impl Clock for Fake {
        fn settings(&self) -> Option<String> {
            if self.deaf_after_write && !self.written.borrow().is_empty() {
                return None;
            }
            Some(self.settings.borrow().clone())
        }

        fn force(&self, rate: u32) {
            self.written.borrow_mut().push(rate);
            if self.writable {
                let now = format!("clock.force-rate' value:'{}'", forced_in(&self.settings.borrow()));
                let next = format!("clock.force-rate' value:'{rate}'");
                let replaced = self.settings.borrow().replace(&now, &next);
                *self.settings.borrow_mut() = replaced;
            }
        }

        fn note(&self) -> Option<std::path::PathBuf> {
            self.note.clone()
        }
    }

    #[test]
    fn a_rate_the_sandbox_cannot_set_is_said_and_never_promised_untouched() {
        // Inside a Flatpak the graph's settings can be read and not written:
        // the forced rate never took, and the reason given was a rate missing
        // from default.clock.allowed-rates.
        let clock = Fake::new(false);
        let why = held_at(&clock, 176_400, true, true, true).expect_err("176.4 kHz would be resampled at 48");
        assert!(why.contains("could not set"), "it says the rate was not set: {why}");
        assert!(why.contains("176400"), "{why}");
        assert_eq!(*clock.written.borrow(), [176_400], "nothing to put back: nothing was set");
        // A rate the graph may switch to on its own still plays alone, and
        // nothing is held: nothing was set to give back.
        assert_eq!(held_at(&clock, 96_000, true, true, true), Ok(None));
    }

    #[test]
    fn a_rate_that_was_set_is_held_and_put_back_by_whoever_holds_it() {
        for sandboxed in [false, true] {
            let clock = Fake::new(true);
            let held = held_at(&clock, 176_400, true, true, sandboxed);
            assert_eq!(held, Ok(Some(0)), "sandboxed={sandboxed}: what was there before: not forced");
            assert_eq!(forced_in(&clock.settings().unwrap()), 176_400);
            assert_eq!(*clock.written.borrow(), [176_400]);
        }
    }

    #[test]
    fn a_read_back_that_fails_still_gives_the_rate_back() {
        // The write took and the read after it failed: nothing could be
        // promised, the stream was refused, and the graph stayed at 192 kHz
        // for every other program. A failed read does not show the write
        // was dropped, so what was there goes back, as it did before the
        // read-back.
        for sandboxed in [false, true] {
            let clock = Fake { deaf_after_write: true, ..Fake::new(true) };
            assert!(held_at(&clock, 192_000, true, true, sandboxed).is_err(), "nothing read, nothing promised");
            assert_eq!(*clock.written.borrow(), [192_000, 0], "sandboxed={sandboxed}: what was there went back");
        }
    }

    #[test]
    fn outside_a_flatpak_a_write_is_given_back_whatever_the_read_back_says() {
        // On a host the forced rate is set, checked and given back as it was
        // before the read-back existed; the read-back is a Flatpak's.
        let clock = Fake::new(false);
        let why = held_at(&clock, 176_400, true, true, false).expect_err("176.4 kHz would be resampled at 48");
        assert!(why.contains("default.clock.allowed-rates") && !why.contains("could not set"), "{why}");
        assert_eq!(*clock.written.borrow(), [176_400, 0], "given back on the refusal");
        assert_eq!(held_at(&clock, 96_000, true, true, false), Ok(Some(0)), "held, and given back on close");
    }

    #[test]
    fn without_forcing_the_graph_is_only_read() {
        let clock = Fake::new(true);
        let why = held_at(&clock, 176_400, true, false, true).expect_err("the graph cannot switch to it");
        assert!(why.contains("default.clock.allowed-rates") && !why.contains("could not set"), "{why}");
        assert_eq!(held_at(&clock, 176_400, false, false, true), Ok(None), "shared: nothing is asked of the graph");
        assert!(clock.written.borrow().is_empty());
    }

    /// A machine where `pw-metadata` is missing or PipeWire does not run:
    /// nothing answers, and every write goes nowhere.
    pub(crate) struct NoGraph(pub(crate) std::cell::RefCell<Vec<u32>>);

    impl Clock for NoGraph {
        fn settings(&self) -> Option<String> {
            None
        }

        fn force(&self, rate: u32) {
            self.0.borrow_mut().push(rate);
        }
    }

    /// What a test answers when it must not be asked.
    pub(crate) fn unasked<T>() -> T {
        panic!("asked although nothing depends on it")
    }

    #[test]
    fn a_shared_stream_that_follows_the_track_moves_the_graph() {
        // Issue #87: with the HiFi Wizard's per-app rule PipeWire does not
        // resample Chilpa, and a 96 kHz track shared with a program holding
        // the output at 48 kHz never ran. A shared stream asked to follow
        // the track was never moved: `held_at` answered `Ok(None)` for any
        // shared stream and wrote nothing.
        for sandboxed in [false, true] {
            let clock = Fake::new(true);
            let held = held_at(&clock, 96_000, false, true, sandboxed);
            assert_eq!(held, Ok(Some(0)), "sandboxed={sandboxed}: 0 to put back");
            let now = forced_in(&clock.settings().unwrap());
            assert_eq!(now, 96_000, "the graph runs at the track's rate");
            let written = clock.written.borrow().clone();
            assert_eq!(written, [96_000], "set once, nothing put back yet");
        }
    }

    #[test]
    fn a_stack_reached_only_through_the_pulse_socket_is_missing() {
        // A Flatpak given --socket=pulseaudio and not PipeWire's own socket:
        // `pactl` answers for PipeWire, and the stack was offered and failed
        // on every track.
        let info = stack_info("PulseAudio (on PipeWire 1.4.9)", false);
        assert!(!info.present, "nothing it opens can reach the graph");
        assert!(info.missing.contains("xdg-run/pipewire-0"), "it names the permission: {}", info.missing);
        let here = stack_info("PulseAudio (on PipeWire 1.4.9)", true);
        assert!(here.present);
        assert_eq!(here.fidelity, Fidelity::Depends);
        assert!(!stack_info("", true).present);
        assert!(!stack_info("pulseaudio", true).present);
    }

    #[test]
    fn a_long_answer_comes_back_whole() {
        // A machine with a score of outputs answers `pactl list sinks` with
        // more than the 64 KiB a pipe holds. Waiting for the program to end
        // before reading waited while it waited to be read, until the
        // patience ran out and the stack said it was missing.
        let said = run("sh", &["-c", "head -c 100000 /dev/zero | tr '\\0' x"]);
        assert_eq!(said.map(|s| s.len()), Some(100_000));
    }

    #[test]
    fn an_answer_past_the_cap_is_cut_there_and_the_tool_still_finishes() {
        // Two megabytes offered, one kept: the rest is drained so the tool
        // ends on its own instead of blocking on the pipe until the
        // patience runs out and the stack says it is missing.
        let said = run("sh", &["-c", "head -c 2097152 /dev/zero | tr '\\0' x"]);
        assert_eq!(said.map(|s| s.len()), Some(1 << 20));
    }

    /// What `pw-metadata -n settings` printed on the machine this was found on.
    pub(crate) const SETTINGS: &str = "Found \"settings\" metadata 32
update: id:0 key:'log.level' value:'2' type:''
update: id:0 key:'clock.rate' value:'48000' type:''
update: id:0 key:'clock.allowed-rates' value:'[ 44100, 48000, 88200, 96000, 192000 ]' type:''
update: id:0 key:'clock.quantum' value:'1024' type:''
update: id:0 key:'clock.force-rate' value:'0' type:''
";

    #[test]
    fn the_graph_s_rates_are_read_from_its_settings() {
        assert_eq!(rates_in(SETTINGS), Some(vec![44_100, 48_000, 88_200, 96_000, 192_000]));
        let forced = SETTINGS.replace("clock.force-rate' value:'0'", "clock.force-rate' value:'96000'");
        assert_eq!(rates_in(&forced), Some(vec![96_000]), "a forced rate is the only one");
        let none = SETTINGS.replace("[ 44100, 48000, 88200, 96000, 192000 ]", "[ ]");
        assert_eq!(rates_in(&none), Some(vec![48_000]), "with no list, the one it runs at");
    }

    #[test]
    fn a_rate_the_graph_cannot_switch_to_is_not_promised_untouched() {
        let rates = rates_in(SETTINGS).unwrap();
        assert!(untouched_at(44_100, Some(&rates)).is_ok());
        assert!(untouched_at(192_000, Some(&rates)).is_ok());
        let dop = untouched_at(176_400, Some(&rates)).expect_err("DSD64 over DoP would be resampled");
        assert!(dop.contains("176400"), "{dop}");
        assert!(untouched_at(44_100, None).is_err(), "nothing is promised from settings nobody read");
    }

    #[test]
    fn asking_never_hangs_and_never_panics() {
        // Whatever is or is not installed, this returns.
        let _ = server();
        let _ = sinks();
    }

    #[test]
    fn the_server_is_found_whatever_language_the_desktop_speaks() {
        // The bug this closes: `pactl` translates its own field names into
        // whatever the desktop speaks, so a parser looking for "Server
        // Name:" finds nothing anywhere but an English machine. PipeWire
        // then reported itself missing on the machine where it was plainly
        // running, and the window quietly fell back to the stack that
        // resamples.
        let under_spanish = std::process::Command::new("pactl")
            .arg("info")
            .env("LANG", "es_MX.UTF-8")
            .env("LC_ALL", "C")
            .env("LANGUAGE", "C")
            .output();
        if let Ok(out) = under_spanish {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                assert!(
                    text.contains("Server Name:") || text.contains("Server String:"),
                    "the field names came out translated: {:?}",
                    text.lines().next()
                );
            }
        }
    }

    #[test]
    fn a_stack_that_is_not_here_says_what_is_missing() {
        let info = PipeWire.info();
        if !info.present {
            assert!(!info.missing.is_empty());
        } else {
            assert_eq!(info.fidelity, Fidelity::Depends);
            assert!(!info.caveat.is_empty(), "a path that is not exact says why");
        }
    }

    #[test]
    fn an_output_that_is_gone_is_refused_and_not_played_somewhere_else() {
        // The trap: the plugin falls back to the default sink for a name it
        // cannot find, so without this an unplugged DAC plays out of the
        // laptop speakers while the window still names the DAC.
        let format =
            StreamFormat::new(chilpa_audio::format::SampleFormat::S16, 44_100, 2);
        let refused = PipeWire.open("no.such.sink.anywhere", format, false);
        assert!(refused.is_err(), "it has to refuse rather than play elsewhere");
    }
}
