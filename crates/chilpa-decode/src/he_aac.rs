//! AAC whose upper half is rebuilt from the lower one (HE-AAC, with and
//! without parametric stereo), which Symphonia plays at half its rate.
//!
//! It takes every stream that says it is one. One coded at 24 kHz or less
//! may be one without saying so, as broadcasts are: it takes those until a
//! packet tells, and gives back the ones that are not. The rest of AAC keeps
//! the decoder it had. One decoder owns
//! its codec state and one two-channel buffer of 2048 frames; no worker or
//! timer is created.
use rusty_aac::{
    AacDecoder,
    config::{self, StreamConfig},
};
use symphonia::core::{
    audio::{AsAudioBufferRef, AudioBuffer, AudioBufferRef, Channels, Signal, SignalSpec},
    codecs::{CODEC_TYPE_AAC, CodecParameters},
    errors::{Error, Result, decode_error, unsupported_error},
    formats::Packet,
};

/// Frames decoded and dropped ahead of a seek: eight units, past the overlap
/// of both filter banks and of the envelopes each unit takes from the last.
pub(crate) const PREROLL: u64 = 8 * MAX_FRAMES as u64;
const MAX_FRAMES: usize = 2_048;
const MAX_PACKET: usize = 65_536;
/// The highest rate of a core that may not say it carries the upper half.
const SILENT_CORE: u32 = 24_000;
const LC: u8 = 2;
/// Packets it may fail to read before a stream that says nothing is given
/// back: one joined halfway starts with a broken one.
const TRIES: u8 = 4;

pub(crate) struct HeAacDecoder {
    params: CodecParameters,
    config: StreamConfig,
    tries: u8,
    decoder: AacDecoder,
    /// What the first packet turned out to be, for every one after it.
    spec: Option<SignalSpec>,
    output: AudioBuffer<f32>,
}

/// Whether the stream says it is one, also at the rate of its core.
fn says(config: &StreamConfig) -> bool {
    config.sbr || config.ext_rate_signalled
}

impl HeAacDecoder {
    /// The decoder of a track, when it is one of those above.
    pub(crate) fn of(params: &CodecParameters) -> Option<Self> {
        if params.codec != CODEC_TYPE_AAC {
            return None;
        }
        let config = match params.extra_data.as_deref() {
            Some(bytes) => config::parse(bytes).ok()?,
            // ADTS says it in each header, which the reader took off.
            None => StreamConfig::lc(LC, params.sample_rate?, u8::try_from(params.channels?.count()).ok()?),
        };
        let silent = !config.sbr_explicitly_absent && config.sample_rate <= SILENT_CORE;
        if config.object_type != LC || !(1..=2).contains(&config.channels()) || !(says(&config) || silent) {
            return None;
        }
        Some(Self {
            decoder: AacDecoder::with_stream_config(config.clone()),
            params: params.clone(),
            config,
            tries: TRIES,
            spec: None,
            output: AudioBuffer::new(MAX_FRAMES as u64, SignalSpec::new(48_000, Channels::FRONT_LEFT)),
        })
    }

    /// Forgets the audio decoded, not what the stream turned out to be.
    pub(crate) fn reset(&mut self) {
        self.decoder = AacDecoder::with_stream_config(self.config.clone());
        self.output.clear();
    }

    pub(crate) fn decode(&mut self, packet: &Packet) -> Result<AudioBufferRef<'_>> {
        self.output.clear();
        if packet.data.len() > MAX_PACKET {
            return decode_error("he-aac: packet exceeds its bounds");
        }
        let unit = self.unit(&packet.data)?;
        let (channels, frames) = (usize::from(unit.channels), unit.frames());
        let mask = match channels {
            1 => Channels::FRONT_LEFT,
            2 => Channels::FRONT_LEFT | Channels::FRONT_RIGHT,
            _ => return unsupported_error("he-aac: unsupported channel count"),
        };
        if unit.sample_rate == 0 || !(1..=MAX_FRAMES).contains(&frames) || unit.samples.iter().any(|sample| !sample.is_finite()) {
            return decode_error("he-aac: invalid decoded samples");
        }
        let spec = SignalSpec::new(unit.sample_rate, mask);
        match self.spec {
            Some(known) if known != spec => return unsupported_error("he-aac: the stream changed inside a track"),
            Some(_) => {}
            None => {
                self.output = AudioBuffer::new(MAX_FRAMES as u64, spec);
                self.spec = Some(spec);
            }
        }
        self.output.render_reserved(Some(frames));
        for plane in 0..channels {
            for (sample, output) in unit.samples.iter().skip(plane).step_by(channels).zip(self.output.chan_mut(plane)) {
                *output = *sample;
            }
        }
        Ok(self.output.as_audio_buffer_ref())
    }

    fn unit(&mut self, bytes: &[u8]) -> Result<rusty_aac::DecodedAudio> {
        self.decoder.decode(bytes, None).map_err(|_| Error::DecodeError("he-aac: invalid access unit"))
    }

    /// The track this packet shows not to be HE-AAC, to be given back to the
    /// decoder it had. Of a stream that did not say it is, what the packet
    /// shows is written down, so that no later one, nor a seek, reads it
    /// otherwise.
    pub(crate) fn not_one(&mut self, packet: &Packet) -> Option<&CodecParameters> {
        if says(&self.config) {
            return None;
        }
        let first = if packet.data.len() <= MAX_PACKET { self.unit(&packet.data).ok() } else { None };
        let Some(first) = first else {
            self.tries = self.tries.saturating_sub(1);
            return (self.tries == 0).then_some(&self.params);
        };
        if first.sample_rate <= self.config.sample_rate {
            return Some(&self.params);
        }
        self.config.sbr = true;
        self.config.ext_sample_rate = first.sample_rate;
        self.config.ps = usize::from(first.channels) > self.config.channels();
        self.reset();
        None
    }
}
