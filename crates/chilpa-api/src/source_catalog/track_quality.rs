//! Display album quality as a fallback without promoting it to a track fact.
use super::store::{CardKind, Format, Store, Track};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many resolved streams keep the codec their plugin declared: the ones
/// playing and read ahead, with room to spare.
const STREAMS: usize = 32;

/// What each stream resolved last was decoded from, by queue entry: its
/// codec, and its bitrate when the plugin states one. A
/// source plays one track in more than one quality, so what it said of the
/// track, or what an earlier play measured, may not be what this one is.
#[derive(Default)]
pub(super) struct Streams(VecDeque<(String, String, Option<u32>)>);

impl Streams {
    pub(super) fn codec(&self, path: &str) -> Option<String> {
        self.0.iter().find(|(kept, ..)| kept == path).map(|(_, codec, _)| codec.clone()).filter(|codec| !codec.is_empty())
    }

    pub(super) fn kbps(&self, path: &str) -> Option<u32> {
        self.0.iter().find(|(kept, ..)| kept == path).and_then(|(.., kbps)| *kbps)
    }

    fn keep(&mut self, path: &str, codec: Option<&str>, kbps: Option<u32>) {
        self.0.retain(|(kept, ..)| kept != path);
        let codec = codec.unwrap_or_default();
        if codec.is_empty() && kbps.is_none() { return; }
        if self.0.len() >= STREAMS {
            self.0.pop_front();
        }
        self.0.push_back((path.to_string(), codec.to_ascii_lowercase(), kbps));
    }
}

/// How many tracks are asked about at once, and how many wait: about what a
/// tall window shows. Past that the row asked for longest ago gives way.
const ASKED_AT_ONCE: usize = 2;
const WAITING: usize = 64;
/// One track that cannot be read says nothing of the others; this many in a
/// row say the source does not answer now.
const FAILURES: usize = 3;
const REST: Duration = Duration::from_secs(60);
const ASK_AGAIN: Duration = Duration::from_secs(300);

/// The rows whose quality is asked of their source, the last one shown
/// first. A row asks once, as it is drawn: one that finds the source busy has
/// to wait here, or it stays without its quality until it plays.
#[derive(Default)]
pub(super) struct Asked {
    waiting: Vec<(i64, String)>,
    running: usize,
    since: HashMap<i64, Instant>,
    failures: HashMap<String, (usize, Instant)>,
}

impl Asked {
    fn resting(&self, plugin: &str, now: Instant) -> bool {
        self.failures.get(plugin).is_some_and(|(count, at)| *count >= FAILURES && now.duration_since(*at) < REST)
    }

    fn want(&mut self, id: i64, plugin: &str, now: Instant) {
        self.since.retain(|_, at| now.duration_since(*at) < ASK_AGAIN);
        if self.since.contains_key(&id) || self.resting(plugin, now) {
            return;
        }
        self.waiting.retain(|(waiting, _)| *waiting != id);
        if self.waiting.len() >= WAITING {
            self.waiting.remove(0);
        }
        self.waiting.push((id, plugin.to_string()));
    }

    fn next(&mut self, now: Instant) -> Option<i64> {
        if self.running >= ASKED_AT_ONCE {
            return None;
        }
        let (id, _) = self.waiting.pop()?;
        self.since.insert(id, now);
        self.running += 1;
        Some(id)
    }

    fn done(&mut self, plugin: &str, answered: bool, now: Instant) {
        self.running = self.running.saturating_sub(1);
        if answered {
            self.failures.remove(plugin);
            return;
        }
        let failed = self.failures.entry(plugin.to_string()).or_insert((0, now));
        // A rest that ended starts the count again.
        if failed.0 >= FAILURES { failed.0 = 0; }
        *failed = (failed.0 + 1, now);
        if failed.0 >= FAILURES {
            self.waiting.retain(|(_, waiting)| waiting != plugin);
        }
    }
}

