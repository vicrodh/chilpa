//! What the player asks when something of a plugin comes up in the queue:
//! where its bytes are and what to call it (`chilpa_core::remote`).
//!
//! An episode goes in the queue as a remote entry, like a track on a
//! server: named by its plugin and its id, never by an address. The address
//! is asked of the plugin when it plays, so a link that expired while it
//! waited in the queue is simply asked for again, and a saved queue carries
//! nothing that goes stale.
//!
//! The player holds one opener. This is that one: it sends what belongs to
//! a plugin here and the rest to the servers' opener.

use crate::plugins::Plugins;
use chilpa_core::remote::{Described, Located, RemoteOpener};
use chilpa_models::{RemoteEntry, SourceId};
use chilpa_plugin::messages::{self, Resolve, Stream};
use chilpa_plugin::native::NativeError;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The provider a plugin's entries carry. The instance is the plugin's id.
pub(crate) const PROVIDER: &str = "plugin";

/// How many redirects are followed to reach a file.
const HOPS: usize = 10;

/// How many plugin read-aheads of a play are kept for a skip to hurry.
const READ_AHEAD_KEPT: usize = 4;

/// The queue entry of something a plugin listed.
pub(crate) fn entry_of(plugin: &str, external_id: &str) -> String {
    RemoteEntry::new(SourceId::new(PROVIDER, plugin), external_id).to_entry()
}

/// Whether a queue entry is a plugin's track.
pub fn on_a_source(path: &str) -> bool {
    of_plugin(path).is_some()
}

/// The plugin and the id of a queue entry, when it is a plugin's.
pub(crate) fn of_plugin(path: &str) -> Option<(String, String)> {
    let entry = RemoteEntry::parse(path)?;
    (entry.source.provider == PROVIDER).then_some((entry.source.instance, entry.external_id))
}

/// How long an address resolved ahead is used. A source's signed address
/// lasts minutes; this is well inside that.
const AHEAD_FOR: Duration = Duration::from_secs(120);

/// How many tracks the player opened last keep the length their source
/// describes: a few, not one, as the player's own count of what it opened
/// keeps (`chilpa_core::remote`): a preload and a relaunch can each open
/// one before either starts.
const DESCRIBED: usize = 8;

#[cfg(test)]
type TestLocator = Arc<dyn Fn(&RemoteEntry) -> Result<Located, String> + Send + Sync>;

pub(crate) struct Openers {
    #[cfg(test)]
    locator: Mutex<Option<TestLocator>>,
    /// Whether each plugin open the test locator answered was the listener's.
    #[cfg(test)]
    asked_seen: Mutex<Vec<bool>>,
    pub(crate) servers: Option<Arc<dyn RemoteOpener>>,
    pub(crate) plugins: Option<Arc<Mutex<Plugins>>>,
    catalog: Arc<crate::source_catalog::Catalog>,
    library: Mutex<Option<chilpa_library::Library>>,
    /// Addresses asked for before their track came up, by queue entry: the
    /// next track's is resolved while the one before it ends, so the gap
    /// between them is not a round trip to the plugin.
    ahead: Mutex<std::collections::HashMap<String, (std::time::Instant, Located)>>,
    /// How fast opens have been failing: a burst of failures slows the next
    /// ones down.
    reports: crate::queue::unavailable::Reports,
    /// The entries the player opened last, with the length the source
    /// described as each started, in milliseconds. The player asks for that
    /// on its own thread; the window reads it here instead of asking the
    /// catalog or the library again on its thread.
    described: Mutex<VecDeque<(RemoteEntry, u64)>>,
    /// The listener asked for a track and nothing was opened for it yet: the
    /// next open is the one they wait for, and any other is read ahead.
    asked: AtomicBool,
    /// Counts the plays launched: a resolve read ahead for one that was left
    /// is nobody's to hurry.
    launches: AtomicU64,
    /// Plugin resolves read ahead whose track has not started yet: their
    /// plugin, their reference, the launch they were read for and whether
    /// they were hurried. The player may wait on that track's audio long
    /// after the resolve answered.
    reading_ahead: Mutex<Vec<ReadAhead>>,
}

