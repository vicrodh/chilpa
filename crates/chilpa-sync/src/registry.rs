//! I keep on the storage what each Chilpa put there and still wants: one bounded JSON file per
//! sync root, replaced whole through three fixed names so any interruption leaves one readable.
use crate::{conflict, invalid, transport::Transport, AssetKind, Cancellation, RelativePath, Result, MAX_ASSETS, MAX_METADATA_BYTES};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const REGISTRY_VERSION: u32 = 1;
pub const MAX_INSTANCES: usize = 64;
const NAME_CHARS: usize = 64;

fn current() -> RelativePath { RelativePath::new(".chilpa-sync/manifest.json").expect("a valid registry path") }
fn next() -> RelativePath { RelativePath::new(".chilpa-sync/manifest.next").expect("a valid registry path") }
fn previous() -> RelativePath { RelativePath::new(".chilpa-sync/manifest.prev").expect("a valid registry path") }

/// One computer's Chilpa: a random id and the computer's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance { pub id: String, pub name: String }
impl Instance {
    pub fn new(id: &str, name: &str) -> Result<Self> {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(NAME_CHARS).collect();
        if !hex(&id.to_ascii_lowercase(), 32) || name.is_empty() { return Err(invalid("a sync instance needs a 32-digit id and a name")); }
        Ok(Self { id: id.to_ascii_lowercase(), name })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    #[serde(with = "kind")]
    pub kind: AssetKind,
    pub sha256: String,
    pub size: u64,
    #[serde(default)] pub title: String,
    #[serde(default)] pub artist: String,
    #[serde(default)] pub album: String,
    /// The instance that placed the file; empty when it is not known.
    #[serde(default)] pub origin: String,
    /// The instances whose last sync chose the file.
    #[serde(default)] pub claims: BTreeSet<String>,
    /// Seconds since 1970 when the file entered the registry.
    #[serde(default)] pub added: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    pub revision: u64,
    pub instances: BTreeMap<String, String>,
    pub files: BTreeMap<RelativePath, Record>,
}

mod kind {
    use crate::AssetKind;
    pub fn serialize<S: serde::Serializer>(kind: &AssetKind, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match kind { AssetKind::Media => "media", AssetKind::Playlist => "playlist", AssetKind::Cover => "cover" })
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<AssetKind, D::Error> {
        match <String as serde::Deserialize>::deserialize(deserializer)?.as_str() {
            "media" => Ok(AssetKind::Media), "playlist" => Ok(AssetKind::Playlist), "cover" => Ok(AssetKind::Cover),
            _ => Err(serde::de::Error::custom("unknown sync registry kind")),
        }
    }
}

/// A JSON object read entry by entry and refused at `LIMIT` before the next value is built.
struct Bounded<K, V, const LIMIT: usize>(BTreeMap<K, V>);
impl<'de, K: Deserialize<'de> + Ord, V: Deserialize<'de>, const LIMIT: usize> Deserialize<'de> for Bounded<K, V, LIMIT> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Visit<K, V, const LIMIT: usize>(std::marker::PhantomData<(K, V)>);
        impl<'de, K: Deserialize<'de> + Ord, V: Deserialize<'de>, const LIMIT: usize> serde::de::Visitor<'de> for Visit<K, V, LIMIT> {
            type Value = Bounded<K, V, LIMIT>;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { formatter.write_str("a bounded registry map") }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> std::result::Result<Self::Value, A::Error> {
                use serde::de::Error;
                let mut entries = BTreeMap::new();
                while let Some(key) = map.next_key::<K>()? {
                    if entries.len() >= LIMIT { return Err(A::Error::custom("sync registry exceeds its entry budget")); }
                    if entries.insert(key, map.next_value::<V>()?).is_some() { return Err(A::Error::custom("duplicate sync registry entry")); }
                }
                Ok(Bounded(entries))
            }
        }
        deserializer.deserialize_map(Visit::<K, V, LIMIT>(std::marker::PhantomData))
    }
}

fn hex(text: &str, length: usize) -> bool { text.len() == length && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) }
fn damaged() -> crate::Error { invalid("damaged sync registry") }

fn validate(registry: &Registry) -> Result<()> {
    if registry.instances.iter().any(|(id, name)| !hex(id, 32) || name.is_empty() || name.chars().count() > NAME_CHARS || name.chars().any(char::is_control)) {
        return Err(damaged());
    }
    for (path, record) in &registry.files {
        if path.as_str().split('/').any(|part| part == ".chilpa-sync") || !hex(&record.sha256, 64) || record.claims.len() > MAX_INSTANCES
            || !(record.origin.is_empty() || hex(&record.origin, 32)) || record.claims.iter().any(|claim| !hex(claim, 32))
            || [&record.title, &record.artist, &record.album].iter().any(|text| text.len() > MAX_TEXT) {
            return Err(damaged());
        }
    }
    Ok(())
}

