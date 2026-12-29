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
    /// Packets in a row that came out in another shape than the first.
    changed: u8,
    decoder: AacDecoder,
    /// The element its packets open with, once one said it, and whether that
    /// is certain: the stream says the same, or a second packet did.
    element: Option<u8>,
    certain: bool,
    /// Packets in a row that opened with the other one.
    strays: u8,
    /// What the first packet turned out to be, for every one after it.
    spec: Option<SignalSpec>,
    output: AudioBuffer<f32>,
}

/// Whether the stream says it is one, also at the rate of its core.
fn says(config: &StreamConfig) -> bool {
    config.sbr || config.ext_rate_signalled
}

/// The elements a packet opens with: one channel, or a pair of them.
const SINGLE: u8 = 0;
const PAIR: u8 = 1;

/// The first element with sound in a packet, past the data and the fill that
/// may go before it. None when it is neither of the two or cannot be found.
fn first_element(bytes: &[u8]) -> Option<u8> {
    let mut at = 0;
    let take = |at: &mut usize, bits: usize| {
        let mut value = 0;
        for _ in 0..bits {
            value = value << 1 | usize::from(bytes.get(*at / 8)? >> (7 - *at % 8) & 1);
            *at += 1;
        }
        Some(value)
    };
    loop {
        match take(&mut at, 3)? {
            opens @ (0 | 1) => return Some(opens as u8),
            4 => {
                let aligned = take(&mut at, 5)? & 1 == 1;
                let mut count = take(&mut at, 8)?;
                if count == 255 {
                    count += take(&mut at, 8)?;
                }
                if aligned {
                    at = at.next_multiple_of(8);
                }
                at += count * 8;
            }
            6 => {
                let mut count = take(&mut at, 4)?;
                if count == 15 {
                    count = 14 + take(&mut at, 8)?;
                }
                at += count * 8;
            }
            _ => return None,
        }
    }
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
            changed: 0,
            element: None,
            certain: false,
            strays: 0,
            spec: None,
            output: AudioBuffer::new(MAX_FRAMES as u64, SignalSpec::new(48_000, Channels::FRONT_LEFT)),
        })
    }

    /// Forgets the audio decoded, not what the stream turned out to be.
    pub(crate) fn reset(&mut self) {
        self.start_over();
        self.output.clear();
        (self.changed, self.strays) = (0, 0);
    }

    /// A decoder of the stream as it is known. A damaged packet can leave the
    /// one in use with other channels or another rate for good, and with them
    /// the packets after it play silent or not at all.
    fn start_over(&mut self) {
        self.decoder = AacDecoder::with_stream_config(self.config.clone());
    }

    pub(crate) fn decode(&mut self, packet: &Packet) -> Result<AudioBufferRef<'_>> {
        self.output.clear();
        if packet.data.len() > MAX_PACKET {
            return decode_error("he-aac: packet exceeds its bounds");
        }
        if self.stray(&packet.data) {
            return decode_error("he-aac: a packet of another element");
        }
        let unit = self.unit(&packet.data)?;
        let (channels, frames) = (usize::from(unit.channels), unit.frames());
        let mask = match channels {
            1 => Channels::FRONT_LEFT,
            2 => Channels::FRONT_LEFT | Channels::FRONT_RIGHT,
            _ => return self.another_shape(),
        };
        if unit.sample_rate == 0 || !(1..=MAX_FRAMES).contains(&frames) || unit.samples.iter().any(|sample| !sample.is_finite()) {
            self.start_over();
            return decode_error("he-aac: invalid decoded samples");
        }
        let spec = SignalSpec::new(unit.sample_rate, mask);
        match self.spec {
            Some(known) if known != spec => return self.another_shape(),
            Some(_) => self.changed = 0,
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

    /// Whether a packet opens with another element than the track's. The
    /// library lays its output out again for good on such a packet, without an
    /// error and with as many channels, and the ones after it play silent: it
    /// must not see it. Several in a row are how the stream is from there on.
    fn stray(&mut self, bytes: &[u8]) -> bool {
        let Some(opens) = first_element(bytes) else { return false };
        if self.element == Some(opens) {
            (self.certain, self.strays) = (true, 0);
            return false;
        }
        if self.certain {
            self.strays += 1;
            if self.strays < TRIES {
                return true;
            }
        }
        if self.element.is_some() {
            self.start_over();
        }
        let said = if self.config.channels() == 1 { SINGLE } else { PAIR };
        (self.certain, self.strays) = (self.certain || opens == said, 0);
        self.element = Some(opens);
        false
    }

    /// A packet that came out with other channels or another rate: one is
    /// damage and is skipped, several in a row are a stream that changed.
    fn another_shape(&mut self) -> Result<AudioBufferRef<'_>> {
        self.start_over();
        self.changed += 1;
        if self.changed >= TRIES {
            return unsupported_error("he-aac: the stream changed inside a track");
        }
        decode_error("he-aac: a packet of another shape")
    }

    fn unit(&mut self, bytes: &[u8]) -> Result<rusty_aac::DecodedAudio> {
        let unit = self.decoder.decode(bytes, None);
        if unit.is_err() && !bytes.is_empty() {
            self.start_over();
        }
        unit.map_err(|_| Error::DecodeError("he-aac: invalid access unit"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia::core::{formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};

    fn read(name: &str) -> (CodecParameters, Vec<Packet>) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/he-aac").join(name);
        let stream = MediaSourceStream::new(Box::new(std::fs::File::open(path).unwrap()), Default::default());
        let mut format = symphonia::default::get_probe()
            .format(&Hint::new(), stream, &FormatOptions::default(), &MetadataOptions::default()).unwrap().format;
        let params = format.default_track().unwrap().codec_params.clone();
        (params, std::iter::from_fn(|| format.next_packet().ok()).collect())
    }

    /// How loud each channel is over the packets after `from`, and whether
    /// every packet either played or was skipped.
    fn loudness(params: &CodecParameters, packets: &[Packet], from: usize) -> ([f64; 2], bool) {
        let mut decoder = HeAacDecoder::of(params).unwrap();
        let (mut sums, mut went_on) = ([0f64; 2], true);
        for (at, packet) in packets.iter().enumerate() {
            match decoder.decode(packet) {
                Ok(AudioBufferRef::F32(heard)) if at > from => {
                    for (sum, plane) in sums.iter_mut().zip(heard.planes().planes()) {
                        *sum += plane.iter().map(|sample| f64::from(sample * sample)).sum::<f64>();
                    }
                }
                Ok(_) | Err(Error::DecodeError(_)) => {}
                Err(_) => went_on = false,
            }
        }
        (sums, went_on)
    }

    /// The bits of `text`, spaces aside, padded to whole bytes.
    fn packed(text: &str) -> Vec<u8> {
        let bits: Vec<u8> = text.bytes().filter(|b| *b != b' ').map(|b| b - b'0').collect();
        bits.chunks(8).map(|eight| eight.iter().enumerate().fold(0, |byte, (at, bit)| byte | bit << (7 - at))).collect()
    }

    /// Whole packets of silence that open with one channel and with a pair:
    /// the element, its tag, its gain and empty window, then the end.
    fn silent(pair: bool) -> Vec<u8> {
        packed(if pair { "001 0000 1 00000000000 00 01100100 000 01100100 000 111" } else { "000 0000 01100100 00000000000 000 111" })
    }

    /// A stream of pairs and one of single channels, each with whether the
    /// element that is not its own is the pair.
    fn both() -> [(&'static str, CodecParameters, Vec<Packet>, bool); 2] {
        [("explicit.mp4", false), ("stereo-explicit.mp4", true)].map(|(name, pair)| {
            let (params, packets) = read(name);
            assert!(packets.iter().all(|packet| first_element(&packet.data) == Some(if pair { SINGLE } else { PAIR })), "{name}");
            (name, params, packets, pair)
        })
    }

    #[test]
    fn a_damaged_packet_that_reads_well_silences_nothing_after_it() {
        for (name, params, packets, pair) in both() {
            assert!(HeAacDecoder::of(&params).unwrap().unit(&silent(pair)).is_ok(), "{name}: the packet reads well");
            let mut hurt = packets.clone();
            let at = packets.len() / 3;
            hurt[at].data = silent(pair).into();
            // From the second packet after it: nothing of the upper half waits
            // for the stream to say again how it is rebuilt.
            let (whole, _) = loudness(&params, &packets, at + 2);
            let (heard, went_on) = loudness(&params, &hurt, at + 2);
            assert!(went_on, "{name}: the track ended");
            for channel in 0..2 {
                let kept = heard[channel] / whole[channel];
                assert!((0.95..1.05).contains(&kept), "{name}: channel {channel} keeps {kept:.3} of its energy");
            }
        }
    }

    #[test]
    fn a_first_packet_that_is_damage_does_not_decide_the_track() {
        for (name, params, packets, pair) in both() {
            let mut hurt = packets.clone();
            hurt[0].data = silent(pair).into();
            let ((whole, _), (heard, went_on)) = (loudness(&params, &packets, 12), loudness(&params, &hurt, 12));
            assert!(went_on, "{name}: the track ended");
            for channel in 0..2 {
                let kept = heard[channel] / whole[channel];
                assert!((0.95..1.05).contains(&kept), "{name}: channel {channel} keeps {kept:.3} of its energy");
            }
        }
    }

    #[test]
    fn a_stream_that_opens_otherwise_than_it_says_is_still_played() {
        let (params, _) = read("stereo-explicit.mp4");
        let (_, packets) = read("explicit.mp4");
        let mut decoder = HeAacDecoder::of(&params).unwrap();
        assert!(packets.iter().take(8).all(|packet| decoder.decode(packet).is_ok()), "from its first packet");
        // One that becomes so halfway is damage at first, and then the stream.
        let mut decoder = HeAacDecoder::of(&params).unwrap();
        let (_, pairs) = read("stereo-explicit.mp4");
        assert!(pairs.iter().take(8).all(|packet| decoder.decode(packet).is_ok()));
        let read: Vec<bool> = packets.iter().take(8).map(|packet| decoder.decode(packet).is_ok()).collect();
        assert_eq!(read, [false, false, false, true, true, true, true, true]);
    }

    #[test]
    fn the_first_element_is_found_past_fill_and_data() {
        assert_eq!(first_element(&silent(false)), Some(SINGLE));
        assert_eq!(first_element(&silent(true)), Some(PAIR));
        // Fill of two bytes; a long fill of fifteen; data, aligned, of one byte.
        assert_eq!(first_element(&packed("110 0010 0000000000000000 001 0000")), Some(PAIR));
        assert_eq!(first_element(&packed(&format!("110 1111 00000001 {} 000 0000", "0".repeat(120)))), Some(SINGLE));
        assert_eq!(first_element(&packed("110 0000 100 0000 1 00000001 0 11111111 001 0000")), Some(PAIR));
        // The end, a channel map, and packets that end too soon.
        for none in ["111 00000", "101 00000", "110 1111 11111111", "11", ""] {
            assert_eq!(first_element(&packed(none)), None, "{none:?}");
        }
    }

    #[test]
    fn one_damaged_packet_silences_nothing_after_it() {
        // What a damaged packet can pass for: another element first (a single
        // channel, a pair, a channel map) or a frame with a header of its own.
        let (params, packets) = read("stereo-unsaid.mp4");
        for hurt_at in 42..47 {
            let from = hurt_at + 24;
            let (whole, _) = loudness(&params, &packets, from);
            for kind in ["single", "pair", "map", "header"] {
                let mut hurt = packets.clone();
                let mut data = hurt[hurt_at].data.to_vec();
                match kind {
                    "header" => data[..7].copy_from_slice(&[0xFF, 0xF1, 0x4C, 0x80, 0x20, 0x1F, 0xFC]),
                    _ => data[0] = data[0] & 0x1F | ["single", "pair", "", "", "", "map"].iter().position(|id| *id == kind).unwrap() as u8 * 0x20,
                }
                hurt[hurt_at].data = data.into();
                let (heard, went_on) = loudness(&params, &hurt, from);
                assert!(went_on, "{kind} at {hurt_at}: the track ended");
                for channel in 0..2 {
                    let kept = heard[channel] / whole[channel];
                    assert!((0.95..1.05).contains(&kept), "{kind} at {hurt_at}: channel {channel} keeps {kept:.3} of its energy");
                }
            }
        }
    }
}