/// Why a plugin's track was not located: what to say, and whether the plugin
/// said that its service is down.
struct NotLocated {
    why: String,
    outage: bool,
}

impl From<String> for NotLocated {
    fn from(why: String) -> Self {
        Self { why, outage: false }
    }
}

struct ReadAhead {
    plugin: String,
    reference: String,
    launch: u64,
    hurried: bool,
}

impl Openers {
    pub(crate) fn new(servers: Option<Arc<dyn RemoteOpener>>, plugins: Option<Arc<Mutex<Plugins>>>, catalog: Arc<crate::source_catalog::Catalog>, reports: crate::queue::unavailable::Reports) -> Self {
        Self { #[cfg(test)] locator: Mutex::new(None), #[cfg(test)] asked_seen: Mutex::new(Vec::new()), servers, plugins, catalog, library: Mutex::new(None), ahead: Mutex::new(std::collections::HashMap::new()), reports, described: Mutex::new(VecDeque::new()),
            asked: AtomicBool::new(false), launches: AtomicU64::new(0), reading_ahead: Mutex::new(Vec::new()) }
    }

    /// The listener asked for a track: a new play, or a skip in the one that
    /// plays. Said before the player hears of it.
    pub(crate) fn listener_asked(&self, launch: bool) {
        if launch { self.launches.fetch_add(1, Ordering::SeqCst); }
        self.asked.store(true, Ordering::SeqCst);
    }

    /// The listener waits for nothing: what they asked for sounds, or ended.
    pub(crate) fn listener_heard(&self) {
        self.asked.store(false, Ordering::SeqCst);
    }

    /// A track started in front of the window: it is read ahead no more.
    pub(crate) fn started(&self, path: &str) {
        let Some((plugin, reference)) = of_plugin(path) else { return };
        let mut pending = self.reading_ahead.lock().unwrap_or_else(|e| e.into_inner());
        pending.retain(|ahead| ahead.plugin != plugin || ahead.reference != reference);
    }

    /// A skip goes to `target`, and when the play reads it ahead the player
    /// takes it from that read-ahead, not from a new resolve: a plugin that
    /// tells the two apart is asked again, to play it now. Its answer is not
    /// used.
    pub(crate) fn hurry(self: &Arc<Self>, target: &str) {
        let Some((plugin, reference)) = of_plugin(target) else { return };
        let launch = self.launches.load(Ordering::SeqCst);
        let Some(natives) = self.catalog.natives() else { return };
        let mut pending = self.reading_ahead.lock().unwrap_or_else(|e| e.into_inner());
        let ours = |ahead: &&mut ReadAhead| ahead.launch == launch && !ahead.hurried && ahead.plugin == plugin && ahead.reference == reference;
        for ahead in pending.iter_mut().filter(ours) {
            if !natives.tells_purposes(&ahead.plugin) { continue; }
            ahead.hurried = true;
            let (natives, plugin, reference) = (natives.clone(), ahead.plugin.clone(), ahead.reference.clone());
            let _ = std::thread::Builder::new().name("chilpa-resolve-hurry".into()).spawn(move || {
                let answer = natives.call(&plugin, "track.resolve", resolve_params(&reference, "play"), Duration::from_secs(20));
                eprintln!("native-resolve: plugin={plugin} purpose=play hurried=true ok={}", answer.is_ok());
            });
        }
    }

    /// The player is opening `entry`: the length its source describes is
    /// kept for the window once the player asks, as the track starts.
    fn opening(&self, entry: &RemoteEntry) {
        let mut described = self.described.lock().unwrap_or_else(|e| e.into_inner());
        described.retain(|(kept, _)| kept != entry);
        if described.len() >= DESCRIBED {
            described.pop_front();
        }
        described.push_back((entry.clone(), 0));
    }

    /// How long the source of a track the player opened said it is, as the
    /// track started: zero when nobody said, or it was not opened.
    pub(crate) fn described_ms(&self, entry: &RemoteEntry) -> u64 {
        let described = self.described.lock().unwrap_or_else(|e| e.into_inner());
        described.iter().rev().find(|(kept, _)| kept == entry).map_or(0, |(_, ms)| *ms)
    }