pub(crate) fn encode(registry: &Registry) -> Result<Vec<u8>> {
    #[derive(Serialize)]
    struct Document<'a> { version: u32, revision: u64, instances: &'a BTreeMap<String, String>, files: &'a BTreeMap<RelativePath, Record> }
    let bytes = serde_json::to_vec(&Document { version: REGISTRY_VERSION, revision: registry.revision, instances: &registry.instances, files: &registry.files })
        .map_err(|error| invalid(error.to_string()))?;
    if bytes.len() > MAX_METADATA_BYTES { return Err(invalid("the sync registry exceeds 16 MiB")); }
    Ok(bytes)
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Registry> {
    #[derive(Deserialize)]
    struct Document {
        version: u32,
        #[serde(default)] revision: u64,
        instances: Option<Bounded<String, String, { MAX_INSTANCES }>>,
        files: Bounded<RelativePath, Record, { MAX_ASSETS }>,
    }
    if bytes.len() > MAX_METADATA_BYTES { return Err(damaged()); }
    let document: Document = serde_json::from_slice(bytes).map_err(|_| damaged())?;
    if document.version != REGISTRY_VERSION { return Err(invalid("this storage was synced by a newer Chilpa")); }
    let registry = Registry { revision: document.revision, instances: document.instances.map(|map| map.0).unwrap_or_default(), files: document.files.0 };
    validate(&registry)?;
    Ok(registry)
}

struct Limited(Vec<u8>);
impl std::io::Write for Limited {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) > MAX_METADATA_BYTES { return Err(std::io::Error::other("the sync registry exceeds 16 MiB")); }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

fn exists(transport: &mut dyn Transport, path: &RelativePath) -> Result<bool> {
    Ok(transport.stat(path)?.is_some_and(|entry| !entry.directory))
}

/// The registry of this sync root, or `None` before the first review with a registry.
pub fn read(transport: &mut dyn Transport, cancel: &Cancellation) -> Result<Option<Registry>> {
    let chosen = if exists(transport, &current())? { current() }
        // The old file was moved aside after the new one was written and checked.
        else if exists(transport, &previous())? { if exists(transport, &next())? { next() } else { previous() } }
        else { return Ok(None) };
    if transport.stat(&chosen)?.is_some_and(|entry| entry.size > MAX_METADATA_BYTES as u64) { return Err(damaged()); }
    let mut bytes = Limited(Vec::new());
    transport.read(&chosen, &mut bytes, cancel)?;
    parse(&bytes.0).map(Some)
}

/// I write the next file, check its size, move the current one aside, publish, then drop the old.
///
/// Callers must have called `read` on this storage successfully first, and must abort on its error
/// without calling `write`. A damaged registry, or one written by a newer Chilpa, is never
/// overwritten (R10): I do not check this myself, because reading the registry again on every
/// write would double the reads over MTP, and `settle` and the replacement below discard whatever
/// `manifest.next`, `manifest.prev` and `manifest.json` hold.
pub(crate) fn write(transport: &mut dyn Transport, registry: &Registry, cancel: &Cancellation) -> Result<()> {
    let bytes = encode(registry)?;
    // I never write what I could not read back.
    parse(&bytes)?;
    settle(transport)?;
    transport.create_dir_all(&RelativePath::new(".chilpa-sync")?)?;
    transport.write_new(&next(), &mut bytes.as_slice(), bytes.len() as u64, cancel, &mut |_| ())?;
    if transport.stat(&next())?.map(|entry| entry.size) != Some(bytes.len() as u64) { return Err(conflict("the sync registry failed verification")); }
    if exists(transport, &current())? { transport.rename_new(&current(), &previous())?; }
    transport.rename_new(&next(), &current())?;
    if exists(transport, &previous())? { transport.remove_file(&previous())?; }
    Ok(())
}

/// I finish or discard what an interrupted write left, so a new write starts from one file.
///
/// This removes `manifest.next` and `manifest.prev`, damaged or not: it is only safe after a
/// successful `read`, which is why `write` documents that requirement.
fn settle(transport: &mut dyn Transport) -> Result<()> {
    if !exists(transport, &current())? && exists(transport, &previous())? {
        let finished = if exists(transport, &next())? { next() } else { previous() };
        transport.rename_new(&finished, &current())?;
    }
    for leftover in [next(), previous()] {
        if exists(transport, &leftover)? { transport.remove_file(&leftover)?; }
    }
    Ok(())
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs())
}

/// What a review knows about the storage before planning: its registry and its files.
pub(crate) struct Registered { pub registry: Registry, pub walk: crate::Walk }

