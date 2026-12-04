//! Finding the lyrics of what plays, off the window's thread.
//!
//! The window never waits for lyrics. A track that starts sends a request
//! to one thread that owns the pipeline; the window picks the answer up on a
//! later tick. When tracks are skipped faster than lyrics are found, only
//! the last one is looked for: the ones in between are no longer playing.
//!
//! Two things reach the pipeline from here: the lyrics service, asked over
//! HTTP for any track ([`crate::lyrics_client`]), and a source that declares
//! `track_lyrics`, which answers `track.lyrics` for its own. The source goes
//! through [`Natives::call_raw`], so the pause it asks for in its error is
//! kept. No plugin is asked to find lyrics by name.
//!
//! Lyrics that carry no translation in the reader's language are sent to
//! the service for one, when the reader asked for that in Settings. The
//! translation comes after the lyrics, in the same place: the lines show
//! while it is made.

use crate::natives::Natives;
use chilpa_lyrics::pipeline::{Answer, Limits, Outcome, Pipeline, Remote, Request, Resolved, Romanizer, Source, Translator};
use chilpa_lyrics::{wire, Cache, Track};
use chilpa_plugin::native::NativeError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Where found lyrics are kept between runs. The version is in the name:
/// a new shape of row starts a new file instead of misreading the old one.
fn cache_path() -> std::path::PathBuf {
    chilpa_dirs::cache().join("lyrics").join("v1.db")
}

/// Forgets the lyrics kept for a plugin's tracks and the ones it gave, when
/// the listener asks for it while uninstalling. Answers how many.
pub(crate) fn forget_plugin_lyrics(plugin: &str) -> usize {
    // A connection of its own: the lyrics thread keeps the other.
    Cache::open(&cache_path()).map(|cache| cache.forget_provider(plugin)).unwrap_or(0)
}

/// The preference that says which language a translation is wanted in:
/// empty or "auto" for the window's own, else a language code.
pub(crate) const TRANSLATION_LANGUAGE: &str = "ui.lyrics.translation";
/// Whether lyrics without a translation in that language are sent to the
/// service for one. Enabled unless the reader turned it off.
pub(crate) const TRANSLATE: &str = "integrations.lyrics.translate";
/// Showing and generating pronunciation is disabled until explicitly requested.
pub(crate) const ROMANIZE: &str = "integrations.lyrics.romanize";
pub(crate) const LYRICS_API: &str = "integrations.lyrics.service";
pub(crate) const ENABLED: &str = "integrations.lyrics.enabled";
/// Whether the lyrics the music carries are used: the file's tags, a
/// `.lrc` beside it, an offline copy's tags, the listener's music server.
/// On unless the listener turned it off.
pub(crate) const FROM_TRACK: &str = "integrations.lyrics.fromTrack";

/// Who has a track's own lyrics, besides the file: the plugin it plays from,
/// or the music server it is on.
pub(crate) enum Home {
    Plugin(String, String),
    Server(Arc<dyn Source>, String),
}
pub(crate) const REMOTE_PROVIDERS: &[&str] = &["lrclib", "netease", "qq", "kugou"];

/// Where the lyrics of what plays stand, for the window to say so.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum State {
    /// Nothing is playing that could have lyrics.
    #[default]
    Idle,
    Searching,
    None,
    Failed,
    Found,
}

/// The lyrics of what is playing, as the facade keeps them.
#[derive(Default)]
pub(crate) struct Lyrics {
    /// The document, so it is not reread on every tick.
    pub(crate) document: Option<chilpa_lyrics::Document>,
    /// The thread that finds lyrics, and the track it is finding them for.
    service: Option<LyricsService>,
    generation: u64,
    state: State,
    /// What the last lookup was for, to look again when the language of
    /// the translation changes.
    asked: Option<(std::path::PathBuf, Option<u32>)>,
    track: Option<Track>,
    origin: Option<chilpa_lyrics::Origin>,
    feedback: Option<Feedback>,
    alternative: Option<String>,
    notice: String,
}

#[derive(Clone)]
pub(crate) struct Feedback {
    track: Track,
    provider: String,
    fingerprint: String,
    remote: bool,
}

struct Job {
    generation: u64,
    request: Request,
    feedback: Option<Feedback>,
}