    /// Resolves a plugin's queue entry on a thread of its own and keeps the
    /// address for when the player asks for it.
    pub(crate) fn resolve_ahead(self: &Arc<Self>, path: String) {
        let Some(entry) = RemoteEntry::parse(&path).filter(|e| e.source.provider == PROVIDER) else { return };
        let me = self.clone();
        let _ = std::thread::Builder::new().name("chilpa-resolve-ahead".into()).spawn(move || {
            let started = std::time::Instant::now();
            let found = me.locate_in_plugin(&entry, false);
            eprintln!("resolve-ahead: ok={} elapsed_ms={}", found.is_ok(), started.elapsed().as_millis());
            if let Ok(located) = found {
                me.ahead.lock().unwrap_or_else(|e| e.into_inner()).insert(path, (std::time::Instant::now(), located));
            }
        });
    }

    fn take_ahead(&self, entry: &RemoteEntry) -> Option<Located> {
        let mut ahead = self.ahead.lock().unwrap_or_else(|e| e.into_inner());
        ahead.retain(|_, (at, _)| at.elapsed() < AHEAD_FOR);
        ahead.remove(&entry.to_entry()).map(|(_, located)| located)
    }

    fn with_library<T>(&self, f: impl FnOnce(&chilpa_library::Library) -> Option<T>) -> Option<T> {
        let mut library = self.library.lock().unwrap_or_else(|e| e.into_inner());
        if library.is_none() {
            *library = chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path()).ok();
        }
        f(library.as_ref()?)
    }

    /// A process plugin gives the address itself, signed and direct: it is
    /// asked without the sandbox lock and its redirects are not walked.
    /// `asked`: the listener waits for this track; otherwise it is read
    /// ahead, and the plugin is told so.
    fn locate_in_native(&self, natives: &std::sync::Arc<crate::natives::Natives>, plugin: &str, reference: &str, asked: bool) -> Result<Located, NotLocated> {
        let started = std::time::Instant::now();
        let purpose = if asked { "play" } else { "preload" };
        let launch = self.launches.load(Ordering::SeqCst);
        if !asked {
            let mut pending = self.reading_ahead.lock().unwrap_or_else(|e| e.into_inner());
            pending.retain(|ahead| ahead.launch == launch && (ahead.plugin != plugin || ahead.reference != reference));
            if pending.len() >= READ_AHEAD_KEPT {
                pending.remove(0);
            }
            pending.push(ReadAhead { plugin: plugin.to_string(), reference: reference.to_string(), launch, hurried: false });
        }
        let answer = natives.call_raw(plugin, "track.resolve", resolve_params(reference, purpose), Duration::from_secs(20));
        if !asked && answer.is_err() {
            let mut pending = self.reading_ahead.lock().unwrap_or_else(|e| e.into_inner());
            pending.retain(|ahead| ahead.plugin != plugin || ahead.reference != reference || ahead.launch != launch);
        }
        eprintln!("native-resolve: plugin={plugin} purpose={purpose} ok={} elapsed_ms={}", answer.is_ok(), started.elapsed().as_millis());
        let answer = answer.map_err(|error| match error {
            // Said in the listener's language; the plugin's own text is not.
            error if service_outage(&error) => NotLocated { why: outage_notice(&self.catalog, plugin), outage: true },
            NativeError::Closed => chilpa_i18n::t("the plugin is not running").into(),
            error => error.to_string().into(),
        })?;
        let url = resolved_address(&answer).ok_or_else(|| chilpa_i18n::t("the source gave no address to play"))?;
        // A stream the plugin serves where its sandbox keeps the engine off,
        // or through its channel alone (`stream:`), goes through the relay,
        // or fails now instead of at a timeout.
        let url = crate::stream_relay::playable(natives, plugin, url)?;
        let codec = answer.pointer("/format/source_codec").and_then(serde_json::Value::as_str);
        let kbps = answer.pointer("/format/bitrate_kbps").and_then(serde_json::Value::as_u64).and_then(|kbps| u32::try_from(kbps).ok()).filter(|kbps| *kbps > 0);
        let known = |codec: Option<&str>| codec.map(|codec| crate::Quality::of_codec(&codec.to_ascii_lowercase(), None, None).format).filter(|name| !name.is_empty());
        eprintln!("native-stream: plugin={plugin} purpose={purpose} codec={} kbps={}",
            known(codec).or_else(|| known(answer.pointer("/format/codec").and_then(serde_json::Value::as_str))).as_deref().unwrap_or("unsaid"),
            kbps.map_or_else(|| "unsaid".to_string(), |kbps| kbps.to_string()));
        self.catalog.stream_codec(&entry_of(plugin, reference), codec, kbps);
        Ok(Located {
            normalization: answer["normalization"]["gain_db"].as_f64().map(|gain| chilpa_core::remote::Normalization::track(
                chilpa_core::loudness::Loudness::from_replaygain(gain as f32, answer["normalization"]["peak"].as_f64().map(|p| p as f32)),
            )).and_then(chilpa_core::remote::Normalization::valid),
            playback: answer.get("resolution_id").and_then(serde_json::Value::as_str).and_then(|id| natives.playback(plugin, id)),
            media: chilpa_core::remote::Media::Remote(chilpa_core::RangedRequest { url, headers: Vec::new() }),
            extension: answer.pointer("/format/codec").and_then(serde_json::Value::as_str).filter(|c| !c.is_empty() && *c != "unknown").map(str::to_string),
            mime: answer.pointer("/format/mime").and_then(serde_json::Value::as_str).filter(|m| !m.is_empty()).map(str::to_string),
            server: self.catalog.name(plugin).unwrap_or_else(|| plugin.to_string()),
        })
    }

    fn locate_in_plugin(&self, entry: &RemoteEntry, asked: bool) -> Result<Located, NotLocated> {
        #[cfg(test)]
        {
            let locator = self.locator.lock().unwrap().clone();
            if let Some(locator) = locator {
                self.asked_seen.lock().unwrap().push(asked);
                return locator(entry).map_err(NotLocated::from);
            }
        }
        let plugin = &entry.source.instance;
        if let Some(natives) = self.catalog.natives().filter(|natives| natives.is_native(plugin)) {
            return self.locate_in_native(&natives, plugin, &entry.external_id, asked);
        }
        let Some(plugins) = &self.plugins else {
            return Err(chilpa_i18n::t("the plugin sandbox is not started").into());
        };
        let ask = messages::write(&Resolve::new(&entry.external_id));
        let (answer, name, domains, requests) = {
            let mut plugins = plugins.lock().map_err(|_| chilpa_i18n::t("the plugin sandbox is not started"))?;
            let name = plugins.panels().into_iter().find(|p| &p.0 == plugin).map(|p| p.1).unwrap_or_default();
            let domains = plugins.worker_domains(plugin);
            (plugins.call_waiting(plugin, messages::op::RESOLVER, &ask), name, domains, plugins.network_requests.clone())
        };
        let stream: Stream = messages::read(&answer?)?;
        let url = crate::sources::playable_url(&stream)?;
        if url.contains(' ') {
            return Err(chilpa_i18n::t("it comes in several parts, which cannot be read as one file").into());
        }
        Ok(Located {
            normalization: None,
            playback: None,
            media: chilpa_core::remote::Media::Remote(chilpa_core::RangedRequest { url: final_address_with(&url, domains.as_deref(), |address| {
                if let Some(host) = url::Url::parse(address).ok().and_then(|url| url.host_str().map(str::to_string)) {
                    if let Ok(mut requests) = requests.lock() {
                        let pending = requests.entry(plugin.clone()).or_default();
                        if pending.len() < 128 { pending.insert(host); }
                    }
                }
            })?, headers: Vec::new() }),
            extension: stream.codec.map(|c| c.to_ascii_lowercase()).filter(|c| !c.is_empty()),
            mime: None,
            server: name,
        })
    }
}

