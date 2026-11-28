//! What the host does with the music between the pipe and the driver's
//! buffers, free of Windows so that it is tested everywhere.
//!
//! The driver wants one buffer per channel; Chilpa writes frames with the
//! channels interleaved. The music is split into one queue per channel as it
//! arrives, and each buffer switch copies from the queues and pads the rest
//! with silence. Silence is not always zero: in one-bit audio a byte of
//! zeros is the lowest level held, a step the DAC turns into a thump, and
//! silence is the pattern `0x69` (`0x96` with the first sample in the low
//! bit).

use crate::protocol::Word;
use std::collections::VecDeque;

/// One-bit silence with the earliest sample in the highest bit.
pub const DSD_SILENCE_MSB: u8 = 0x69;

/// The byte that is silence for that word, laid out for the driver.
pub fn silence(word: Word, low_bit_first: bool) -> u8 {
    match (word.is_dsd(), low_bit_first) {
        (false, _) => 0,
        (true, false) => DSD_SILENCE_MSB,
        (true, true) => DSD_SILENCE_MSB.reverse_bits(),
    }
}

/// The music waiting for the driver, one queue per channel.
pub struct Queues {
    channels: Vec<VecDeque<u8>>,
    word: Word,
    /// The driver takes one-bit audio with the earliest sample in the low
    /// bit, so every byte is reversed on the way in.
    low_bit_first: bool,
    silence: u8,
}

impl Queues {
    pub fn new(channels: usize, word: Word, low_bit_first: bool) -> Queues {
        Queues {
            channels: vec![VecDeque::new(); channels],
            word,
            low_bit_first: low_bit_first && word.is_dsd(),
            silence: silence(word, low_bit_first),
        }
    }

    pub fn silence(&self) -> u8 {
        self.silence
    }

    /// Bytes one channel takes per frame.
    pub fn word_bytes(&self) -> usize {
        self.word.bytes()
    }

    /// Frame bytes across all channels.
    pub fn frame_bytes(&self) -> usize {
        self.word.bytes() * self.channels.len()
    }

    /// Splits whole frames into the queues and returns the bytes taken.
    /// A trailing part of a frame is left for the caller.
    pub fn push(&mut self, interleaved: &[u8]) -> usize {
        let frame = self.frame_bytes();
        if frame == 0 {
            return 0;
        }
        let whole = interleaved.len() / frame * frame;
        let width = self.word.bytes();
        for frame_bytes in interleaved[..whole].chunks_exact(frame) {
            for (channel, sample) in self.channels.iter_mut().zip(frame_bytes.chunks_exact(width)) {
                if self.low_bit_first {
                    channel.extend(sample.iter().map(|b| b.reverse_bits()));
                } else {
                    channel.extend(sample);
                }
            }
        }
        whole
    }

    /// Bytes waiting in each channel.
    pub fn queued(&self) -> usize {
        self.channels.first().map_or(0, VecDeque::len)
    }

    /// Frames waiting, in the stream's frames.
    pub fn queued_frames(&self) -> u64 {
        (self.queued() / self.word.bytes().max(1)) as u64
    }

    pub fn clear(&mut self) {
        self.channels.iter_mut().for_each(VecDeque::clear);
    }

    /// Fills each output with music while there is any and silence after
    /// it, and returns the bytes of music each channel gave.
    pub fn fill(&mut self, outputs: &mut [&mut [u8]]) -> usize {
        let mut given = usize::MAX;
        for (queue, out) in self.channels.iter_mut().zip(outputs.iter_mut()) {
            let take = queue.len().min(out.len());
            for (slot, byte) in out.iter_mut().zip(queue.drain(..take)) {
                *slot = byte;
            }
            out[take..].fill(self.silence);
            given = given.min(take);
        }
        if given == usize::MAX { 0 } else { given }
    }
}

/// What the driver's buffer size counts in one-bit mode. The interface does
/// not say: the one open host that implements it reads it as samples, eight
/// to a byte, and was never heard on a device. It is measured instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// One sample per bit: a half buffer is `size / 8` bytes.
    Samples,
    /// One byte per unit: a half buffer is `size` bytes.
    Bytes,
}

/// The unit that matches the time between two buffer switches, if one does
/// within a quarter: at the DSD rate a half buffer lasts `size / rate` if
/// the size counts samples, eight times that if it counts bytes.
pub fn unit_from_interval(interval_seconds: f64, dsd_rate: f64, size: i32) -> Option<Unit> {
    if interval_seconds <= 0.0 || size <= 0 {
        return None;
    }
    let samples = interval_seconds * dsd_rate;
    let near = |expected: f64| (samples - expected).abs() <= expected * 0.25;
    if near(f64::from(size)) {
        Some(Unit::Samples)
    } else if near(f64::from(size) * 8.0) {
        Some(Unit::Bytes)
    } else {
        None
    }
}