#[derive(Clone, Copy)]
enum FeedbackStatus { Recorded, LocalOnly, Failed }
type Delivery = (u64, Outcome, Option<FeedbackStatus>);

/// The lyrics thread, seen from the facade.
pub(crate) struct LyricsService {
    jobs: Sender<Job>,
    /// The generation of the last track asked about. Answers for older ones
    /// are dropped.
    wanted: Arc<AtomicU64>,
    delivered: Arc<Mutex<Option<Delivery>>>,
    /// One pending document for preference-only enrichment. Replaced on a
    /// newer request and released when consumed; documents never queue in jobs.
    seed: Arc<Mutex<Option<(u64, Resolved)>>>,
}

impl LyricsService {
    pub(crate) fn start() -> LyricsService {
        let (jobs, rx) = mpsc::channel::<Job>();
        let wanted = Arc::new(AtomicU64::new(0));
        let delivered: Arc<Mutex<Option<Delivery>>> = Arc::new(Mutex::new(None));
        let seed: Arc<Mutex<Option<(u64, Resolved)>>> = Arc::new(Mutex::new(None));
        let (thread_wanted, thread_delivered, thread_seed) = (wanted.clone(), delivered.clone(), seed.clone());
        let spawned = std::thread::Builder::new().name("lyrics".into()).spawn(move || {
            // A cache that cannot open on disk still works in memory: the
            // lyrics are found again next run, nothing worse.
            let Some(cache) = Cache::open(&cache_path()).or_else(|_| Cache::in_memory()).ok() else { return };
            // The lyrics service, asked for what neither the file nor its
            // source has, and for the translation of what is shown.
            let service = Arc::new(crate::lyrics_client::LyricsServiceClient::new());
            let pipeline = Pipeline::new(cache, Some(service.clone() as Arc<dyn Remote>), Limits::default())
                .with_translator(service.clone() as Arc<dyn Translator>).with_romanizer(service.clone() as Arc<dyn Romanizer>);
            while let Ok(mut job) = rx.recv() {
                let mut feedback = Vec::new();
                if let Some(report) = job.feedback.take() { feedback.push((job.generation, report)); }
                while let Ok(mut newer) = rx.try_recv() {
                    if let Some(report) = newer.feedback.take() { feedback.push((newer.generation, report)); }
                    job = newer;
                }
                // Feedback is explicit user data, including for a track
                // skipped meanwhile. Coalescing lookups never discards it.
                let mut reported = None;
                let mut local_failed = false;
                for (generation, report) in feedback {
                    let kept = pipeline.reject_result(&report.track, &report.provider, &report.fingerprint).is_ok();
                    let sent = kept && (!report.remote || service.reject(&report.track, &report.provider, &report.fingerprint).is_ok());
                    if generation == job.generation { reported = Some(if !kept { FeedbackStatus::Failed } else if sent { FeedbackStatus::Recorded } else { FeedbackStatus::LocalOnly }); }
                    if !kept && generation == job.generation {
                        local_failed = true;
                    }
                }
                if local_failed {
                    *thread_delivered.lock().unwrap_or_else(|e| e.into_inner()) = Some((job.generation,
                        Outcome { resolved: None, failed: true, refresh: false }, Some(FeedbackStatus::Failed)));
                    continue;
                }
                if job.generation != thread_wanted.load(Ordering::SeqCst) {
                    continue;
                }
                let shown = {
                    let mut seed = thread_seed.lock().unwrap_or_else(|e| e.into_inner());
                    if seed.as_ref().is_some_and(|(generation, _)| *generation == job.generation) {
                        seed.take().map(|(_, document)| document)
                    } else { None }
                };
                let outcome = match shown {
                    Some(document) => Outcome { resolved: Some(document), failed: false, refresh: false },
                    None => pipeline.resolve(&job.request, false),
                };
                let deliver = |answer: Outcome| {
                    if job.generation == thread_wanted.load(Ordering::SeqCst) {
                        *thread_delivered.lock().unwrap_or_else(|e| e.into_inner()) = Some((job.generation, answer, reported));
                    }
                };
                deliver(outcome.clone());
                // A translation the lyrics lack comes after them, in the
                // same place. A track that stopped playing meanwhile is not
                // translated.
                let enriched = |resolved: &Option<Resolved>| {
                    if !job.request.romanize && !job.request.translate { return; }
                    let Some(original) = resolved.as_ref() else { return };
                    let mut enriched: Option<Resolved> = None;
                    for pronunciation in [true, false] {
                        if job.generation != thread_wanted.load(Ordering::SeqCst) { return; }
                        let document = &enriched.as_ref().unwrap_or(original).document;
                        let layer = if pronunciation { pipeline.romanize(&job.request, document) }
                            else { pipeline.translate(&job.request, document) };
                        if let Some(layer) = layer {
                            let found = enriched.get_or_insert_with(|| original.clone());
                            found.document.layers.push(layer);
                            deliver(Outcome { resolved: Some(found.clone()), failed: false, refresh: false });
                        }
                    }
                };
                enriched(&outcome.resolved);
                if outcome.refresh && job.generation == thread_wanted.load(Ordering::SeqCst) {
                    // What the cache had is old: it was shown, and now the
                    // source and the service are asked again. What they
                    // say now replaces it.
                    let again = pipeline.resolve(&job.request, true);
                    if again.resolved.is_some() && again.resolved != outcome.resolved {
                        deliver(again.clone());
                        enriched(&again.resolved);
                    }
                }
            }
        });
        if let Err(e) = spawned {
            eprintln!("lyrics: the thread did not start: {e}");
        }
        LyricsService { jobs, wanted, delivered, seed }
    }