/// Where an address ends up once its redirects are followed.
///
/// The reader of remote files follows none, on purpose: for a server of
/// mine a redirect would carry a credential somewhere else. A published
/// file is the opposite case -- it carries no credential and is reached
/// through several redirects -- so they are followed here, before the
/// address is handed over. Whatever goes wrong leaves the address as it
/// was: opening it will say what is the matter.
#[cfg(test)]
fn final_address(address: &str, domains: Option<&[String]>) -> Result<String, String> {
    final_address_with(address, domains, |_| {})
}

fn final_address_with(address: &str, domains: Option<&[String]>, denied: impl Fn(&str)) -> Result<String, String> {
    let mut at = address.to_string();
    for _ in 0..HOPS {
        if domains.is_some_and(|domains| !chilpa_core::worker_url_allowed(&at, domains)) {
            denied(&at);
            return Err(chilpa_i18n::t("the stream needs a network domain that this plugin was not granted"));
        }
        let range = [("Range".to_string(), "bytes=0-0".to_string())];
        let asked = chilpa_core::Call {
            method: "GET",
            url: &at,
            headers: &range,
            body: None,
            timeout: Duration::from_secs(10),
            max_bytes: 64 * 1024,
        };
        let Ok(reply) = chilpa_core::call_server(&asked) else { return Ok(at) };
        let Some(next) = reply.headers.get("location").filter(|_| (300..400).contains(&reply.status)) else {
            return Ok(at);
        };
        at = joined(&at, next);
    }
    if domains.is_some_and(|domains| !chilpa_core::worker_url_allowed(&at, domains)) {
        denied(&at);
        return Err(chilpa_i18n::t("the stream needs a network domain that this plugin was not granted"));
    }
    Ok(at)
}