/// Brings the registry up to date with what is on the storage and with this computer's history,
/// and writes it only when that changed. The first review with a registry is the migration.
///
/// The registry is read first and any error aborts before a write, so a damaged or newer one
/// is never replaced.
pub(crate) fn register(state: &crate::State, transport: &mut dyn Transport, instance: &Instance, cancel: &Cancellation) -> Result<Registered> {
    transport.set_cancellation(cancel);
    transport.end_review();
    if state.interrupted()? { return Err(conflict("recover the interrupted sync before reading the registry")); }
    let target = state.target()?.ok_or_else(|| invalid("pair a storage before reading its registry"))?;
    crate::engine::check_target(transport, &target, cancel)?;
    // Over USB a review lists each folder once; outside one, reaching a folder lists its parent
    // again for every child. The review ends on every way out, before anything is written.
    transport.begin_review();
    let listed = listing(transport, cancel);
    transport.end_review();
    let (walk, stored) = listed?;
    let merged = merge(stored.clone().unwrap_or_default(), &state.files()?, &walk.files, instance, now());
    if stored.as_ref().is_some_and(|stored| stored.instances == merged.instances && stored.files == merged.files) {
        return Ok(Registered { registry: merged, walk });
    }
    let mut registry = merged;
    registry.revision = stored.map_or(0, |stored| stored.revision) + 1;
    write(transport, &registry, cancel)?;
    Ok(Registered { registry, walk })
}

/// The sync folder's files and its registry, read inside one review.
fn listing(transport: &mut dyn Transport, cancel: &Cancellation) -> Result<(crate::Walk, Option<Registry>)> {
    let walk = crate::walk::walk(transport, cancel)?;
    if !walk.complete { return Err(invalid("the sync folder exceeds its listing budget")); }
    let stored = read(transport, cancel)?;
    if let Some(path) = stored.as_ref().and_then(|stored| unreachable(&walk, stored)) {
        return Err(conflict(format!("this computer cannot open {path}, which Chilpa placed on the storage: take it out of the sync on a computer that opens it, then review here again")));
    }
    Ok((walk, stored))
}

/// A registry row this computer cannot reach: its file, or a folder holding it, is listed but does
/// not open here. Taken for gone, the row would leave and the file be copied again beside itself.
fn unreachable<'r>(walk: &crate::Walk, registry: &'r Registry) -> Option<&'r RelativePath> {
    if walk.unreadable.is_empty() { return None; }
    let blocked: Vec<String> = walk.unreadable.iter().map(|path| crate::fold_case(path.as_str())).collect();
    registry.files.keys().find(|key| {
        let key = crate::fold_case(key.as_str());
        blocked.iter().any(|blocked| key == *blocked || key.strip_prefix(blocked.as_str()).is_some_and(|rest| rest.starts_with('/')))
    })
}

/// Files that are gone or changed size leave; this computer's claims follow its own history;
/// what its history published and the storage still holds enters with its claim.
/// The longest title, artist or album the registry accepts, in bytes.
const MAX_TEXT: usize = 4096;
/// Clips a tag to the registry's limit without splitting a character.
pub(crate) fn clip(text: &str) -> String {
    if text.len() <= MAX_TEXT { return text.to_owned(); }
    let mut end = MAX_TEXT;
    while !text.is_char_boundary(end) { end -= 1; }
    text[..end].to_owned()
}

pub(crate) fn merge(mut registry: Registry, known: &BTreeMap<RelativePath, crate::state::Managed>,
    present: &BTreeMap<RelativePath, u64>, me: &Instance, now: u64) -> Registry {
    // A copy planned as `Music/THE BEATLES/...` is listed in the folder the card already had: its
    // record and history row follow the listed name. An exact key keeps its file first.
    let disk = crate::spelling::Spelling::new(present.keys(), std::iter::empty());
    let files = std::mem::take(&mut registry.files);
    registry.files = crate::spelling::place_with(&disk, files, present, |record: &Record, size| record.size == size)
        .into_iter().map(|(path, record)| (path.clone(), record)).collect();
    let mine = crate::spelling::place_with(&disk, known.iter(), present, |_, _| true);
    for (path, record) in registry.files.iter_mut() {
        match mine.get(path).and_then(|row| row.digest().ok()) {
            Some(digest) if digest.size == record.size => {
                record.claims.insert(me.id.clone());
                // Only this computer wants the file and its history has newer content.
                if record.sha256 != digest.sha256 && record.claims.len() == 1 { record.sha256 = digest.sha256.clone(); }
            }
            _ => { record.claims.remove(&me.id); }
        }
    }
    for (path, row) in mine {
        let Ok(digest) = row.digest() else { continue };
        if registry.files.contains_key(path) || present.get(path) != Some(&digest.size) { continue; }
        registry.files.insert(path.clone(), Record { kind: row.kind, sha256: digest.sha256.clone(), size: digest.size,
            title: clip(&row.title), artist: clip(&row.artist), album: clip(&row.album),
            origin: me.id.clone(), claims: BTreeSet::from([me.id.clone()]), added: now });
    }
    registry.instances.insert(me.id.clone(), me.name.clone());
    registry
}

