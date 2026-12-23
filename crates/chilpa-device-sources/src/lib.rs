//! Music a device sync copies that is not a file of this computer as it
//! stands: a track inside a disc image, a song of a server of mine, a
//! podcast episode, and the cover an album folder lacks.

mod container;
mod covers;
mod disc;
mod episode;
mod server;

pub use container::{container, extension};
pub use covers::{covers, Covers, Want};
pub use episode::{stage, Episode, Unstaged};
pub use server::{ask, clear, forget, refused, Answer, Lease, Origin, Stopped};

use chilpa_sync::{Input, Render, Rendition};
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// A song of a server: what names its bytes there and, once they are here,
/// where. `length` is what the server said at review; 0 when it did not.
struct Song {
    version: String,
    length: u64,
    extension: String,
    /// Whether the length is what its owner says today, not what a past sync copied.
    asked: bool,
    here: Option<Here>,
}
struct Here {
    path: PathBuf,
    length: u64,
    /// Keeps an offline copy from being removed while the sync reads it.
    _lease: Option<Lease>,
}

/// What the sync asks for the bytes of such music.
#[derive(Default)]
pub struct Sources {
    songs: Mutex<BTreeMap<String, Song>>,
}

impl Sources {
    fn songs(&self) -> MutexGuard<'_, BTreeMap<String, Song>> {
        self.songs.lock().unwrap_or_else(|error| error.into_inner())
    }
    /// A song the review can count on, by the id of its sync input.
    pub fn add(&self, id: &str, version: String, length: u64, extension: String, asked: bool) {
        self.songs().insert(id.to_owned(), Song { version, length, extension, asked, here: None });
    }
    /// Which of the songs a plan copies are known only from a past sync.
    pub fn unasked(&self, ids: &[&str]) -> std::collections::HashSet<String> {
        let songs = self.songs();
        ids.iter().filter(|id| songs.get(**id).is_some_and(|song| !song.asked)).map(|id| (*id).to_owned()).collect()
    }
}

impl Render for Sources {
    fn describe(&self, input: &Input) -> Option<io::Result<Rendition>> {
        if let Some(song) = self.songs().get(&input.id) {
            return Some(Ok(Rendition {
                file: PathBuf::new(),
                version: Some(song.version.clone()),
                length: song.length,
                extension: song.extension.clone(),
                recipe: input.id.clone(),
            }));
        }
        disc::describe(input)
    }
    fn open(&self, recipe: &str) -> io::Result<Box<dyn Read + Send>> {
        if let Some(song) = self.songs().get(recipe) {
            let here = song.here.as_ref().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            return Ok(Box::new(std::fs::File::open(&here.path)?));
        }
        disc::open_recipe(recipe)
    }
    fn arrived(&self, recipe: &str) -> Option<u64> {
        self.songs().get(recipe)?.here.as_ref().map(|here| here.length)
    }
}