    /// Asks for the lyrics of a track. `generation` grows with every track
    /// that starts; [`LyricsService::take`] gives back the answer for it.
    ///
    /// The plugins are the ones running now, handed in with every request:
    /// the first track can start before they do, and whoever kept the
    /// plugins of that moment would never ask a source for its lyrics.
    pub(crate) fn request(&self, natives: &Arc<Natives>, generation: u64, request: (Track, Option<std::path::PathBuf>, Option<Home>, Option<String>, bool, bool, bool, Option<Vec<String>>), feedback: Option<Feedback>, shown: Option<Resolved>) {
        let (track, path, source, language, translate, romanize, allow_remote, remote_providers) = request;
        self.cancel(generation);
        *self.seed.lock().unwrap_or_else(|e| e.into_inner()) = shown.map(|document| (generation, document));
        let source = match source {
            Some(Home::Plugin(id, reference)) if natives.has_track_lyrics(&id) => {
                let name = natives.display_name(&id);
                Some((Arc::new(NativeSource { natives: natives.clone(), id, name }) as Arc<dyn Source>, reference))
            }
            Some(Home::Server(source, reference)) => Some((source, reference)),
            Some(Home::Plugin(..)) | None => None,
        };
        let _ = self.jobs.send(Job { generation, feedback, request: Request { track, path, source, language, translate, romanize, allow_remote, offline: chilpa_core::network::current().offline, remote_providers } });
    }

