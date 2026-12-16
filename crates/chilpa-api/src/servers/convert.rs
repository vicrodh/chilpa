//! A server's lossless tracks converted before they play, when its playback
//! settings ask for it: to Opus at a bitrate, always or only while the
//! server answers at its address away from home.
//!
//! The conversion is taken whole into a folder of the cache, checked by
//! decoding it, and handed to the player as a file: the player's reader is
//! never asked to read a conversion as it comes (ADR-017). It is taken
//! where the player asks for the track, on the preload's thread while the
//! track before it plays, so in a queue it is usually ready when its turn
//! comes; the first track of a queue waits for it. Past `WITHIN`, or when
//! the server does not convert, the original plays and the window says so.
//!
//! The folder keeps the last `KEPT` conversions and is emptied the first
//! time a run of the program converts. A renderer is always sent the
//! original: casting asks for the track inside `as_originals`.

use std::cell::Cell;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, Once, PoisonError, RwLock};
use std::time::{Duration, Instant};

use chilpa_servers::convert::{offered, worth_it, BITRATES};
use chilpa_servers::{Credential, Net, Server};

/// A server's settings, by its source id: `servers.<id>.convert`.
pub(crate) const CONVERT: &str = "convert";
pub(crate) const BITRATE: &str = "bitrate";
const BITRATE_DEFAULT: u16 = 192;
/// How long a conversion is waited for, asked and taken whole.
const WITHIN: Duration = Duration::from_secs(30);
/// Conversions kept in the folder; past it the oldest goes.
const KEPT: usize = 6;
/// How the last tracks came out, for the window.
const SAID: usize = 16;
/// The largest conversion asked for, a little under the largest reply the
/// facade takes (`net::MAX_REPLY`): a longer track plays as it is.
const MOST_BYTES: u64 = 30 * 1024 * 1024;

/// When a server's lossless tracks are converted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum When {
    #[default]
    Never,
    /// While the server answers at its address away from home.
    Away,
    Always,
}

impl When {
    pub(crate) fn name(self) -> &'static str {
        match self {
            When::Never => "never",
            When::Away => "away",
            When::Always => "always",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [When::Never, When::Away, When::Always].into_iter().find(|when| when.name() == name)
    }
}

/// One server's conversion settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Conversion {
    pub when: When,
    pub kbps: u16,
}

impl Default for Conversion {
    fn default() -> Self {
        Self { when: When::Never, kbps: BITRATE_DEFAULT }
    }
}

fn key(source: i64, name: &str) -> String {
    format!("servers.{source}.{name}")
}

impl Conversion {
    pub(crate) fn read(settings: &BTreeMap<String, String>, source: i64) -> Self {
        let when = settings.get(&key(source, CONVERT)).and_then(|value| When::named(value)).unwrap_or_default();
        let kbps = settings.get(&key(source, BITRATE)).and_then(|value| value.parse::<u16>().ok())
            .filter(|kbps| BITRATES.contains(kbps)).unwrap_or(BITRATE_DEFAULT);
        Self { when, kbps }
    }

    /// The servers that convert, of all the settings.
    pub(crate) fn read_all(settings: &BTreeMap<String, String>) -> BTreeMap<i64, Self> {
        settings.keys()
            .filter_map(|name| name.strip_prefix("servers.")?.strip_suffix(".convert")?.parse::<i64>().ok())
            .map(|source| (source, Self::read(settings, source)))
            .filter(|(_, conversion)| conversion.when != When::Never)
            .collect()
    }

    /// Whether a setting takes this value.
    pub(crate) fn valid(name: &str, value: &str) -> bool {
        match name {
            CONVERT => When::named(value).is_some(),
            BITRATE => value.parse::<u16>().is_ok_and(|kbps| BITRATES.contains(&kbps)),
            _ => false,
        }
    }

    /// Whether this server's tracks are converted where it answers now.
    pub(crate) fn applies(&self, server: &Server) -> bool {
        match self.when {
            When::Never => false,
            When::Always => true,
            When::Away => server.details.connections.first().is_some_and(|home| *home != server.address),
        }
    }
}

thread_local! {
    static ORIGINALS: Cell<bool> = const { Cell::new(false) };
}

/// Runs `locate` with every track found as its original, whatever its
/// server's settings say: what a renderer is sent.
pub(crate) fn as_originals<T>(locate: impl FnOnce() -> T) -> T {
    let before = ORIGINALS.with(|originals| originals.replace(true));
    let found = locate();
    ORIGINALS.with(|originals| originals.set(before));
    found
}

/// How a track asked converted came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Converted(u16),
    /// The original played, and why.
    Original(String),
}

pub(crate) struct Converter {
    folder: PathBuf,
    settings: RwLock<BTreeMap<i64, Conversion>>,
    /// The conversions being taken now, by file name: a second asker of
    /// the same one waits for the first and plays its file.
    taking: Mutex<HashSet<String>>,
    taken: Condvar,
    said: Mutex<VecDeque<(String, Outcome)>>,
    emptied: Once,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Converter {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self { folder, settings: RwLock::default(), taking: Mutex::default(), taken: Condvar::new(), said: Mutex::default(), emptied: Once::new() }
    }

    /// The servers that convert, as the settings say now.
    pub(crate) fn set(&self, settings: BTreeMap<i64, Conversion>) {
        *self.settings.write().unwrap_or_else(PoisonError::into_inner) = settings;
    }

    fn conversion(&self, source: i64) -> Conversion {
        self.settings.read().unwrap_or_else(PoisonError::into_inner).get(&source).copied().unwrap_or_default()
    }

