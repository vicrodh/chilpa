//! What one-bit audio in PCM words (DoP) asks of this output: which devices
//! may be sent it, and what fills a period the music does not.

/// Whether DoP may be sent to a device, once the user chose DoP for it, holds
/// it alone and its driver takes the exact carrier. `buses` are the ones it
/// hangs from, its own first, as Windows' device tree climbs to its root.
///
/// It has to be shown to be on USB. DoP played by what does not know it is
/// loud noise, and a list of the buses that do not know it is never whole:
/// a laptop's own codec came as `SOUNDWIRE` and passed one. A DAC on its
/// maker's driver has a bus of that driver's name (`TUSBAUDIO_ENUM` is a
/// common one) and hangs from the `USB` device below it, so names nobody
/// knows are climbed over. Bluetooth, the board's codec and software devices
/// are refused where they are met: a Bluetooth radio hangs from USB too.
pub(crate) fn carries_dop<S: AsRef<str>>(buses: &[S]) -> bool {
    for bus in buses {
        let bus = bus.as_ref().trim().to_ascii_uppercase();
        if bus == "USB" {
            return true;
        }
        if bus.is_empty() || bus.starts_with("BTH")
            || matches!(bus.as_str(), "HDAUDIO" | "INTELAUDIO" | "SOUNDWIRE" | "ACPI" | "PCI" | "ROOT" | "SW" | "SWD" | "MMDEVAPI" | "HTREE")
        {
            return false;
        }
    }
    false
}

/// The marker the queued music opens with, when it is DoP: the same marker
/// on every channel of the first frame, and the other one on every channel of
/// the second. The bytes are looked at and not the flag alone, because a sink
/// kept from a PCM track is told of the DoP that follows while the end of the
/// PCM is still queued: a frame of silence put into that is a click.
/// `byte` reads the queue, which starts at a whole frame.
pub(crate) fn opening_marker(byte: impl Fn(usize) -> Option<u8>, word_bytes: usize, channels: usize) -> Option<u8> {
    let marker = |frame: usize| {
        let mut words = (0..channels).map(|channel| byte((frame * channels + channel + 1) * word_bytes - 1));
        let first = words.next()??;
        (matches!(first, 0x05 | 0xFA) && words.all(|other| other == Some(first))).then_some(first)
    };
    let first = marker(0)?;
    let second_queued = byte(2 * channels * word_bytes - 1).is_some();
    (!second_queued || marker(1) == Some(first ^ 0xFF)).then_some(first)
}

