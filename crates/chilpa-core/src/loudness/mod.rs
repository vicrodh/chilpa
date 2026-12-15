//! Loudness normalization, ported from QBZ: `qbz-audio`'s `loudness.rs`,
//! `loudness_cache.rs`, `loudness_analyzer.rs` and `dynamic_amplify.rs`,
//! and `qbz-player`'s `normalization.rs`.
//!
//! A track starts at a gain resolved before its first sample. By default
//! that is the cache of measured loudness, then the ReplayGain the source or
//! the file gives (kept in the cache as such). When nothing is known the
//! track starts with a cautious cut ([`unknown_start_gain`]), not at unity,
//! so a loud master does not play at full level before its first
//! measurement. Asked to, the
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

/// The loudness assumed for a track nothing is known about, until its first
/// measurement: loud masters and broadcast chains sit around it.
const UNKNOWN_ASSUMED_LUFS: f32 = -10.0;
/// The most a track nothing is known about is lowered before measurement.
const UNKNOWN_MAX_CUT_DB: f32 = 12.0;

/// The targets the setting offers: QBZ's, and the 2 dB steps between -12 and
/// -26 LUFS.
pub const TARGETS: [f32; 10] = [-11.0, -12.0, -14.0, -16.0, -18.0, -20.0, -22.0, -23.0, -24.0, -26.0];
/// The target until one is chosen: what streaming services aim at.
pub const DEFAULT_TARGET: f32 = -14.0;

/// A gain in dB as a factor: 0 dB is 1.0, -6 dB about 0.5.
pub fn db_to_linear(db: f32) -> f32 {
    10_f32.powf(db / 20.0)
}

/// The gain a track starts with when nothing is known about its loudness:
/// the target less [`UNKNOWN_ASSUMED_LUFS`], as a cut only and at most
/// [`UNKNOWN_MAX_CUT_DB`]. The first measurement replaces it, and a replay
/// starts from the measured cache.
pub fn unknown_start_gain(target: f32) -> f32 {
    // A target that is no number leaves the track as it is, as in [`gain_for`].
    if !target.is_finite() {
        return 1.0;
    }
    db_to_linear((target - UNKNOWN_ASSUMED_LUFS).clamp(-UNKNOWN_MAX_CUT_DB, 0.0))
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

    /// Nothing when the figure is no loudness music has: not a number, or
    /// outside [`PLAUSIBLE`], as a tag written at another scale would be. A
    /// peak that is none is dropped.
    fn valid(self) -> Option<Self> {
        PLAUSIBLE.contains(&self.lufs).then(|| Self { lufs: self.lufs, peak: self.peak.filter(|p| p.is_finite() && *p > 0.0) })
    }
}

/// The loudness a figure the music carries may say, in LUFS. Past either
/// end it is a broken tag: a cut that would silence the track, or a boost.
pub const PLAUSIBLE: std::ops::RangeInclusive<f32> = -70.0..=3.0;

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

    /// The figure `prefer` asks for, or the other one when it is missing,
    /// and which one it is.
    fn chosen(self, prefer: Prefer) -> Option<(Loudness, GainFrom)> {
        let album = self.album.map(|album| (album, GainFrom::Album));
        let track = self.track.map(|track| (track, GainFrom::Track));
        match prefer {
            Prefer::Album => album.or(track),
            Prefer::Track | Prefer::Measured => track.or(album),
        }
    }
}

/// Where the gain a track plays at comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GainFrom {
    /// The album's figure, as the music says it.
    Album,
    /// The track's own figure, as the music says it.
    Track,
    /// A track figure the music said on an earlier play, kept in the cache.
    Kept,
    /// Measured here over the whole track.
    Measured,
    /// Measured here over part of the track.
    Partial,
    /// Nothing was known as it started: the analyzer sets it after its
    /// first window.
    Measuring,
    /// Measured here during this play, after it started at the cautious
    /// cut of [`unknown_start_gain`].
    Live,
}

