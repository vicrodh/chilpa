use crate::{conflict, invalid, Result, BUFFER_BYTES};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);
impl Cancellation {
    pub fn cancel(&self) { self.0.store(true, Ordering::Relaxed); }
    pub fn check(&self) -> Result<()> {
        if self.0.load(Ordering::Relaxed) { Err(crate::Error::Cancelled) } else { Ok(()) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub version: u32,
    pub id: String,
    pub name: String,
}
impl Target {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.version != 1 || self.id.len() != 32 || !self.id.bytes().all(|c| c.is_ascii_hexdigit())
            || self.name.len() > 256 { return Err(invalid("unsupported or damaged device identity")); }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingerprint { pub size: u64, pub sha256: String }
impl Fingerprint {
    /// A file known only by its size: Chilpa never wrote it and never read it.
    pub fn size_only(size: u64) -> Self { Self { size, sha256: String::new() } }
    pub fn is_size_only(&self) -> bool { self.sha256.is_empty() }
}

// I reserve the largest compact Fingerprint replacing a deferred JSON null.
// A validated digest has exactly 64 hexadecimal bytes, none requiring escaping.
pub(crate) const MAX_DIGEST_JSON_GROWTH: usize =
    br#"{"size":18446744073709551615,"sha256":""}"#.len() + 64 - b"null".len();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssetKind { Media, Playlist, Cover }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub id: String,
    pub source: PathBuf,
    pub artist: String,
    pub album: String,
    pub title: String,
    pub track_number: u32,
    /// Where the sleeve puts it, "A1", on a record numbered by side, whose
    /// `track_number` is only its order (side times a hundred plus the place).
    #[serde(default)]
    pub position: Option<String>,
}

impl Input {
    /// What its file name starts with: the sleeve's place when it has one,
    /// else the number in two digits.
    pub(crate) fn place(&self) -> String {
        match self.position.as_deref().map(str::trim).filter(|position| !position.is_empty()) {
            Some(position) => crate::component(position),
            None => format!("{:02}", self.track_number),
        }
    }
}
/// Bytes the caller makes for a source that is not a file of its own, such as one track of a
/// disc image. A review asks only for their length; the copy reads them as it goes.
pub trait Render: Send + Sync {
    /// How `input` goes to the storage, or None when its source is a file copied as it is.
    fn describe(&self, input: &Input) -> Option<std::io::Result<Rendition>>;
    /// The bytes `describe` measured, made again from its recipe.
    fn open(&self, recipe: &str) -> std::io::Result<Box<dyn Read + Send>>;
    /// How long a remote source turned out to be once it was brought here,
    /// which is what the copy goes by; `describe` had only its owner's word.
    fn arrived(&self, _recipe: &str) -> Option<u64> { None }
}
#[derive(Clone, Debug)]
pub struct Rendition {
    /// The file the bytes come from: a change to it is a change to them.
    /// Not read when the source is remote.
    pub file: PathBuf,
    /// For a source that is not on this computer yet, what names these bytes
    /// where they are: another version is copied again, the same one is not.
    pub version: Option<String>,
    pub length: u64,
    /// The extension the copy gets on the storage.
    pub extension: String,
    /// What `open` needs to make the same bytes; it is kept with the operation.
    pub recipe: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    /// I preserve both order and duplicate occurrences.
    pub tracks: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub completed_files: usize,
    pub total_files: usize,
    pub current_path: String,
    pub transferred_bytes: u64,
    pub verifying: bool,
    /// Bytes of the whole sync, done and to do. A copy read back counts twice.
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// I report completed units within the named review stage, never simulated transfer bytes.
#[derive(Clone, Debug)]
pub struct ReviewProgress {
    pub stage: &'static str,
    pub completed: usize,
    pub total: usize,
    pub current_path: String,
    pub selected_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Source {
    File(PathBuf),
    CheckedFile { path: PathBuf, stamp: crate::source::Stamp },
    Bytes(Vec<u8>),
    /// Bytes a `Render` makes from `file`, whose stamp is the one it had at review.
    Rendered { file: PathBuf, stamp: crate::source::Stamp, recipe: String },
    /// Bytes brought here between the review and the copy.
    Remote { recipe: String },
}
impl Source {
    pub fn check(&self) -> Result<()> {
        if let Self::CheckedFile { path, stamp } | Self::Rendered { file:path, stamp, .. } = self { stamp.check(path)?; }
        Ok(())
    }
    pub fn reader(&self, render: Option<&dyn Render>) -> Result<SourceReader<'_>> {
        let (input, guard): (Box<dyn Read + Send + '_>, _) = match self {
            Self::File(path) => (Box::new(std::fs::File::open(path)?), None),
            Self::CheckedFile { path, stamp } => {
                let file = std::fs::File::open(path)?;
                stamp.check_file(&file, path)?;
                (Box::new(file.try_clone()?), Some((file, path.as_path(), stamp)))
            },
            Self::Bytes(bytes) => (Box::new(bytes.as_slice()), None),
            Self::Rendered { file, stamp, recipe } => {
                let render = render.ok_or_else(|| conflict("this sync source has no renderer"))?;
                stamp.check(file)?;
                (render.open(recipe)?, None)
            },
            Self::Remote { recipe } => (render.ok_or_else(|| conflict("this sync source has no renderer"))?.open(recipe)?, None),
        };
        Ok(SourceReader { input, guard })
    }
}
pub(crate) struct SourceReader<'a> {
    input: Box<dyn Read + Send + 'a>,
    guard: Option<(std::fs::File, &'a std::path::Path, &'a crate::source::Stamp)>,
}
impl SourceReader<'_> {
    pub fn check(&self) -> Result<()> {
        if let Some((file, path, stamp)) = &self.guard { stamp.check_file(file, path)?; }
        Ok(())
    }
}
impl Read for SourceReader<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> { self.input.read(bytes) }
}

pub(crate) struct HashWriter { hash: Sha256, size: u64, cancel: Cancellation }
impl HashWriter {
    pub fn new(cancel: &Cancellation) -> Self { Self { hash: Sha256::new(), size: 0, cancel: cancel.clone() } }
    pub fn finish(self) -> Fingerprint { Fingerprint { size: self.size, sha256: format!("{:x}", self.hash.finalize()) } }
}
impl Write for HashWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.cancel.check().map_err(std::io::Error::other)?;
        self.hash.update(bytes);
        self.size += bytes.len() as u64;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}
pub(crate) fn fingerprint(reader: &mut dyn Read, cancel: &Cancellation) -> Result<Fingerprint> {
    let mut writer = HashWriter::new(cancel);
    let mut buffer = vec![0; BUFFER_BYTES];
    loop {
        cancel.check()?;
        let n = reader.read(&mut buffer)?;
        if n == 0 { break; }
        writer.write_all(&buffer[..n])?;
    }
    Ok(writer.finish())
}
pub(crate) fn hash_text(text: &str) -> String { format!("{:x}", Sha256::digest(text.as_bytes())) }
