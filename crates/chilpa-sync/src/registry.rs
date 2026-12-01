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
            || [&record.title, &record.artist, &record.album].iter().any(|text| text.len() > 4096) {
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

    #[test]
    fn an_instance_needs_a_32_digit_id_and_a_name() {
        assert_eq!(Instance::new(&"A".repeat(32), " desk\n").unwrap(), Instance { id: "a".repeat(32), name: "desk".into() });
        assert!(Instance::new("short", "desk").is_err());
        assert!(Instance::new(&"a".repeat(32), "  ").is_err());
    }
}
