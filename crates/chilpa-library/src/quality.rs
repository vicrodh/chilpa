//! What a file is, said the way a list shows it.
//!
//! The window colors one icon by tier and writes a short label next to it
//! ("FLAC 24/96"). Both are decided here, not in QML: the bits are the ones
//! that carry the signal, which is what the file and the engine say, and
//! never the width of the word the device was opened with. A 16 bit rip
//! going out in 32 bit words is still 16 bits, and saying 24 or 32 is the
//! bug that already shipped once.

/// How good a file is, as the quality icon is colored.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tier {
    #[default]
    Unknown,
    /// MP3, AAC, Ogg, Opus: what was thrown away is gone.
    Lossy,
    /// 16 bits at 48 kHz or less.
    Lossless,
    /// 24 bits or more, or above 48 kHz.
    HiRes,
    /// DSD64 and up.
    Dsd,
}

impl Tier {
    /// As a number, for a model role: 0 unknown to 4 DSD.
    pub fn rank(self) -> i32 {
        self as i32
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Quality {
    /// "FLAC", "ALAC", "MP3", "DSD". Empty when it is not known.
    pub format: String,
    /// The bits that carry the signal. `None` on a lossy file.
    pub bits: Option<u8>,
    pub rate_hz: Option<u32>,
    /// The bitrate of a lossy file, when it is known. `None` on the rest.
    pub kbps: Option<u32>,
    pub tier: Tier,
}

/// The lowest DSD rate, DSD64: 64 times 44.1 kHz.
const DSD64: u32 = 2_822_400;

impl Quality {
    /// A file's quality from its extension and what its header states.
    pub fn of_file(path: &str, bits: Option<u8>, rate_hz: Option<u32>) -> Quality {
        let ext = std::path::Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let (format, lossy) = match ext.as_str() {
            "flac" => ("FLAC", false),
            "alac" => ("ALAC", false),
            // One container, two codecs: only the lossless one states bits.
            "m4a" | "mp4" if bits.is_some() => ("ALAC", false),
            "m4a" | "mp4" | "aac" => ("AAC", true),
            "mp3" => ("MP3", true),
            "ogg" | "oga" => ("Ogg", true),
            "opus" => ("Opus", true),
            "wav" => ("WAV", false),
            "aif" | "aiff" => ("AIFF", false),
            "wv" => ("WavPack", false),
            "ape" => ("APE", false),
            "dsf" | "dff" | "dsd" | "iso" => ("DSD", false),
            _ => ("", bits.is_none()),
        };
        let dsd = format == "DSD" || rate_hz.is_some_and(|r| r >= DSD64);
        let tier = if dsd {
            Tier::Dsd
        } else if format.is_empty() && bits.is_none() {
            Tier::Unknown
        } else if lossy {
            Tier::Lossy
        } else if bits.is_some_and(|b| b >= 24) || rate_hz.is_some_and(|r| r > 48_000) {
            Tier::HiRes
        } else {
            Tier::Lossless
        };
        Quality {
            format: if dsd { "DSD".to_string() } else { format.to_string() },
            bits: if lossy || dsd { None } else { bits },
            rate_hz,
            kbps: None,
            tier,
        }
    }

    /// The same with its bitrate, which only a lossy file is told by.
    pub fn with_kbps(mut self, kbps: Option<u32>) -> Quality {
        self.kbps = kbps.filter(|kbps| *kbps > 0 && self.tier == Tier::Lossy);
        self
    }

    /// What plays, with the bitrate stated for its track. Only when both name
    /// one format: a server that converts, or a receiver that is sent
    /// something else, plays another bitrate.
    pub fn with_bitrate_of(self, stated: Option<&Quality>) -> Quality {
        let kbps = stated.filter(|stated| stated.format == self.format).and_then(|stated| stated.kbps);
        self.with_kbps(kbps)
    }

    /// A track's quality from what the library knows of it. A server's track
    /// is named by its queue entry, which has no extension; its codec says
    /// what the extension would (ADR-017).
    pub fn of_track(path: &str, codec: Option<&str>, bits: Option<u8>, rate_hz: Option<u32>) -> Quality {
        // A track cut from a file by a sheet has no extension of its own: the
        // codec of the file it is cut from names it.
        let cut = chilpa_models::inside::is_cue(path) && codec.is_some_and(|codec| !codec.is_empty());
        if !cut && !chilpa_models::RemoteEntry::is_remote(path) {
            return Self::of_file(path, bits, rate_hz);
        }
        Self::of_codec(codec.unwrap_or(""), bits, rate_hz)
    }

    /// The codec that names a track a server or a source sent: what the
    /// decoder opened, or the type a receiver was sent, unless that is plain
    /// PCM. Plain PCM is how audio travels, not what it is: a source that
    /// decodes before handing audio over sends PCM, and the format it
    /// declared names the track.
    ///
    /// What was found and is not plain PCM beats any declaration, named or
    /// not: a source that says FLAC and sends MP3 sent MP3. Only a container
    /// that does not say which codec it holds (MP4, Ogg) takes a
    /// declaration it can hold. A declaration counts only when it names a
    /// format, and declared DSD never names PCM: DSD that arrives as PCM
    /// was converted. Plain PCM nobody declared keeps a name a listing
    /// gives a file ("wav", "aiff") and is "pcm" by any other. `declared`
    /// is asked only when it is needed.
    pub fn source_codec(opened: Option<&str>, declared: impl FnOnce() -> Option<String>) -> Option<String> {
        let opened = opened.filter(|codec| !codec.is_empty());
        if let Some(found) = opened.filter(|codec| !plain_pcm(codec)) {
            let held = if matches!(found, "m4a" | "mp4" | "ogg" | "oga") {
                declared().map(|codec| codec.to_ascii_lowercase()).filter(|codec| holds(found, codec))
            } else {
                None
            };
            return held.or_else(|| Some(found.to_string()));
        }
        // Here what was opened, if anything, is plain PCM.
        let named = |codec: &str| !Self::of_codec(codec, None, None).format.is_empty();
        // Plain PCM keeps a name a listing gives a file ("wav", "aiff") and
        // is "pcm" by any other.
        let pcm = |codec: String| if matches!(codec.as_str(), "wav" | "aiff" | "aif") { codec } else { "pcm".to_string() };
        // Nor does a container that does not say its codec: MP4 with bits
        // reads ALAC, and AAC decoded to PCM is not ALAC.
        let names = |codec: &String| named(codec.as_str()) && !(opened.is_some() && Self::of_codec(codec, None, None).tier == Tier::Dsd)
            && !(opened.is_some() && matches!(codec.as_str(), "m4a" | "mp4"));
        let transport = opened.map(|codec| pcm(codec.to_ascii_lowercase()));
        let declared = declared().map(|codec| codec.to_ascii_lowercase()).map(|codec| if plain_pcm(&codec) { pcm(codec) } else { codec });
        declared.filter(names).or(transport)
    }

    /// Whether a resolution declared with the codec `declared` belongs to a
    /// track `named` by `source_codec`: one format both ("dsf" and "dsd",
    /// "vorbis" and "ogg"), plain PCM both, or one of them not said. DSD's
    /// rate on PCM would call it DSD, and a type nobody can name takes no
    /// declared resolution.
    pub fn resolution_fits(named: Option<&str>, declared: Option<&str>) -> bool {
        let (Some(named), Some(declared)) = (named.filter(|codec| !codec.is_empty()), declared.filter(|codec| !codec.is_empty())) else {
            return true;
        };
        if plain_pcm(named) && plain_pcm(declared) {
            return true;
        }
        let format = |codec: &str| Self::of_codec(&codec.to_ascii_lowercase(), None, None).format;
        let named = format(named);
        !named.is_empty() && named == format(declared)
    }

    /// A quality from a codec's name alone, for what has no file name.
    pub fn of_codec(codec: &str, bits: Option<u8>, rate_hz: Option<u32>) -> Quality {
        let ext = match codec {
            "flac" => "flac",
            "alac" => "alac",
            "aac" => "aac",
            // One container, two codecs: `of_file` tells them by the bits.
            "m4a" | "mp4" => "m4a",
            "mp3" => "mp3",
            "vorbis" | "ogg" | "oga" => "ogg",
            "opus" => "opus",
            "wav" | "pcm" => "wav",
            "aiff" | "aif" => "aiff",
            "wavpack" => "wv",
            "ape" => "ape",
            "dsd" | "dsf" | "dff" => "dsf",
            // Plain PCM by any other name: "pcm_s24le", "L16", "x-wav".
            other => pcm_container(other).unwrap_or(""),
        };
        Self::of_file(&format!("track.{ext}"), bits, rate_hz)
    }

    /// For a list column: "FLAC 24/96", "DSD64", "MP3 320", "MP3".
    pub fn short(&self) -> String {
        if self.tier == Tier::Dsd {
            return self.dsd_name();
        }
        match (self.bits, self.rate_hz) {
            (Some(bits), Some(rate)) => format!("{} {bits}/{}", self.format, khz(rate)),
            _ => self.kbps.map_or_else(|| self.format.clone(), |kbps| format!("{} {kbps}", self.format)),
        }
    }

    /// Where there is little room: "FLAC 24-96", "DSD64".
    pub fn brief(&self) -> String {
        if self.tier == Tier::Dsd {
            return self.dsd_name();
        }
        match (self.bits, self.rate_hz) {
            (Some(bits), Some(rate)) => format!("{} {bits}-{}", self.format, khz(rate)),
            (None, Some(rate)) if !self.format.is_empty() => format!("{} {}", self.format, khz(rate)),
            _ => self.format.clone(),
        }
    }

    /// For a record's header: "FLAC · 24-bit / 192 kHz".
    pub fn long(&self) -> String {
        if self.tier == Tier::Dsd {
            return self.dsd_name();
        }
        if let Some(kbps) = self.kbps {
            let rate = self.rate_hz.map(|rate| format!(" · {} kHz", khz(rate))).unwrap_or_default();
            return format!("{} · {kbps} kbps{rate}", self.format);
        }
        match (self.bits, self.rate_hz) {
            (Some(bits), Some(rate)) => format!("{} · {bits}-bit / {} kHz", self.format, khz(rate)),
            (None, Some(rate)) if !self.format.is_empty() => format!("{} · {} kHz", self.format, khz(rate)),
            _ => self.format.clone(),
        }
    }

    fn dsd_name(&self) -> String {
        match self.rate_hz {
            Some(r) if r >= DSD64 => format!("DSD{}", r / 44_100),
            _ => "DSD".to_string(),
        }
    }
}

/// The container plain PCM travels in, by any name the decoder, a
/// container, a server or a media type gives it ("pcm", "pcm_s24le",
/// "x-wav", "L16;rate=44100", "aif"): AIFF for AIFF's names, WAV for the
/// rest. None for what is not plain PCM.
fn pcm_container(codec: &str) -> Option<&'static str> {
    let name = codec.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    match name.trim_start_matches("x-") {
        "aif" | "aiff" => Some("aiff"),
        "lpcm" | "wav" | "wave" | "vnd.wave" | "l16" | "l24" => Some("wav"),
        pcm if pcm.starts_with("pcm") => Some("wav"),
        _ => None,
    }
}

/// Whether a codec is plain PCM, by any name (`pcm_container`).
fn plain_pcm(codec: &str) -> bool {
    pcm_container(codec).is_some()
}

/// Whether a container whose name does not say which codec it holds can
/// hold that one.
fn holds(container: &str, codec: &str) -> bool {
    matches!((container, codec), ("m4a" | "mp4", "alac" | "aac") | ("ogg" | "oga", "vorbis" | "opus"))
}

/// 44100 as "44.1", 96000 as "96".
fn khz(rate: u32) -> String {
    if rate % 1000 == 0 {
        (rate / 1000).to_string()
    } else {
        format!("{:.1}", f64::from(rate) / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_codec_names_the_format_of_what_has_no_file_name() {
        assert_eq!(Quality::of_codec("flac", Some(16), Some(44_100)).brief(), "FLAC 16-44.1");
        assert_eq!(Quality::of_codec("flac", Some(24), Some(96_000)).long(), "FLAC · 24-bit / 96 kHz");
    }

    #[test]
    fn an_explicit_alac_codec_does_not_require_known_resolution() {
        let q = Quality::of_codec("alac", None, None);
        assert_eq!((q.short(), q.tier, q.bits, q.rate_hz), ("ALAC".into(), Tier::Lossless, None, None));
        let q = Quality::of_codec("alac", None, Some(96_000));
        assert_eq!((q.format.as_str(), q.tier, q.bits, q.rate_hz), ("ALAC", Tier::HiRes, None, Some(96_000)));
        assert_eq!(Quality::of_codec("alac", Some(24), Some(48_000)).short(), "ALAC 24/48");
        assert_eq!(Quality::of_codec("aac", None, None).tier, Tier::Lossy);
    }

    #[test]
    fn a_cd_rip_is_lossless_and_says_16_bits() {
        let q = Quality::of_file("/m/a.flac", Some(16), Some(44_100));
        assert_eq!(q.tier, Tier::Lossless);
        assert_eq!(q.short(), "FLAC 16/44.1");
        assert_eq!(q.long(), "FLAC · 16-bit / 44.1 kHz");
    }

    #[test]
    fn more_bits_or_a_higher_rate_is_hi_res() {
        assert_eq!(Quality::of_file("a.flac", Some(24), Some(48_000)).tier, Tier::HiRes);
        assert_eq!(Quality::of_file("a.flac", Some(16), Some(96_000)).tier, Tier::HiRes);
        assert_eq!(Quality::of_file("a.flac", Some(24), Some(192_000)).short(), "FLAC 24/192");
    }

    #[test]
    fn a_lossy_file_carries_no_bits_even_if_a_decoder_reports_some() {
        let q = Quality::of_file("a.mp3", Some(32), Some(44_100));
        assert_eq!((q.tier, q.bits), (Tier::Lossy, None));
        assert_eq!(q.short(), "MP3");
    }

    #[test]
    fn a_lossy_file_says_its_bitrate_and_a_lossless_one_does_not() {
        let q = Quality::of_codec("aac", None, Some(44_100)).with_kbps(Some(96));
        assert_eq!((q.short(), q.long()), ("AAC 96".into(), "AAC · 96 kbps · 44.1 kHz".into()));
        assert_eq!(Quality::of_file("a.mp3", None, Some(44_100)).with_kbps(Some(0)).short(), "MP3");
        let flac = Quality::of_file("a.flac", Some(16), Some(44_100));
        assert_eq!(flac.clone().with_kbps(Some(900)), flac);
        let mp3 = Quality::of_codec("mp3", None, None).with_kbps(Some(320));
        assert_eq!(Quality::of_codec("mp3", None, None).with_bitrate_of(Some(&mp3)).kbps, Some(320));
        assert_eq!(Quality::of_codec("opus", None, None).with_bitrate_of(Some(&mp3)).kbps, None, "converted on the way");
    }

    #[test]
    fn a_vorbis_pcm_reference_does_not_turn_the_source_into_hi_res() {
        for q in [
            Quality::of_file("track.ogg", Some(32), Some(96_000)),
            Quality::of_file("track.oga", Some(32), Some(44_100)),
            Quality::of_codec("vorbis", Some(32), Some(48_000)),
        ] {
            assert_eq!((q.tier, q.bits), (Tier::Lossy, None));
            assert_eq!(q.short(), "Ogg");
        }
    }

    #[test]
    fn the_same_container_is_alac_with_bits_and_aac_without() {
        assert_eq!(Quality::of_file("a.m4a", Some(24), Some(96_000)).short(), "ALAC 24/96");
        let aac = Quality::of_file("a.m4a", None, Some(44_100));
        assert_eq!((aac.format.as_str(), aac.tier), ("AAC", Tier::Lossy));
    }

    #[test]
    fn dsd_is_named_by_its_multiple() {
        let q = Quality::of_file("a.dsf", Some(1), Some(2_822_400));
        assert_eq!((q.tier, q.short()), (Tier::Dsd, "DSD64".to_string()));
        assert_eq!(Quality::of_file("a.dff", None, Some(5_644_800)).short(), "DSD128");
        assert_eq!(Quality::of_file("a.dsf", None, None).short(), "DSD");
    }

    #[test]
    fn what_cannot_be_told_says_nothing() {
        let q = Quality::of_file("a.xyz", None, None);
        assert_eq!((q.tier, q.short()), (Tier::Unknown, String::new()));
    }
}

#[cfg(test)]
mod remote_tests {
    use super::*;

    #[test]
    fn a_server_s_track_is_labelled_by_its_codec() {
        let entry = "remote:example-server/aaaa/0Hj5";
        assert_eq!(Quality::of_track(entry, Some("flac"), Some(24), Some(96_000)).short(), "FLAC 24/96");
        assert_eq!(Quality::of_track(entry, Some("alac"), Some(16), Some(48_000)).short(), "ALAC 16/48");
        assert_eq!(Quality::of_track(entry, Some("opus"), None, Some(48_000)).tier, Tier::Lossy);
        assert_eq!(Quality::of_track("/m/a.flac", Some("mp3"), Some(16), Some(44_100)).format, "FLAC", "a file is named by its extension");
    }

    #[test]
    fn a_track_cut_from_a_sheet_is_labelled_by_the_codec_of_its_audio() {
        let cut = "cue:/m/album.cue#1";
        assert_eq!(Quality::of_track(cut, Some("flac"), Some(16), Some(44_100)).short(), "FLAC 16/44.1");
        assert_eq!(Quality::of_track(cut, Some("mp3"), None, Some(44_100)).tier, Tier::Lossy);
        assert_eq!(Quality::of_track(cut, None, Some(16), Some(44_100)).format, "", "no codec, nothing to say");
    }

    #[test]
    fn every_extension_a_sheet_can_cut_names_a_format() {
        // A cut track's codec is its audio's extension: each one the scan
        // lists, one-bit audio aside, names it as the file itself is named.
        let cut = "cue:/m/album.cue#1";
        for extension in ["flac", "wav", "aiff", "aif", "m4a", "mp4", "alac", "aac", "mp3", "ogg", "oga", "opus"] {
            let file = Quality::of_file(&format!("/m/album.{extension}"), None, Some(44_100));
            let track = Quality::of_track(cut, Some(extension), None, Some(44_100));
            assert_ne!(track.format, "", "{extension}");
            assert_eq!((track.format, track.tier), (file.format, file.tier), "{extension}");
        }
    }

    #[test]
    fn plain_pcm_by_any_name_reads_as_its_container() {
        for codec in ["pcm", "pcm_s24le", "pcm_f32le", "lpcm", "L16", "x-wav", "wave", "wav"] {
            assert_eq!(Quality::of_codec(codec, Some(24), Some(96_000)).short(), "WAV 24/96", "{codec}");
        }
        for codec in ["aiff", "aif", "x-aiff"] {
            assert_eq!(Quality::of_codec(codec, Some(24), Some(96_000)).short(), "AIFF 24/96", "{codec}");
        }
        let entry = "remote:example-server/aaaa/0Hj5";
        assert_eq!(Quality::of_track(entry, Some("pcm_s24le"), Some(24), Some(96_000)).long(), "WAV · 24-bit / 96 kHz", "a server row agrees with the player");
    }

    #[test]
    fn plain_pcm_is_how_a_source_sent_its_track_and_the_declared_codec_names_it() {
        let flac = || Some("flac".to_string());
        for opened in ["pcm", "pcm_s24le", "wav", "x-wav", "aiff", "aif", "x-aiff", "L16;rate=44100"] {
            assert_eq!(Quality::source_codec(Some(opened), flac).as_deref(), Some("flac"), "{opened} is a transport, not a format");
        }
        assert_eq!(Quality::source_codec(Some("pcm"), || Some("FLAC".to_string())).as_deref(), Some("flac"), "named as the library names it");
        let entry = "remote:example-server/aaaa/0Hj5";
        let named = Quality::source_codec(Some("pcm"), flac);
        assert_eq!(Quality::of_track(entry, named.as_deref(), Some(24), Some(96_000)).short(), "FLAC 24/96", "the measured resolution stays");
    }

    #[test]
    fn plain_pcm_nobody_declared_is_wav() {
        let named = Quality::source_codec(Some("pcm"), || None);
        assert_eq!(named.as_deref(), Some("pcm"));
        assert_eq!(Quality::of_codec(named.as_deref().unwrap_or_default(), Some(24), Some(96_000)).short(), "WAV 24/96");
        assert_eq!(Quality::source_codec(Some("pcm"), || Some(String::new())).as_deref(), Some("pcm"), "an empty declaration says nothing");
        for opened in ["L16;rate=44100", "x-wav", "lpcm", "pcm_s24le"] {
            let named = Quality::source_codec(Some(opened), || None);
            assert_eq!(named.as_deref(), Some("pcm"), "{opened} nobody declared is plain PCM");
            assert_eq!(Quality::of_codec(named.as_deref().unwrap_or_default(), None, None).format, "WAV");
        }
        assert_eq!(Quality::source_codec(Some("aiff"), || None).as_deref(), Some("aiff"), "a name it has keeps");
    }

    #[test]
    fn a_declaration_counts_only_when_it_names_a_format() {
        // A server that keeps a probe's codec names ("pcm_s24le") or a plugin's own word.
        for declared in ["pcm_s24le", "pcm_f32le", "lossless", "unknown"] {
            assert_eq!(Quality::source_codec(Some("pcm"), || Some(declared.to_string())).as_deref(), Some("pcm"), "{declared}");
        }
        assert_eq!(Quality::source_codec(None, || Some("pcm_s24le".to_string())).as_deref(), Some("pcm"), "plain PCM by any name");
        let named = Quality::source_codec(Some("pcm"), || Some("pcm_s24le".to_string()));
        assert_eq!(Quality::of_codec(named.as_deref().unwrap_or_default(), Some(24), Some(96_000)).long(), "WAV · 24-bit / 96 kHz");
        // A server that keeps the file's suffix: "aif" is AIFF.
        let named = Quality::source_codec(Some("pcm"), || Some("aif".to_string()));
        assert_eq!(Quality::of_codec(named.as_deref().unwrap_or_default(), Some(24), Some(96_000)).short(), "AIFF 24/96");
    }

    #[test]
    fn a_container_that_does_not_say_its_codec_takes_a_declaration_it_can_hold() {
        assert_eq!(Quality::source_codec(Some("m4a"), || Some("alac".to_string())).as_deref(), Some("alac"));
        assert_eq!(Quality::source_codec(Some("m4a"), || Some("aac".to_string())).as_deref(), Some("aac"));
        assert_eq!(Quality::source_codec(Some("ogg"), || Some("opus".to_string())).as_deref(), Some("opus"));
        assert_eq!(Quality::source_codec(Some("m4a"), || Some("flac".to_string())).as_deref(), Some("m4a"), "an MP4 does not hold FLAC here");
        assert_eq!(Quality::of_codec("m4a", None, Some(44_100)).format, "AAC");
        assert_eq!(Quality::of_codec("m4a", Some(24), Some(96_000)).short(), "ALAC 24/96");
        // A type nobody can name stays unnamed: the declaration does not take its place.
        assert_eq!(Quality::source_codec(Some("application/octet-stream"), || Some("flac".to_string())).as_deref(), Some("application/octet-stream"));
    }

    #[test]
    fn a_declared_resolution_goes_only_with_its_codec() {
        assert!(Quality::resolution_fits(Some("flac"), Some("flac")));
        assert!(Quality::resolution_fits(Some("pcm"), Some("pcm_s24le")), "plain PCM both");
        assert!(Quality::resolution_fits(Some("flac"), None));
        assert!(Quality::resolution_fits(None, Some("flac")));
        assert!(!Quality::resolution_fits(Some("pcm"), Some("dsf")), "DSD's rate on PCM would call it DSD");
        assert!(!Quality::resolution_fits(Some("mp3"), Some("flac")));
        assert!(Quality::resolution_fits(Some("dsf"), Some("dsd")), "one format by two names");
        assert!(Quality::resolution_fits(Some("ogg"), Some("vorbis")));
        assert!(Quality::resolution_fits(Some("flac"), Some("FLAC")));
        assert!(!Quality::resolution_fits(Some("application/octet-stream"), Some("flac")), "a type nobody can name");
    }

    #[test]
    fn a_decoded_compressed_codec_beats_what_the_source_declared() {
        let mut asked = false;
        let named = Quality::source_codec(Some("mp3"), || { asked = true; Some("flac".to_string()) });
        assert_eq!(named.as_deref(), Some("mp3"), "a source that says FLAC and sends MP3 sent MP3");
        assert!(!asked, "a codec the decoder named needs no declaration");
        assert_eq!(Quality::source_codec(None, || Some("flac".to_string())).as_deref(), Some("flac"), "nothing opened: the declaration names it");
        assert_eq!(Quality::source_codec(Some(""), || None), None);
    }

    #[test]
    fn declared_dsd_never_names_what_arrived_as_pcm() {
        for declared in ["dsd", "dsf", "dff", "DSF"] {
            let named = Quality::source_codec(Some("pcm"), || Some(declared.to_string()));
            assert_eq!(named.as_deref(), Some("pcm"), "{declared} sent as PCM was converted");
            let quality = Quality::of_codec(named.as_deref().unwrap_or_default(), Some(24), Some(176_400));
            assert_eq!((quality.short(), quality.tier), ("WAV 24/176.4".to_string(), Tier::HiRes));
        }
        assert_eq!(Quality::source_codec(Some("wav"), || Some("dsd".to_string())).as_deref(), Some("wav"));
        assert_eq!(Quality::source_codec(None, || Some("dsd".to_string())).as_deref(), Some("dsd"), "DSD read as it is keeps its name");
    }

    #[test]
    fn a_container_declared_does_not_name_what_arrived_as_pcm() {
        for declared in ["mp4", "m4a"] {
            let named = Quality::source_codec(Some("pcm"), || Some(declared.to_string()));
            assert_eq!(named.as_deref(), Some("pcm"), "{declared} does not say its codec");
            assert_ne!(Quality::of_codec(named.as_deref().unwrap_or_default(), Some(24), Some(96_000)).format, "ALAC");
        }
    }
}