/// The address a process plugin's `track.resolve` answered: one on the
/// network or its loopback, or a stream it serves through its channel alone
/// (`stream:`), which `crate::stream_relay` reads.
fn resolved_address(answer: &serde_json::Value) -> Option<&str> {
    answer.get("url").and_then(serde_json::Value::as_str)
        .filter(|url| url.starts_with("https://") || url.starts_with("http://") || url.starts_with(crate::stream_relay::CHANNEL))
}

/// Whether a process plugin said, in the `data` of its error, that the
/// service behind it is down. Only the kind is read, never its message.
fn service_outage(error: &NativeError) -> bool {
    matches!(error, NativeError::Rpc { data: Some(data), .. } if data["kind"] == "service_outage")
}

/// What is said of a source whose service is down, by the name the catalog
/// has for it.
pub(crate) fn outage_notice(catalog: &crate::source_catalog::Catalog, plugin: &str) -> String {
    let name = catalog.name(plugin)
        .or_else(|| catalog.natives().and_then(|natives| natives.source_name(plugin)))
        .unwrap_or_else(|| plugin.to_string());
    chilpa_i18n::t_args("{} is not responding right now.", &[&name])
}

/// What `track.resolve` asks of a process plugin. `purpose` is "play" for a
/// track the listener waits for and "preload" for one read ahead.
fn resolve_params(reference: &str, purpose: &str) -> serde_json::Value {
    serde_json::json!({"ref": reference, "purpose": purpose, "output": {"max_rate": 192_000, "max_bits": 24}})
}

/// A redirect's target, which may be given relative to where it came from.
fn joined(from: &str, to: &str) -> String {
    if to.starts_with("http://") || to.starts_with("https://") {
        return to.to_string();
    }
    let Some((scheme, rest)) = from.split_once("://") else { return to.to_string() };
    let host = rest.split('/').next().unwrap_or(rest);
    if let Some(path) = to.strip_prefix("//") {
        return format!("{scheme}://{path}");
    }
    if to.starts_with('/') {
        return format!("{scheme}://{host}{to}");
    }
    let folder = from.rsplit_once('/').map(|(f, _)| f).unwrap_or(from);
    format!("{folder}/{to}")
}