    fn cancel(&self, generation: u64) {
        self.wanted.store(generation, Ordering::SeqCst);
        self.seed.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.delivered.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// I deliver the result for the current generation, including lookup failures.
    fn take(&self, generation: u64) -> Option<(Outcome, Option<FeedbackStatus>)> {
        let mut delivered = self.delivered.lock().unwrap_or_else(|e| e.into_inner());
        match delivered.as_ref() {
            Some((g, _, _)) if *g == generation => delivered.take().map(|(_, r, reported)| (r, reported)),
            _ => None,
        }
    }
}

impl crate::Chilpa {
    /// Asks for the lyrics of what is starting to play.
    ///
    /// The lyrics thread looks for them, in the order `chilpa_lyrics::pipeline`
    /// describes: what came with the file, the cache, the source and the
    /// lyrics service. Playback does not wait; they show when they arrive.
    /// A station has no lyrics to look for.
    pub(crate) fn load_lyrics(&mut self, path: &std::path::Path, length_ms: Option<u32>) {
        let alternative = self.lyrics.alternative.take();
        self.now.lyrics.clear();
        self.now.lyrics_synced = false;
        self.now.lyrics_source.clear();
        self.now.lyrics_line = -1;
        self.now.lyrics_revision += 1;
        self.lyrics.document = None;
        self.lyrics.origin = None;
        self.lyrics.notice.clear();
        self.lyrics.generation += 1;
        self.lyrics.asked = Some((path.to_path_buf(), length_ms));
        if let Some(service) = &self.lyrics.service { service.cancel(self.lyrics.generation); }
        if !chilpa_core::network::current().lyrics {
            self.lyrics.state = State::Idle;
            return;
        }
        self.lyrics.state = if self.now.live { State::Idle } else { State::Searching };
        if self.now.live {
            return;
        }
        let source = crate::source_opener::of_plugin(&self.now.path);
        let from_track = self.preference(FROM_TRACK).as_deref() != Some("false");
        // A track on a music server: its offline copy's tags, and the server.
        let server = chilpa_models::RemoteEntry::parse(&self.now.path)
            .filter(|_| source.is_none() && from_track && alternative.is_none())
            .and_then(|entry| self.servers.opener.clone().map(|opener| (opener, entry)));
        // The ISRC the scan read from the tags, when the file is in the
        // library: with it, lyrics for another recording cannot get through.
        let (isrc, mbid) = match source {
            None => self
                .library()
                .and_then(|library| {
                    let row = library.tracks_by_paths(&[path.display().to_string()]).ok()?.pop().flatten()?;
                    library.fingerprints_for(&[row.id]).ok()?.remove(&row.id)
                })
                .unwrap_or_default(),
            Some(_) => (None, None),
        };
        let track = chilpa_lyrics::Track {
            title: self.now.title.clone(),
            artist: self.now.artist.clone(),
            album: Some(self.now.album.clone()).filter(|a| !a.trim().is_empty()),
            duration_ms: length_ms.or_else(|| (self.now.total_seconds > 0.0).then(|| (self.now.total_seconds * 1000.0).min(f64::from(u32::MAX)) as u32)),
            isrc,
            mbid,
        };
        // Asked on the window's own connection: the opener's is the player's.
        let (file, home) = match &server {
            Some((_, entry)) => self.library().map_or((None, None), |lib| {
                (crate::servers::opener::offline_file(lib, entry), crate::servers::opener::lyrics_home(lib, entry))
            }),
            None => ((from_track && alternative.is_none() && source.is_none() && path.is_file()).then(|| path.to_path_buf()), None),
        };
        let source = match server {
            Some((opener, entry)) => home.map(|name| {
                let id = format!("{}/{}", entry.source.provider, entry.source.instance);
                Home::Server(Arc::new(ServerSource { opener, entry: entry.clone(), id, name }) as Arc<dyn Source>, entry.external_id)
            }),
            None => source.filter(|_| alternative.is_none()).map(|(id, reference)| Home::Plugin(id, reference)),
        };
        let language = self.translation_language();
        let translate = self.translating();
        let romanize = self.preference(ROMANIZE).as_deref() == Some("true");
        let policy = chilpa_core::network::current();
        let allow_remote = policy.lyrics && policy.lyrics_service;
        let feedback = self.lyrics.feedback.take();
        let selected: Vec<String> = REMOTE_PROVIDERS.iter().filter(|id| {
            self.preference(&format!("integrations.lyrics.provider.{id}")).as_deref() != Some("false")
                && feedback.as_ref().is_none_or(|report| report.provider != **id)
                && alternative.as_ref().is_none_or(|provider| provider != **id)
        }).map(|id| (*id).to_string()).collect();
        let remote_providers = (selected.len() != REMOTE_PROVIDERS.len()).then_some(selected);
        let generation = self.lyrics.generation;
        self.lyrics.track = Some(track.clone());
        let service = self.lyrics.service.get_or_insert_with(LyricsService::start);
        service.request(&self.natives, generation, (track, file, source, Some(language), translate, romanize, allow_remote, remote_providers), feedback, None);
    }

    /// Rejects only the document still shown, then asks another source.
    pub fn reject_lyrics(&mut self, revision: &str) -> bool {
        if revision.parse::<u64>().ok() != Some(self.now.lyrics_revision) { return false; }
        let Some(document) = self.lyrics.document.as_ref() else { return false; };
        let Some(origin) = self.lyrics.origin.as_ref() else { return false; };
        let Some(track) = self.lyrics.track.clone() else { return false; };
        let Some((path, length)) = self.lyrics.asked.clone() else { return false; };
        self.lyrics.feedback = Some(Feedback { track, provider: origin.provider.clone(),
            fingerprint: chilpa_lyrics::cache::result_id(document),
            remote: REMOTE_PROVIDERS.contains(&origin.provider.as_str()) });
        self.load_lyrics(&path, length);
        true
    }