    /// How the track `entry` came out the last time it was asked converted.
    pub(crate) fn outcome(&self, entry: &str) -> Option<Outcome> {
        lock(&self.said).iter().rev().find(|(said, _)| said == entry).map(|(_, outcome)| outcome.clone())
    }

    /// The same, taken: it is said once.
    fn take_outcome(&self, entry: &str) -> Option<Outcome> {
        let mut said = lock(&self.said);
        let at = said.iter().rposition(|(said, _)| said == entry)?;
        said.remove(at).map(|(_, outcome)| outcome)
    }

    fn say(&self, entry: &str, outcome: Outcome) {
        if let Outcome::Original(why) = &outcome {
            eprintln!("chilpa-servers: a track plays as it is instead of converted: {why}");
        }
        let mut said = lock(&self.said);
        said.retain(|(said, _)| said != entry);
        if said.len() >= SAID {
            said.pop_front();
        }
        said.push_back((entry.to_string(), outcome));
    }

    /// The track converted, as a file to play, or `None` for its original:
    /// its server is not asked to convert it here, or did not in time.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn converted(&self, net: &dyn Net, source: i64, server: &Server, key: &Credential, entry: &str, id: &str, codec: Option<&str>, revision: Option<&str>, duration_ms: u64) -> Option<std::fs::File> {
        let conversion = self.conversion(source);
        if ORIGINALS.with(Cell::get) || !offered(server.kind) || !worth_it(codec) || !conversion.applies(server) {
            return None;
        }
        if duration_ms / 1000 * u64::from(conversion.kbps) * 1000 / 8 * 5 / 4 > MOST_BYTES {
            self.say(entry, Outcome::Original(chilpa_i18n::t("it is too long to be converted whole")));
            return None;
        }
        self.emptied.call_once(|| empty(&self.folder));
        let name = file_name(entry, revision, conversion.kbps);
        let path = self.folder.join(&name);
        let deadline = Instant::now() + WITHIN;
        {
            let mut taking = lock(&self.taking);
            while taking.contains(&name) {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    self.say(entry, Outcome::Original(chilpa_i18n::t("the conversion took too long")));
                    return None;
                }
                taking = self.taken.wait_timeout(taking, left).unwrap_or_else(PoisonError::into_inner).0;
            }
            if let Ok(file) = std::fs::File::open(&path) {
                self.say(entry, Outcome::Converted(conversion.kbps));
                return Some(file);
            }
            taking.insert(name.clone());
        }
        let taken = take(net, server, key, id, conversion.kbps, deadline, &path);
        lock(&self.taking).remove(&name);
        self.taken.notify_all();
        match taken {
            Ok(file) => {
                self.say(entry, Outcome::Converted(conversion.kbps));
                keep_newest(&self.folder, KEPT);
                Some(file)
            }
            Err(why) => {
                self.say(entry, Outcome::Original(why));
                None
            }
        }
    }
}

/// The conversion's name in the folder: the track, its file as the server
/// last said it was, and the bitrate.
fn file_name(entry: &str, revision: Option<&str>, kbps: u16) -> String {
    let mut hasher = std::hash::DefaultHasher::new();
    (entry, revision.unwrap_or(""), kbps).hash(&mut hasher);
    format!("{:016x}.opus", hasher.finish())
}

/// Asks for it, writes it next to where it goes, checks it decodes whole,
/// and puts it in its place.
fn take(net: &dyn Net, server: &Server, key: &Credential, id: &str, kbps: u16, deadline: Instant, path: &Path) -> Result<std::fs::File, String> {
    let within = deadline.saturating_duration_since(Instant::now());
    let bytes = chilpa_servers::convert::fetch(net, server, key, id, kbps, within).map_err(|failure| failure.to_string())?;
    let written = |error: std::io::Error| chilpa_i18n::t_args("the conversion could not be written: {}", &[&error.kind().to_string()]);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(written)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, &bytes).map_err(written)?;
    drop(bytes);
    let checked = std::fs::File::open(&part).map_err(written)
        .and_then(|file| chilpa_core::remote::validate_copy(file, Some("opus"), || false).map_err(|why| chilpa_i18n::t_args("the conversion does not read whole: {}", &[&why])));
    if let Err(why) = checked {
        let _ = std::fs::remove_file(&part);
        return Err(why);
    }
    std::fs::rename(&part, path).map_err(written)?;
    std::fs::File::open(path).map_err(written)
}

/// Takes out what an earlier run left.
fn empty(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension == "opus" || extension == "part") {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Keeps the `kept` newest conversions. One open elsewhere may refuse to
/// go; it goes on a later turn.
fn keep_newest(folder: &Path, kept: usize) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = entries.flatten()
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "opus"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in found.into_iter().skip(kept) {
        let _ = std::fs::remove_file(path);
    }
}

impl crate::Chilpa {
    /// A server's track that started: the bitrate it was converted at, if
    /// it was. When its original stood in for a conversion, the window says
    /// why, once.
    pub(crate) fn server_conversion_started(&mut self, path: &Path) -> Option<u16> {
        let entry = chilpa_models::RemoteEntry::parse(&path.to_string_lossy())?.to_entry();
        match self.servers.opener.as_ref()?.converter.take_outcome(&entry)? {
            Outcome::Converted(kbps) => Some(kbps),
            Outcome::Original(why) => {
                let title = crate::title_of(path);
                self.servers.notice.0 += 1;
                self.servers.notice.1 = chilpa_i18n::t_args("{} plays as it is, not converted: {}", &[&title, &why]);
                self.servers.changed = true;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests;