/// What a period takes: frames of silence first, then frames of music. The
/// rest of it is silence.
///
/// The marker alternates on every frame, and the frames a gap fills are as
/// many as it lasted, odd as often as even: a period can be odd itself (533
/// frames at 176.4 kHz). So the music that comes back is looked at: when it
/// opens with the marker sent last, one frame of silence goes before it.
/// `first` is the marker it opens with; `last` is 0 when nothing was sent.
pub(crate) fn period_split(period: usize, queued: usize, first: Option<u8>, last: u8) -> (usize, usize) {
    let lead = usize::from(queued > 0 && period > 0 && first == Some(last));
    (lead, queued.min(period - lead))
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
    fn a_dac_carries_dop_under_windows_driver_and_under_its_makers() {
        for buses in [&["USB", "USB", "PCI", "ACPI", "HTREE"][..], &["usb"], &["TUSBAUDIO_ENUM", "USB", "PCI"], &["MAKERAUDIO_ENUM", "MAKERBUS", "USB"]] {
            assert!(carries_dop(buses), "{buses:?}");
        }
    }

    #[test]
    fn what_plays_dop_as_noise_is_refused() {
        for buses in [
            &["HDAUDIO", "PCI", "ACPI"][..], &["INTELAUDIO", "PCI"], &["SOUNDWIRE", "PCI"],
            // The radio of these hangs from USB.
            &["BTHENUM", "BTH", "USB", "PCI"], &["BTHHFENUM", "USB"], &["BTHLEENUM", "USB"],
            &["ROOT", "HTREE"], &["SWD", "USB"], &["SW"], &[""], &[],
            // A bus nobody knows that never reaches USB.
            &["NEWBUS", "PCI", "ACPI", "HTREE"], &["NEWBUS"],
        ] {
            assert!(!carries_dop(buses), "{buses:?}");
        }
    }

    fn markers(bytes: &[u8], word: usize) -> Vec<u8> {
        bytes.chunks_exact(word * 2).map(|f| { assert_eq!(f[word - 1], f[word * 2 - 1]); f[word - 1] }).collect()
    }

    /// A stream of real periods with a ring that runs short at every length:
    /// the DAC must see the marker alternate on every single frame, and every
    /// frame of the music must reach it, once and in order.
    #[test]
    fn the_marker_alternates_across_every_gap() {
        for word in [3, 4] {
            for period in [64usize, 147, 480, 533] {
                for short in 0..period {
                    let total = period * 3;
                    let frame = word * 2;
                    let mut ring: Vec<u8> = Vec::new();
                    for f in 0..total {
                        for _ in 0..2 {
                            let mut w = vec![0u8; word];
                            w[word - 3] = (f % 251) as u8;
                            w[word - 2] = 1;
                            w[word - 1] = if f % 2 == 0 { 0x05 } else { 0xFA };
                            ring.extend(w);
                        }
                    }
                    let (mut sent, mut last, mut at) = (Vec::new(), 0u8, 0usize);
                    for queued in [period, short, 0, period, 0, 0, period, period] {
                        let queued = queued.min(total - at);
                        let first = opening_marker(|i| ring[at * frame..][..queued * frame].get(i).copied(), word, 2);
                        let (lead, music) = period_split(period, queued, first, last);
                        let mut out = vec![0u8; period * frame];
                        last = fill_dop_silence(&mut out[..lead * frame], word, 2, last);
                        out[lead * frame..][..music * frame].copy_from_slice(&ring[at * frame..][..music * frame]);
                        at += music;
                        if music > 0 { last = out[(lead + music) * frame - 1]; }
                        last = fill_dop_silence(&mut out[(lead + music) * frame..], word, 2, last);
                        sent.extend(out);
                    }
                    let seen = markers(&sent, word);
                    assert!(seen.windows(2).all(|m| m[0] != m[1]), "word {word}, period {period}, short {short}");
                    let heard: Vec<u8> = sent.chunks_exact(frame).filter(|f| f[word - 2] == 1).map(|f| f[word - 3]).collect();
                    assert_eq!(heard, (0..at).map(|f| (f % 251) as u8).collect::<Vec<_>>(), "word {word}, period {period}, short {short}");
                }
            }
        }
    }

    #[test]
    fn the_end_of_a_pcm_track_is_never_taken_for_dop() {
        let opens = |frames: &[[u8; 2]]| {
            let bytes: Vec<u8> = frames.iter().flatten().flat_map(|top| [1, 2, *top]).collect();
            opening_marker(|i| bytes.get(i).copied(), 3, 2)
        };
        assert_eq!(opens(&[[0x05, 0x05], [0xFA, 0xFA]]), Some(0x05));
        assert_eq!(opens(&[[0xFA, 0xFA], [0x05, 0x05]]), Some(0xFA));
        assert_eq!(opens(&[[0xFA, 0xFA]]), Some(0xFA), "the last frame of a track");
        // Quiet music, and louder music that passes through a marker's byte.
        for pcm in [&[[0, 0], [0, 0]][..], &[[0x05, 0x05], [0x05, 0x05]], &[[0x05, 0x04], [0xFA, 0xFA]], &[[0x05, 0x05], [0xFA, 0xF9]], &[[0, 0]], &[]] {
            assert_eq!(opens(pcm), None, "{pcm:?}");
            assert_eq!(period_split(480, 900, opens(pcm), 0), (0, 480));
        }
    }

    #[test]
    fn music_that_follows_on_is_never_pushed_back() {
        assert_eq!(period_split(480, 900, Some(0x05), 0), (0, 480), "the first period of a stream");
        assert_eq!(period_split(480, 900, Some(0x05), 0xFA), (0, 480));
        assert_eq!(period_split(480, 1, Some(0x05), 0xFA), (0, 1), "the last frame is handed over");
        assert_eq!(period_split(480, 900, Some(0x05), 0x05), (1, 479));
        assert_eq!(period_split(480, 0, None, 0x05), (0, 0));
        assert_eq!(period_split(480, 479, None, 0x05), (0, 479), "PCM has no marker");
    }

    #[test]
    fn silence_is_dsd_and_not_zeros() {
        let mut out = [9u8; 8];
        assert_eq!(fill_dop_silence(&mut out, 4, 2, 0xFA), 0x05);
        assert_eq!(out, [0, 0x69, 0x69, 0x05, 0, 0x69, 0x69, 0x05]);
    }
}