/// The bytes of one half buffer of one channel.
pub fn half_bytes(word: Word, size: i32, unit: Unit) -> usize {
    let size = size.max(0) as usize;
    if word.is_dsd() {
        match unit {
            Unit::Samples => size / 8,
            Unit::Bytes => size,
        }
    } else {
        size * word.bytes()
    }
}

/// The middle of the measured intervals: a scheduler hiccup does not
/// decide the unit.
pub fn median(mut intervals: Vec<f64>) -> Option<f64> {
    if intervals.is_empty() {
        return None;
    }
    intervals.sort_by(|a, b| a.total_cmp(b));
    Some(intervals[intervals.len() / 2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_bit_silence_is_not_zero() {
        assert_eq!(silence(Word::DsdU32Be, false), 0x69);
        assert_eq!(silence(Word::DsdU32Be, true), 0x96, "the same pattern, its bits the other way round");
        assert_eq!(silence(Word::S32, false), 0);
        assert_eq!(silence(Word::S16, true), 0, "bit order means nothing for PCM");
    }

    #[test]
    fn interleaved_frames_split_into_one_queue_per_channel() {
        let mut queues = Queues::new(2, Word::DsdU32Be, false);
        // Two frames: left bytes 1..4 and 9..12, right 5..8 and 13..16, plus
        // half a frame that waits.
        let wire: Vec<u8> = (1..=18).collect();
        assert_eq!(queues.push(&wire), 16, "the trailing half frame is left");
        let (mut left, mut right) = ([0u8; 8], [0u8; 8]);
        assert_eq!(queues.fill(&mut [&mut left, &mut right]), 8);
        assert_eq!(left, [1, 2, 3, 4, 9, 10, 11, 12]);
        assert_eq!(right, [5, 6, 7, 8, 13, 14, 15, 16]);
    }

    #[test]
    fn a_short_queue_is_padded_with_that_word_s_silence() {
        let mut queues = Queues::new(2, Word::DsdU32Be, false);
        queues.push(&[0xAA; 8]);
        let (mut left, mut right) = ([0u8; 6], [0u8; 6]);
        assert_eq!(queues.fill(&mut [&mut left, &mut right]), 4);
        assert_eq!(left, [0xAA, 0xAA, 0xAA, 0xAA, 0x69, 0x69], "never zeros in one-bit audio");
        assert_eq!(right, [0xAA, 0xAA, 0xAA, 0xAA, 0x69, 0x69]);
        let mut pcm = Queues::new(2, Word::S32, false);
        let (mut a, mut b) = ([7u8; 4], [7u8; 4]);
        assert_eq!(pcm.fill(&mut [&mut a, &mut b]), 0);
        assert_eq!(a, [0; 4]);
    }

    #[test]
    fn a_low_bit_first_driver_gets_every_byte_reversed() {
        let mut queues = Queues::new(1, Word::DsdU32Be, true);
        queues.push(&[0b1000_0000, 0x69, 0x01, 0xF0]);
        let mut out = [0u8; 6];
        queues.fill(&mut [&mut out]);
        assert_eq!(out, [0b0000_0001, 0x96, 0x80, 0x0F, 0x96, 0x96]);
    }

    #[test]
    fn pcm_frames_split_by_their_own_width() {
        let mut queues = Queues::new(2, Word::S24Packed, false);
        assert_eq!(queues.push(&[1, 2, 3, 4, 5, 6]), 6);
        assert_eq!(queues.queued_frames(), 1);
        let (mut left, mut right) = ([0u8; 3], [0u8; 3]);
        queues.fill(&mut [&mut left, &mut right]);
        assert_eq!((left, right), ([1, 2, 3], [4, 5, 6]));
    }

    #[test]
    fn the_unit_is_what_the_interval_says() {
        // DSD64, a size of 4096: 1.45 ms if it counts samples, 11.6 if bytes.
        let rate = 2_822_400.0;
        assert_eq!(unit_from_interval(4096.0 / rate, rate, 4096), Some(Unit::Samples));
        assert_eq!(unit_from_interval(4096.0 * 8.0 / rate, rate, 4096), Some(Unit::Bytes));
        assert_eq!(unit_from_interval(4096.0 * 1.1 / rate, rate, 4096), Some(Unit::Samples), "a tenth of jitter is still samples");
        assert_eq!(unit_from_interval(4096.0 * 3.0 / rate, rate, 4096), None, "anything else is not trusted");
        assert_eq!(unit_from_interval(0.0, rate, 4096), None);
    }

    #[test]
    fn a_half_buffer_s_bytes_follow_the_unit() {
        assert_eq!(half_bytes(Word::DsdU32Be, 4096, Unit::Samples), 512);
        assert_eq!(half_bytes(Word::DsdU32Be, 4096, Unit::Bytes), 4096);
        assert_eq!(half_bytes(Word::S32, 512, Unit::Samples), 2048, "PCM counts samples of its own width");
    }

    #[test]
    fn the_median_ignores_one_late_switch() {
        assert_eq!(median(vec![1.0, 1.1, 0.9, 50.0, 1.0]), Some(1.0));
        assert_eq!(median(Vec::new()), None);
    }
}