    /// I offer another remote provider only while its lookup is allowed.
    fn can_change_lyrics_source(&self) -> bool {
        let policy = chilpa_core::network::current();
        let Some(origin) = &self.lyrics.origin else { return false; };
        let Some(track) = &self.lyrics.track else { return false; };
        self.lyrics.document.is_some() && !track.title.trim().is_empty() && !track.artist.trim().is_empty()
            && policy.lyrics && policy.lyrics_service && !policy.offline
            && REMOTE_PROVIDERS.iter().any(|id| *id != origin.provider.as_str()
                && self.preference(&format!("integrations.lyrics.provider.{id}")).as_deref() != Some("false"))
    }

    /// I skip this source for one lookup without reporting or rejecting it.
    pub fn change_lyrics_source(&mut self, revision: &str) -> bool {
        if revision.parse::<u64>().ok() != Some(self.now.lyrics_revision) || !self.can_change_lyrics_source() { return false; }
        let Some((path, length)) = self.lyrics.asked.clone() else { return false; };
        self.lyrics.alternative = self.lyrics.origin.as_ref().map(|origin| origin.provider.clone());
        self.load_lyrics(&path, length);
        true
    }

    /// Whether the reader asked for lyrics without a translation in their
    /// language to be translated.
    fn translating(&self) -> bool {
        chilpa_core::network::current().lyrics && self.preference(TRANSLATE).as_deref() != Some("false")
    }

    /// The language a translation is wanted in: the one chosen for lyrics,
    /// or the window's own. Its primary subtag only: "es", not "es-MX".
    fn translation_language(&self) -> String {
        let chosen = self.preference(TRANSLATION_LANGUAGE).filter(|c| !c.is_empty() && c != "auto");
        let code = chosen.unwrap_or_else(|| chilpa_i18n::current_language().to_string());
        code.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase()
    }

    /// A preference of the lyrics changed. Another language for the
    /// translation asks the track's source again, which is who translates,
    /// and the service when translating is on; for any other track it only
    /// changes which translation is offered.
    pub(crate) fn lyrics_preference_changed(&mut self, key: &str) {
        if !matches!(key, TRANSLATION_LANGUAGE | TRANSLATE | ROMANIZE | LYRICS_API | ENABLED | FROM_TRACK | "integrations.offline")
            && !key.starts_with("integrations.lyrics.provider.") {
            return;
        }
        if key == ROMANIZE && self.enrich_shown_lyrics() { return; }
        let again = key != TRANSLATION_LANGUAGE || self.translating() || crate::source_opener::of_plugin(&self.now.path).is_some();
        match self.lyrics.asked.clone() {
            Some((path, length_ms)) if again => self.load_lyrics(&path, length_ms),
            _ => self.now.lyrics_revision += 1,
        }
    }

    /// A pronunciation toggle retains the visible source, translation and timing.
    /// Only the existing worker enriches this document; no lookup replaces it.
    fn enrich_shown_lyrics(&mut self) -> bool {
        if self.lyrics.state != State::Found { return false; }
        let (Some(document), Some(origin), Some(track)) = (
            self.lyrics.document.as_ref(), self.lyrics.origin.as_ref(), self.lyrics.track.as_ref(),
        ) else { return false; };
        let shown = Resolved { document: document.clone(), origin: origin.clone() };
        let track = track.clone();
        let language = self.translation_language();
        let translate = self.translating();
        let romanize = self.preference(ROMANIZE).as_deref() == Some("true");
        let policy = chilpa_core::network::current();
        self.lyrics.generation += 1;
        self.now.lyrics_revision += 1;
        let service = self.lyrics.service.get_or_insert_with(LyricsService::start);
        service.request(&self.natives, self.lyrics.generation,
            (track, None, None, Some(language), translate, romanize, policy.lyrics && policy.lyrics_service, None),
            None, Some(shown));
        true
    }

