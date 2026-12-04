//! Loudness normalization, ported from QBZ: `qbz-audio`'s `loudness.rs`,
//! `loudness_cache.rs`, `loudness_analyzer.rs` and `dynamic_amplify.rs`,
//! and `qbz-player`'s `normalization.rs`.
//!
//! A track starts at a gain resolved before its first sample. By default
//! that is the cache of measured loudness, then the ReplayGain the source or
//! the file gives (kept in the cache as such), else unity. Asked to, the
//! loudness the music says about itself -- the track's or its album's --
//! comes before any measurement. While it plays, the analyzer
//! measures it (BS.1770 integrated loudness and true peak, `ebur128`): when
//! nothing was known, the first measurement after ten seconds sets the gain
//! once, and the ramp glides to it in 400 ms; every later window only
//! refines the cache. The gain is a plain multiplication: no limiter, no
//! compressor. It changes the samples, so a normalized track is processed,
//! never bit-perfect.

pub mod analyzer;
pub mod cache;
pub mod level;
pub mod ramp;

/// ReplayGain 2.0's reference: a track gain of `g` dB means the track sits
/// at `-18 - g` LUFS.
pub const REPLAYGAIN_REFERENCE_LUFS: f32 = -18.0;
/// The most a track is raised. Lowering is never capped.
pub const MAX_BOOST_DB: f32 = 6.0;
/// What is kept under full scale when a peak is known and clipping is
/// guarded.
const PEAK_HEADROOM_DB: f32 = -1.0;

/// The targets the setting offers, QBZ's.
pub const TARGETS: [f32; 5] = [-11.0, -14.0, -16.0, -18.0, -23.0];
/// The target until one is chosen: what streaming services aim at.
pub const DEFAULT_TARGET: f32 = -14.0;

/// A gain in dB as a factor: 0 dB is 1.0, -6 dB about 0.5.
pub fn db_to_linear(db: f32) -> f32 {
    10_f32.powf(db / 20.0)
}

pub fn lufs_from_replaygain(gain_db: f32) -> f32 {
    REPLAYGAIN_REFERENCE_LUFS - gain_db
}

/// How loud a piece of music is, in LUFS, and its peak as a fraction of
/// full scale when known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    pub lufs: f32,
    pub peak: Option<f32>,
}

impl Loudness {
    /// What a ReplayGain 2.0 gain says: the music sits at `-18 - gain`.
    pub fn from_replaygain(gain_db: f32, peak: Option<f32>) -> Self {
        Self { lufs: lufs_from_replaygain(gain_db), peak }
    }

    /// Nothing when the figure is no number; a peak that is none is dropped.
    fn valid(self) -> Option<Self> {
        self.lufs.is_finite().then(|| Self { lufs: self.lufs, peak: self.peak.filter(|p| p.is_finite() && *p > 0.0) })
    }
}

/// What a track says about its own loudness and its album's: from its
/// source or its file's tags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Told {
    pub track: Option<Loudness>,
    pub album: Option<Loudness>,
}

impl Told {
    /// The track's figure alone.
    pub fn track(loudness: Loudness) -> Self {
        Self { track: Some(loudness), album: None }
    }

    /// What is a number of it, or nothing when none of it is.
    pub fn valid(self) -> Option<Self> {
        let told = Self { track: self.track.and_then(Loudness::valid), album: self.album.and_then(Loudness::valid) };
        (told.track.is_some() || told.album.is_some()).then_some(told)
    }

    /// The figure `prefer` asks for, or the other one when it is missing.
    fn chosen(self, prefer: Prefer) -> Option<Loudness> {
        match prefer {
            Prefer::Album => self.album.or(self.track),
            Prefer::Track | Prefer::Measured => self.track.or(self.album),
        }
    }
}

/// What a file's tags say about its loudness and its album's.
pub fn told_by(tags: &chilpa_tags::Tags) -> Told {
    let loudness = |gain: chilpa_tags::Gain| Loudness { lufs: gain.lufs(), peak: gain.peak };
    Told { track: tags.track_gain().map(loudness), album: tags.album_gain().map(loudness) }
}

/// Which loudness a track starts at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Prefer {
    /// What was measured, else the track's own ReplayGain.
    #[default]
    Measured,
    /// The track's gain from its source or its tags, over any measurement.
    Track,
    /// The album's, so its tracks keep their levels against each other.
    Album,
}

