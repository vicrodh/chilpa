//! What one-bit audio in PCM words (DoP) asks of this output: which devices
//! may be sent it, and what fills a period the music does not.

/// Whether DoP may be sent to a device on that bus, once the user chose DoP
/// for it, holds it alone and its driver takes the exact carrier.
///
/// The buses refused are the ones known to end in something that plays DoP as
/// loud noise: the board's codec and HDMI, Bluetooth, and software devices.
/// Any other is a DAC's own: `USB` under Windows' driver, and a name of its
/// maker's under theirs (`TUSBAUDIO_ENUM` is a common one). Asking for `USB`
/// alone turned DoP into PCM on every DAC with its maker's driver.
pub(crate) fn carries_dop(bus: &str) -> bool {
    let bus = bus.trim().to_ascii_uppercase();
    !(bus.is_empty() || bus.starts_with("BTH")
        || matches!(bus.as_str(), "HDAUDIO" | "INTELAUDIO" | "ACPI" | "PCI" | "ROOT" | "SW" | "SWD" | "MMDEVAPI" | "HTREE"))
}

/// Frames of music a period takes from the ring.
///
/// The marker alternates on every frame, so a gap keeps it alternating only
/// when it is an even number of frames: one frame waits for the next period
/// when the gap would be odd. Not while draining, when no more music comes.
pub(crate) fn music_frames(period: usize, queued: usize, dop: bool, draining: bool) -> usize {
    let music = period.min(queued);
    if dop && !draining && music > 0 && (period - music) % 2 == 1 { music - 1 } else { music }
}

/// Fills `out` with DSD silence whose markers go on from `last`, the marker of
/// the frame before it, and says the last marker written. A word is little
/// endian with the marker in its top byte, in three bytes and in four.
pub(crate) fn fill_dop_silence(out: &mut [u8], word_bytes: usize, channels: usize, last: u8) -> u8 {
    let mut last = last;
    for frame in out.chunks_exact_mut(word_bytes * channels) {
        last = if last == 0x05 { 0xFA } else { 0x05 };
        for word in frame.chunks_exact_mut(word_bytes) {
            word.fill(0);
            word[word_bytes - 3] = 0x69;
            word[word_bytes - 2] = 0x69;
            word[word_bytes - 1] = last;
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dac_on_its_makers_driver_carries_dop() {
        for bus in ["USB", "usb", "TUSBAUDIO_ENUM", "MAKERAUDIO_ENUM"] {
            assert!(carries_dop(bus), "{bus}");
        }
    }

    #[test]
    fn what_plays_dop_as_noise_is_refused() {
        for bus in ["HDAUDIO", "INTELAUDIO", "BTHENUM", "BTHHFENUM", "ROOT", "SWD", "SW", ""] {
            assert!(!carries_dop(bus), "{bus:?}");
        }
    }

    fn markers(bytes: &[u8], word: usize) -> Vec<u8> {
        bytes.chunks_exact(word * 2).map(|f| { assert_eq!(f[word - 1], f[word * 2 - 1]); f[word - 1] }).collect()
    }

    /// A stream of real periods with a ring that runs short at every length:
    /// the DAC must see the marker alternate on every single frame.
    #[test]
    fn the_marker_alternates_across_every_gap() {
        for word in [3, 4] {
            for period in [64usize, 480] {
                for short in 0..period {
                    let total = period * 3;
                    let mut ring: Vec<u8> = Vec::new();
                    for f in 0..total {
                        for _ in 0..2 {
                            let mut w = vec![0u8; word];
                            w[word - 1] = if f % 2 == 0 { 0x05 } else { 0xFA };
                            ring.extend(w);
                        }
                    }
                    let (mut sent, mut last, mut at) = (Vec::new(), 0u8, 0usize);
                    for queued in [period, short, 0, period, period] {
                        let queued = queued.min(total - at);
                        let music = music_frames(period, queued, true, false);
                        let mut out = vec![0u8; period * word * 2];
                        let bytes = music * word * 2;
                        out[..bytes].copy_from_slice(&ring[at * word * 2..][..bytes]);
                        at += music;
                        if music > 0 { last = out[bytes - 1]; }
                        last = fill_dop_silence(&mut out[bytes..], word, 2, last);
                        sent.extend(out);
                    }
                    let seen = markers(&sent, word);
                    assert!(seen.windows(2).all(|m| m[0] != m[1]), "word {word}, period {period}, short {short}");
                }
            }
        }
    }

    #[test]
    fn a_drain_hands_over_the_last_frame_and_pcm_is_left_alone() {
        assert_eq!(music_frames(480, 1, true, false), 0);
        assert_eq!(music_frames(480, 1, true, true), 1);
        assert_eq!(music_frames(480, 479, false, false), 479);
        assert_eq!(music_frames(480, 900, true, false), 480);
    }

    #[test]
    fn silence_is_dsd_and_not_zeros() {
        let mut out = [9u8; 8];
        assert_eq!(fill_dop_silence(&mut out, 4, 2, 0xFA), 0x05);
        assert_eq!(out, [0, 0x69, 0x69, 0x05, 0, 0x69, 0x69, 0x05]);
    }
}