/// Whether a format names the codec its source declared. A stored "pcm" is
/// the decoder's name for what an earlier play measured, not a declaration.
fn declares(format: &Format) -> bool {
    !format.codec.is_empty() && format.codec != "pcm"
}

impl Store {
    fn album_format<'a>(&'a self, track: &'a Track) -> Option<&'a Format> {
        self.cards.get(&track.album_id)
            .filter(|card| card.kind == CardKind::Album && card.plugin == track.plugin)
            .and_then(|card| card.format.as_ref())
    }

    /// A track's format as it is shown: its own, unless its own declares no
    /// codec. Then the record's codec names it, by the rule plain PCM
    /// follows (`Quality::source_codec`), with the track's own resolution
    /// when it has one and the record's when it fits that codec.
    pub(super) fn track_format<'a>(&'a self, track: &'a Track) -> Option<Cow<'a, Format>> {
        let (own, record) = (track.format.as_ref(), self.album_format(track));
        let (Some(own), Some(record)) = (own, record) else { return own.or(record).map(Cow::Borrowed) };
        if declares(own) || !declares(record) {
            return Some(Cow::Borrowed(own));
        }
        let measured = Some(own.codec.as_str()).filter(|codec| !codec.is_empty());
        let codec = crate::Quality::source_codec(measured, || Some(record.codec.clone())).unwrap_or_default();
        let resolution = if own.rate.is_none() && crate::Quality::resolution_fits(Some(codec.as_str()), Some(record.codec.as_str())) { record } else { own };
        Some(Cow::Owned(Format { codec, bits: resolution.bits, rate: resolution.rate, advertised_hires: resolution.advertised_hires, kbps: own.kbps }))
    }

    /// The codec the source declared for a track, its own or its record's.
    pub(super) fn declared_codec(&self, track: &Track) -> Option<String> {
        self.track_format(track).filter(|format| declares(format)).map(|format| format.codec.clone())
    }

    pub(super) fn with_album_quality(&self, mut track: Track) -> Track {
        if !track.format.as_ref().is_some_and(declares) {
            track.format = self.track_format(&track).map(Cow::into_owned);
        }
        track
    }
}

impl super::Catalog {
    /// Read technical metadata for a displayed row without opening audio.
    pub fn want_quality(self: &Arc<Self>, id: i64) {
        let Some(natives) = self.natives() else { return };
        let mut inner = self.lock();
        let Some(track) = inner.store.tracks.get(&id) else { return };
        let whole = |f: &Format| f.rate.is_some() && (f.bits.is_some() || matches!(f.codec.as_str(), "aac" | "mp3" | "m4a"));
        if track.format.as_ref().is_some_and(whole) || track.metadata["ref"].as_str().unwrap_or_default().is_empty() { return; }
        let plugin = track.plugin.clone();
        if !natives.has_track_quality(&plugin) || !natives.is_native(&plugin) { return; }
        inner.asked.want(id, &plugin, Instant::now());
        drop(inner);
        self.ask_quality(&natives);
    }

    /// Asks for the rows that wait, as many at once as may be.
    fn ask_quality(self: &Arc<Self>, natives: &Arc<crate::natives::Natives>) {
        loop {
            let mut inner = self.lock();
            let Some(id) = inner.asked.next(Instant::now()) else { return };
            let known = inner.store.tracks.get(&id).map(|track| (track.plugin.clone(), track.metadata["ref"].as_str().unwrap_or_default().to_string()));
            // Its source was forgotten while it waited.
            let Some((plugin, reference)) = known else { inner.asked.done("", true, Instant::now()); continue };
            drop(inner);
            let (catalog, natives) = (self.clone(), natives.clone());
            std::thread::spawn(move || {
                let result = natives.call(&plugin, "track.quality", serde_json::json!({"ref": reference}), Duration::from_secs(20));
                let mut inner = catalog.lock();
                inner.asked.done(&plugin, result.is_ok(), Instant::now());
                if let (true, Some(format)) = (natives.is_native(&plugin), result.ok().as_ref().and_then(super::native::format)) {
                    if let Some(track) = inner.store.tracks.get_mut(&id) { track.format = Some(format); inner.dirty = true; }
                }
                drop(inner);
                catalog.changed();
                catalog.ask_quality(&natives);
            });
        }
    }

