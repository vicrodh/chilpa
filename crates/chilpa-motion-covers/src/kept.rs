//! The covers already converted, up to a size on disk.
use crate::strip::{self, Said, Strip};
use crate::{convert::convert, GoOn, MAX_FILE, MAX_SIDE, MAX_STRIP};
use sha2::{Digest, Sha256};
use std::fs::{File, Metadata};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SUFFIX: &str = ".strip";
const MAKING: &str = ".making-";
/// One being made that is older than this was left by a crash.
const LEFT: Duration = Duration::from_secs(3_600);

/// A folder of converted covers, of its own: what it does not know there is
/// left alone. It can be emptied at any time, and they are made again.
pub struct Kept {
    folder: PathBuf,
    cap: u64,
}

impl Kept {
    /// About `cap` bytes stay in `folder`: room is made for each before it is
    /// kept, and the ones being made at that moment do not count.
    pub fn new(folder: PathBuf, cap: u64) -> Self {
        Self { folder, cap }
    }

    /// `source` as squares of `side` pixels, converted if it was not yet.
    /// `None` when it does not move, cannot be read or `go_on` said no. The
    /// first time takes seconds: it has a thread of its own to run in.
    pub fn strip(&self, source: &Path, side: u32, go_on: GoOn) -> Option<Strip> {
        // Asked before opening: opening a pipe waits for somebody to write.
        let about = std::fs::metadata(source).ok()?;
        if !about.is_file() || about.len() > MAX_FILE || side == 0 {
            return None;
        }
        let side = side.min(MAX_SIDE);
        let place = self.folder.join(name(source, &about, side));
        if let Some(said) = strip::open(&place) {
            // The time says when it was last shown; the oldest go first.
            let _ = File::options().append(true).open(&place).and_then(|file| file.set_modified(SystemTime::now()));
            return shown(said);
        }
        let bytes = whole(source, &about, go_on)?;
        std::fs::create_dir_all(&self.folder).ok()?;
        let mut making = tempfile::Builder::new().prefix(MAKING).tempfile_in(&self.folder).ok()?;
        let mut out = BufWriter::new(making.as_file_mut());
        let made = convert(bytes, side, MAX_STRIP.min(self.cap), &mut out, go_on).ok()?;
        strip::finish(&mut out, made.as_ref()).ok()?;
        out.flush().ok()?;
        drop(out);
        if made.is_none() {
            // Only its end counts, which says that it was looked at.
            making = tempfile::Builder::new().prefix(MAKING).tempfile_in(&self.folder).ok()?;
            strip::finish(making.as_file_mut(), None).ok()?;
        }
        self.make_room(making.as_file().metadata().ok()?.len());
        // It is read from here on, and not looked for by its name again:
        // somebody may let it go meanwhile. Nor does it matter if it cannot
        // be put there, as when Windows has the same one open.
        let file = making.persist(&place).unwrap_or_else(|error| error.file.into_file());
        shown(strip::whole(file)?)
    }

    /// Bytes the converted covers take.
    pub fn size(&self) -> u64 {
        self.files().iter().map(|(_, about)| about.len()).sum()
    }

    /// Lets go of every converted cover.
    pub fn clear(&self) {
        for (path, _) in self.files() {
            let _ = std::fs::remove_file(path);
        }
    }

    fn files(&self) -> Vec<(PathBuf, Metadata)> {
        let Ok(entries) = std::fs::read_dir(&self.folder) else { return Vec::new() };
        entries
            .flatten()
            .filter(|entry| entry.file_name().to_str().is_some_and(|name| name.ends_with(SUFFIX) || name.starts_with(MAKING)))
            .filter_map(|entry| Some((entry.path(), entry.metadata().ok().filter(Metadata::is_file)?)))
            .collect()
    }

    /// Lets go of the ones shown longest ago until `coming` bytes more fit.
    fn make_room(&self, coming: u64) {
        let now = SystemTime::now();
        let time = |about: &Metadata| about.modified().unwrap_or(UNIX_EPOCH);
        let (making, mut done): (Vec<_>, Vec<_>) =
            self.files().into_iter().partition(|(path, _)| path.extension().is_none_or(|end| end != &SUFFIX[1..]));
        for (path, about) in making {
            if now.duration_since(time(&about)).is_ok_and(|age| age > LEFT) {
                let _ = std::fs::remove_file(path);
            }
        }
        done.sort_by_key(|(_, about)| time(about));
        let mut total = done.iter().map(|(_, about)| about.len()).sum::<u64>() + coming;
        for (path, about) in done {
            if total <= self.cap {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total -= about.len();
            }
        }
    }
}

fn shown(said: Said) -> Option<Strip> {
    match said {
        Said::Moves(strip) => Some(strip),
        Said::Still => None,
    }
}

/// A file that changed is another one, and so is another size of it.
fn name(source: &Path, about: &Metadata, side: u32) -> String {
    let changed = about.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_nanos());
    let mut hash = Sha256::new();
    hash.update(source.as_os_str().as_encoded_bytes());
    hash.update([0]);
    hash.update(about.len().to_le_bytes());
    hash.update(changed.to_le_bytes());
    hash.update(side.to_le_bytes());
    let mut name: String = hash.finalize().iter().take(16).map(|byte| format!("{byte:02x}")).collect();
    name.push_str(SUFFIX);
    name
}

/// All of `source`, or nothing if it is no longer the one asked about.
fn whole(source: &Path, about: &Metadata, go_on: GoOn) -> Option<Vec<u8>> {
    let mut file = File::open(source).ok()?;
    let mut bytes = Vec::new();
    while go_on() {
        let read = (&mut file).take(256 * 1024).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > about.len() {
            return None;
        }
        if read == 0 {
            let after = file.metadata().ok()?;
            let same = after.modified().ok() == about.modified().ok();
            return (same && bytes.len() as u64 == about.len()).then_some(bytes);
        }
    }
    None
}