    /// Shows the lyrics the lyrics thread found for what is playing.
    pub(crate) fn advance_lyrics(&mut self) {
        let Some(service) = &self.lyrics.service else { return };
        let Some((answer, reported)) = service.take(self.lyrics.generation) else { return };
        match reported {
            Some(FeedbackStatus::LocalOnly) => self.lyrics.notice = chilpa_i18n::t("The lyrics API could not save the report. This result is excluded on this device."),
            Some(FeedbackStatus::Failed) => self.lyrics.notice = chilpa_i18n::t("The incorrect lyrics could not be excluded. Try again."),
            _ => {}
        }
        self.now.lyrics_revision += 1;
        let Some(found) = answer.resolved else {
            self.lyrics.state = if answer.failed { State::Failed } else { State::None };
            return;
        };
        self.lyrics.state = State::Found;
        self.lyrics.origin = Some(found.origin.clone());
        self.now.lyrics = found.document.lines.iter().map(|l| l.text.clone()).collect();
        self.now.lyrics_synced = found.document.timing > chilpa_lyrics::Timing::Unsynced;
        self.now.lyrics_source = match found.origin.provider.as_str() {
            "file" => chilpa_i18n::t("file"),
            "tags" => chilpa_i18n::t("tags"),
            _ => found.origin.name.clone(),
        };
        self.lyrics.document = Some(found.document);
        self.now.lyrics_line = self.line_at(self.now.seconds);
    }

    /// The lyrics' own buttons in Settings: what each does, and what its
    /// row says afterwards.
    pub(crate) fn lyrics_maintenance(&mut self, key: &str) -> Option<String> {
        matches!(key, "library.lyricsCache" | "storage.clear.lyrics").then(|| self.clear_lyrics_cache())
    }

    /// Forgets every lyric kept on this machine, found or not, and looks
    /// again for the lyrics of what plays. Answers what to say about it.
    fn clear_lyrics_cache(&mut self) -> String {
        // A connection of its own: the lyrics thread keeps the other, and
        // SQLite has them take turns.
        let Ok(cache) = Cache::open(&cache_path()) else {
            return chilpa_i18n::t("The lyrics cache could not be opened.");
        };
        let forgotten = cache.clear();
        drop(cache);
        if let Some((path, length_ms)) = self.lyrics.asked.clone() {
            self.load_lyrics(&path, length_ms);
        }
        chilpa_i18n::t_args("Cleared: {} lyrics forgotten. They are looked up again as tracks play.", &[&forgotten.to_string()])
    }