/// The factor that moves a track at `lufs` to `target`: a boost capped at
/// [`MAX_BOOST_DB`], and with `prevent_clipping` a boost further capped at
/// what keeps the known peak [`PEAK_HEADROOM_DB`] under full scale. The guard
/// only limits a boost: a track that needs none keeps unity (or its cut)
/// even when its own peaks already sit above the headroom.
pub fn gain_for(lufs: f32, peak: Option<f32>, target: f32, prevent_clipping: bool) -> f32 {
    let db = (target - lufs).min(MAX_BOOST_DB);
    let mut gain = db_to_linear(db);
    if prevent_clipping {
        if let Some(peak) = peak.filter(|p| *p > 0.0) {
            let ceiling = (db_to_linear(PEAK_HEADROOM_DB) / peak).max(1.0);
            if gain > ceiling {
                gain = ceiling;
            }
        }
    }
    gain
}

/// A track's gain before its first sample, and whether it was known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartGain {
    pub gain: f32,
    pub known: bool,
}

/// The start gain (QBZ, `resolve_start_gain`).
///
/// Measured first, by default: the cache, then the track's figure from its
/// source or its file's tags, which is kept in the cache as a full-track
/// figure. With the music's own figures preferred, the one asked for -- the
/// track's or the album's, or the other when it is missing -- comes before
/// the cache, and nothing is kept: an album's figure is not the track's.
/// Unity when nothing is known, and the analyzer measures it.
///
/// What the source says is the whole answer when it says anything; the
/// file's tags are read only otherwise, and only when needed.
pub fn start_gain(
    cache: &cache::LoudnessCache,
    key: &str,
    prefer: Prefer,
    said: Option<Told>,
    tags: impl FnOnce() -> Told,
    target: f32,
    prevent_clipping: bool,
) -> StartGain {
    let mut tags = Some(tags);
    let mut told = || said.and_then(Told::valid).or_else(|| tags.take().and_then(|tags| tags().valid()));
    let known = |loudness: Loudness| StartGain { gain: gain_for(loudness.lufs, loudness.peak, target, prevent_clipping), known: true };
    if prefer != Prefer::Measured {
        if let Some(loudness) = told().and_then(|told| told.chosen(prefer)) {
            return known(loudness);
        }
    }
    if let Some((gain, _)) = cache.resolve_gain(key, target, prevent_clipping) {
        return StartGain { gain, known: true };
    }
    if prefer == Prefer::Measured {
        if let Some(track) = told().and_then(|told| told.track) {
            cache.store(key, track.lufs, track.peak, cache::Rank::ReplayGain);
            return known(track);
        }
    }
    StartGain { gain: 1.0, known: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decibels_are_factors() {
        assert!((db_to_linear(0.0) - 1.0).abs() < 0.001);
        assert!((db_to_linear(-6.0) - 0.501).abs() < 0.01);
        assert!((db_to_linear(6.0) - 1.995).abs() < 0.01);
        assert!((db_to_linear(-20.0) - 0.1).abs() < 0.001);
    }

    #[test]
    fn the_gain_follows_the_target_and_its_caps() {
        // -12 LUFS to -14: two dB down; to -18: six down.
        assert!((gain_for(-12.0, None, -14.0, true) - db_to_linear(-2.0)).abs() < 0.001);
        assert!((gain_for(-12.0, None, -18.0, true) - db_to_linear(-6.0)).abs() < 0.001);
        // A quiet track: never more than +6 dB without a peak.
        assert!((gain_for(-30.0, None, -14.0, true) - db_to_linear(6.0)).abs() < 0.001);
        // With a peak at 0.5 the ceiling is -1 dBFS over it.
        assert!((gain_for(-30.0, Some(0.5), -14.0, true) - db_to_linear(-1.0) / 0.5).abs() < 0.001);
        // A peak already at 0.9 leaves no room to boost, and is not cut.
        assert_eq!(gain_for(-20.0, Some(0.9), -14.0, true), 1.0);
        // Without the guard the boost is the full six.
        assert!((gain_for(-30.0, Some(0.9), -14.0, false) - db_to_linear(6.0)).abs() < 0.001);
        // A cut is never capped.
        assert!((gain_for(-5.0, Some(1.0), -14.0, true) - db_to_linear(-9.0)).abs() < 0.001);
        assert_eq!(lufs_from_replaygain(-4.0), -14.0);
    }

    /// What a ReplayGain of `gain_db` says about a track, from its source
    /// or its tags.
    fn replaygain(gain_db: f32, peak: Option<f32>) -> Told {
        Told::track(Loudness::from_replaygain(gain_db, peak))
    }

    fn nothing() -> Told {
        Told::default()
    }

    #[test]
    fn the_start_gain_prefers_the_cache_then_replaygain_then_unity() {
        let cache = cache::LoudnessCache::in_memory();
        let measured = Prefer::Measured;
        let unknown = start_gain(&cache, "a", measured, None, nothing, -14.0, true);
        assert_eq!(unknown, StartGain { gain: 1.0, known: false });
        // ReplayGain -4 dB is -14 LUFS: at a -14 target, unity, and it is kept.
        let said = start_gain(&cache, "b", measured, Some(replaygain(-4.0, None)), || panic!("the source's gain wins over the tags"), -14.0, true);
        assert_eq!(said, StartGain { gain: 1.0, known: true });
        assert_eq!(cache.lookup("b").map(|r| r.rank), Some(cache::Rank::ReplayGain));
        let tagged = start_gain(&cache, "c", measured, None, || replaygain(-4.0, Some(0.5)), -18.0, true);
        assert!(tagged.known && (tagged.gain - db_to_linear(-4.0)).abs() < 0.001);
        // A measured row wins over everything.
        cache.store("d", -20.0, None, cache::Rank::Measured);
        let kept = start_gain(&cache, "d", measured, Some(replaygain(-10.0, None)), nothing, -14.0, true);
        assert!((kept.gain - db_to_linear(6.0)).abs() < 0.001);
    }

    #[test]
    fn a_source_gain_of_zero_still_replaces_the_tags() {
        let cache = cache::LoudnessCache::in_memory();
        let said = start_gain(&cache, "z", Prefer::Measured, Some(replaygain(0.0, None)), || panic!("the tags are not read"), -18.0, true);
        assert_eq!(said, StartGain { gain: 1.0, known: true });
        let nan = start_gain(&cache, "n", Prefer::Measured, Some(replaygain(f32::NAN, None)), nothing, -18.0, true);
        assert_eq!(nan, StartGain { gain: 1.0, known: false }, "a gain that is no number says nothing");
    }

    #[test]
    fn the_music_s_own_figure_wins_over_a_measurement_when_preferred() {
        let cache = cache::LoudnessCache::in_memory();
        // Measured at -20 LUFS after a whole play; the file says -10.
        cache.store("e", -20.0, None, cache::Rank::Measured);
        let tags = || replaygain(-8.0, None);
        let measured = start_gain(&cache, "e", Prefer::Measured, None, tags, -14.0, true);
        assert!((measured.gain - db_to_linear(6.0)).abs() < 0.001, "by default the measurement stays");
        let own = start_gain(&cache, "e", Prefer::Track, None, tags, -14.0, true);
        assert!(own.known && (own.gain - db_to_linear(-4.0)).abs() < 0.001, "the tag's -10 LUFS, four dB down");
        assert_eq!(cache.lookup("e").map(|r| (r.lufs, r.rank)), Some((-20.0, cache::Rank::Measured)), "and the cache is left as it was");
        // Nothing in the music: the measurement is still there for it.
        let none = start_gain(&cache, "e", Prefer::Album, None, nothing, -14.0, true);
        assert!((none.gain - db_to_linear(6.0)).abs() < 0.001);
    }

    #[test]
    fn the_album_or_the_track_figure_and_the_other_when_one_is_missing() {
        let cache = cache::LoudnessCache::in_memory();
        let both = Told { track: Some(Loudness { lufs: -10.0, peak: None }), album: Some(Loudness { lufs: -12.0, peak: None }) };
        let at = |prefer, told: Told| start_gain(&cache, "f", prefer, Some(told), nothing, -14.0, true).gain;
        assert!((at(Prefer::Track, both) - db_to_linear(-4.0)).abs() < 0.001);
        assert!((at(Prefer::Album, both) - db_to_linear(-2.0)).abs() < 0.001);
        let track_only = Told { album: None, ..both };
        assert!((at(Prefer::Album, track_only) - db_to_linear(-4.0)).abs() < 0.001, "no album figure: the track's");
        let album_only = Told { track: None, ..both };
        assert!((at(Prefer::Track, album_only) - db_to_linear(-2.0)).abs() < 0.001, "no track figure: the album's");
        assert_eq!(cache.lookup("f"), None, "an album figure is never kept as the track's");
        // Measuring by default, an album figure alone is not the track's.
        let alone = start_gain(&cache, "g", Prefer::Measured, Some(album_only), nothing, -14.0, true);
        assert_eq!(alone, StartGain { gain: 1.0, known: false });
    }

    #[test]
    fn the_tags_are_read_once_and_only_when_needed() {
        let cache = cache::LoudnessCache::in_memory();
        cache.store("h", -14.0, None, cache::Rank::Measured);
        let _ = start_gain(&cache, "h", Prefer::Measured, None, || panic!("the cache answered"), -14.0, true);
        let reads = std::cell::Cell::new(0);
        let tags = || {
            reads.set(reads.get() + 1);
            nothing()
        };
        let _ = start_gain(&cache, "i", Prefer::Track, None, tags, -14.0, true);
        assert_eq!(reads.get(), 1);
    }
}
