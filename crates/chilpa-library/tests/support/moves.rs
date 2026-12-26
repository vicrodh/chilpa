//! Storms of what people do to their music between two scans, and whose
//! track each file is after it.
//!
//! What is expected follows from what each change **means**: a song that is
//! renamed takes its track along, a file saved again keeps the track of its
//! path. Nothing here knows how the scan tells one from the other. A song is
//! told by its number, and lasts as many milliseconds.
//!
//! What means two things and is one on disk is not generated:
//!
//! - an unknown file where a single song was moved away from, and backups
//!   that rotate, the two limits in `scan::moved`;
//! - a file put over another that was in the library: a song renamed to the
//!   name of one just deleted, which is generated as that, or a backup
//!   restored over its original.

use super::{rename, wave};
use chilpa_library::scan::{self, ContainedTrack, Containers, NoContainers, ScanControl};
use chilpa_library::Library;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Stops the scan the `left`th time it asks what a file is: while it walks,
/// or at any file it looks at.
pub struct Stop<'a> {
    pub left: Cell<usize>,
    pub control: &'a ScanControl,
}

impl Containers for Stop<'_> {
    fn may_hold(&self, _: &Path) -> bool {
        match self.left.get() {
            0 => self.control.stop(),
            left => self.left.set(left - 1),
        }
        false
    }

    fn tracks(&self, _: &Path) -> Option<Vec<ContainedTrack>> {
        None
    }
}

struct Luck(u64);

impl Luck {
    fn new(seed: u64) -> Self {
        let mut luck = Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            luck.next(2);
        }
        luck
    }

    fn next(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[self.next(from.len())].clone())
    }
}

const LAST: usize = 5;
const FOLDERS: [&str; 2] = ["In", "z"];
const LOOSE: [&str; 4] = ["a.wav", "b.wav", "m.wav", "In/9.wav"];

#[derive(Clone, Copy)]
struct File {
    song: u32,
    track: usize,
}

struct Shelf {
    root: PathBuf,
    /// Out of the library: where a file waits while two others are swapped,
    /// and where the deleted ones go.
    outside: PathBuf,
    files: BTreeMap<String, File>,
    /// The tracks of deleted files, by the path they keep until another
    /// track has it.
    missing: BTreeMap<String, usize>,
    /// Deleted files that can be brought back.
    trash: Vec<(String, File)>,
    /// Paths renamed from or to since the last whole scan. Any number of
    /// renames one after another is still each song's own.
    renamed: BTreeSet<String>,
    /// Paths changed in any other way since then.
    changed: BTreeSet<String>,
    /// The originals saved over a backup since then, with the backup.
    saved: Vec<(String, String)>,
    songs: u32,
    tracks: usize,
    /// The last thing done to each path since then.
    why: BTreeMap<String, &'static str>,
    log: Vec<String>,
}

