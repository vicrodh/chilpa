//! A write that gives up on a PCM that takes no audio.
//!
//! On a PCM that ALSA's own plugins carry -- `default`, `pipewire:`,
//! `plughw:`, `sysdefault:` -- the blocking write is alsa-lib's, and it
//! waits for room with no limit: when a wait times out it waits again
//! (`snd_pcm_write_areas`, pcm.c:7738-7749 in alsa-lib 1.2.16). A stream
//! whose consumer never runs held the player thread there for good. PipeWire
//! does that to a stream it may not resample when the output runs at
//! another rate: the stream stays suspended with no format, the plugin's
//! descriptor is never woken, and every order after the play queued behind
//! it until Chilpa was restarted.
//!
//! Here the waits are the same ones in the same places, each as short as
//! alsa-lib's own (one period and a little more, [`EACH_WAIT`]) so a late
//! wakeup costs no more than it did, and all of them under a deadline: a PCM
//! that takes nothing for [`LIMIT`] fails the write and says why. A `hw:` device does not come here: the kernel bounds its writes
//! itself and fails one the card stopped taking (`wait_for_avail`,
//! sound/core/pcm_lib.c).

use alsa::pcm::PCM;
use chilpa_audio::sink::SinkError;
// What a `Writable` is written in, for one outside this crate.
pub use alsa::pcm::{Frames, State};
pub use alsa::Error;
use std::time::{Duration, Instant};

/// How long a PCM may take nothing before the write gives it up.
///
/// Ten times the half second of buffer a stream is opened with. A healthy
/// stream frees room every period, 12.5 to 125 ms; a start that has to wait
/// for the server to switch the output's rate, or for a wireless output to
/// wake, takes a second or two. Five seconds is also what the player gives
/// a sink that answers "full" (`STALL_LIMIT` in chilpa-audio's render),
/// which is what PipeWire's own DSD stream lives with when it starts.
pub const LIMIT: Duration = Duration::from_secs(5);

/// The longest one wait for room lasts before the room is read again: what
/// alsa-lib waits each time, a period and 200 ms (pcm.c:2929-2940), for the
/// longest period a stream is opened with. A wakeup a plugin misses costs a
/// quarter of a second, inside the half second of buffer, as it did before.
pub const EACH_WAIT: Duration = Duration::from_millis(325);

/// What the bounded write needs of a PCM: a seam, so a PCM that never takes
/// anything can be written to without a device.
pub trait Writable {
    /// `snd_pcm_state`.
    fn current_state(&self) -> State;
    /// Room in frames after asking the device where it is: `snd_pcm_avail`.
    fn room(&self) -> alsa::Result<Frames>;
    /// Room in frames as last known: `snd_pcm_avail_update`.
    fn room_as_known(&self) -> alsa::Result<Frames>;
    /// Waits up to `timeout_ms` for room; false when the time ran out:
    /// `snd_pcm_wait`.
    fn wait_for_room(&self, timeout_ms: u32) -> alsa::Result<bool>;
    /// Interleaved bytes in, frames taken back: `snd_pcm_writei`.
    fn write_bytes(&self, bytes: &[u8]) -> alsa::Result<usize>;
}

impl Writable for PCM {
    fn current_state(&self) -> State {
        self.state()
    }
    fn room(&self) -> alsa::Result<Frames> {
        self.avail()
    }
    fn room_as_known(&self) -> alsa::Result<Frames> {
        self.avail_update()
    }
    fn wait_for_room(&self, timeout_ms: u32) -> alsa::Result<bool> {
        self.wait(Some(timeout_ms))
    }
    fn write_bytes(&self, bytes: &[u8]) -> alsa::Result<usize> {
        self.io_bytes().writei(bytes)
    }
}

/// Why a write did not go through.
#[derive(Debug)]
pub enum Fault {
    /// What ALSA answered.
    Alsa(alsa::Error),
    /// The PCM took nothing for this long.
    Stalled(Duration),
}