impl RemoteOpener for Openers {
    fn locate(&self, entry: &RemoteEntry) -> Result<Located, String> {
        // The first open after the listener asked is theirs; a later one, as
        // the next track's read ahead while it loads, is not.
        let asked = self.asked.swap(false, Ordering::SeqCst);
        self.opening(entry);
        // An outage told of this entry before says nothing of this open,
        // whoever asked for it and however it ends.
        let source_entry = (entry.source.provider == PROVIDER).then(|| entry.to_entry());
        if let Some(path) = &source_entry { self.reports.take_outage(path); }
        // The player passes over items that fail one after another; a server
        // or a source that keeps saying no is asked no faster than this.
        let wait = self.reports.pause();
        if !wait.is_zero() && !chilpa_core::network::current().offline {
            std::thread::sleep(wait);
        }
        if let Some(path) = source_entry {
            if chilpa_core::network::current().offline { return Err(chilpa_core::network::blocked()); }
            if let Some(located) = self.take_ahead(entry) {
                return Ok(located);
            }
            return self.locate_in_plugin(entry, asked).map_err(|failed| {
                if failed.outage { self.reports.outage(path); }
                failed.why
            });
        }
        match &self.servers {
            Some(servers) => servers.locate(entry),
            None => Err(chilpa_i18n::t("this track is on a server, and servers are not connected")),
        }
    }

    fn describe(&self, entry: &RemoteEntry) -> Described {
        let described = self.read_description(entry);
        // A track the player opened keeps its length for the window.
        let ms = u64::try_from(described.duration.as_millis()).unwrap_or(0);
        let mut opened = self.described.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, length)) = opened.iter_mut().rev().find(|(kept, _)| kept == entry) {
            *length = ms;
        }
        described
    }

    fn failed(&self, entry: &RemoteEntry, why: &str) {
        // Health and pacing only: the play that asked says what it passed over.
        self.reports.failed(!chilpa_core::network::current().offline);
        if entry.source.provider != PROVIDER {
            if let Some(servers) = &self.servers {
                servers.failed(entry, why);
            }
        }
    }
}