/// Where a start gain came from, and whether a peak held its boost down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub from: GainFrom,
    /// Said by the track's source (a server, an offline copy of it), not
    /// read from the file's tags.
    pub said: bool,
    /// A known peak, or no peak known at all, kept it from the boost the
    /// figure asked for.
    pub limited: bool,
}

/// The normalization of the track playing, as the window reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Applied {
    pub origin: Origin,
    /// The gain now, in dB: the analyzer may move it once after the start.
    pub db: f32,
}

/// The gain a track's ramp follows, and whether the analyzer has written
/// it during this play.
#[derive(Clone, Debug, Default)]
pub struct Live {
    pub gain: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub measured: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// What the player tells the window about the gain of the track it is
/// playing. Set as each track's gain stage is built, never per block.
#[derive(Default)]
pub struct GainNow(std::sync::Mutex<Option<(Origin, Live)>>);

impl GainNow {
    /// The track now playing is leveled from `origin`, at the gain `live`
    /// holds; or, with nothing, it is not leveled at all.
    pub fn set(&self, now: Option<(Origin, Live)>) {
        if let Ok(mut held) = self.0.lock() {
            *held = now;
        }
    }

    /// The normalization of the track playing, if it is leveled. A start
    /// that knew nothing becomes [`GainFrom::Live`] once the analyzer has
    /// written its gain, even when that gain is unity.
    pub fn read(&self) -> Option<Applied> {
        let held = self.0.lock().ok()?;
        let (origin, live) = held.as_ref()?;
        let mut origin = *origin;
        // The flag first: once it is seen, so is the gain written before it.
        if origin.from == GainFrom::Measuring && live.measured.load(std::sync::atomic::Ordering::Acquire) {
            origin.from = GainFrom::Live;
        }
        Some(Applied { origin, db: linear_to_db(f32::from_bits(live.gain.load(std::sync::atomic::Ordering::Relaxed))) })
    }
}

fn linear_to_db(gain: f32) -> f32 {
    if gain > 0.0 { 20.0 * gain.log10() } else { f32::NEG_INFINITY }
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
/// what keeps the known peak [`PEAK_HEADROOM_DB`] under full scale. Without
/// a peak nothing says a boost is safe, and with the guard none is made. The
/// guard only limits a boost: a track that needs none keeps unity (or its
/// cut) even when its own peaks already sit above the headroom.
pub fn gain_for(lufs: f32, peak: Option<f32>, target: f32, prevent_clipping: bool) -> f32 {
    // A figure that is no number moves nothing: `min` would turn it into
    // the full boost.
    let wanted = target - lufs;
    if !wanted.is_finite() {
        return 1.0;
    }
    let gain = db_to_linear(wanted.min(MAX_BOOST_DB));
    if !prevent_clipping || gain <= 1.0 {
        return gain;
    }
    match peak.filter(|p| *p > 0.0) {
        Some(peak) => gain.min((db_to_linear(PEAK_HEADROOM_DB) / peak).max(1.0)),
        None => 1.0,
    }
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
/// figure, so a partial measurement does not replace it. With the music's
/// own figures preferred, the
/// one asked for -- the track's or the album's, or the other when it is
/// missing -- comes before the cache, and nothing is kept: an album's figure
/// is not the track's. Unity when nothing is known, and the analyzer
/// measures it; the leveler then starts at [`unknown_start_gain`].
///
/// The peak that guards a boost is the highest one known for the track: its
/// own, its album's, or the one measured here. With `prevent_clipping` and no
/// peak known anywhere, [`gain_for`] makes no boost: a cut still is made.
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
    start_gain_from(cache, key, prefer, said, tags, target, prevent_clipping).0
}

/// [`start_gain`], and where it came from.
pub fn start_gain_from(
    cache: &cache::LoudnessCache,
    key: &str,
    prefer: Prefer,
    said: Option<Told>,
    tags: impl FnOnce() -> Told,
    target: f32,
    prevent_clipping: bool,
) -> (StartGain, Origin) {
    let said = said.and_then(Told::valid);
    let by_source = said.is_some();
    let mut tags = Some(tags);
    let mut told = || said.or_else(|| tags.take().and_then(|tags| tags().valid()));
    let guarded = |lufs: f32, peak: Option<f32>, from: GainFrom, said: bool| {
        let gain = gain_for(lufs, peak, target, prevent_clipping);
        let asked = db_to_linear((target - lufs).min(MAX_BOOST_DB));
        (StartGain { gain, known: true }, Origin { from, said, limited: gain < asked * 0.999 })
    };
    let measured = cache.lookup(key);
    if prefer != Prefer::Measured {
        if let Some(told) = told() {
            if let Some((chosen, from)) = told.chosen(prefer) {
                let peaks = [chosen.peak, told.track.and_then(|t| t.peak), told.album.and_then(|a| a.peak), measured.as_ref().and_then(|row| row.peak)];
                return guarded(chosen.lufs, peaks.into_iter().flatten().reduce(f32::max), from, by_source);
            }
        }
    }
    if let Some(row) = measured {
        let from = match row.rank {
            cache::Rank::Measured => GainFrom::Measured,
            cache::Rank::Partial => GainFrom::Partial,
            cache::Rank::ReplayGain => GainFrom::Kept,
        };
        return guarded(row.lufs, row.peak, from, false);
    }
    if prefer == Prefer::Measured {
        if let Some(track) = told().and_then(|told| told.track) {
            cache.store(key, track.lufs, track.peak, cache::Rank::ReplayGain);
            return guarded(track.lufs, track.peak, GainFrom::Track, by_source);
        }
    }
    (StartGain { gain: 1.0, known: false }, Origin { from: GainFrom::Measuring, said: false, limited: false })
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
        // A quiet track without a peak: no boost while clipping is guarded,
        // never more than +6 dB when it is not.
        assert_eq!(gain_for(-30.0, None, -14.0, true), 1.0);
        assert!((gain_for(-30.0, None, -14.0, false) - db_to_linear(6.0)).abs() < 0.001);
        // With a peak at 0.5 the ceiling is -1 dBFS over it.
        assert!((gain_for(-30.0, Some(0.5), -14.0, true) - db_to_linear(-1.0) / 0.5).abs() < 0.001);
        // A peak already at 0.9 leaves no room to boost, and is not cut.
        assert_eq!(gain_for(-20.0, Some(0.9), -14.0, true), 1.0);
        // Without the guard the boost is the full six.
        assert!((gain_for(-30.0, Some(0.9), -14.0, false) - db_to_linear(6.0)).abs() < 0.001);
        // A cut is never capped.
        assert!((gain_for(-5.0, Some(1.0), -14.0, true) - db_to_linear(-9.0)).abs() < 0.001);
        // A loudness or target that is no number leaves the track as it is.
        assert_eq!(gain_for(f32::NAN, Some(0.1), -14.0, false), 1.0);
        assert_eq!(gain_for(-20.0, Some(0.1), f32::NAN, true), 1.0);
        assert_eq!(gain_for(f32::NEG_INFINITY, None, -14.0, false), 1.0);
        assert_eq!(lufs_from_replaygain(-4.0), -14.0);
    }

    #[test]
    fn a_track_nothing_is_known_about_starts_with_a_capped_cut_and_never_a_boost() {
        // -10 LUFS assumed: four down to -14, eight to -18.
        assert!((unknown_start_gain(-14.0) - db_to_linear(-4.0)).abs() < 0.0001);
        assert!((unknown_start_gain(-18.0) - db_to_linear(-8.0)).abs() < 0.0001);
        // Sixteen down to -26 is held at twelve.
        assert!((unknown_start_gain(-26.0) - db_to_linear(-12.0)).abs() < 0.0001);
        // A target louder than the assumption is no reason to boost.
        assert_eq!(unknown_start_gain(-8.0), 1.0);
        assert_eq!(unknown_start_gain(f32::NAN), 1.0);
        for target in TARGETS {
            let gain = unknown_start_gain(target);
            assert!(gain > 0.0 && gain < 1.0, "{target}");
        }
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
        let said = start_gain(&cache, "b", measured, Some(replaygain(-4.0, Some(0.5))), || panic!("the source's gain wins over the tags"), -14.0, true);
        assert_eq!(said, StartGain { gain: 1.0, known: true });
        assert_eq!(cache.lookup("b").map(|r| r.rank), Some(cache::Rank::ReplayGain));
        // Without its peak it is kept too, so a partial measurement does
        // not replace it; kept, it still boosts nothing blind.
        let without_peak = start_gain(&cache, "b2", measured, Some(replaygain(-4.0, None)), nothing, -14.0, true);
        assert_eq!(without_peak, StartGain { gain: 1.0, known: true });
        assert_eq!(cache.lookup("b2").map(|r| (r.peak, r.rank)), Some((None, cache::Rank::ReplayGain)));
        assert!(!cache.store("b2", -30.0, Some(0.2), cache::Rank::Partial), "a partial window does not replace it");
        let tagged = start_gain(&cache, "c", measured, None, || replaygain(-4.0, Some(0.5)), -18.0, true);
        assert!(tagged.known && (tagged.gain - db_to_linear(-4.0)).abs() < 0.001);
        // A measured row wins over everything.
        cache.store("d", -20.0, Some(0.3), cache::Rank::Measured);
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
        cache.store("e", -20.0, Some(0.3), cache::Rank::Measured);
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
    fn a_boost_is_guarded_by_the_highest_peak_known_and_never_made_blind() {
        // A Jellyfin track at -25 LUFS whose true peak, measured here, is
        // 0.97: its server says +7 dB and no peak. Six dB up would clip it.
        let cache = cache::LoudnessCache::in_memory();
        let server = Told::track(Loudness::from_replaygain(7.0, None));
        cache.store("j", -25.0, Some(0.97), cache::Rank::Measured);
        let guarded = start_gain(&cache, "j", Prefer::Track, Some(server), nothing, -14.0, true);
        assert_eq!(guarded, StartGain { gain: 1.0, known: true }, "the measured peak leaves no room");
        // Nothing measured yet: no peak anywhere, so no boost at all.
        let blind = start_gain(&cache, "k", Prefer::Track, Some(server), nothing, -14.0, true);
        assert_eq!(blind, StartGain { gain: 1.0, known: true });
        // A cut needs no peak, and with the guard off the boost is the listener's call.
        let loud = start_gain(&cache, "k", Prefer::Track, Some(Told::track(Loudness::from_replaygain(-6.0, None))), nothing, -14.0, true);
        assert!((loud.gain - db_to_linear(-2.0)).abs() < 0.001);
        let unguarded = start_gain(&cache, "k", Prefer::Track, Some(server), nothing, -14.0, false);
        assert!((unguarded.gain - db_to_linear(6.0)).abs() < 0.001);
        // The album's figure has no peak, the track's says 0.98: that one guards.
        let album = Told { track: Some(Loudness { lufs: -20.0, peak: Some(0.98) }), album: Some(Loudness { lufs: -22.0, peak: None }) };
        let kept = start_gain(&cache, "l", Prefer::Album, Some(album), nothing, -14.0, true);
        assert_eq!(kept, StartGain { gain: 1.0, known: true });
        // Measuring by default, a figure without a peak boosts nothing, then
        // or later from the cache.
        let first = start_gain(&cache, "m", Prefer::Measured, Some(server), nothing, -14.0, true);
        assert_eq!(first, StartGain { gain: 1.0, known: true });
        assert_eq!(start_gain(&cache, "m", Prefer::Measured, None, nothing, -14.0, true), StartGain { gain: 1.0, known: true });
    }

    #[test]
    fn a_figure_no_music_has_is_no_figure() {
        let cache = cache::LoudnessCache::in_memory();
        // R128_TRACK_GAIN written in hundredths instead of 1/256 dB steps.
        let broken = Told::track(Loudness { lufs: -23.0 + 2283000.0 / 256.0, peak: None });
        assert_eq!(start_gain(&cache, "p", Prefer::Track, Some(broken), nothing, -14.0, true), StartGain { gain: 1.0, known: false });
        let silent = Told::track(Loudness::from_replaygain(500.0, None));
        assert_eq!(start_gain(&cache, "q", Prefer::Track, Some(silent), nothing, -14.0, true), StartGain { gain: 1.0, known: false });
    }

    #[test]
    fn the_start_gain_says_where_it_came_from() {
        let cache = cache::LoudnessCache::in_memory();
        let from = |key: &str, prefer, said: Option<Told>, tags: Told| start_gain_from(&cache, key, prefer, said, || tags, -14.0, true).1;
        let both = Told { track: Some(Loudness { lufs: -10.0, peak: Some(0.9) }), album: Some(Loudness { lufs: -12.0, peak: Some(0.9) }) };
        assert_eq!(from("a", Prefer::Album, None, both), Origin { from: GainFrom::Album, said: false, limited: false }, "the file's album figure");
        assert_eq!(from("a", Prefer::Track, Some(both), nothing()), Origin { from: GainFrom::Track, said: true, limited: false }, "the server's track figure");
        assert_eq!(from("a", Prefer::Album, None, Told { album: None, ..both }).from, GainFrom::Track, "no album figure: the track's");
        assert_eq!(from("b", Prefer::Measured, None, nothing()), Origin { from: GainFrom::Measuring, said: false, limited: false });
        // Measuring by default, the track's figure is kept and said as kept the next time.
        assert_eq!(from("c", Prefer::Measured, None, both).from, GainFrom::Track);
        assert_eq!(from("c", Prefer::Measured, None, nothing()).from, GainFrom::Kept);
        cache.store("d", -14.0, Some(0.5), cache::Rank::Measured);
        cache.store("e", -14.0, Some(0.5), cache::Rank::Partial);
        assert_eq!(from("d", Prefer::Measured, None, nothing()).from, GainFrom::Measured);
        assert_eq!(from("e", Prefer::Measured, None, nothing()).from, GainFrom::Partial);
        // A quiet track whose peak leaves no room: held down. A cut never is.
        let quiet = Told::track(Loudness { lufs: -25.0, peak: Some(0.97) });
        assert!(from("f", Prefer::Track, Some(quiet), nothing()).limited);
        assert!(from("f", Prefer::Track, Some(Told::track(Loudness { lufs: -25.0, peak: None })), nothing()).limited, "no peak, no boost");
        assert!(!from("f", Prefer::Track, Some(Told::track(Loudness { lufs: -8.0, peak: None })), nothing()).limited);
    }

    #[test]
    fn the_window_reads_the_gain_now_and_a_live_measurement_as_one() {
        use std::sync::atomic::Ordering;
        let now = GainNow::default();
        assert_eq!(now.read(), None);
        let live = Live { gain: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(1.0f32.to_bits())), ..Live::default() };
        now.set(Some((Origin { from: GainFrom::Measuring, said: false, limited: false }, live.clone())));
        assert_eq!(now.read().map(|applied| (applied.origin.from, applied.db)), Some((GainFrom::Measuring, 0.0)));
        // Measured and left at unity: a peak that forbids the boost.
        live.measured.store(true, Ordering::Relaxed);
        assert_eq!(now.read().map(|applied| (applied.origin.from, applied.db)), Some((GainFrom::Live, 0.0)), "measured, even at unity");
        live.gain.store(db_to_linear(-6.0).to_bits(), Ordering::Relaxed);
        let measured = now.read().expect("still leveled");
        assert_eq!(measured.origin.from, GainFrom::Live);
        assert!((measured.db - -6.0).abs() < 0.01);
        now.set(None);
        assert_eq!(now.read(), None, "a track not leveled says nothing");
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
