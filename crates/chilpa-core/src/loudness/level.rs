//! What a track's samples go through on their way out, in QBZ's order
//! (`AnalyzerTap`, then `DynamicAmplify`): a copy for the analyzer as
//! decoded, then the normalization gain and the player bar's volume.

use super::analyzer::{Message, Track};
use super::cache::LoudnessCache;
use super::ramp::{scale_int, GainRamp};
use crate::queue_playback::Level;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::Arc;

/// What normalization is set to, read as each track starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Normalize {
    pub target: f32,
    pub prevent_clipping: bool,
    /// Whether the music's own figure comes before a measurement.
    pub prefer: super::Prefer,
}

/// The track being leveled: its key in the cache, its own rate and
/// channels (before a mono track is spread), and its length when known.
pub struct Shape<'a> {
    pub key: &'a str,
    pub rate: u32,
    pub channels: u16,
    pub frames: Option<u64>,
}

pub struct Leveler {
    ramp: Option<GainRamp>,
    volume: Option<Level>,
    analyzer: Option<SyncSender<Message>>,
    /// The track's announcement, until the analyzer's channel takes it: a
    /// block sent before it would be measured as the previous track's.
    pending: Option<Track>,
    reset: bool,
    /// The start gain, and whether it was known.
    start: super::StartGain,
    /// Where it came from, and the gain the ramp follows, for the window.
    origin: Option<(super::Origin, super::Live)>,
}

impl Leveler {
    /// The volume alone: normalization is off.
    pub fn volume_only(volume: Option<Level>) -> Self {
        Self { ramp: None, volume, analyzer: None, pending: None, reset: false, start: super::StartGain { gain: 1.0, known: true }, origin: None }
    }

    /// Normalization on for one track: its gain worked out before its first
    /// sample (QBZ, `plan_start_gain`), and the analyzer told it starts.
    pub fn normalizing(
        shape: Shape<'_>,
        settings: Normalize,
        cache: &LoudnessCache,
        analyzer: SyncSender<Message>,
        said: Option<super::Told>,
        tags: impl FnOnce() -> super::Told,
        volume: Option<Level>,
    ) -> Self {
        let (mut start, origin) = super::start_gain_from(cache, shape.key, settings.prefer, said, tags, settings.target, settings.prevent_clipping);
        // Nothing known: a cautious cut instead of unity, so a loud master
        // does not play at full level until the analyzer's first
        // measurement sets the gain, ten seconds in.
        if !start.known {
            start.gain = super::unknown_start_gain(settings.target);
        }
        chilpa_audio::diagnostics::trace(
            "loudness",
            "start_gain",
            format_args!("key={} gain={:.4} known={} from={:?} said={} limited={}", shape.key, start.gain, start.known, origin.from, origin.said, origin.limited),
        );
        let shared = Arc::new(AtomicU32::new(start.gain.to_bits()));
        let measured = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let rate = shape.rate.max(1);
        let track = Track {
            key: shape.key.to_string(),
            rate,
            channels: shape.channels.max(1),
            duration_secs: shape.frames.map_or(0, |frames| frames / u64::from(rate)),
            target: settings.target,
            prevent_clipping: settings.prevent_clipping,
            gain: Arc::clone(&shared),
            known: start.known,
            measured: Arc::clone(&measured),
        };
        Self {
            ramp: Some(GainRamp::new(Arc::clone(&shared), start.gain, rate, shape.channels.max(1))),
            volume,
            analyzer: Some(analyzer),
            pending: Some(track),
            reset: false,
            start,
            origin: Some((origin, super::Live { gain: shared, measured })),
        }
    }

    /// Where this track's gain came from and the gain it is at, for the
    /// window; nothing when it is not leveled.
    pub fn origin(&self) -> Option<(super::Origin, super::Live)> {
        self.origin.clone()
    }

    /// I leave the analyzer with the decoder and move gains to consumption.
    pub fn take_output(&mut self) -> Self {
        Self { ramp: self.ramp.take(), volume: self.volume.take(), analyzer: None,
            pending: None, reset: false, start: super::StartGain { gain: self.start.gain, known: self.start.known }, origin: None }
    }