    /// The lyrics of what is playing, whole, as JSON. Empty when nothing
    /// that could have lyrics plays; `{"status":"searching"}` while they
    /// are looked for; `{"status":"none"}` when there are none; and found,
    /// `{"status":"found","source","document","translation"}`: who gave
    /// them, the document with its lines, words and times, and the position
    /// in its layers of the translation in the reader's language, or null
    /// when it carries none. Read it again
    /// when `lyrics_revision` changes.
    pub fn lyrics_json(&self) -> String {
        match (self.lyrics.state, &self.lyrics.document) {
            (State::Idle, _) => String::new(),
            (State::Searching, _) => serde_json::json!({ "status": "searching" }).to_string(),
            (State::Failed, _) => serde_json::json!({ "status": "failed", "notice": self.lyrics.notice }).to_string(),
            (State::Found, Some(document)) => serde_json::json!({
                "status": "found",
                "source": self.now.lyrics_source,
                "document": document,
                "translation": document.translation_for(&self.translation_language()),
                "romanization": if self.preference(ROMANIZE).as_deref() == Some("true") { document.romanization_for() } else { None },
                "revision": self.now.lyrics_revision.to_string(),
                "can_change_source": self.can_change_lyrics_source(),
                "notice": self.lyrics.notice,
            })
            .to_string(),
            (State::None | State::Found, _) => serde_json::json!({ "status": "none", "notice": self.lyrics.notice }).to_string(),
        }
    }
}

/// A track's length in milliseconds from its frames and rate, when known.
pub(crate) fn length_ms(frames: Option<u64>, rate: u32) -> Option<u32> {
    match (frames, rate) {
        (Some(f), rate) if rate > 0 => Some((f * 1000 / u64::from(rate)).min(u64::from(u32::MAX)) as u32),
        _ => None,
    }
}

/// What a plugin's failure means to the pipeline: a failure, with the pause
/// it asked for when it asked for one.
fn failed(error: NativeError) -> Answer {
    let retry_after = match &error {
        NativeError::Rpc { data: Some(data), .. } => wire::retry_after_ms(&serde_json::json!({ "data": data })).map(Duration::from_millis),
        _ => None,
    };
    Answer::Failed { retry_after, message: error.to_string() }
}

/// A source that has lyrics for its own tracks.
struct NativeSource {
    natives: Arc<Natives>,
    id: String,
    name: String,
}

/// The listener's music server, for the lyrics it keeps for its own tracks.
/// It is asked every time: what it keeps may change, and it is near.
struct ServerSource {
    opener: Arc<crate::servers::opener::Opener>,
    entry: chilpa_models::RemoteEntry,
    /// `<provider>/<instance>`: the lyrics cache and a rejection name it so.
    id: String,
    name: String,
}

impl Source for ServerSource {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn lyrics(&self, _reference: &str, track: &Track, _language: Option<&str>, timeout: Duration) -> Answer {
        let policy = chilpa_core::network::current();
        if policy.offline || !policy.lyrics { return Answer::None; }
        let lyrics = match self.opener.lyrics(&self.entry, timeout) {
            Ok(Some(chilpa_servers::lyrics::Lyrics::Lrc(text))) => serde_json::json!({"format": "lrc", "text": text}),
            Ok(Some(chilpa_servers::lyrics::Lyrics::Plain(text))) => serde_json::json!({"format": "plain", "text": text}),
            Ok(None) => return Answer::None,
            Err(message) => return Answer::Failed { retry_after: None, message },
        };
        match wire::read_source(&serde_json::json!({"status": "found", "lyrics": lyrics}), track) {
            Ok(Some(candidate)) => Answer::Found(vec![candidate]),
            Ok(None) => Answer::None,
            Err(message) => Answer::Failed { retry_after: None, message },
        }
    }
    fn kept(&self) -> bool {
        false
    }
}

impl Source for NativeSource {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn lyrics(&self, reference: &str, track: &Track, language: Option<&str>, timeout: Duration) -> Answer {
        let policy = chilpa_core::network::current();
        if policy.offline || !policy.lyrics { return Answer::None; }
        match self.natives.call_raw(&self.id, "track.lyrics", wire::source_params(reference, language), timeout) {
            Ok(answer) => match wire::read_source(&answer, track) {
                Ok(Some(candidate)) => Answer::Found(vec![candidate]),
                Ok(None) => Answer::None,
                Err(message) => Answer::Failed { retry_after: None, message },
            },
            Err(error) => failed(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejecting_the_visible_lyrics_clears_them_and_cannot_target_a_newer_track() {
        const CHILD: &str = "CHILPA_TEST_LYRICS_REJECTION";
        if std::env::var(CHILD).as_deref() != Ok("1") {
            let profile = tempfile::tempdir().unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "lyrics_service::tests::rejecting_the_visible_lyrics_clears_them_and_cannot_target_a_newer_track", "--nocapture"])
                .env(CHILD, "1").envs(crate::test_support::profile_environment(profile.path())).output().unwrap();
            assert!(result.status.success(), "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed"));
            return;
        }
        let mut api = crate::Chilpa::new();
        let (jobs, received) = mpsc::channel();
        let delivered = Arc::new(Mutex::new(None));
        api.lyrics.service = Some(LyricsService { jobs, wanted: Arc::new(AtomicU64::new(4)), delivered: delivered.clone(), seed: Arc::new(Mutex::new(None)) });
        api.now.title = "Song".into();
        api.now.artist = "Artist".into();
        api.now.lyrics_revision = 20;
        api.lyrics.generation = 4;
        api.lyrics.state = State::Found;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("song.wav");
        std::fs::write(&path, []).unwrap();
        api.now.path = path.display().to_string();
        api.lyrics.asked = Some((path, Some(200_000)));
        api.lyrics.track = Some(Track { title: "Song".into(), artist: "Artist".into(), duration_ms: Some(200_000), ..Default::default() });
        let wrong = chilpa_lyrics::lrc::parse("An incorrect answer");
        api.lyrics.document = Some(wrong.clone());
        api.lyrics.origin = Some(chilpa_lyrics::Origin { provider: "kugou".into(), name: "Kugou".into() });
        let policy = chilpa_core::network::current();
        chilpa_core::network::configure(chilpa_core::network::Policy { offline: true, ..policy });
        assert!(!api.can_change_lyrics_source());
        assert!(!api.change_lyrics_source("20"));
        chilpa_core::network::configure(chilpa_core::network::Policy { lyrics_service: false, ..policy });
        assert!(!api.can_change_lyrics_source());
        chilpa_core::network::configure(policy);
        assert!(api.can_change_lyrics_source());
        assert!(!api.change_lyrics_source("19"));
        assert!(api.change_lyrics_source("20"));
        let switched = received.try_recv().unwrap();
        assert!(switched.feedback.is_none(), "a source change sends no rejection");
        assert!(switched.request.path.is_none() && switched.request.source.is_none(), "I bypass the current local or plugin source for this lookup");
        assert!(!switched.request.remote_providers.unwrap().contains(&"kugou".to_string()));
        api.lyrics.document = Some(wrong.clone());
        api.lyrics.origin = Some(chilpa_lyrics::Origin { provider: "kugou".into(), name: "Kugou".into() });
        let revision = api.now.lyrics_revision.to_string();
        assert!(!api.reject_lyrics("19"), "a stale panel cannot reject a newer result");
        assert!(received.try_recv().is_err());
        assert!(api.reject_lyrics(&revision));
        assert!(api.lyrics.document.is_none() && api.now.lyrics.is_empty());
        assert_eq!(api.lyrics.state, State::Searching);
        let job = received.try_recv().unwrap();
        assert!(!job.request.remote_providers.unwrap().contains(&"kugou".to_string()));
        let report = job.feedback.unwrap();
        assert_eq!(report.track.title, "Song");
        assert_eq!(report.provider, "kugou");
        assert_eq!(report.fingerprint, chilpa_lyrics::cache::result_id(&wrong));
        *delivered.lock().unwrap() = Some((4, Outcome { resolved: Some(Resolved { document: wrong,
            origin: chilpa_lyrics::Origin { provider: "kugou".into(), name: "Kugou".into() } }), failed: false, refresh: false }, None));
        api.advance_lyrics();
        assert_eq!(api.lyrics.state, State::Searching, "the old answer cannot resurrect the rejected text");
    }