/// Writes `frames` as `snd_pcm_writei` does -- what fits goes in, and a
/// running PCM without room is waited on until it has some -- except that
/// no wait outlasts `limit` without a frame going in.
///
/// What went in before ALSA failed is handed back, as alsa-lib hands it back
/// (pcm.c:7788), and the failure comes again on the next write. A stall is
/// said at once even after part of the write went in: said as a short write,
/// the next one would wait the whole limit again.
pub fn write_within<P: Writable + ?Sized>(
    pcm: &P,
    frames: &[u8],
    frame_bytes: usize,
    limit: Duration,
) -> Result<usize, Fault> {
    let frame_bytes = frame_bytes.max(1);
    let total = frames.len() / frame_bytes;
    let mut done = 0;
    // Since the last frames went in.
    let mut since = Instant::now();
    while done < total {
        let rest = total - done;
        let fits = match pcm.current_state() {
            State::Running => match fitting(pcm, rest, since, limit) {
                Ok(Some(fits)) => fits,
                Ok(None) => return Err(Fault::Stalled(since.elapsed())),
                Err(e) => return cut(done, e),
            },
            // Below the start threshold nothing waits: what fits goes in and
            // alsa-lib starts the stream once enough has. Never more than
            // fits, or alsa-lib would start it and wait for the rest with no
            // limit.
            State::Prepared => match pcm.room_as_known() {
                Ok(room) => frames_of(room).min(rest),
                Err(e) => return cut(done, e),
            },
            // No other state waits in alsa-lib: the write as it always was.
            _ => {
                return match pcm.write_bytes(&frames[done * frame_bytes..total * frame_bytes]) {
                    Ok(written) => Ok(done + written),
                    Err(e) => cut(done, e),
                }
            }
        };
        // Prepared and full, or woken without room: alsa-lib hands back what
        // went in and does not wait, and neither does this.
        if fits == 0 {
            return Ok(done);
        }
        match pcm.write_bytes(&frames[done * frame_bytes..(done + fits) * frame_bytes]) {
            Ok(0) => return Ok(done),
            Ok(written) => {
                done += written;
                since = Instant::now();
            }
            Err(e) => return cut(done, e),
        }
    }
    Ok(done)
}

/// Frames of `rest` a running PCM takes now. Without room for all of them it
/// waits where alsa-lib waits (pcm.c:7738-7749) -- `snd_pcm_wait` returns at
/// once when alsa-lib would not have waited -- and gives up, `None`, once
/// `limit` has passed since `since` with no room at all.
fn fitting<P: Writable + ?Sized>(
    pcm: &P,
    rest: usize,
    since: Instant,
    limit: Duration,
) -> alsa::Result<Option<usize>> {
    loop {
        let room = frames_of(pcm.room()?);
        if room >= rest {
            return Ok(Some(rest));
        }
        let left = limit.saturating_sub(since.elapsed());
        if left.is_zero() {
            return Ok(None);
        }
        let timeout_ms = u32::try_from(left.min(EACH_WAIT).as_millis()).unwrap_or(u32::MAX).max(1);
        if pcm.wait_for_room(timeout_ms)? {
            // Woken with still no room, alsa-lib writes nothing and returns
            // (pcm.c:7763); so does this, rather than poll again at once on
            // the player's real-time thread.
            return Ok(Some(frames_of(pcm.room()?).min(rest)));
        }
    }
}

fn frames_of(room: Frames) -> usize {
    usize::try_from(room).unwrap_or(0)
}

fn cut(done: usize, e: alsa::Error) -> Result<usize, Fault> {
    if done > 0 {
        Ok(done)
    } else {
        Err(Fault::Alsa(e))
    }
}

/// What a person reads when the output took nothing for `waited`.
///
/// Through `default` or PipeWire's own PCM, with the HiFi Wizard's per-app
/// bit-perfect rule in place, it also says the likeliest reason: with
/// resampling turned off for Chilpa, PipeWire does not start a stream at a
/// rate other than the one another program holds the output at.
pub fn stalled(device: &str, waited: Duration) -> SinkError {
    let carried = device == crate::SYSTEM_DEFAULT || device.starts_with("pipewire");
    reason(waited, carried && wizard_rule())
}

/// Whether the HiFi Wizard's per-app bit-perfect rule is in place for this
/// user, in PipeWire's client rules: with it PipeWire does not resample
/// Chilpa's streams, so a stream runs only at the rate the graph runs at.
pub fn wizard_rule() -> bool {
    let folder = chilpa_dirs::config_base()
        .join("pipewire")
        .join("client.conf.d");
    rule_in(&folder)
}

/// Whether `folder` holds one of the HiFi Wizard's per-app bit-perfect
/// rules. Reads at most 256 names: a folder of PipeWire client rules holds a
/// handful.
fn rule_in(folder: &std::path::Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().take(256).any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("99-chilpa-bitperfect-") && name.ends_with(".conf")
        })
    })
}

fn reason(waited: Duration, rule: bool) -> SinkError {
    let seconds = waited.as_secs().max(1).to_string();
    if rule {
        SinkError::Backend(chilpa_i18n::t_args(
            "the output took no audio for {} seconds. This can happen when another program holds \
             the same output at a different rate while resampling is turned off for Chilpa, as the \
             HiFi Wizard's per-app bit-perfect rule does: stop that program, or remove the rule \
             (~/.config/pipewire/client.conf.d/99-chilpa-bitperfect-*.conf)",
            &[&seconds],
        ))
    } else {
        SinkError::Backend(chilpa_i18n::t_args("the output took no audio for {} seconds", &[&seconds]))
    }
}

#[cfg(test)]
#[path = "stall_tests.rs"]
mod tests;