impl Openers {
    /// What the catalog, the server or the library says of an entry, read
    /// from them now.
    fn read_description(&self, entry: &RemoteEntry) -> Described {
        if entry.source.provider != PROVIDER {
            return self.servers.as_ref().map(|s| s.describe(entry)).unwrap_or_default();
        }
        // What the catalog read of it: its record, its artist and its cover.
        if let Some((track, art)) = self.catalog.track_by_path(&entry.to_entry()) {
            let album_artist = self.catalog.cards(&[track.album_id]).pop().map(|c| c.artist).filter(|a| !a.is_empty());
            return Described { duration: Duration::from_millis(track.duration_ms), tags: chilpa_tags::Tags {
                title: Some(track.title), artists: if track.artist.is_empty() { Vec::new() } else { vec![track.artist] },
                album: Some(track.album).filter(|a| !a.is_empty()), album_artist,
                ..Default::default()
            }, artwork: Some(art).filter(|a| !a.is_empty()).map(std::path::PathBuf::from) };
        }
        if let Some((title, artist, album, album_artist, artwork, duration_ms)) = self.with_library(|lib| lib.server_track_card(&entry.to_entry()).ok().flatten()) {
            return Described { duration: Duration::from_millis(duration_ms), tags: chilpa_tags::Tags {
                title: Some(title), artists: if artist.is_empty() { Vec::new() } else { vec![artist] },
                album: Some(album).filter(|a| !a.is_empty()), album_artist: Some(album_artist).filter(|a| !a.is_empty()),
                ..Default::default()
            }, artwork: artwork.map(std::path::PathBuf::from) };
        }
        let heard = self.with_library(|lib| lib.heard(&entry.source.instance, &entry.external_id).ok().flatten());
        let Some(heard) = heard else { return Described::default() };
        let tags = chilpa_tags::Tags {
            title: Some(heard.title),
            artists: if heard.subtitle.is_empty() { Vec::new() } else { vec![heard.subtitle] },
            ..Default::default()
        };
        // Only a picture already on disk: this runs on the player's thread,
        // which does not wait on the network for a cover.
        let artwork = crate::pictures::kept(&heard.image_url).map(std::path::PathBuf::from);
        Described { tags, artwork, duration: Duration::from_millis(heard.duration_ms) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After the listener asks for a track, the first open is the one they
    /// wait for; the next track read ahead while it loads is not, nor is an
    /// open once what they asked for sounds.
    #[test]
    fn only_the_first_open_after_the_listener_asked_is_theirs() {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.install_openers();
        let openers = api.installed_openers();
        *openers.locator.lock().unwrap() = Some(Arc::new(|_| Err("fixture".into())));
        let entry = RemoteEntry::new(SourceId::new(PROVIDER, "app.example.source"), "t1");
        let _ = openers.locate(&entry);
        openers.listener_asked(true);
        let _ = openers.locate(&entry);
        let _ = openers.locate(&entry);
        openers.listener_asked(false);
        openers.listener_heard();
        let _ = openers.locate(&entry);
        assert_eq!(*openers.asked_seen.lock().unwrap(), [false, true, false, false]);
        assert_eq!(resolve_params("t1", "preload")["purpose"], "preload");
    }

    /// An open the listener waited for that was passed over hands the mark
    /// to the open after it.
    #[test]
    fn a_passed_over_open_hands_the_mark_on() {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.install_openers();
        let openers = api.installed_openers();
        *openers.locator.lock().unwrap() = Some(Arc::new(|_| Err("fixture".into())));
        let entry = RemoteEntry::new(SourceId::new(PROVIDER, "app.example.source"), "t1");
        api.launched(941, 0, crate::Relaunch::Track);
        openers.listener_asked(true);
        let _ = openers.locate(&entry);
        let skipped = chilpa_core::player::PlayerEvent::Skipped { attempt: 1, index: 0, path: entry.to_entry().into(), message: "gone".into() };
        api.apply_player_event(941, skipped, &mut false);
        let _ = openers.locate(&entry);
        let _ = openers.locate(&entry);
        assert_eq!(*openers.asked_seen.lock().unwrap(), [true, true, false]);
    }

    /// A read-ahead stays a skip's to hurry after its resolve answered, while
    /// the player may still wait on its audio, and leaves once its track
    /// starts.
    #[test]
    fn a_read_ahead_is_kept_until_its_track_starts() {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.install_openers();
        let openers = api.installed_openers();
        let ahead = |reference: &str| ReadAhead { plugin: "app.example.source".into(), reference: reference.into(), launch: 0, hurried: false };
        openers.reading_ahead.lock().unwrap().extend([ahead("t2"), ahead("t3")]);
        openers.started(&entry_of("app.example.other", "t2"));
        assert_eq!(openers.reading_ahead.lock().unwrap().len(), 2, "another plugin's track is not this one");
        openers.started(&entry_of("app.example.source", "t2"));
        let kept: Vec<String> = openers.reading_ahead.lock().unwrap().iter().map(|ahead| ahead.reference.clone()).collect();
        assert_eq!(kept, ["t3"]);
    }

    /// An open the player started for a play that is gone, failing late:
    /// the opener hears of it for its pacing and nothing else does.
    #[test]
    fn a_late_failure_of_an_open_marks_nothing_in_the_queue_in_front() {
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        let entry = RemoteEntry::new(SourceId::new(PROVIDER, "app.example.shows"), "ep-1");
        api.swap_rows(vec![entry.to_entry()]);
        api.launched(9, 0, crate::Relaunch::Track);
        let openers = Openers::new(None, None, api.catalog.clone(), api.unavailable.reports());
        for _ in 0..3 {
            openers.failed(&entry, "timed out");
        }
        api.poll();
        assert!(!api.marked_at(0), "only the play that reaches the entry says it was passed over");
        assert!(!api.now.error.starts_with("Skipped"), "{}", api.now.error);
        // Its own play passing it over is what marks it.
        api.apply_player_event(9, chilpa_core::player::PlayerEvent::Skipped { attempt: 1, index: 0, path: entry.to_entry().into(), message: "timed out".into() }, &mut false);
        assert!(api.marked_at(0));
    }

    #[test]
    fn an_entry_of_a_plugin_round_trips_and_a_server_s_is_not_one() {
        let path = entry_of("app.example.shows", "ep:https://a.b/c d.mp3?x=1&y=2");
        assert_eq!(of_plugin(&path), Some(("app.example.shows".into(), "ep:https://a.b/c d.mp3?x=1&y=2".into())));
        let server = RemoteEntry::new(SourceId::new("example-server", "abc"), "tr-1").to_entry();
        assert_eq!(of_plugin(&server), None);
        assert_eq!(of_plugin("/music/a.flac"), None);
    }

    #[test]
    fn only_the_kind_a_plugin_declares_is_a_service_outage() {
        let refused = |data: Option<serde_json::Value>| NativeError::Rpc { code: -32000, message: "service_outage (HTTP 502)".into(), data };
        assert!(service_outage(&refused(Some(serde_json::json!({"terminal": true, "kind": "service_outage", "status": 502})))));
        for data in [None, Some(serde_json::json!({"terminal": true})), Some(serde_json::json!({"kind": "no_rights"})), Some(serde_json::json!("service_outage"))] {
            assert!(!service_outage(&refused(data.clone())), "{data:?}");
        }
        assert!(!service_outage(&NativeError::Timeout) && !service_outage(&NativeError::Closed));
    }

    /// A process plugin hands over a track at an address on the network,
    /// on its loopback, or through its channel; nothing else, and never a
    /// path of the host's.
    #[test]
    fn a_native_resolve_answers_an_address_or_a_stream_of_its_channel() {
        let address = |url: serde_json::Value| resolved_address(&serde_json::json!({"url": url})).map(str::to_string);
        for kept in ["https://cdn.example.org/a.flac", "http://127.0.0.1:5001/t", "stream:track/42"] {
            assert_eq!(address(kept.into()).as_deref(), Some(kept));
        }
        for refused in [serde_json::json!("file:///etc/passwd"), serde_json::json!("/cache/a.flac"), serde_json::json!("unix:/cache/a.sock"), serde_json::json!(42)] {
            assert_eq!(address(refused.clone()), None, "{refused}");
        }
        assert_eq!(resolved_address(&serde_json::json!({})), None);
    }

    #[test]
    fn a_redirect_is_joined_to_where_it_came_from() {
        let from = "https://a.b/x/y.mp3?q=1";
        assert_eq!(joined(from, "https://c.d/z.mp3"), "https://c.d/z.mp3");
        assert_eq!(joined(from, "//c.d/z.mp3"), "https://c.d/z.mp3");
        assert_eq!(joined(from, "/z.mp3"), "https://a.b/z.mp3");
        assert_eq!(joined(from, "z.mp3"), "https://a.b/x/z.mp3");
    }

    #[test]
    fn a_worker_stream_cannot_redirect_outside_its_approved_domains() {
        assert!(final_address("https://denied.example/audio", Some(&[])).is_err());
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/audio", server.server_addr());
        let thread = std::thread::spawn(move || {
            let request = server.recv_timeout(Duration::from_secs(3)).unwrap().unwrap();
            let response = tiny_http::Response::empty(302).with_header(
                tiny_http::Header::from_bytes("Location", "https://denied.example/audio").unwrap());
            request.respond(response).unwrap();
        });
        let result = final_address(&url, Some(&["127.0.0.1".into()]));
        thread.join().unwrap();
        assert!(result.unwrap_err().contains("not granted"));
    }
}

impl crate::Chilpa {
    /// Who serves what plays, by name: a source plugin by its own, a
    /// server by the name it was given, or empty for the library's files.
    pub fn playing_source_name(&mut self) -> String {
        let path = self.now.path.clone();
        if let Some((instance, _)) = of_plugin(&path) {
            return self.natives.display_name(&instance);
        }
        let Some(entry) = chilpa_models::RemoteEntry::parse(&path) else { return String::new() };
        let id: Option<i64> = entry.source.instance.parse().ok();
        self.servers()
            .into_iter()
            .find(|row| Some(row.id) == id && row.provider == entry.source.provider)
            .map(|row| row.name)
            .unwrap_or_else(|| {
                let mut chars = entry.source.provider.chars();
                chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
            })
    }

    /// How long a source's or a server's track is, as the opener the player
    /// holds described it to the player when it started: what stands in for
    /// the length of a stream its decoder cannot count. Nothing is read for
    /// it here. Zero for a file, or when nobody said.
    pub(crate) fn described_ms(&self, path: &std::path::Path) -> u64 {
        let Some(entry) = RemoteEntry::parse(&path.to_string_lossy()) else { return 0 };
        let Some(openers) = &self.sources.openers else { return 0 };
        openers.described_ms(&entry)
    }
}

#[cfg(test)]
#[path = "source_opener_race_tests.rs"]
mod race_tests;

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[path = "source_opener_outage_tests.rs"]
mod outage_tests;