    /// A badge only borrows stored quality; it never schedules metadata or artwork.
    pub(crate) fn card_quality(&self, id: i64) -> crate::Quality {
        let inner = self.lock();
        let Some(card) = inner.store.cards.get(&id) else { return crate::Quality::default() };
        let known = card.tracks.as_deref().unwrap_or_default().iter()
            .filter_map(|id| inner.store.tracks.get(id))
            .filter_map(|track| inner.store.track_format(track))
            .filter(|format| format.rate.is_some()).map(|format| format.quality())
            .max_by_key(|quality| (quality.tier.rank(), quality.bits, quality.rate_hz));
        known.or_else(|| card.format.as_ref().map(|format| format.quality())).unwrap_or_default()
    }

    /// What a plugin said, as it resolved that queue entry, that the audio
    /// it hands over was decoded from (`format.source_codec`), and its
    /// bitrate (`format.bitrate_kbps`). Nothing said leaves the track to its
    /// listing.
    pub(crate) fn stream_codec(&self, path: &str, codec: Option<&str>, kbps: Option<u32>) {
        self.lock().streams.keep(path, codec, kbps);
    }

    /// The codec a source declared for the track of that queue entry, of the
    /// stream it resolved or else as its listing said it: what names it when
    /// it arrives as plain PCM.
    pub(crate) fn declared_codec(&self, path: &str) -> Option<String> {
        let inner = self.lock();
        inner.streams.codec(path).or_else(|| inner.store.declared_codec(inner.store.track_by_path(path)?))
    }

    /// A track as a listing of the plugin gives it.
    #[cfg(test)]
    pub(crate) fn list_track(&self, plugin: &str, item: &serde_json::Value) {
        self.lock().store.take_item_track(plugin, item, None, 1).unwrap();
    }