    #[test]
    fn lookup_failures_and_confirmed_absence_stay_distinct_for_the_current_track() {
        let mut api = crate::Chilpa::new();
        let (jobs, _received) = mpsc::channel();
        let delivered = Arc::new(Mutex::new(Some((1, Outcome { resolved: None, failed: true, refresh: false }, None))));
        api.lyrics.generation = 1;
        api.lyrics.service = Some(LyricsService { jobs, wanted: Arc::new(AtomicU64::new(1)), delivered: delivered.clone(), seed: Arc::new(Mutex::new(None)) });
        api.advance_lyrics();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&api.lyrics_json()).unwrap()["status"], "failed");
        *delivered.lock().unwrap() = Some((1, Outcome { resolved: None, failed: false, refresh: false }, None));
        api.advance_lyrics();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&api.lyrics_json()).unwrap()["status"], "none");
        api.lyrics.generation = 2;
        api.lyrics.state = State::Searching;
        *delivered.lock().unwrap() = Some((1, Outcome { resolved: None, failed: true, refresh: false }, None));
        api.advance_lyrics();
        assert_eq!(api.lyrics.state, State::Searching);
    }

    #[test]
    fn a_pause_asked_for_in_an_error_is_kept() {
        let error = NativeError::Rpc { code: -32000, message: "busy".into(), data: Some(serde_json::json!({"retry_after_ms": 2500})) };
        assert_eq!(failed(error), Answer::Failed { retry_after: Some(Duration::from_millis(2500)), message: "busy".into() });
        assert_eq!(failed(NativeError::Timeout), Answer::Failed { retry_after: None, message: NativeError::Timeout.to_string() });
    }

    #[test]
    fn the_length_comes_from_frames_and_rate() {
        assert_eq!(length_ms(Some(441_000), 44_100), Some(10_000));
        assert_eq!(length_ms(Some(441_000), 0), None);
        assert_eq!(length_ms(None, 44_100), None);
    }
}