/// The copy every computer keeps of content stored more than once: the oldest copy someone
/// claims, else the oldest; ties go to the smaller path. Every computer computes the same one.
pub(crate) fn keepers(registry: &Registry) -> BTreeMap<String, RelativePath> {
    let mut groups: BTreeMap<&str, Vec<(&RelativePath, &Record)>> = BTreeMap::new();
    for (path, record) in &registry.files {
        if record.kind == AssetKind::Media { groups.entry(record.sha256.as_str()).or_default().push((path, record)); }
    }
    groups.into_iter().filter(|(_, copies)| copies.len() > 1).filter_map(|(sha, copies)| {
        copies.into_iter().min_by_key(|(path, record)| (record.claims.is_empty(), record.added, *path)).map(|(path, _)| (sha.to_owned(), path.clone()))
    }).collect()
}
/// The path every computer uses for each content: its kept copy, else its only copy.
pub(crate) fn holders(registry: &Registry, keepers: &BTreeMap<String, RelativePath>) -> BTreeMap<String, RelativePath> {
    let mut holders = keepers.clone();
    for (path, record) in &registry.files {
        if record.kind == AssetKind::Media { holders.entry(record.sha256.clone()).or_insert_with(|| path.clone()); }
    }
    holders
}
pub(crate) fn non_keeper(registry: &Registry, keepers: &BTreeMap<String, RelativePath>, path: &RelativePath) -> bool {
    registry.files.get(path).is_some_and(|record| record.kind == AssetKind::Media && keepers.get(&record.sha256).is_some_and(|keeper| keeper != path))
}
/// Every copy of content stored more than once.
pub fn duplicate_paths(registry: &Registry) -> BTreeSet<RelativePath> {
    let mut groups: BTreeMap<&str, Vec<&RelativePath>> = BTreeMap::new();
    for (path, record) in &registry.files {
        if record.kind == AssetKind::Media { groups.entry(record.sha256.as_str()).or_default().push(path); }
    }
    groups.into_values().filter(|paths| paths.len() > 1).flatten().cloned().collect()
}