    pub fn packed(&mut self, bytes: &mut [u8], format: chilpa_audio::format::StreamFormat, duplicate_mono: bool) -> bool {
        let volume = self.volume.as_ref().map_or(1.0, Level::get);
        let mut changed = false;
        let mut sample = 0;
        let mut gain = volume;
        chilpa_audio::dsp::volume::scale(bytes, format, || {
            if !duplicate_mono || sample % 2 == 0 {
                gain = self.ramp.as_mut().map_or(1.0, GainRamp::next) * volume;
            }
            sample += 1;
            changed |= gain != 1.0;
            gain
        });
        changed
    }

    /// Whether the samples change: a start gain that is not unity or not
    /// known yet, or a volume under full.
    pub fn touches(&self) -> bool {
        (self.ramp.is_some() && (!self.start.known || self.start.gain != 1.0))
            || self.volume.as_ref().is_some_and(|volume| volume.get() != 1.0)
    }

    /// A seek: the analyzer's window starts over, the gain stays.
    pub fn moved(&mut self) {
        self.reset = self.analyzer.is_some();
    }

    /// Hands the analyzer a copy of a block without ever waiting: a full
    /// channel drops it.
    fn tell(&mut self, copy: impl FnOnce() -> Vec<f32>) {
        let Some(sender) = &self.analyzer else { return };
        if let Some(track) = self.pending.take() {
            match sender.try_send(Message::Track(track)) {
                Ok(()) => {}
                Err(TrySendError::Full(Message::Track(track))) => {
                    self.pending = Some(track);
                    return;
                }
                Err(_) => {
                    self.analyzer = None;
                    return;
                }
            }
        }
        if self.reset {
            if sender.try_send(Message::Reset).is_err() {
                return;
            }
            self.reset = false;
        }
        let _ = sender.try_send(Message::Samples(copy()));
    }

    pub fn int(&mut self, frames: &mut [i32], bits: u8) {
        if self.analyzer.is_some() {
            let scale = 1.0 / (1u64 << (bits.clamp(2, 32) - 1)) as f32;
            self.tell(|| frames.iter().map(|v| *v as f32 * scale).collect());
        }
        let volume = self.volume.as_ref().map_or(1.0, Level::get);
        match &mut self.ramp {
            Some(ramp) => ramp.apply_int(frames, bits, volume),
            None if volume != 1.0 => scale_int(frames, bits, volume),
            None => {}
        }
    }