impl Shelf {
    fn new(dir: &Path) -> Self {
        let mut shelf = Self {
            root: dir.join("music"), outside: dir.join("outside"), files: BTreeMap::new(), missing: BTreeMap::new(), trash: Vec::new(),
            renamed: BTreeSet::new(), changed: BTreeSet::new(), saved: Vec::new(), songs: 20, tracks: 0, why: BTreeMap::new(), log: Vec::new(),
        };
        // Neither folder is ever empty, which would be a share that is away.
        for path in ["In/keep.wav", "keep.wav", "In/1.wav", "In/2.wav", "In/3.wav", "z/1.wav", "z/2.wav", "a.wav"] {
            shelf.write(path, "new");
        }
        shelf
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    fn did(&mut self, path: &str, why: &'static str) {
        self.why.insert(path.into(), why);
        self.log.push(format!("{why}: {path}{}", self.files.get(path).map_or(String::new(), |file| format!(", song {}", file.song))));
    }

    fn untouched(&self, path: &str) -> bool {
        !self.renamed.contains(path) && !self.changed.contains(path)
    }

    /// The songs nothing was done to since the last whole scan.
    fn still(&self) -> Vec<String> {
        self.files.keys().filter(|path| self.untouched(path) && !path.contains("keep")).cloned().collect()
    }

    /// Another song at a path, which keeps the track it has: its file was
    /// saved again, or replaced.
    fn write(&mut self, path: &str, why: &'static str) {
        self.songs += 1;
        wave(&self.at(path), self.songs);
        self.settle(path, self.songs, why);
    }

    fn settle(&mut self, path: &str, song: u32, why: &'static str) {
        let had = self.files.get(path).map(|file| file.track).or_else(|| self.missing.remove(path));
        let track = had.unwrap_or_else(|| { self.tracks += 1; self.tracks });
        self.files.insert(path.into(), File { song, track });
        self.changed.insert(path.into());
        self.did(path, why);
    }

    /// Songs that take each other's names, or free ones, all at once.
    fn rename(&mut self, moves: &[(String, String)], why: &'static str) {
        let songs: Vec<File> = moves.iter().enumerate().map(|(n, (from, _))| {
            rename(&self.at(from), &self.outside.join(n.to_string()));
            self.files.remove(from).unwrap()
        }).collect();
        for (n, ((from, to), song)) in moves.iter().zip(songs).enumerate() {
            rename(&self.outside.join(n.to_string()), &self.at(to));
            assert!(self.files.insert(to.clone(), song).is_none(), "nothing is put over {to}");
            self.renamed.extend([from.clone(), to.clone()]);
            self.did(to, why);
        }
    }

    fn delete(&mut self, path: &str) {
        let kept = self.outside.join(format!("song {}", self.files[path].song));
        rename(&self.at(path), &kept);
        let file = self.files.remove(path).unwrap();
        self.missing.insert(path.into(), file.track);
        self.trash.push((path.into(), file));
        self.did(path, "deleted");
    }

    /// The numbered songs of a folder from one on, none of them touched, and
    /// the free number after them.
    fn run(&self, folder: &str, from: usize) -> Option<Vec<String>> {
        let mut run = Vec::new();
        for n in from..=LAST + 1 {
            let path = format!("{folder}/{n}.wav");
            if !self.untouched(&path) {
                return None;
            }
            run.push(path);
            if !self.files.contains_key(&run[run.len() - 1]) {
                return Some(run);
            }
        }
        None
    }

    fn change(&mut self, luck: &mut Luck) {
        let still = self.still();
        // Songs that may be renamed: again, too.
        let songs: Vec<String> = self.files.keys().filter(|path| !self.changed.contains(*path) && !path.contains("keep")).cloned().collect();
        let free: Vec<String> = FOLDERS.iter().flat_map(|folder| (1..=LAST).map(move |n| format!("{folder}/{n}.wav")))
            .chain(LOOSE.map(String::from)).filter(|path| !self.files.contains_key(path) && !self.changed.contains(path)).collect();
        let folder = FOLDERS[luck.next(2)];
        match luck.next(13) {
            0 | 1 => if let (Some(from), Some(to)) = (luck.pick(&songs), luck.pick(&free)) {
                self.rename(&[(from, to)], "renamed");
            },
            2 | 3 => if let (Some(one), Some(other)) = (luck.pick(&songs), luck.pick(&songs)) {
                if one != other {
                    self.rename(&[(one.clone(), other.clone()), (other, one)], "swapped");
                }
            },
            // Room is made for a new one. A single song moved on for it is
            // the first of the limits.
            4 | 5 => if let Some(run) = self.run(folder, 1 + luck.next(2)).filter(|run| run.len() > 2) {
                let moves: Vec<(String, String)> = run.windows(2).map(|pair| (pair[0].clone(), pair[1].clone())).collect();
                self.rename(&moves, "renumbered up");
                self.write(&run[0], "new, before the renumbered");
                self.changed.extend(run);
            },
            // One is deleted and the gap closed, and sometimes one is added.
            6 => if let Some(run) = self.run(folder, 1 + luck.next(2)).filter(|run| run.len() > 2) {
                self.delete(&run[0]);
                let songs = &run[..run.len() - 1];
                let moves: Vec<(String, String)> = songs.windows(2).map(|pair| (pair[1].clone(), pair[0].clone())).collect();
                self.rename(&moves, "renumbered down");
                if moves.len() > 1 && luck.next(2) == 0 {
                    self.write(&songs[songs.len() - 1], "new, after the renumbered");
                }
                self.changed.extend(run);
            },
            // Saved over a backup, the same one again or a first time.
            7 | 8 => {
                let again = if luck.next(2) == 0 { luck.pick(&self.saved) } else { None };
                let pair = again.or_else(|| {
                    let song = luck.pick(&still).filter(|song| !song.ends_with("bak.wav"))?;
                    let name = ["0-bak.wav", "9-bak.wav"][luck.next(2)];
                    let backup = song.rsplit_once('/').map_or(name.to_string(), |(folder, _)| format!("{folder}/{name}"));
                    self.untouched(&backup).then_some((song, backup))
                });
                let Some((song, backup)) = pair else { return };
                if self.files.contains_key(&backup) && luck.next(3) == 0 {
                    std::fs::remove_file(self.at(&backup)).unwrap();
                }
                let old = self.files[&song].song;
                match luck.next(3) {
                    0 => rename(&self.at(&song), &self.at(&backup)),
                    1 => {
                        let _ = std::fs::remove_file(self.at(&backup));
                        std::fs::hard_link(self.at(&song), self.at(&backup)).unwrap();
                        std::fs::remove_file(self.at(&song)).unwrap();
                    }
                    _ => { std::fs::copy(self.at(&song), self.at(&backup)).unwrap(); }
                }
                self.settle(&backup, old, "a backup");
                self.write(&song, "saved with a backup");
                self.saved.push((song, backup));
            }
            9 => if let Some(song) = luck.pick(&still) {
                match luck.next(3) {
                    0 => self.write(&song, "saved in place"),
                    1 => {
                        self.songs += 1;
                        let new = self.outside.join("new.wav");
                        wave(&new, self.songs);
                        rename(&new, &self.at(&song));
                        self.settle(&song, self.songs, "saved by a rename");
                    }
                    _ => {
                        std::fs::remove_file(self.at(&song)).unwrap();
                        self.write(&song, "replaced");
                    }
                }
            },
            10 => if let Some(song) = luck.pick(&still) {
                self.delete(&song);
                // Another may be given its name.
                self.renamed.insert(song);
            },
            11 => if let Some((path, file)) = luck.pick(&self.trash) {
                if self.missing.get(&path) == Some(&file.track) && !self.files.contains_key(&path) && !self.changed.contains(&path) {
                    rename(&self.outside.join(format!("song {}", file.song)), &self.at(&path));
                    self.missing.remove(&path);
                    self.files.insert(path.clone(), file);
                    self.trash.retain(|(_, other)| other.song != file.song);
                    self.changed.insert(path.clone());
                    self.did(&path, "brought back");
                }
            },
            _ => if let Some(path) = luck.pick(&free).filter(|path| self.untouched(path)) {
                self.write(&path, "new");
            },
        }
    }

    /// Everything was scanned. A path is one track's.
    fn scanned(&mut self) {
        self.missing.retain(|path, _| !self.files.contains_key(path));
        self.renamed.clear();
        self.changed.clear();
        self.saved.clear();
        self.why.clear();
    }
}

/// A few rounds of changes, each scanned, and every track held to what was
/// meant. The error starts with what had been done to the file that is wrong.
pub fn storm(seed: u64, nested: bool, stopped: bool) -> Result<(), String> {
    let mut luck = Luck::new(seed);
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::in_memory().unwrap();
    let mut shelf = Shelf::new(dir.path());
    let mut ids: BTreeMap<usize, i64> = BTreeMap::new();
    for round in 0..5 {
        for _ in 0..if round == 0 { 0 } else { 1 + luck.next(5) } {
            shelf.change(&mut luck);
        }
        let mut order = if nested { vec!["", "In"] } else { vec![""] };
        if luck.next(2) == 0 {
            order.reverse();
        }
        let folder = |under: &str| -> PathBuf { shelf.root.join(under).components().collect() };
        if stopped {
            let control = ScanControl::default();
            let stop = Stop { left: Cell::new(luck.next(4 * shelf.files.len())), control: &control };
            let at = stop.left.get();
            scan::scan_controlled(&lib, &folder(order[0]), None, &|_| {}, &stop, &control, &|| {}).map_err(|e| e.to_string())?;
            shelf.log.push(format!("a scan of {:?} stopped at {at}", order[0]));
            // More is done before the next one, to other files or to the
            // same backups.
            let renamed = std::mem::take(&mut shelf.renamed);
            shelf.changed.extend(renamed);
            for _ in 0..luck.next(3) {
                shelf.change(&mut luck);
            }
        }
        shelf.log.push(format!("scan of {order:?}"));
        let folder = |under: &str| -> PathBuf { shelf.root.join(under).components().collect() };
        let scan = |under: &str| scan::scan_root_with(&lib, &folder(under), None, &|_| {}, &NoContainers).map_err(|e| format!("refused: {e}"));
        for under in &order {
            scan(under)?;
        }
        let missing: BTreeMap<String, usize> = shelf.missing.iter()
            .filter(|(path, _)| !shelf.files.contains_key(*path)).map(|(path, track)| (path.clone(), *track)).collect();
        let told = |(path, wrong): (String, String)| {
            format!("{}: round {round}, {wrong}\n  {}", shelf.why.get(&path).unwrap_or(&"left alone"), shelf.log.join("\n  "))
        };
        agree(&lib, &shelf, &missing, &mut ids).map_err(told)?;
        // Read again, the other way round, nothing is anybody else's.
        for under in order.iter().rev() {
            scan(under)?;
        }
        agree(&lib, &shelf, &missing, &mut ids).map_err(told)?;
        shelf.scanned();
    }
    Ok(())
}

/// The library has every track where it was meant to be. `ids` says which row
/// each of them is, from the first time it is seen.
fn agree(lib: &Library, shelf: &Shelf, missing: &BTreeMap<String, usize>, ids: &mut BTreeMap<usize, i64>) -> Result<(), (String, String)> {
    let wanted = shelf.files.iter().map(|(path, file)| (path, file.track, Some(file.song)))
        .chain(missing.iter().map(|(path, track)| (path, *track, None)));
    for (path, track, song) in wanted {
        let wrong = |what: String| (path.clone(), format!("{path} {what}"));
        let (id, present, lasts): (i64, bool, u32) = lib.connection()
            .query_row("SELECT id, present, duration_ms FROM tracks WHERE external_id = ?1", [shelf.at(path).display().to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(|e| wrong(format!("is no track: {e}")))?;
        if present != song.is_some() || song.is_some_and(|song| song != lasts) {
            return Err(wrong(format!("is listed {present} with song {lasts}, on disk {song:?}")));
        }
        if !ids.contains_key(&track) && ids.values().any(|known| *known == id) {
            return Err(wrong(format!("got the track {id} of another song")));
        }
        let known = *ids.entry(track).or_insert(id);
        if known != id {
            return Err(wrong(format!("is track {id} and should be {known}")));
        }
    }
    let count = |sql: &str| -> i64 { lib.connection().query_row(sql, [], |r| r.get(0)).unwrap() };
    let (listed, loose) = (count("SELECT count(*) FROM tracks WHERE present = 1"),
        count("SELECT count(*) FROM scanned_files f LEFT JOIN tracks t ON t.id = f.track_id WHERE t.id IS NULL OR f.path <> t.external_id"));
    if (listed, loose) != (shelf.files.len() as i64, 0) {
        return Err((String::new(), format!("{listed} listed of {} files, {loose} rows apart from their tracks", shelf.files.len())));
    }
    Ok(())
}