fn suffix(filename: &str) -> Option<&str> {
    let stem = filename.rsplit_once('.').map_or(filename, |(stem, _)| stem);
    stem.rsplit_once("--").map(|(_, suffix)| suffix)
}
fn any_hex(text: &str, length: usize) -> bool { text.len() == length && text.bytes().all(|b| b.is_ascii_hexdigit()) }
fn version(text: &str) -> bool { any_hex(text, 16) || (text.len() == 16 && text.starts_with('m') && any_hex(&text[1..], 15)) }
/// Whether a file name follows any Chilpa naming: `--{content}`, `--m{metadata}` or the older
/// `--{library id}-{version}`.
pub fn chilpa_named(filename: &str) -> bool {
    suffix(filename).is_some_and(|suffix| version(suffix) || suffix.split_once('-').is_some_and(|(id, rest)| any_hex(id, 16) && version(rest)))
}
/// The first 16 digits of the content's SHA-256 a Chilpa name carries, when it carries them.
pub(crate) fn named_digest(filename: &str) -> Option<String> {
    let suffix = suffix(filename)?;
    let content = match suffix.split_once('-') { Some((id, rest)) if any_hex(id, 16) => rest, Some(_) => return None, None => suffix };
    any_hex(content, 16).then(|| content.to_ascii_lowercase())
}
/// A picture a player already finds in an album folder by its name.
pub fn folder_picture(filename: &str) -> bool {
    matches!(filename.to_ascii_lowercase().as_str(), "cover.jpg" | "cover.jpeg" | "cover.png" | "folder.jpg" | "folder.jpeg" | "folder.png")
}
/// A planned registry is sized with every digest still to be computed at its full length.
pub(crate) fn check_budget(registry: &Registry) -> Result<()> {
    let mut sized = registry.clone();
    for record in sized.files.values_mut().filter(|record| record.sha256.is_empty()) { record.sha256 = "0".repeat(64); }
    if sized.files.len() > MAX_ASSETS || encode(&sized).is_err() { return Err(invalid("the sync registry would exceed 50,000 files or 16 MiB")); }
    Ok(())
}
/// Reads the registry and refuses one another Chilpa changed since `revision`. A damaged or newer
/// registry fails the read, so this is also the read that must precede every `write`.
pub(crate) fn expect_revision(transport: &mut dyn Transport, revision: u64, cancel: &Cancellation) -> Result<()> {
    if read(transport, cancel)?.map_or(0, |registry| registry.revision) != revision {
        return Err(conflict("another Chilpa changed this storage after the review"));
    }
    Ok(())
}
/// Writes a finished sync's registry over the one its review read, and only over that one.
pub(crate) fn commit(transport: &mut dyn Transport, base: u64, mut next: Registry, instance: &Instance, cancel: &Cancellation) -> Result<()> {
    expect_revision(transport, base, cancel)?;
    next.revision = base + 1;
    next.instances.insert(instance.id.clone(), instance.name.clone());
    let used: BTreeSet<&str> = next.files.values().flat_map(|record| record.claims.iter().map(String::as_str).chain(std::iter::once(record.origin.as_str()))).collect();
    next.instances.retain(|id, _| *id == instance.id || used.contains(id.as_str()));
    if next.instances.len() > MAX_INSTANCES { return Err(invalid("more than 64 Chilpa computers share this storage")); }
    write(transport, &next, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::memory::Memory;

    pub(crate) fn path(text: &str) -> RelativePath { RelativePath::new(text).unwrap() }
    pub(crate) fn record(sha: char, size: u64, claims: &[&str]) -> Record {
        Record { kind: AssetKind::Media, sha256: sha.to_string().repeat(64), size, title: "T".into(), artist: "A".into(), album: "B".into(),
            origin: "a".repeat(32), claims: claims.iter().map(|claim| claim.repeat(32)).collect(), added: 1 }
    }
    fn sample() -> Registry {
        let mut registry = Registry { revision: 3, ..Registry::default() };
        registry.instances.insert("a".repeat(32), "desk".into());
        registry.files.insert(path("Music/A/B/01 - T--aaaaaaaaaaaaaaaa.flac"), record('b', 5, &["a"]));
        registry
    }

    #[test]
    fn the_registry_round_trips_in_its_documented_shape() {
        let bytes = encode(&sample()).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!((json["version"].as_u64(), json["revision"].as_u64()), (Some(1), Some(3)));
        let file = &json["files"]["Music/A/B/01 - T--aaaaaaaaaaaaaaaa.flac"];
        assert_eq!((file["kind"].as_str(), file["size"].as_u64()), (Some("media"), Some(5)));
        assert_eq!(file["claims"][0], "a".repeat(32));
        assert_eq!(parse(&bytes).unwrap(), sample());
    }

    #[test]
    fn damaged_or_newer_registries_are_refused() {
        assert!(parse(br#"{"version":2,"files":{}}"#).is_err());
        assert!(parse(br#"{"version":1,"files":{"../x":{"kind":"media","sha256":"","size":1}}}"#).is_err());
        let mut digest: serde_json::Value = serde_json::from_slice(&encode(&sample()).unwrap()).unwrap();
        digest["files"]["Music/A/B/01 - T--aaaaaaaaaaaaaaaa.flac"]["sha256"] = "zz".into();
        assert!(parse(digest.to_string().as_bytes()).is_err());
        let mut metadata = sample();
        metadata.files.insert(path(".chilpa-sync/x"), record('c', 1, &[]));
        assert!(parse(&encode(&metadata).unwrap()).is_err());
    }

    #[test]
    fn a_write_replaces_the_registry_and_leaves_no_temporaries() {
        let mut storage = Memory::new("Chilpa");
        let cancel = Cancellation::default();
        assert!(read(&mut storage, &cancel).unwrap().is_none());
        write(&mut storage, &sample(), &cancel).unwrap();
        let second = Registry { revision: 4, ..sample() };
        write(&mut storage, &second, &cancel).unwrap();
        assert_eq!(read(&mut storage, &cancel).unwrap(), Some(second));
        let left: Vec<_> = storage.files.keys().filter(|key| key.starts_with("Chilpa/.chilpa-sync/")).cloned().collect();
        assert_eq!(left, ["Chilpa/.chilpa-sync/manifest.json"]);
    }

    #[test]
    fn every_interrupted_write_reads_as_one_whole_registry() {
        let cancel = Cancellation::default();
        let (old, new) = (sample(), Registry { revision: 4, ..sample() });
        let (old_bytes, new_bytes, partial) = (encode(&old).unwrap(), encode(&new).unwrap(), b"{\"vers".to_vec());
        // Each case is one crash point: which of current, next and previous exist.
        let cases = [
            (Some(&old_bytes), Some(&partial), None, Some(&old)),
            (None, Some(&new_bytes), Some(&old_bytes), Some(&new)),
            (Some(&new_bytes), None, Some(&old_bytes), Some(&new)),
            (None, Some(&partial), None, None),
        ];
        for (current, next, previous, expected) in cases {
            let mut storage = Memory::new("Chilpa");
            for (name, bytes) in [("manifest.json", current), ("manifest.next", next), ("manifest.prev", previous)] {
                if let Some(bytes) = bytes { storage.put(&format!("Chilpa/.chilpa-sync/{name}"), bytes); }
            }
            assert_eq!(read(&mut storage, &cancel).unwrap().as_ref(), expected);
            let mut later = Registry { revision: 9, ..sample() };
            later.instances.insert("b".repeat(32), "mini".into());
            write(&mut storage, &later, &cancel).unwrap();
            assert_eq!(read(&mut storage, &cancel).unwrap(), Some(later));
            assert_eq!(storage.files.keys().filter(|key| key.contains("manifest")).count(), 1);
        }
    }

    #[test]
    fn a_damaged_or_newer_registry_stays_byte_identical_when_the_caller_reads_first() {
        let cancel = Cancellation::default();
        let whole = encode(&sample()).unwrap();
        let newer = br#"{"version":2,"revision":7,"files":{}}"#.to_vec();
        let damaged = b"{\"vers".to_vec();
        // A newer current file, and no current with a damaged next beside a whole previous one.
        let cases: [Vec<(&str, &[u8])>; 2] = [
            vec![("manifest.json", &newer)],
            vec![("manifest.next", &damaged), ("manifest.prev", &whole)],
        ];
        for files in cases {
            let mut storage = Memory::new("Chilpa");
            for (name, bytes) in &files { storage.put(&format!("Chilpa/.chilpa-sync/{name}"), bytes); }
            let before = storage.files.clone();
            // The read-then-write path of the callers: a failed read aborts before any write.
            let outcome = read(&mut storage, &cancel).and_then(|_| write(&mut storage, &sample(), &cancel));
            assert!(outcome.is_err());
            assert_eq!(storage.files, before);
        }
    }

    fn me() -> Instance { Instance::new(&"a".repeat(32), "desk").unwrap() }
    fn paired(storage: &mut Memory, directory: &std::path::Path) -> crate::State {
        let mut state = crate::State::open(&directory.join("sync.db")).unwrap();
        crate::pair(&mut state, storage, "Card", &Cancellation::default()).unwrap();
        state
    }
    fn publish(state: &mut crate::State, storage: &mut Memory, at: &str, bytes: &[u8]) {
        storage.put(&format!("Chilpa/{at}"), bytes);
        let digest = crate::model::fingerprint(&mut &bytes[..], &Cancellation::default()).unwrap();
        state.published(&crate::state::Operation { path: path(at), previous: None, source: None, storage: false,
            desired: Some(crate::state::Managed { fingerprint: Some(digest), source_stamp: None, kind: AssetKind::Media, key: at.into(),
                title: "T".into(), artist: "A".into(), album: "B".into() }) }).unwrap();
    }

    #[test]
    fn the_first_review_registers_local_history_once_and_renames_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let mut storage = Memory::new("Chilpa");
        let mut state = paired(&mut storage, directory.path());
        publish(&mut state, &mut storage, "Music/A/B/01 - T--1111111111111111-2222222222222222.flac", b"audio");
        publish(&mut state, &mut storage, "Music/A/B/02 - Gone--3333333333333333-4444444444444444.flac", b"gone");
        storage.files.remove("Chilpa/Music/A/B/02 - Gone--3333333333333333-4444444444444444.flac");
        storage.put("Chilpa/Music/X/Y/stray.mp3", b"foreign");
        let cancel = Cancellation::default();
        let first = register(&state, &mut storage, &me(), &cancel).unwrap();
        assert!(storage.files.contains_key("Chilpa/.chilpa-sync/manifest.json"), "the first review writes the registry");
        assert_eq!(first.registry.files.keys().map(RelativePath::as_str).collect::<Vec<_>>(),
            ["Music/A/B/01 - T--1111111111111111-2222222222222222.flac"], "only what is there, by the name it has");
        let mine = first.registry.files.values().next().unwrap();
        assert_eq!((mine.origin.clone(), mine.claims.len()), ("a".repeat(32), 1));
        let stored = storage.files["Chilpa/.chilpa-sync/manifest.json"].clone();
        register(&state, &mut storage, &me(), &cancel).unwrap();
        // A rewrite raises the revision, so the same bytes mean it was not written again.
        assert_eq!(storage.files["Chilpa/.chilpa-sync/manifest.json"], stored, "an unchanged registry is not rewritten");
        assert!(storage.files.contains_key("Chilpa/Music/X/Y/stray.mp3"), "registering never touches music");
    }

    /// Lists like a player over USB: reaching a folder lists its parent, and a review keeps every
    /// listing, so inside one each folder is listed once. Counts listings by folder.
    struct Usb { storage: Memory, kept: Option<BTreeSet<String>>, listings: BTreeMap<String, usize>, fail_at: Option<String>, cancel_at: Option<(String, Cancellation)> }
    impl Usb {
        fn listed(&mut self, folder: String) {
            if self.kept.as_mut().is_some_and(|kept| !kept.insert(folder.clone())) { return; }
            *self.listings.entry(folder).or_default() += 1;
        }
    }
    impl Transport for Usb {
        fn begin_review(&mut self) { self.kept = Some(BTreeSet::new()); }
        fn end_review(&mut self) { self.kept = None; }
        fn available_bytes(&mut self) -> Result<u64> { self.storage.available_bytes() }
        fn stat(&mut self, path: &RelativePath) -> Result<Option<crate::transport::Entry>> { self.storage.stat(path) }
        fn create_dir_all(&mut self, path: &RelativePath) -> Result<()> { self.storage.create_dir_all(path) }
        fn read(&mut self, path: &RelativePath, output: &mut dyn std::io::Write, cancel: &Cancellation) -> Result<()> { self.storage.read(path, output, cancel) }
        fn write_new(&mut self, path: &RelativePath, input: &mut (dyn std::io::Read + Send), size: u64, cancel: &Cancellation,
            progress: &mut (dyn FnMut(u64) + Send)) -> Result<()> { self.storage.write_new(path, input, size, cancel, progress) }
        fn rename_new(&mut self, from: &RelativePath, to: &RelativePath) -> Result<()> { self.storage.rename_new(from, to) }
        fn remove_file(&mut self, path: &RelativePath) -> Result<()> { self.storage.remove_file(path) }
        fn list(&mut self, folder: Option<&RelativePath>) -> Result<Vec<crate::transport::Listed>> {
            let name = folder.map_or_else(String::new, ToString::to_string);
            if let Some(folder) = folder { self.listed(folder.parent().map_or_else(String::new, |parent| parent.to_string())); }
            self.listed(name.clone());
            if self.fail_at.as_ref() == Some(&name) { return Err(crate::Error::Transport { problem: crate::TransportProblem::Timeout, detail: "listing".into() }); }
            if let Some((_, cancel)) = self.cancel_at.as_ref().filter(|(at, _)| *at == name) { cancel.cancel(); }
            self.storage.list(folder)
        }
    }

    #[test]
    fn a_review_lists_each_folder_of_the_sync_folder_once_and_ends_on_every_way_out() {
        let directory = tempfile::tempdir().unwrap();
        let mut storage = Memory::new("Chilpa");
        let state = paired(&mut storage, directory.path());
        for artist in 0..100 { storage.put(&format!("Chilpa/Music/Artist {artist}/Album/01 - a.flac"), b"a"); }
        let mut usb = Usb { storage, kept: None, listings: BTreeMap::new(), fail_at: None, cancel_at: None };
        let registered = register(&state, &mut usb, &me(), &Cancellation::default()).unwrap();
        assert_eq!((registered.walk.files.len(), registered.walk.folders.len()), (100, 201));
        assert!(usb.kept.is_none(), "the review ended");
        assert_eq!(usb.listings.len(), 202, "the top, Music, 100 artists and 100 albums");
        let again: Vec<_> = usb.listings.iter().filter(|(_, count)| **count > 1).collect();
        assert!(again.is_empty(), "listed more than once: {again:?}");
        usb.fail_at = Some("Music/Artist 7".into());
        assert!(register(&state, &mut usb, &me(), &Cancellation::default()).is_err());
        assert!(usb.kept.is_none(), "a failed listing ends the review");
        let cancel = Cancellation::default();
        (usb.fail_at, usb.cancel_at) = (None, Some(("Music/Artist 7".into(), cancel.clone())));
        assert!(matches!(register(&state, &mut usb, &me(), &cancel), Err(crate::Error::Cancelled)));
        assert!(usb.kept.is_none(), "a cancelled review ends");
    }

    #[test]
    fn a_foreign_file_with_a_refused_name_does_not_stop_the_review() {
        let directory = tempfile::tempdir().unwrap();
        let mut storage = Memory::new("Chilpa");
        let mut state = paired(&mut storage, directory.path());
        publish(&mut state, &mut storage, "Music/A/B/01 - T--1111111111111111-2222222222222222.flac", b"audio");
        storage.put("Chilpa/Music/X/what?.mp3", b"foreign");
        storage.put("Chilpa/Music/X/trailing.", b"foreign");
        storage.put(&format!("Chilpa/Music/X/{}.flac", "\u{9898}".repeat(100)), b"foreign");
        let registered = register(&state, &mut storage, &me(), &Cancellation::default()).unwrap();
        assert_eq!(registered.registry.files.len(), 1);
    }

    #[test]
    fn a_walk_cut_by_its_budget_still_refuses_the_review() {
        let directory = tempfile::tempdir().unwrap();
        let mut storage = Memory::new("Chilpa");
        let state = paired(&mut storage, directory.path());
        for index in 0..=MAX_ASSETS { storage.files.insert(format!("Chilpa/f{index}"), Vec::new()); }
        assert!(register(&state, &mut storage, &me(), &Cancellation::default()).is_err());
    }

    #[test]
    fn a_title_over_the_registry_limit_is_clipped_on_a_character_boundary() {
        let directory = tempfile::tempdir().unwrap();
        let mut storage = Memory::new("Chilpa");
        let mut state = paired(&mut storage, directory.path());
        let at = "Music/A/B/01 - T--1111111111111111-2222222222222222.flac";
        storage.put(&format!("Chilpa/{at}"), b"audio");
        let digest = crate::model::fingerprint(&mut &b"audio"[..], &Cancellation::default()).unwrap();
        let long = "\u{9898}".repeat(1667);
        assert!(long.len() > 5000);
        state.published(&crate::state::Operation { path: path(at), previous: None, source: None, storage: false,
            desired: Some(crate::state::Managed { fingerprint: Some(digest), source_stamp: None, kind: AssetKind::Media, key: at.into(),
                title: long.clone(), artist: long.clone(), album: long }) }).unwrap();
        let cancel = Cancellation::default();
        register(&state, &mut storage, &me(), &cancel).unwrap();
        let stored = read(&mut storage, &cancel).unwrap().unwrap();
        let record = &stored.files[&path(at)];
        for text in [&record.title, &record.artist, &record.album] {
            assert!(text.len() <= 4096 && text.len() > 4090 && text.chars().all(|c| c == '\u{9898}'));
        }
        assert!(register(&state, &mut storage, &me(), &cancel).is_ok(), "the next review reads it back");
    }

    #[test]
    fn another_computer_keeps_its_claims_and_this_one_follows_its_history() {
        let mut registry = Registry::default();
        registry.files.insert(path("Music/a.flac"), record('b', 5, &["b"]));
        registry.files.insert(path("Music/gone.flac"), record('c', 4, &["a", "b"]));
        registry.files.insert(path("Music/mine.flac"), record('d', 3, &["a"]));
        let present = BTreeMap::from([(path("Music/a.flac"), 5), (path("Music/mine.flac"), 3)]);
        let merged = merge(registry, &BTreeMap::new(), &present, &me(), 7);
        assert_eq!(merged.files.len(), 2, "absent files leave the registry");
        assert_eq!(merged.files[&path("Music/a.flac")].claims, BTreeSet::from(["b".repeat(32)]));
        assert!(merged.files[&path("Music/mine.flac")].claims.is_empty(), "a claim this computer's history lacks is dropped");
        assert_eq!(merged.instances.get(&"a".repeat(32)).map(String::as_str), Some("desk"));
    }

    #[test]
    fn records_and_history_follow_the_one_listed_file_that_differs_only_in_case() {
        let row = |size: u64| crate::state::Managed { fingerprint: Some(crate::Fingerprint { size, sha256: "d".repeat(64) }), source_stamp: None,
            kind: AssetKind::Media, key: "k".into(), title: "T".into(), artist: "A".into(), album: "B".into() };
        let mut registry = Registry::default();
        registry.files.insert(path("Music/THE BEATLES/a.flac"), record('b', 5, &["b"]));
        registry.files.insert(path("Music/a/X.FLAC"), record('c', 2, &["b"]));
        let known = BTreeMap::from([(path("Music/the beatles/MINE.flac"), row(3)), (path("Music/A/X.flac"), row(2))]);
        // Two listed files share `music/a/x.flac` without case: neither is taken for the other.
        let present = BTreeMap::from([(path("Music/The Beatles/a.flac"), 5), (path("Music/The Beatles/mine.flac"), 3),
            (path("Music/A/x.flac"), 2), (path("Music/a/x.flac"), 2)]);
        let merged = merge(registry, &known, &present, &me(), 7);
        assert_eq!(merged.files.keys().map(RelativePath::as_str).collect::<Vec<_>>(), ["Music/The Beatles/a.flac", "Music/The Beatles/mine.flac"]);
        assert_eq!(merged.files[&path("Music/The Beatles/a.flac")].claims, BTreeSet::from(["b".repeat(32)]));
        assert_eq!(merged.files[&path("Music/The Beatles/mine.flac")].claims, BTreeSet::from(["a".repeat(32)]));
    }

    #[test]
    fn a_damaged_registry_aborts_the_review_and_stays_byte_identical() {
        let directory = tempfile::tempdir().unwrap();
        let mut storage = Memory::new("Chilpa");
        let state = paired(&mut storage, directory.path());
        storage.put("Chilpa/.chilpa-sync/manifest.json", b"{\"version\":2,\"files\":{}}");
        let before = storage.files.clone();
        assert!(register(&state, &mut storage, &me(), &Cancellation::default()).is_err());
        assert_eq!(storage.files, before);
    }

    #[test]
    fn chilpa_names_carry_their_content_prefix_when_they_have_one() {
        assert_eq!(named_digest("01 - Song--0123456789abcdef.flac").as_deref(), Some("0123456789abcdef"));
        assert_eq!(named_digest("01 - Song--fedcba9876543210-0123456789ABCDEF.flac").as_deref(), Some("0123456789abcdef"));
        assert_eq!(named_digest("01 - Song--fedcba9876543210-m123456789abcdef.flac"), None);
        assert!(chilpa_named("01 - Song--fedcba9876543210-m123456789abcdef.flac"));
        assert!(chilpa_named("01 - Song--m123456789abcdef.flac"));
        assert!(!chilpa_named("01 - Song.flac"));
        assert!(!chilpa_named("Live -- Encore.flac"));
    }

    #[test]
    fn every_computer_picks_the_same_copy_to_keep() {
        let mut registry = Registry::default();
        registry.files.insert(path("Music/z.flac"), Record { added: 1, ..record('e', 5, &["b"]) });
        registry.files.insert(path("Music/a.flac"), Record { added: 2, ..record('e', 5, &["a"]) });
        registry.files.insert(path("Music/m.flac"), Record { added: 0, ..record('e', 5, &[]) });
        registry.files.insert(path("Music/solo.flac"), record('f', 5, &["a"]));
        assert_eq!(keepers(&registry), BTreeMap::from([("e".repeat(64), path("Music/z.flac"))]));
        assert_eq!(holders(&registry, &keepers(&registry))["f".repeat(64).as_str()], path("Music/solo.flac"));
        assert!(non_keeper(&registry, &keepers(&registry), &path("Music/a.flac")));
        assert_eq!(duplicate_paths(&registry).len(), 3);
    }

    #[test]
    fn an_instance_needs_a_32_digit_id_and_a_name() {
        assert_eq!(Instance::new(&"A".repeat(32), " desk\n").unwrap(), Instance { id: "a".repeat(32), name: "desk".into() });
        assert!(Instance::new("short", "desk").is_err());
        assert!(Instance::new(&"a".repeat(32), "  ").is_err());
    }
}