    pub fn float(&mut self, frames: &mut [f32]) {
        if self.analyzer.is_some() {
            self.tell(|| frames.to_vec());
        }
        let volume = self.volume.as_ref().map_or(1.0, Level::get);
        match &mut self.ramp {
            Some(ramp) => ramp.apply_float(frames, volume),
            None if volume != 1.0 => frames.iter_mut().for_each(|v| *v *= volume),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;
    #[test]
    fn packed_gain_reports_consumed_blocks_and_live_unity_without_inferring_from_a_switch() {
        let volume = Level::new(1.0);
        let mut level = Leveler::volume_only(Some(volume.clone()));
        let format = chilpa_audio::format::StreamFormat::new(chilpa_audio::format::SampleFormat::S16,44_100,1);
        let mut sample = 10_000i16.to_le_bytes();
        assert!(!level.packed(&mut sample,format,false));
        volume.set(0.5); assert!(level.packed(&mut sample,format,false));
        assert_eq!(i16::from_le_bytes(sample),5000);
        volume.set(1.0); assert!(!level.packed(&mut sample,format,false));
        assert_eq!(i16::from_le_bytes(sample),5000);
    }

    #[test]
    fn late_combined_gain_avoids_clipping_a_boost_before_low_volume() {
        use chilpa_audio::format::{SampleFormat, StreamFormat};
        let shared = Arc::new(AtomicU32::new(2.0f32.to_bits()));
        let mut reader = Leveler::volume_only(Some(Level::new(0.25)));
        reader.ramp = Some(GainRamp::new(shared, 2.0, 44_100, 1));
        let mut output = reader.take_output();
        let mut samples = [30_000];
        reader.int(&mut samples, 16);
        assert_eq!(samples, [30_000], "read-ahead retains unscaled PCM");
        let mut bytes = 30_000i16.to_le_bytes();
        output.packed(&mut bytes, StreamFormat::new(SampleFormat::S16, 44_100, 1), false);
        assert_eq!(i16::from_le_bytes(bytes), 15_000, "boost and volume combine before rounding or clipping");
    }

    fn shape(key: &str) -> Shape<'_> {
        Shape { key, rate: 1000, channels: 1, frames: Some(60_000) }
    }

    const ON: Normalize = Normalize { target: -14.0, prevent_clipping: true, prefer: crate::loudness::Prefer::Measured };

    #[test]
    fn off_it_is_the_volume_and_nothing_else() {
        let mut level = Leveler::volume_only(Some(Level::new(0.5)));
        let mut floats = vec![1.0f32, -1.0];
        level.float(&mut floats);
        assert_eq!(floats, vec![0.5, -0.5]);
        let mut ints = vec![1000, -1000];
        level.int(&mut ints, 16);
        assert_eq!(ints, vec![500, -500]);
        assert!(level.touches());
        assert!(!Leveler::volume_only(Some(Level::new(1.0))).touches());
        assert!(!Leveler::volume_only(None).touches());
    }

    #[test]
    fn a_known_gain_is_on_the_first_sample_and_the_analyzer_hears_the_track_as_decoded() {
        let cache = LoudnessCache::in_memory();
        let (sender, receiver) = sync_channel(64);
        // ReplayGain -10 dB: -8 LUFS, six over a -14 target.
        let mut level = Leveler::normalizing(shape("a"), ON, &cache, sender, Some(crate::loudness::Told::track(crate::loudness::Loudness::from_replaygain(-10.0, None))), crate::loudness::Told::default, None);
        assert!(level.touches());
        let mut ints = vec![16384];
        level.int(&mut ints, 16);
        assert_eq!(ints, vec![(16384.0 * super::super::db_to_linear(-6.0)).round() as i32]);
        let Ok(Message::Track(track)) = receiver.try_recv() else { panic!("the track comes first") };
        assert!(track.known && track.key == "a" && track.duration_secs == 60);
        let Ok(Message::Samples(copy)) = receiver.try_recv() else { panic!("then its samples") };
        assert_eq!(copy, vec![0.5], "before the gain, as a float");
    }

    #[test]
    fn the_preference_reaches_the_first_sample() {
        use crate::loudness::{Loudness, Prefer, Told};
        let cache = LoudnessCache::in_memory();
        // Measured here at -20 LUFS with a 0.3 peak; the music says -10.
        cache.store("b", -20.0, Some(0.3), crate::loudness::cache::Rank::Measured);
        let told = Told::track(Loudness::from_replaygain(-8.0, None));
        let first = |prefer| {
            let (sender, _receiver) = sync_channel(64);
            let mut level = Leveler::normalizing(shape("b"), Normalize { prefer, ..ON }, &cache, sender, Some(told), Told::default, None);
            let mut ints = vec![4096];
            level.int(&mut ints, 16);
            ints[0]
        };
        assert_eq!(first(Prefer::Measured), (4096.0 * super::super::db_to_linear(6.0)).round() as i32, "the measurement, six up");
        assert_eq!(first(Prefer::Track), (4096.0 * super::super::db_to_linear(-4.0)).round() as i32, "the music's own -10, four down");
    }

    #[test]
    fn the_leveler_tells_where_its_gain_came_from_and_the_volume_alone_tells_nothing() {
        use crate::loudness::{GainFrom, Loudness, Told};
        let cache = LoudnessCache::in_memory();
        let (sender, _receiver) = sync_channel(64);
        let level = Leveler::normalizing(shape("c"), ON, &cache, sender, Some(Told::track(Loudness::from_replaygain(-10.0, Some(0.5)))), Told::default, None);
        let (origin, live) = level.origin().expect("a leveled track says where its gain came from");
        assert_eq!((origin.from, origin.said), (GainFrom::Track, true));
        assert!((f32::from_bits(live.gain.load(std::sync::atomic::Ordering::Relaxed)) - super::super::db_to_linear(-6.0)).abs() < 0.001);
        assert!(Leveler::volume_only(Some(Level::new(0.5))).origin().is_none());
    }

    #[test]
    fn an_unknown_gain_starts_with_a_cut_and_still_says_it_touches() {
        let cache = LoudnessCache::in_memory();
        let (sender, _receiver) = sync_channel(64);
        let mut level = Leveler::normalizing(shape("b"), ON, &cache, sender, None, crate::loudness::Told::default, None);
        assert!(level.touches(), "the analyzer may move it");
        let mut floats = vec![0.25f32];
        level.float(&mut floats);
        let expected = 0.25 * super::super::unknown_start_gain(ON.target);
        assert!((floats[0] - expected).abs() < 0.0001, "{floats:?}, not {expected}");
        let (origin, live) = level.origin().expect("a leveled track");
        assert_eq!(origin.from, crate::loudness::GainFrom::Measuring);
        assert_eq!(f32::from_bits(live.gain.load(std::sync::atomic::Ordering::Relaxed)), super::super::unknown_start_gain(ON.target), "the window reads the gain it starts at");
    }

    #[test]
    fn the_cautious_start_reaches_the_output_and_the_analyzer_hears_the_block_unscaled() {
        use chilpa_audio::format::{SampleFormat, StreamFormat};
        let cache = LoudnessCache::in_memory();
        let (sender, receiver) = sync_channel(64);
        let mut reader = Leveler::normalizing(shape("e"), ON, &cache, sender, None, crate::loudness::Told::default, None);
        // The player's split: the reader keeps the analyzer, the output the gain.
        let mut output = reader.take_output();
        let mut samples = [16384];
        reader.int(&mut samples, 16);
        assert_eq!(samples, [16384], "read-ahead keeps the block as decoded");
        let Ok(Message::Track(track)) = receiver.try_recv() else { panic!("the track comes first") };
        assert!(!track.known);
        let Ok(Message::Samples(copy)) = receiver.try_recv() else { panic!("then its samples") };
        assert_eq!(copy, vec![0.5], "the analyzer measures the block, not the cut");
        let mut bytes = 16384i16.to_le_bytes();
        assert!(output.packed(&mut bytes, StreamFormat::new(SampleFormat::S16, 1000, 1), false));
        let expected = (16384.0 * super::super::unknown_start_gain(ON.target)).round() as i16;
        assert!((i16::from_le_bytes(bytes) - expected).abs() <= 1, "{} against {expected}", i16::from_le_bytes(bytes));
    }

    #[test]
    fn the_first_measurement_replaces_the_cautious_start() {
        let cache = LoudnessCache::in_memory();
        let (sender, _receiver) = sync_channel(64);
        let mut level = Leveler::normalizing(shape("d"), ON, &cache, sender, None, crate::loudness::Told::default, None);
        let (_, live) = level.origin().expect("a leveled track");
        // What the analyzer does once it measured the track at -14 LUFS.
        live.gain.store(1.0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
        // The ramp glides there in 400 ms: 400 samples at 1 kHz, mono.
        let mut floats = vec![0.5f32; 1000];
        level.float(&mut floats);
        assert!(floats[0] < 0.5, "it starts below the track's level");
        assert_eq!(floats[999], 0.5, "and ends at the measured gain");
    }

    #[test]
    fn a_full_channel_keeps_the_announcement_and_drops_the_block() {
        let cache = LoudnessCache::in_memory();
        let (sender, receiver) = sync_channel(1);
        sender.try_send(Message::Reset).unwrap();
        let mut level = Leveler::normalizing(shape("c"), ON, &cache, sender, None, crate::loudness::Told::default, None);
        level.float(&mut [0.1]);
        assert!(matches!(receiver.try_recv(), Ok(Message::Reset)));
        assert!(receiver.try_recv().is_err(), "the block went nowhere");
        level.moved();
        level.float(&mut [0.2]);
        assert!(matches!(receiver.try_recv(), Ok(Message::Track(_))), "the track before anything of it");
        assert!(receiver.try_recv().is_err());
        level.float(&mut [0.3]);
        assert!(matches!(receiver.try_recv(), Ok(Message::Reset)));
        level.float(&mut [0.4]);
        assert!(matches!(receiver.try_recv(), Ok(Message::Samples(_))));
    }
}