    /// The format the catalog shows for the track of that queue entry, as
    /// its row shows it. A measured "pcm" stays: it reads as plain PCM.
    pub(crate) fn declared_format(&self, path: &str) -> Option<Format> {
        let inner = self.lock();
        let track = inner.store.track_by_path(path)?;
        Some(inner.store.track_format(track)?.into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_catalog::{store::{Card, Format}, Catalog};
    use serde_json::json;

    fn fixture() -> (std::sync::Arc<Catalog>, i64, i64, i64) {
        let catalog = Catalog::new();
        let (album, unknown, different) = {
            let mut inner = catalog.lock();
            inner.loaded = true;
            let album = inner.store.take_item("fixture", &json!({"kind":"album","ref":"album:1","title":"Record",
                "quality":{"codec":"flac","bits":24,"rate":96000}}), 1).unwrap();
            let under = inner.store.cards.get(&album).cloned().unwrap();
            let unknown = inner.store.take_item_track("fixture", &json!({"kind":"track","ref":"track:1","title":"Inherited"}), Some(&under), 1).unwrap();
            let different = inner.store.take_item_track("fixture", &json!({"kind":"track","ref":"track:2","title":"Own",
                "quality":{"codec":"flac","bits":16,"rate":44100}}), Some(&under), 1).unwrap();
            inner.store.cards.get_mut(&album).unwrap().tracks = Some(vec![unknown, different]);
            (album, unknown, different)
        };
        (catalog, album, unknown, different)
    }

    #[test]
    fn album_quality_reaches_rows_without_changing_stored_track_facts() {
        let (catalog, album, unknown, different) = fixture();
        let rows = catalog.tracks(album).unwrap();
        assert_eq!(rows[0].format.as_ref().unwrap().quality().short(), "FLAC 24/96");
        assert_eq!(rows[1].format.as_ref().unwrap().quality().short(), "FLAC 16/44.1");
        let rows = catalog.tracks_by_ids(&[unknown, different]);
        assert_eq!(super::super::view::row_of(&rows[0].0, String::new()).quality.short(), "FLAC 24/96");
        assert_eq!(super::super::view::row_of(&rows[1].0, String::new()).quality.short(), "FLAC 16/44.1");
        let path = catalog.lock().store.tracks.get(&unknown).unwrap().path.clone();
        assert_eq!(catalog.track_by_path(&path).unwrap().0.format.unwrap().quality().short(), "FLAC 24/96");
        let inner = catalog.lock();
        assert!(inner.store.tracks.get(&unknown).unwrap().format.is_none());
        assert!(inner.queue.queued.is_empty(), "Showing a quality fallback must not schedule work");
    }

    #[test]
    fn card_badges_borrow_fallbacks_without_scheduling_or_mutating_tracks() {
        let (catalog, album, unknown, different) = fixture();
        assert_eq!(catalog.card_quality(album).short(), "FLAC 24/96");
        {
            let mut inner = catalog.lock();
            inner.store.tracks.get_mut(&unknown).unwrap().format = Some(Format {
                codec: "dsd".into(), rate: None, ..Default::default()
            });
        }
        assert_eq!(catalog.card_quality(album).short(), "FLAC 16/44.1", "a track without a rate does not displace known quality");
        {
            let mut inner = catalog.lock();
            inner.store.tracks.get_mut(&different).unwrap().format = Some(Format {
                codec: "dsd".into(), rate: Some(2822400), ..Default::default()
            });
        }
        assert_eq!(catalog.card_quality(album).short(), "DSD64");
        {
            let mut inner = catalog.lock();
            inner.store.cards.get_mut(&album).unwrap().tracks = Some(vec![unknown, -999]);
            inner.store.cards.get_mut(&album).unwrap().format = Some(Format {
                codec: "flac".into(), advertised_hires: true, ..Default::default()
            });
        }
        assert_eq!(catalog.card_quality(album).short(), "FLAC Hi-Res", "card hints survive when no member has a known rate");
        assert_eq!(catalog.card_quality(-999), crate::Quality::default());
        let inner = catalog.lock();
        assert_eq!(inner.store.tracks.get(&unknown).unwrap().format.as_ref().unwrap().rate, None);
        assert!(inner.queue.queued.is_empty(), "a badge never schedules artwork or metadata");
    }

    #[test]
    fn measured_track_quality_wins_over_album_fallback_after_refresh() {
        let (catalog, album, unknown, _) = fixture();
        let path = catalog.lock().store.tracks.get(&unknown).unwrap().path.clone();
        catalog.measured(&path, Some("mp3"), None, 44100);
        {
            let mut inner = catalog.lock();
            let under = inner.store.cards.get(&album).cloned().unwrap();
            inner.store.take_item_track("fixture", &json!({"kind":"track","ref":"track:1","title":"Inherited"}), Some(&under), 2).unwrap();
        }
        assert_eq!(catalog.tracks_by_ids(&[unknown])[0].0.format.as_ref().unwrap().codec, "mp3");
        let mut inner = catalog.lock();
        inner.store.cards.get_mut(&album).unwrap().format = Some(Format {codec:"flac".into(), bits:Some(24), rate:Some(192000), ..Default::default()});
        drop(inner);
        assert_eq!(catalog.track_by_path(&path).unwrap().0.format.unwrap().codec, "mp3");
    }

    #[test]
    fn plain_pcm_measured_keeps_the_declared_codec_and_takes_the_measured_resolution() {
        let (catalog, album, unknown, different) = fixture();
        let path = |id: i64| catalog.lock().store.tracks.get(&id).unwrap().path.clone();
        let (inherited, own) = (path(unknown), path(different));
        catalog.measured(&own, Some("pcm"), Some(24), 96_000);
        catalog.measured(&inherited, Some("pcm"), Some(16), 44_100);
        let rows = catalog.tracks_by_ids(&[different, unknown]);
        assert_eq!(rows[0].0.format.as_ref().unwrap().quality().short(), "FLAC 24/96", "its own declared codec, the measured resolution");
        assert_eq!(rows[1].0.format.as_ref().unwrap().quality().short(), "FLAC 16/44.1", "its record's declared codec");
        assert_eq!(catalog.card_quality(album).short(), "FLAC 24/96", "the badge after a play");
        assert_eq!(catalog.declared_codec(&own).as_deref(), Some("flac"));
        catalog.measured(&own, Some("mp3"), None, 44_100);
        assert_eq!(catalog.track_by_path(&own).unwrap().0.format.unwrap().quality().short(), "MP3", "a decoded compressed codec beats the declaration");
    }

    #[test]
    fn plain_pcm_an_earlier_play_saved_is_a_measure_and_the_record_names_it() {
        // Catalogs saved before kept plain PCM a play measured as the track's own format.
        let (catalog, album, unknown, _) = fixture();
        let own = |format: Format| { catalog.lock().store.tracks.get_mut(&unknown).unwrap().format = Some(format); };
        own(Format { codec: "pcm".into(), bits: Some(24), rate: Some(96_000), ..Default::default() });
        let path = catalog.lock().store.tracks.get(&unknown).unwrap().path.clone();
        assert_eq!(catalog.declared_codec(&path).as_deref(), Some("flac"), "the record's codec");
        let shown = catalog.declared_format(&path).unwrap();
        assert_eq!((shown.codec.as_str(), shown.bits, shown.rate), ("flac", Some(24), Some(96_000)), "with the measured resolution");
        assert_eq!(catalog.tracks_by_ids(&[unknown])[0].0.format.as_ref().unwrap().quality().short(), "FLAC 24/96");
        assert_eq!(catalog.card_quality(album).short(), "FLAC 24/96");
        catalog.measured(&path, Some("pcm"), Some(24), 96_000);
        assert_eq!(catalog.lock().store.tracks.get(&unknown).unwrap().format.as_ref().unwrap().codec, "flac", "the next play keeps the declared codec");
        // A format that names no codec agrees with `declared_codec` too.
        own(Format { codec: String::new(), bits: Some(16), rate: Some(44_100), ..Default::default() });
        let shown = catalog.declared_format(&path).unwrap();
        assert_eq!((shown.codec.as_str(), shown.bits, shown.rate), ("flac", Some(16), Some(44_100)));
        assert_eq!(catalog.declared_codec(&path).as_deref(), Some("flac"));
        // Under a record declared DSD it stays plain PCM: DSD that arrived as PCM was converted.
        own(Format { codec: "pcm".into(), bits: Some(24), rate: Some(176_400), ..Default::default() });
        catalog.lock().store.cards.get_mut(&album).unwrap().format = Some(Format { codec: "dsd".into(), bits: Some(1), rate: Some(2_822_400), ..Default::default() });
        assert_eq!(catalog.declared_codec(&path), None);
        assert_eq!(catalog.declared_format(&path).unwrap().codec, "pcm", "what was measured, as its row shows it");
        assert_eq!(catalog.track_by_path(&path).unwrap().0.format.unwrap().quality().short(), "WAV 24/176.4");
    }

    #[test]
    fn playlist_quality_is_not_an_album_fallback_and_cross_source_cards_do_not_match() {
        let mut store = Store::default();
        store.cards.insert(-1, Card {id:-1,plugin:"fixture".into(),kind:CardKind::Playlist,
            format:Some(Format{codec:"flac".into(),bits:Some(24),rate:Some(192000),..Default::default()}),..Default::default()});
        let track = Track {plugin:"fixture".into(),album_id:-1,..Default::default()};
        assert!(store.with_album_quality(track.clone()).format.is_none());
        let card = store.cards.get_mut(&-1).unwrap();card.kind=CardKind::Album;card.plugin="other".into();
        assert!(store.with_album_quality(track).format.is_none());
    }

    #[test]
    fn a_playlist_revision_changes_when_its_tracks_inherit_new_album_quality() {
        let (catalog, album, unknown, _) = fixture();
        let playlist = {
            let mut inner=catalog.lock();
            let id=inner.store.take_item("fixture",&json!({"kind":"playlist","ref":"playlist:3","title":"List"}),1).unwrap();
            inner.store.cards.get_mut(&id).unwrap().tracks=Some(vec![unknown]);id
        };
        let before=catalog.entity_revision(playlist);
        assert_eq!(catalog.entity_revision(playlist),before);
        catalog.lock().store.cards.get_mut(&album).unwrap().format=Some(Format{codec:"flac".into(),bits:Some(16),rate:Some(44100),..Default::default()});
        let after=catalog.entity_revision(playlist);
        assert_ne!(after.0,before.0);
        assert_eq!(after.1,before.1);
        assert_eq!(catalog.entity_revision(playlist),after);
        assert!(catalog.lock().store.tracks.get(&unknown).unwrap().format.is_none());
    }

    #[test]
    fn every_row_shown_is_asked_about_and_the_last_one_shown_first() {
        let (mut asked, now) = (Asked::default(), Instant::now());
        for id in 1..=5 { asked.want(id, "p", now); }
        assert_eq!((asked.next(now), asked.next(now), asked.next(now)), (Some(5), Some(4), None), "two at once");
        asked.want(5, "p", now);
        asked.done("p", true, now);
        assert_eq!(asked.next(now), Some(3), "the rest waited, and one being asked is not asked twice");
        asked.done("p", true, now);
        asked.done("p", true, now);
        assert_eq!((asked.next(now), asked.next(now), asked.next(now)), (Some(2), Some(1), None));
        for id in 100..100 + 2 * WAITING as i64 { asked.want(id, "p", now); }
        assert_eq!(asked.waiting.len(), WAITING);
    }

    #[test]
    fn a_track_that_fails_does_not_stop_the_others_and_a_source_that_does_not_answer_rests() {
        let (mut asked, now) = (Asked::default(), Instant::now());
        for id in 1..=9 { asked.want(id, "p", now); }
        asked.want(20, "other", now);
        asked.next(now);
        asked.done("other", true, now);
        for left in [8, 7] {
            asked.next(now);
            asked.done("p", false, now);
            assert_eq!(asked.waiting.len(), left);
        }
        asked.next(now);
        asked.done("p", false, now);
        assert!(asked.waiting.is_empty());
        asked.want(30, "p", now);
        assert!(asked.waiting.is_empty(), "it rests");
        asked.want(30, "p", now + REST);
        assert_eq!(asked.waiting.len(), 1);
    }

    #[test]
    fn a_stream_that_states_its_bitrate_gives_it_to_the_row_until_another_is_played() {
        let (catalog, _, track, _) = fixture();
        let path = catalog.lock().store.tracks[&track].path.clone();
        let shown = || catalog.declared_format(&path).unwrap().quality().short();
        catalog.stream_codec(&path, Some("aac"), Some(96));
        catalog.measured(&path, Some("aac"), None, 44_100);
        assert_eq!(shown(), "AAC 96");
        catalog.stream_codec(&path, None, None);
        catalog.measured(&path, Some("aac"), None, 44_100);
        assert_eq!(shown(), "AAC 96", "a stream that says nothing leaves what is known");
        catalog.stream_codec(&path, Some("flac"), Some(900));
        catalog.measured(&path, Some("flac"), Some(16), 44_100);
        assert_eq!(shown(), "FLAC 16/44.1");
    }
}
