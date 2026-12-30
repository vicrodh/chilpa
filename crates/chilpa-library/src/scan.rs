//! Scanning a folder into the library.
//!
//! Two rules that come from the QBZ audit:
//!
//! 1. **What did not change is not touched.** A file whose time and size are
//!    the same is neither reread nor has its row rewritten. In QBZ a rescan
//!    with no changes did three passes and rewrote every row.
//! 2. **A root that cannot be read deletes nothing.** If the folder is not
//!    there or cannot be opened, it is marked unreachable and we leave. In
//!    QBZ an unmounted mountpoint looked empty and pruned all its tracks.

use crate::store::Library;
use crate::scan_sidecar::{overlaid, Homes, Seen};
use crate::sidecar::Home;
use rusqlite::{params, OptionalExtension};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// What happened in a scan.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ScanReport {
    pub root: PathBuf,
    /// Audio files seen.
    pub seen: usize,
    /// The ones read because they are new or changed.
    pub read: usize,
    /// The ones skipped because nothing changed.
    pub unchanged: usize,
    /// The ones that are gone and were marked missing.
    pub missing: usize,
    /// Audio files found that could not be read: a link that points
    /// nowhere, a file that vanished between the listing and the read. And
    /// the ones the library refused to record, left as they were.
    pub unreadable: usize,
    /// Sidecars that are there and cannot be read. Their folders were
    /// scanned as if they had none.
    pub sidecars_unreadable: usize,
    /// True when the root could not be read; then nothing was touched.
    pub unreachable: bool,
    /// I stopped before reconciliation; completed batches remain available.
    pub interrupted: bool,
    /// Availability, paths or derived records changed without rereading tags.
    pub changed: bool,
}

/// A track that lives inside another file, with a path of its own and what
/// its container says about it.
pub struct ContainedTrack {
    pub path: String,
    pub info: chilpa_tags::FileInfo,
    /// What the tracks are encoded as ("flac", "wav"), when the container
    /// cuts them from a file that says so; a disc image says nothing here.
    pub codec: Option<String>,
}

/// Files that hold several tracks -- a disc image -- read by whoever knows
/// how.
///
/// The library does not know what is inside a SACD image and may not depend
/// on what does (ADR-001). The core, which assembles both, hands the reader
/// in.
pub trait Containers {
    /// Whether a file may hold tracks, by its name. Nothing is opened.
    fn may_hold(&self, path: &Path) -> bool;

    /// The tracks a file holds, or `None` when it holds none: a DVD image
    /// beside the music is neither an error nor audio.
    fn tracks(&self, path: &Path) -> Option<Vec<ContainedTrack>>;

    /// What a file holds, telling one that could not be read from one that
    /// holds no tracks: what the library had from the first is kept. By
    /// default, what `tracks` says, and nothing is unreadable.
    fn contents(&self, path: &Path) -> Contents {
        self.tracks(path).map_or(Contents::Nothing, Contents::Tracks)
    }

    /// A side file's change marker, folded into the container's scan stamp.
    fn evidence_stamp(&self, _: &Path) -> u64 { 0 }

    /// The audio files this container holds the tracks of: a CUE sheet
    /// holds the image it cuts. They are listed by the container's tracks
    /// and not as tracks of their own, and are scanned as before once the
    /// container is gone.
    ///
    /// `Some(list)` is the answer for this scan, an empty one included (a
    /// sheet of several files holds none). `None` is "could not tell this
    /// time", a sheet that does not read: what it held before stays held,
    /// so the whole file never shows next to tracks that are still there.
    /// Asked of every container of the walk before any file is read, so it
    /// must agree with `contents`: a container that holds a file yields
    /// tracks or says it could not. A disc image holds no other file.
    fn claims(&self, _: &Path) -> Option<Vec<PathBuf>> { Some(Vec::new()) }

    /// The file whose embedded cover stands for the container's tracks,
    /// when it is not the container itself.
    fn cover_from(&self, _: &Path) -> Option<PathBuf> { None }
}

/// What a file that may hold tracks was found to hold.
pub enum Contents {
    Tracks(Vec<ContainedTrack>),
    /// No tracks: it is not what the reader reads.
    Nothing,
    /// It could not be read this time, which says nothing about what it
    /// holds.
    Unreadable(std::io::Error),
}

/// Every file is one track.
pub struct NoContainers;

impl Containers for NoContainers {
    fn may_hold(&self, _: &Path) -> bool {
        false
    }

    fn tracks(&self, _: &Path) -> Option<Vec<ContainedTrack>> {
        None
    }
}

use crate::scan_walk::{walk, walk_controlled, Listing};

/// What a scan says while it runs. Each does nothing unless a watcher asks.
pub trait ScanWatch {
    /// The root answered and is about to be walked.
    fn walking(&self) {}
    /// How many audio files the walk has found so far, every few hundred.
    fn found(&self, _so_far: usize) {}
    /// The walk finished and `files` are about to be read.
    fn listed(&self, _files: usize) {}
    /// How many of them have been looked at, every 25.
    fn advanced(&self, _done: usize) {}
    /// What the scan of the first `done` files wrote is committed and can be
    /// shown. `written` is how many rows the root's scan has changed so far
    /// -- its availability, its records and, once reconciled, what is gone
    /// -- and stays at zero while everything is as it was, so a rescan that
    /// finds nothing asks no screen to read the library again.
    fn committed(&self, _done: usize, _written: u64) {}
    /// Reading ended and what is gone is being reconciled.
    fn finalizing(&self) {}
    /// A transaction of the scan was committed: after every container of the
    /// first phase and every batch of the second. The library is in a state
    /// a screen can show.
    fn transaction(&self) {}
}

/// The two callbacks `scan_controlled` takes, as a watcher.
struct Callbacks<'a> {
    progress: &'a dyn Fn(usize),
    finalizing: &'a dyn Fn(),
}

impl ScanWatch for Callbacks<'_> {
    fn advanced(&self, done: usize) { (self.progress)(done) }
    fn finalizing(&self) { (self.finalizing)() }
}

/// Scans a folder and its subfolders, leaving covers in `cache`.
pub fn scan_root_with_cache(
    lib: &Library,
    root: &Path,
    cache: Option<&Path>,
) -> rusqlite::Result<ScanReport> {
    scan_root_with(lib, root, cache, &|_| {}, &NoContainers)
}

/// Scans a folder and its subfolders.
pub fn scan_root(lib: &Library, root: &Path) -> rusqlite::Result<ScanReport> {
    scan_root_with(lib, root, None, &|_| {}, &NoContainers)
}

/// The root a library track `t` was scanned from, as SQL.
pub(crate) const ROOT_OF: &str = "(SELECT r.path FROM scanned_files sf JOIN roots r ON r.id=sf.root_id WHERE sf.track_id=t.id LIMIT 1)";

mod moved;
use moved::{mtime, Arrival, Stamp, Walked};
pub(crate) use moved::LEFT;
mod saved;
pub use saved::{assemble_saved, settle_saved};

/// Reconcile one already indexed file after an explicit metadata write. This
/// never imports an external file, prunes a root, or opens another media file.
/// The caller assembles releases once after the batch has reconciled its files.
pub fn reconcile_metadata_file(lib: &Library, id: i64, expected: &str, path: &Path) -> Result<(), String> {
    lib.prepare_metadata_reconcile().map_err(|error| error.to_string())?;
    let tx = lib.db.unchecked_transaction().map_err(|error| error.to_string())?;
    let (source, external, root): (i64,String,Option<String>) = tx.query_row(
        &format!("SELECT t.source_id,t.external_id,{ROOT_OF}
         FROM tracks t JOIN sources s ON s.id=t.source_id WHERE t.id=?1 AND s.provider='local'"), [id],
        |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).map_err(|error| error.to_string())?;
    if external != expected { return Err(chilpa_i18n::t("The library entry changed while metadata was being edited.")); }
    let (mut info, bitrate) = chilpa_tags::read_with_bitrate(path).map_err(|error| error.to_string())?;
    let home = Home::of(&path.to_string_lossy(),None);
    let sidecar = crate::sidecar::load(&home,&path.to_string_lossy()).map_err(|error| error.to_string())?;
    let presentation = sidecar.as_ref().and_then(|sidecar| chilpa_tags::edit::snapshot(path).ok().and_then(|snapshot|
        sidecar.presentation(&home.key(&path.to_string_lossy()),&snapshot)));
    if let Some(sidecar) = sidecar {
        sidecar.overlay(&mut info.tags,&home.key(&path.to_string_lossy()));
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let before = lib.naming_of(id).map_err(|error| error.to_string())?;
    save_track(lib,source,&external,Some(&info),&name,path,root.as_deref().map(Path::new),now,None)
        .map_err(|error| error.to_string())?;
    save_bitrate(lib,id,bitrate).map_err(|error| error.to_string())?;
    read_whole_file(lib,id).map_err(|error| error.to_string())?;
    // A credit it stopped naming apart is matched again, as a scan would.
    if before.left_by(&lib.naming_of(id).map_err(|error| error.to_string())?) {
        lib.match_credits().map_err(|error| error.to_string())?;
    }
    lib.set_file_presentation(id,presentation.as_ref()).map_err(|error| error.to_string())?;
    lib.metadata_release_changed(id).map_err(|error| error.to_string())?;
    crate::sort_keys::settle(&tx).map_err(|error| error.to_string())?;
    tx.commit().map_err(|error| error.to_string())
}

/// The same, reporting how many files it has looked at.
pub fn scan_root_reporting(
    lib: &Library,
    root: &Path,
    cache: Option<&Path>,
    on_progress: &dyn Fn(usize),
) -> rusqlite::Result<ScanReport> {
    scan_root_with(lib, root, cache, on_progress, &NoContainers)
}

/// The same, with files that hold several tracks read by `containers`.
pub fn scan_root_with(
    lib: &Library,
    root: &Path,
    cache: Option<&Path>,
    on_progress: &dyn Fn(usize),
    containers: &dyn Containers,
) -> rusqlite::Result<ScanReport> {
    scan_controlled(lib, root, cache, on_progress, containers, &ScanControl::default(), &|| {})
}

/// How many audio files live under a folder. It does not touch the database.
pub fn count_audio_files(root: &Path) -> usize {
    walk(root, &NoContainers).files.len()
}

/// The same, counting a file that may hold tracks as one.
pub fn count_files(root: &Path, containers: &dyn Containers) -> usize {
    walk(root, containers).files.len()
}

/// Walks the root and scans what it finds.
pub fn scan_controlled(
    lib: &Library,
    root: &Path,
    cache: Option<&Path>,
    on_progress: &dyn Fn(usize),
    containers: &dyn Containers,
    control: &ScanControl,
    on_finalizing: &dyn Fn(),
) -> rusqlite::Result<ScanReport> {
    scan_watched(lib, root, cache, containers, control, &Callbacks { progress: on_progress, finalizing: on_finalizing })
}

/// How many files go into the first batch. It is small so the first
/// records reach the screens about as soon as reading starts, instead of
/// after a full batch; `ScanWatch::committed` says when they have.
const FIRST_BATCH: usize = 25;

/// How many unchanged files a scan writes the new inode of. An editor that
/// saves a new file over the old one leaves a few, and they are put right at
/// once; a volume that numbers its files anew each time it is mounted would
/// have every one of them written in every scan, for nothing.
const RENUMBERED_PER_SCAN: usize = 2_000;

/// Walks the root and scans what it finds, telling `watch` as it goes.
/// When `control` stops it, nothing more is read and the scan reports
/// itself interrupted.
///
/// The root is asked whether it answers before the walk, and the walk is
/// read straight after it. A listing is never taken ahead and kept: one
/// taken while a share was away is empty, and read once the share was back
/// it took every track under it for deleted.
pub fn scan_watched(
    lib: &Library,
    root: &Path,
    cache: Option<&Path>,
    containers: &dyn Containers,
    control: &ScanControl,
    watch: &dyn ScanWatch,
) -> rusqlite::Result<ScanReport> {
    let mut report = ScanReport { root: root.to_path_buf(), ..ScanReport::default() };
    if control.stopped() { report.interrupted = true; return Ok(report); }
    let source = lib.source_id("local", "default")?;
    let root_id = lib.root_id(source, root)?;
    // The rows this root's scan changes that a screen shows: whether the
    // root can be reached, its records, and what reconciliation takes away.
    // A root found as it was changes none. The sidecars' bookkeeping is set
    // aside, and the root's scan date is written after the last notice.
    let unwritten = lib.db.total_changes();
    let aside = std::cell::Cell::new(0);
    let written = || lib.db.total_changes() - unwritten - aside.get();

    if !crate::store::reach::root_answers(lib, root_id, root)? {
        report.changed |= lib.set_root_reachable(root_id, false)?;
        report.unreachable = true;
        if report.changed { watch.committed(0, written()); }
        return Ok(report);
    }
    report.changed |= lib.set_root_reachable(root_id, true)?;
    let now = now_unix();
    watch.walking();
    let Listing { files, blocked, root_empty } = walk_controlled(root, containers, control, &|found| watch.found(found));
    if control.stopped() { report.interrupted = true; return Ok(report); }
    // The walk's own look at the root, under the rule `root_answers` keeps:
    // nothing at all in a root the library holds files from is a mount
    // point with nothing mounted. A share that dropped after that check and
    // is back for the one after reading would have this listing taken for
    // an emptied folder.
    if root_empty && crate::store::reach::root_holds_files(lib, root_id)? {
        if lib.set_root_reachable(root_id, false)? {
            report.changed = true;
            watch.committed(0, written());
        }
        report.unreachable = true;
        return Ok(report);
    }
    watch.listed(files.len());
    // The audio files a container holds the tracks of. They are not tracks
    // of their own while it is there, and what was recorded for them is taken
    // for gone with the files that are not found, the way a deleted file is;
    // taken out of the container's way, they come back as they were read.
    let claims = crate::scan_claims::resolve(lib, root, &files, &blocked, containers)?;
    // The tracks whose record was named by their folder this time.
    let mut from_place: Vec<i64> = Vec::new();

    // Committing once per file costs more than writing the file's row. Every
    // statement outside a transaction is its own commit, and a file takes
    // several -- look it up, write the track, write what was scanned, write
    // its genres.
    //
    // Measured on this machine, five thousand files into a library on disk:
    // a first scan went from 1.17 ms to 0.53 ms a file and a rescan that
    // found nothing changed from 221 us to 96 us. On a hundred thousand
    // tracks that is two minutes off the first scan and twelve seconds off
    // every one after it.
    //
    // Not one transaction for the whole scan, though. A batch is what keeps
    // the three things that matter true at once: the library fills in while
    // the scan runs instead of appearing at the end, the write-ahead log
    // stays a size instead of growing to hold everything, and a scan that
    // is interrupted loses at most a batch -- the files in it were never
    // recorded as scanned, so the next scan reads them again.
    const BATCH: usize = 200;
    // What could be read. Only these are present at the end: a path that is
    // listed but cannot be opened is not a track anybody can play.
    let mut readable: HashSet<String> = HashSet::with_capacity(files.len());
    // What is listed and could not be looked at.
    let mut unread = Unread::default();
    let mut homes = Homes::new();

    // Phase one: the containers, each in a transaction of its own that does
    // everything it changes -- what it holds, its tracks, the audio's own
    // track and whatever else was listed for that audio -- so that a scan
    // stopped anywhere leaves every audio file listed once at most.
    let mut owned: HashSet<String> = HashSet::new();
    let mut handled = 0usize;
    {
        let found = Found { lib, source, root_id, now, cache };
        for (container, held) in &claims.gone {
            if control.stopped() {
                report.interrupted = true;
                return Ok(report);
            }
            let tx = lib.write_transaction()?;
            report.changed |= hide_container(lib, container)?;
            report.changed |= set_claims(lib, container, &BTreeSet::new(), held)?;
            report.changed |= relist_freed(lib, source, &claims, held, &BTreeSet::new())?;
            tx.commit()?;
            watch.transaction();
            handled += 1;
        }
        for holder in &claims.holders {
            if control.stopped() {
                report.interrupted = true;
                return Ok(report);
            }
            let tx = lib.write_transaction()?;
            let said = holder.now.clone().unwrap_or_else(|| holder.remembered.clone());
            let lost = !said.is_empty() && said.iter().all(|file| owned.contains(file));
            let holds: BTreeSet<String> = if lost {
                // Another sheet cuts this audio: this one is set aside, as a
                // sidecar would be.
                report.changed |= hide_container(lib, &holder.key)?;
                BTreeSet::new()
            } else {
                let read = report.read;
                let cut = moved::one_file(lib, &holder.path, || found.container(&holder.path, containers, &mut report, &mut readable, &mut unread, &mut homes))?;
                if cut.is_none() {
                    // Refused: what it listed before stands, and it is read
                    // again by the next scan.
                    report.read = read;
                    report.unreadable += 1;
                    unread.back.insert(holder.key.clone());
                    homes.unfinished(&Home::of("", Some(&holder.key)));
                }
                match cut.unwrap_or(Cut::Unreadable) {
                    Cut::Listed | Cut::Unchanged => said,
                    // It cuts nothing now: its audio scans as it is.
                    Cut::Nothing => BTreeSet::new(),
                    // It could not be read this time, which says nothing of
                    // what it holds.
                    // Only what nothing else holds, and only while its tracks
                    // are listed.
                    Cut::Unreadable => {
                        if has_present_tracks(lib, &holder.key)? {
                            holder.remembered.iter().filter(|file| !owned.contains(*file)).cloned().collect()
                        } else {
                            BTreeSet::new()
                        }
                    }
                }
            };
            report.changed |= set_claims(lib, &holder.key, &holds, &holder.remembered)?;
            for file in &holds {
                owned.insert(file.clone());
                for audio in claims.walked_of(file) {
                    report.changed |= hide_track(lib, source, audio)?;
                }
                report.changed |= hide_rivals(lib, &holder.key, file)?;
            }
            report.changed |= relist_freed(lib, source, &claims, &holder.remembered, &holds)?;
            tx.commit()?;
            watch.transaction();
            handled += 1;
            // Said every 25, like the audio: one by one floods the channel.
            if handled % 25 == 0 {
                watch.advanced(handled);
                watch.committed(handled, written());
            }
        }
    }
    watch.advanced(handled);
    if handled > 0 {
        watch.committed(handled, written());
    }
    let claimed: HashSet<PathBuf> = claims.walked_paths(owned.iter());
    let walked = Walked { source, root, root_id, files: &files, blocked: &blocked };
    let mut renumbered = 0;
    // The files that wait for all the others (`moved`), by their place in the
    // listing. Those in doubt go first: an unknown one takes over what tells
    // them apart.
    let (mut doubted, mut held): (Vec<usize>, Vec<usize>) = Default::default();
    let mut counted = None;
    let mut tx = lib.write_transaction()?;
    for turn in 0.. {
        let waited = turn >= files.len();
        let at = if waited { doubted.iter().chain(&held).nth(turn - files.len()).copied() } else { Some(turn) };
        let Some(at) = at else { break };
        let file = &files[at];
        if control.stopped() {
            crate::store::composer_identity::settle(&lib.db)?;
            tx.commit()?;
            watch.transaction();
            report.interrupted = true;
            return Ok(report);
        }
        // A file that waits is not done, and leaves the count where it was.
        let done = turn - doubted.len() - held.len();
        if counted != Some(done) {
            counted = Some(done);
            // Reported every 25 files: one by one floods the channel without
            // the interface being able to draw any faster.
            if done % 25 == 0 {
                // Never behind what the first phase already said.
                watch.advanced(done.max(handled));
            }
            if done == FIRST_BATCH || (done > 0 && done % BATCH == 0) {
                // The composers follow what the batch read before it shows.
                crate::store::composer_identity::settle(&lib.db)?;
                tx.commit()?;
                watch.committed(done, written());
                watch.transaction();
                tx = lib.write_transaction()?;
            }
        }
        if containers.may_hold(file) {
            // Handled in the first phase.
            continue;
        }
        if claimed.contains(file) {
            // Held by a container: not a track of its own.
            continue;
        }
        if !waited {
            report.seen += 1;
        }
        let path = file.display().to_string();
        let meta = match std::fs::metadata(file) {
            Ok(meta) => meta,
            Err(error) => {
                // One that waited could be looked at the first time.
                readable.remove(&path);
                // A link that points nowhere, or a file gone since the
                // listing. It used to be skipped in silence and still counted
                // as seen: a folder with 20,298 links into a layout that no
                // longer existed reported 20,405 files and recorded 107.
                report.unreadable += 1;
                unread.note(file, &error);
                continue;
            }
        };
        readable.insert(path.clone());
        let now_at = Stamp::of(&meta);
        let Stamp { mtime, size, inode } = now_at;
        let home = Home::of(&path, None);
        let stale = homes.of(lib, &home, &path).stale;

        // Every statement of this loop is prepared once and kept: a
        // statement on `tracks` compiles its triggers as it is prepared,
        // which was 0.45 ms of the 1.4 ms an insert took, and the same
        // again for a no-op update on a rescan.
        let known: Option<(i64, i64, Option<i64>, Option<i64>)> = lib
            .db
            .prepare_cached("SELECT mtime, size, track_id, inode FROM scanned_files WHERE path = ?1")
            .and_then(|mut stmt| stmt.query_row(params![path], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional())?;

        // A path nobody has seen might not be a new file: it might be one
        // that moved. Every player that keys a track by its path loses the
        // play count, the rating and the analysis the moment somebody
        // reorganises their music, and the whole history is sitting right
        // there under the old name. Nor is a path whose file changed always
        // the same file written again: another one may have been moved over
        // it, or have swapped names with it.
        let arrived = known.as_ref().is_none_or(|(m, s, ..)| *m != mtime || *s != size);
        let left = known.as_ref().is_some_and(|(m, _, track, _)| *m == LEFT && track.is_none());
        let arrival = if arrived { walked.arrival(lib, &path, now_at, left)? } else { Arrival::Unknown };
        let waits = if matches!(arrival, Arrival::InDoubt) { &mut doubted } else { &mut held };
        let moved = if let Arrival::Moved(moved) = arrival { Some(moved) } else { None };
        if arrived && known.is_some() && moved.is_none() {
            if !waited {
                waits.push(at);
                continue;
            }
            if known.as_ref().is_some_and(|(.., track, _)| track.is_some_and(|id| unread.moving.contains(&id))) {
                // Its track went with a file the library refused, and is
                // still that file's: the next scan settles both.
                report.unreadable += 1;
                continue;
            }
        }

        if let (Some((m, s, track, was)), None) = (&known, &moved) {
            report.changed |= lib.db.prepare_cached(
                // A track taken out of the library stays out when its file is found.
                "UPDATE tracks SET present = 1, reachable = 1 WHERE id = ?1 AND (present <> 1 OR reachable <> 1)
                 AND NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = ?1)",
            )?.execute(params![track])? > 0;
            // A sidecar that changed makes its folder's files worth reading
            // again, though none of them did.
            // A track that came in without a record is read again, when its
            // folders can name one now; a loose file at the root cannot.
            let settled = has_album(lib, *track) || crate::from_path::from_path(file, Some(root)).album.is_none();
            if *m == mtime && *s == size && track.is_some() && !stale && evidence_read(lib, *track) && settled {
                // Same as last time: neither read nor rewritten. Only what
                // it will be told by when it moves is kept true, and no
                // screen shows that.
                if *was != inode && renumbered < RENUMBERED_PER_SCAN {
                    lib.db.prepare_cached("UPDATE scanned_files SET inode = ?2 WHERE path = ?1")?.execute(params![path, inode])?;
                    renumbered += 1;
                    aside.set(aside.get() + 1);
                }
                report.unchanged += 1;
                continue;
            }
        }

        let done = moved::one_file(lib, file, || {
            if let Some(moved) = &moved {
                walked.take_path(lib, moved, &path, now)?;
                return Ok(None);
            }
            let (track_id, guessed) = save_file(lib, source, file, root, now, cache, &home, homes.of(lib, &home, &path))?;
            lib.db.prepare_cached(
                "INSERT INTO scanned_files (root_id, path, mtime, size, inode, track_id, scanned_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(path) DO UPDATE SET
                    mtime = excluded.mtime, size = excluded.size, inode = excluded.inode,
                    track_id = excluded.track_id, scanned_at = excluded.scanned_at",
            )?.execute(params![root_id, path, mtime, size, inode, track_id, now])?;
            Ok(Some((track_id, guessed)))
        })?;
        match done {
            // It moved: neither read nor new.
            Some(None) => {
                report.unchanged += 1;
                report.changed = true;
            }
            Some(Some((track_id, guessed))) => {
                if guessed {
                    from_place.push(track_id);
                }
                report.read += 1;
            }
            // Refused: listed as it was, and tried again by the next scan.
            None => {
                report.unreadable += 1;
                homes.unfinished(&home);
                unread.moving.extend(moved.map(|moved| moved.track_id));
            }
        }
    }

    crate::store::composer_identity::settle(&lib.db)?;
    tx.commit()?;
    watch.transaction();
    watch.advanced(files.len());
    // The last batch, and the only one of a root under `FIRST_BATCH` files.
    watch.committed(files.len(), written());
    if control.stopped() { report.interrupted = true; return Ok(report); }
    // Asked again before anything is taken for gone: a share that went away
    // while it was read leaves the rest of its files unreadable, and an
    // unreadable file is reconciled as missing.
    if !crate::store::reach::root_answers(lib, root_id, root)? {
        if lib.set_root_reachable(root_id, false)? {
            report.changed = true;
            watch.committed(files.len(), written());
        }
        report.unreachable = true;
        return Ok(report);
    }
    watch.finalizing();

    // What was there and is not, or is there and cannot be read: marked
    // missing, never deleted.
    let sidecars = lib.db.total_changes();
    report.sidecars_unreadable = homes.record(lib, now)?;
    aside.set(aside.get() + lib.db.total_changes() - sidecars);
    let mut before_reconcile = lib.db.total_changes();
    unread.settle();
    let (missing, forgotten) = mark_missing(lib, root_id, &readable, &blocked, &unread)?;
    report.missing = missing;
    before_reconcile += forgotten;
    aside.set(aside.get() + forgotten);
    join_tagged_neighbours(lib, &from_place)?;
    lib.assemble_local_releases()?;
    // Once the parts are one record, its discs can be compared.
    own_disc_covers(lib, root, cache)?;
    // What came in can be the artist a joined credit was waiting for.
    lib.match_credits()?;
    // And the composers follow which files are here now and which records
    // they make: written only where that changed something.
    lib.rebuild_composers()?;
    if lib.db.total_changes() != before_reconcile {
        report.changed = true;
        // Shown now, not when every other root has been read too.
        watch.committed(files.len(), written());
    }
    lib.db
        .execute("UPDATE roots SET last_scan = ?2 WHERE id = ?1", params![root_id, now])?;
    // A scan is the only thing that changes the size of the library, so it is
    // the only moment the planner's statistics can go stale. See
    // `schema::update_statistics` for what they are worth. A rescan that
    // found nothing new changed nothing and pays nothing, which matters
    // because that is the scan that runs at every startup.
    if report.read > 0 || report.missing > 0 {
        crate::schema::update_statistics(&lib.db)?;
    }
    Ok(report)
}

/// What reading a container came to.
enum Cut {
    /// Its tracks were written.
    Listed,
    /// Its tracks are as they were.
    Unchanged,
    /// It holds no tracks.
    Nothing,
    /// It could not be read this time.
    Unreadable,
}

/// What a scan needs to record a track, carried together.
struct Found<'a> {
    lib: &'a Library,
    source: i64,
    root_id: i64,
    now: i64,
    cache: Option<&'a Path>,
}

impl Found<'_> {
    /// A file that holds tracks: each on its own row, keyed to the file.
    ///
    /// What was read from it last time is kept, unopened, when the file has
    /// not changed: reading a disc image's tables is a few sectors that cost
    /// about 0.4 s over a network share, and the rescan that finds nothing
    /// changed is the one that runs at every startup.
    fn container(
        &self,
        file: &Path,
        containers: &dyn Containers,
        report: &mut ScanReport,
        readable: &mut HashSet<String>,
        unread: &mut Unread,
        homes: &mut Homes,
    ) -> rusqlite::Result<Cut> {
        let lib = self.lib;
        let meta = match std::fs::metadata(file) {
            Ok(meta) => meta,
            Err(error) => {
                report.seen += 1;
                report.unreadable += 1;
                unread.note(file, &error);
                return Ok(Cut::Unreadable);
            }
        };
        let mtime = mtime(&meta);
        let size = (meta.len() as i64) ^ (containers.evidence_stamp(file) as i64);
        let container = file.display().to_string();
        let home = Home::of("", Some(&container));
        let stale = homes.of(lib, &home, &container).stale;

        let known: Vec<(String, i64, i64, Option<i64>)> = lib
            .db
            .prepare("SELECT path, mtime, size, track_id FROM scanned_files WHERE container = ?1")?
            .query_map(params![container], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if !stale && !known.is_empty() && known.iter().all(|(_, m, s, t)| *m == mtime && *s == size && t.is_some() && evidence_read(lib, *t)) {
            for (path, _, _, track) in &known {
                report.changed |= lib.db.execute("UPDATE tracks SET present = 1, reachable = 1 WHERE id = ?1 AND (present <> 1 OR reachable <> 1) AND NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = ?1)", params![track])? > 0;
                readable.insert(path.clone());
            }
            report.seen += known.len();
            report.unchanged += known.len();
            return Ok(Cut::Unchanged);
        }

        let tracks = match containers.contents(file) {
            Contents::Tracks(tracks) => tracks,
            Contents::Nothing => {
                // What was listed from it is not any more; the end of the
                // scan takes the rows for missing.
                report.changed |= hide_container(lib, &container)?;
                return Ok(Cut::Nothing);
            }
            Contents::Unreadable(error) => {
                report.seen += 1;
                report.unreadable += 1;
                unread.note(file, &error);
                return Ok(Cut::Unreadable);
            }
        };
        // What it listed before goes, and what it lists now comes back in the
        // same transaction: a track the sheet no longer has must not stay
        // listed beside the audio it was cut from.
        report.changed |= hide_container(lib, &container)?;
        let name = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let cover_file = containers.cover_from(file);
        for track in &tracks {
            report.seen += 1;
            let seen = homes.of(lib, &home, &container);
            // The names the holding file gives apart are its own, like its
            // title: a track inside it is named apart only by its sidecar.
            let mut info = track.info.clone();
            info.tags.artist_names.clear();
            let info = overlaid(Some(info), seen, &home.key(&track.path));
            let (track_id, _) = save_track(
                lib,
                self.source,
                &track.path,
                info.as_ref(),
                &name,
                cover_file.as_deref().unwrap_or(file),
                None,
                self.now,
                self.cache,
            )?;
            seen.cover_onto(lib, &home, track_id)?;
            if let Some(codec) = &track.codec {
                lib.db.prepare_cached("UPDATE tracks SET codec = ?2 WHERE id = ?1 AND codec IS NOT ?2")?.execute(params![track_id, codec])?;
            }
            // No inode: every track of a container shares the file's, and a
            // move is told by the inode, so they would be taken for each
            // other. A container that moves comes back as new tracks.
            lib.db.execute(
                "INSERT INTO scanned_files
                   (root_id, path, mtime, size, inode, track_id, scanned_at, container)
                 VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7)
                 ON CONFLICT(path) DO UPDATE SET
                    mtime = excluded.mtime, size = excluded.size,
                    track_id = excluded.track_id, scanned_at = excluded.scanned_at,
                    container = excluded.container",
                params![self.root_id, track.path, mtime, size, track_id, self.now, container],
            )?;
            readable.insert(track.path.clone());
            report.read += 1;
        }
        Ok(Cut::Listed)
    }
}

/// Each disc of a record shows its own cover, found as QBZ's scan finds a
/// track's (`decorate_tracks`): from the narrowest place outwards, the
/// picture inside the disc's first file, then its own folder's cover
/// ([`chilpa_tags::cover_in`], which does not look up to the record's
/// folder), then its record's.
///
/// A track's cover is kept as its record's was when the track was read,
/// and a record's is its first disc's. So the discs that hold their record's
/// cover, or none, are looked at again, every time: their files did not
/// change, so no scan reads them as tracks. A disc that holds another cover
/// already found its own and is left alone. Before this, a cover taken out
/// of a file was left alone wherever it came from, and a box whose first
/// disc carries its cover inside its files showed that one on all thirteen.
///
/// Then the discs of one record are compared. A set that copies one cover
/// into every disc's folder has one cover, not several, and its discs are
/// given the same one, so nothing shows it once per disc. Two files of the
/// same size are taken for the same picture; nothing is opened.
fn own_disc_covers(lib: &Library, root: &Path, cache: Option<&Path>) -> rusqlite::Result<()> {
    let under = format!("{}%", crate::store::browse::folder_prefix(&root.display().to_string()));
    // Only a record of several parts can hold another part's cover.
    let parts: Vec<(String, Option<String>, i64, String, Option<String>)> = {
        let mut stmt = lib.db.prepare(
            "SELECT t.release_part, min(t.release_artwork), t.album_id, min(t.external_id),
                    (SELECT artwork_path FROM albums WHERE id = t.album_id)
             FROM tracks t JOIN sources s ON s.id = t.source_id
             WHERE s.provider = 'local' AND t.present = 1 AND t.release_part LIKE ?1 AND t.album_id IN
               (SELECT album_id FROM tracks WHERE present = 1 GROUP BY album_id HAVING count(DISTINCT release_part) > 1)
             GROUP BY t.album_id, t.release_part ORDER BY t.album_id, t.release_part",
        )?;
        let rows = stmt.query_map(params![under], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    // The covers a record's parts have so far.
    let mut records: std::collections::BTreeMap<i64, Vec<(u64, String)>> = Default::default();
    for (part, kept, album, first, record) in parts {
        let folder = Path::new(&part);
        // A disc image is its own part; its folder is the image's.
        let folder = if folder.is_file() { folder.parent().unwrap_or(folder) } else { folder };
        let found = kept.is_some() && kept != record;
        let own = if found {
            kept.clone()
        } else {
            cache
                .and_then(|cache| chilpa_tags::extract_artwork(Path::new(&first), cache).ok().flatten())
                .or_else(|| chilpa_tags::cover_in(folder))
                .map(|own| own.display().to_string())
                .or_else(|| kept.clone())
        };
        let Some(own) = own else { continue };
        let Ok(size) = std::fs::metadata(&own).map(|meta| meta.len()) else { continue };
        let siblings = records.entry(album).or_default();
        let cover = match siblings.iter().find(|(other, _)| *other == size) {
            Some((_, same)) => same.clone(),
            None => {
                siblings.push((size, own.clone()));
                own
            }
        };
        if kept.as_deref() != Some(cover.as_str()) {
            lib.db.execute(
                "UPDATE tracks SET release_artwork = ?2 WHERE release_part = ?1 AND release_artwork IS NOT ?2",
                params![part, cover],
            )?;
        }
    }
    Ok(())
}

/// The date when it is whole, "1981-04-26" out of "1981-04-26T00:00:00Z";
/// nothing when it holds only a year or does not read as a date.
fn whole_date(date: Option<&str>) -> Option<&str> {
    let head = date?.trim().get(..10)?;
    let b = head.as_bytes();
    let digits = |range: std::ops::Range<usize>| b[range].iter().all(u8::is_ascii_digit);
    if !(digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10)) {
        return None;
    }
    let month: u8 = head[5..7].parse().ok()?;
    let day: u8 = head[8..10].parse().ok()?;
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some(head)
}

fn evidence_read(lib: &Library, track: Option<i64>) -> bool {
    lib.db.prepare_cached("SELECT release_evidence_read FROM tracks WHERE id = ?1")
        .and_then(|mut stmt| stmt.query_row([track], |r| r.get(0))).unwrap_or(false)
}

/// Keeps a file's bitrate, writing only when it is another.
fn save_bitrate(lib: &Library, track: i64, kbps: Option<u32>) -> rusqlite::Result<()> {
    lib.db.prepare_cached("UPDATE tracks SET bitrate_kbps = ?2 WHERE id = ?1 AND bitrate_kbps IS NOT ?2")?.execute(params![track, kbps])?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn save_file(
    lib: &Library,
    source: i64,
    path: &Path,
    root: &Path,
    now: i64,
    cache: Option<&Path>,
    home: &Home,
    seen: &Seen,
) -> rusqlite::Result<(i64, bool)> {
    let external_id = path.display().to_string();
    let (read, bitrate) = chilpa_tags::read_with_bitrate(path).ok().unzip();
    let read_whole = read.is_some();
    let info = overlaid(read, seen, &home.key(&external_id));
    let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let saved = save_track(lib, source, &external_id, info.as_ref(), &name, path, Some(root), now, cache)?;
    // A read that failed says nothing of the file's sort tags: the pass
    // tries it again.
    if read_whole {
        save_bitrate(lib, saved.0, bitrate.flatten())?;
        read_whole_file(lib, saved.0)?;
    }
    seen.cover_onto(lib, home, saved.0)?;
    seen.presentation_onto(lib,path,saved.0)?;
    Ok(saved)
}

/// A file read whole: its sort tags are the file's now, and its track no
/// longer waits for them (`Library::read_waiting_sort_tags`).
fn read_whole_file(lib: &Library, track_id: i64) -> rusqlite::Result<()> {
    lib.db.prepare_cached("DELETE FROM artist_sort_pending WHERE track_id = ?1")?.execute([track_id])?;
    Ok(())
}

/// A track into the library: its row, its album and its genres, and the
/// album's cover out of `cover_from` when the album has none yet. `name` is
/// the title when the tags carry none.
///
/// With `root`, a file whose tags leave out its record joins the one its
/// tagged neighbours in the folder share, or failing that takes the one its
/// folders name (`from_path`), and its number and title from its name: a
/// track with no record is on no record's screen. The second value says the
/// record was named by the folder.
#[allow(clippy::too_many_arguments)]
fn save_track(
    lib: &Library,
    source: i64,
    external_id: &str,
    info: Option<&chilpa_tags::FileInfo>,
    name: &str,
    cover_from: &Path,
    root: Option<&Path>,
    now: i64,
    cache: Option<&Path>,
) -> rusqlite::Result<(i64, bool)> {
    let mut tags = info.map(|i| i.tags.clone()).unwrap_or_default();
    // A side and place, "A1", stands for the number the track field does
    // not give, and sorts the record side by side. A number set over it --
    // a sheet's, a sidecar's -- wins, and the label goes.
    let position = tags.position.take().filter(|_| tags.track_number.is_none());
    if let Some(label) = &position {
        tags.track_number = chilpa_tags::position(label).map(|place| place.order);
    }
    let (joined, from_folder) = settle(lib, source, external_id, &mut tags, root)?;
    let title = tags.title.clone().unwrap_or_else(|| name.to_string());
    let artist = tags.artist_line();
    // The sort tags as the file, or its sidecar, gives them. One that changed
    // changes the key of the artist it is for (`crate::sort_keys`).
    let artist_sort = tags.artist_sort.as_deref().map(str::trim).unwrap_or_default();
    // A record's sort tag is for the album artist it names: without one,
    // it is nobody's (`read_waiting_sort_tags` takes it the same way).
    let album_artist_sort = tags.album_artist.as_deref().filter(|named| !named.trim().is_empty())
        .and(tags.album_artist_sort.as_deref()).map(str::trim).unwrap_or_default();
    let sorted_before: Option<(String, String)> = lib.db
        .prepare_cached("SELECT artist_sort, album_artist_sort FROM tracks WHERE source_id = ?1 AND external_id = ?2")?
        .query_row(params![source, external_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    // Who the credit names: what the file or its sidecar gives apart from
    // it, or the artists of a file with a field for each.
    let names = if tags.artist_names.is_empty() { &tags.artists } else { &tags.artist_names };
    let before = lib.naming_at(source, external_id)?;
    lib.state_credit(&artist, names)?;
    let album_id = match &tags.album {
        Some(album_title) => {
            // An empty tag names nobody: it is no album artist, and keying a
            // record by it credited the record to nobody and joined every
            // record of that title that had one.
            let named = tags.album_artist.as_deref().map(str::trim).filter(|a| !a.is_empty());
            let location = crate::store::releases::location(external_id);
            // I retain a known track's album until the assembly transaction
            // can move its marks and preferences along with the whole part.
            let existing: Option<i64> = lib.db
                .prepare_cached("SELECT album_id FROM tracks WHERE source_id = ?1 AND external_id = ?2")
                .and_then(|mut stmt| stmt.query_row(params![source, external_id], |r| r.get(0))).ok().flatten();
            let id = match (existing, &joined) {
                (Some(id), _) => id,
                (None, Some((id, _, _))) => *id,
                (None, None) => lib.local_edition(source, album_title, named.unwrap_or(&artist), &location, tags.year())?,
            };
            // The album's cover comes from the first file that carries one.
            if let Some(cache) = cache {
                save_cover(lib, id, cover_from, cache)?;
            }
            Some(id)
        }
        None => None,
    };
    let duration = info.map(|i| i.duration.as_millis() as i64).unwrap_or(0);

    // The row and what was read about its release go in together. They
    // went in as an insert and then an update, and the update named
    // `album_credit`, which made the members trigger delete and write
    // again what the insert's trigger had just written: on a library being
    // filled that was 0.8 ms of the 1 ms the update took, per file.
    lib.db.prepare_cached(
        "INSERT INTO tracks
           (source_id, external_id, title, artist, album_id, track_number, disc_number,
            duration_ms, sample_rate_hz, bit_depth, channels, isrc, recording_mbid,
            present, added_at, label, explicit,
            album_credit, album_title, disc_total, release_part, release_year, release_artwork,
            release_date, disc_subtitle, work, release_evidence_read, position,
            section, movement, movement_number, movement_total, work_type, opus, work_mbid, recording_work_mbid,
            artist_sort, album_artist_sort)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1, ?14, ?15, ?16,
                 ?17, ?18, ?19, ?20, ?21, (SELECT artwork_path FROM albums WHERE id = ?5),
                 ?22, ?23, ?24, 1, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35)
         ON CONFLICT(source_id, external_id) DO UPDATE SET
           title = excluded.title, artist = excluded.artist, album_id = excluded.album_id,
           track_number = excluded.track_number, disc_number = excluded.disc_number,
           duration_ms = excluded.duration_ms, sample_rate_hz = excluded.sample_rate_hz,
           bit_depth = excluded.bit_depth, channels = excluded.channels,
           isrc = excluded.isrc, recording_mbid = excluded.recording_mbid,
           present = NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = tracks.id),
           label = excluded.label, explicit = excluded.explicit,
           album_credit = excluded.album_credit, album_title = excluded.album_title,
           disc_total = excluded.disc_total, release_part = excluded.release_part,
           release_year = excluded.release_year,
           release_artwork = coalesce(tracks.release_artwork, excluded.release_artwork),
           release_date = excluded.release_date, disc_subtitle = excluded.disc_subtitle,
           work = excluded.work, release_evidence_read = 1, position = excluded.position,
           section = excluded.section, movement = excluded.movement,
           movement_number = excluded.movement_number, movement_total = excluded.movement_total,
           work_type = excluded.work_type, opus = excluded.opus,
           work_mbid = excluded.work_mbid, recording_work_mbid = excluded.recording_work_mbid,
           artist_sort = excluded.artist_sort, album_artist_sort = excluded.album_artist_sort",
    )?.execute(
        params![
            source,
            external_id,
            title,
            artist,
            album_id,
            tags.track_number,
            tags.disc_number,
            duration,
            info.and_then(|i| i.sample_rate_hz),
            info.and_then(|i| i.bit_depth),
            info.and_then(|i| i.channels),
            tags.isrc,
            tags.musicbrainz_recording_id,
            now,
            tags.label,
            tags.explicit,
            tags.album_artist.as_deref().unwrap_or("").trim(),
            tags.album.as_deref().unwrap_or(""),
            tags.disc_total,
            crate::store::releases::location(external_id),
            tags.year(),
            whole_date(tags.date.as_deref()),
            tags.disc_subtitle,
            tags.work,
            position,
            tags.section,
            tags.movement,
            tags.movement_number,
            tags.movement_total,
            tags.work_type,
            tags.opus,
            tags.musicbrainz_work_id,
            tags.musicbrainz_recording_work_id,
            artist_sort,
            album_artist_sort
        ],
    )?;
    let track_id: i64 = lib.db.prepare_cached(
        "SELECT id FROM tracks WHERE source_id = ?1 AND external_id = ?2",
    )?.query_row(params![source, external_id], |r| r.get(0))?;
    if sorted_before.is_none_or(|(artist, album)| artist != artist_sort || album != album_artist_sort) {
        lib.db.prepare_cached(
            "INSERT INTO artist_sort_stale(name)
             SELECT trim(artist) FROM tracks WHERE id = ?1 UNION ALL SELECT trim(album_credit) FROM tracks WHERE id = ?1",
        )?.execute([track_id])?;
    }
    // What it names now, and a credit it stopped naming taken back. The
    // scan matches credits again when it ends.
    lib.name_track(track_id, &before, names)?;
    // Genres go in their own table: a file declares several, and joining
    // them into one string makes none of them usable for filtering.
    lib.set_track_genres(track_id, &tags.genres)?;
    // One way to a composer, with a work or without: the record below links
    // the file's composers itself, with their ids.
    if tags.work.is_some()
        || !tags.roles.is_empty()
        || !tags.performers.is_empty()
        || !tags.musicbrainz_composer_ids.is_empty()
        || !tags.composer_sort.is_empty()
        || !tags.album_composers.is_empty()
        || !tags.lyricists.is_empty()
        || !tags.arrangers.is_empty()
    {
        lib.save_track_classical_records(track_id, album_id, &tags, "tag")?;
    } else {
        // A work or a role the file no longer names leaves no row behind,
        // and it is gone before the composers are linked: a role an earlier
        // read kept would make them classical.
        lib.clear_track_classical_records(track_id)?;
        lib.set_track_composers(track_id, &tags.composers)?;
    }
    Ok((track_id, from_folder))
}

/// The record, the year, the title, the place and the artists the scan
/// gives a file whose tags leave them out, from its neighbours or its
/// folder under `root`. Returns the album of the neighbours it joined, and
/// whether its folder named the record.
pub(crate) fn settle(
    lib: &Library,
    source: i64,
    external_id: &str,
    tags: &mut chilpa_tags::Tags,
    root: Option<&Path>,
) -> rusqlite::Result<(Option<(i64, String, Option<String>)>, bool)> {
    settle_with(external_id, tags, root, || neighbours_album(lib, source, external_id, None))
}

/// [`settle`], the record the folder's other files share given by
/// `neighbours`, which is asked only for a file without a title.
pub(crate) fn settle_with(
    external_id: &str,
    tags: &mut chilpa_tags::Tags,
    root: Option<&Path>,
    neighbours: impl FnOnce() -> rusqlite::Result<Option<(i64, String, Option<String>)>>,
) -> rusqlite::Result<(Option<(i64, String, Option<String>)>, bool)> {
    let mut joined = None;
    let mut from_folder = false;
    if let Some(root) = root {
        let place = crate::from_path::from_path(Path::new(external_id), Some(root));
        if tags.album.is_none() {
            joined = neighbours()?;
            match &joined {
                Some((_, title, artist)) => {
                    tags.album = Some(title.clone());
                    tags.album_artist = tags.album_artist.take().or_else(|| artist.clone());
                }
                None => {
                    from_folder = place.album.is_some();
                    tags.album = place.album.clone();
                    tags.album_artist = tags.album_artist.take().or_else(|| place.album_artist.clone());
                }
            }
        }
        // A year left blank in the tags is the one the folder says.
        if tags.year().is_none() {
            tags.date = place.year.map(|year| year.to_string()).or(tags.date.take());
        }
        tags.title = tags.title.take().or_else(|| place.title.clone());
        tags.track_number = tags.track_number.or(place.track);
        tags.disc_number = tags.disc_number.or(place.disc);
        if tags.artists.is_empty() {
            tags.artists = place.artist.clone().or_else(|| tags.album_artist.clone()).into_iter().collect();
        }
    }
    Ok((joined, from_folder))
}

/// The record the other files of `external_id`'s folder share, when they
/// all share one -- leaving out `except` -- with its title and album
/// artist. A folder of loose tracks from several records names none.
fn neighbours_album(lib: &Library, source: i64, external_id: &str, except: Option<i64>) -> rusqlite::Result<Option<(i64, String, Option<String>)>> {
    let Some(dir) = Path::new(external_id).parent().map(|d| crate::store::browse::folder_prefix(&d.display().to_string())) else { return Ok(None) };
    let mut stmt = lib.db.prepare_cached(&crate::store::browse::separated(
        "SELECT DISTINCT t.album_id, a.title, a.album_artist FROM tracks t JOIN albums a ON a.id = t.album_id
          WHERE t.source_id = ?1 AND t.external_id != ?2 AND t.album_id IS NOT ?4
            AND substr(t.external_id, 1, length(?3)) = ?3
            AND instr(substr(t.external_id, length(?3) + 1), '/') = 0
          LIMIT 2".to_string(),
        &dir,
    ))?;
    let found: Vec<(i64, String, Option<String>)> = stmt
        .query_map(params![source, external_id, dir, except], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(if found.len() == 1 { found.into_iter().next() } else { None })
}

/// Tracks whose folder named their record, moved to the record their tagged
/// neighbours share when the neighbours came later in the same scan: files
/// are read in name order, and "05" can come before the "06" that carries
/// the tags. The record the folder named is left empty and goes with the
/// releases' clean-up.
fn join_tagged_neighbours(lib: &Library, guessed: &[i64]) -> rusqlite::Result<()> {
    for track in guessed {
        let row: Option<(String, i64, Option<i64>)> = lib
            .db
            .query_row("SELECT external_id, source_id, album_id FROM tracks WHERE id = ?1", params![track], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((path, source, own)) = row else { continue };
        let Some((album, title, artist)) = neighbours_album(lib, source, &path, own)? else { continue };
        lib.db.execute(
            "UPDATE tracks SET album_id = ?2, album_title = ?3, album_credit = ?4 WHERE id = ?1",
            params![track, album, title, artist.unwrap_or_default()],
        )?;
    }
    Ok(())
}

/// Whether a track has a record: one that came in without is read again.
fn has_album(lib: &Library, track: Option<i64>) -> bool {
    lib.db.prepare_cached("SELECT album_id IS NOT NULL FROM tracks WHERE id = ?1")
        .and_then(|mut stmt| stmt.query_row([track], |r| r.get(0))).unwrap_or(true)
}


/// After a sidecar's cover was deleted: a record or a track whose cover was
/// that file has none, and takes its file's own, as a scan would.
pub fn reclaim_cover(lib: &Library, track_id: i64, path: &Path, cache: &Path) -> rusqlite::Result<()> {
    let (album, kept): (Option<i64>, Option<String>) = lib.db.query_row(
        "SELECT t.album_id, t.release_artwork FROM tracks t WHERE t.id = ?1", params![track_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let gone = |cover: &Option<String>| cover.as_deref().is_some_and(|cover| !Path::new(cover).exists());
    if gone(&kept) {
        lib.db.execute("UPDATE tracks SET release_artwork = NULL WHERE id = ?1", params![track_id])?;
    }
    let Some(album) = album else { return Ok(()) };
    let record: Option<String> = lib.db.query_row("SELECT artwork_path FROM albums WHERE id = ?1", params![album], |r| r.get(0))?;
    if gone(&record) {
        lib.db.execute("UPDATE albums SET artwork_path = NULL WHERE id = ?1", params![album])?;
    }
    save_cover(lib, album, path, cache)
}

/// Gives the album a cover if it does not have one yet.
///
/// The file's own first; failing that, the one next to it in the folder,
/// which is how half the libraries in the world keep their covers; and for
/// a disc of a set that has none, the one its set keeps in the folder above.
fn save_cover(lib: &Library, album: i64, path: &Path, cache: &Path) -> rusqlite::Result<()> {
    let has: Option<String> = lib
        .db
        .prepare_cached("SELECT artwork_path FROM albums WHERE id = ?1")
        .and_then(|mut stmt| stmt.query_row(params![album], |r| r.get(0)))
        .unwrap_or(None);
    if has.is_some() {
        return Ok(());
    }
    let cover = chilpa_tags::artwork_for(path, cache)
        .or_else(|| chilpa_tags::cover_beside(&Path::new(&crate::album_folder::album_folder(path)).join("_")));
    if let Some(cover) = cover {
        lib.db.execute(
            "UPDATE albums SET artwork_path = ?2 WHERE id = ?1",
            params![album, cover.display().to_string()],
        )?;
    }
    Ok(())
}



/// Listed files that could not be looked at, by what that says.
#[derive(Default)]
struct Unread {
    /// Failed for a reason other than not being there -- no permission to
    /// look, a share that stops answering -- which says nothing about
    /// whether they are there: kept, unplayable.
    away: HashSet<String>,
    /// Not there when read: a link that points nowhere, a file deleted
    /// since the listing, or one being replaced right then.
    vanished: Vec<PathBuf>,
    /// Left as they were: vanished and there again before reconciling, or
    /// refused by the library.
    back: HashSet<String>,
    /// The tracks of files that moved and that the library refused to give
    /// their new path. Their own is empty, or another's, and what was scanned
    /// of them is all the next scan has to try the move again.
    moving: HashSet<i64>,
}

impl Unread {
    fn note(&mut self, file: &Path, error: &std::io::Error) {
        if error.kind() == std::io::ErrorKind::NotFound {
            self.vanished.push(file.to_path_buf());
        } else {
            self.away.insert(file.display().to_string());
        }
    }

    /// Looks for the vanished files again before anything is taken for
    /// gone. One that is there again was replaced while the scan ran, as an
    /// editor that writes a new file over the old one does, and the next
    /// scan reads it; one still not there is gone.
    fn settle(&mut self) {
        for file in std::mem::take(&mut self.vanished) {
            match std::fs::metadata(&file) {
                Ok(meta) if !meta.is_dir() => { self.back.insert(file.display().to_string()); }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => { self.away.insert(file.display().to_string()); }
            }
        }
    }
}

/// Marks the root's files that did not turn up as missing.
///
/// Not the ones under a subfolder that could not be opened: whether they
/// are still there is unknown, so they stay listed and cannot be played,
/// like a folder that does not answer (ADR-017 §2). A subfolder that was
/// never readable, a `lost+found`, holds none and changes nothing. Nor the
/// files listed and not looked at (`Unread`). A track inside a file is
/// where that file is: its own path names no place on disk.
///
/// Returns how many went missing, and how many rows it wrote that no screen
/// shows: of a file the scan of a root inside this one already took for
/// gone, or of a path that no track had any more.
fn mark_missing(lib: &Library, root_id: i64, seen: &HashSet<String>, blocked: &[PathBuf], unread: &Unread) -> rusqlite::Result<(usize, u64)> {
    let mut stmt = lib
        .db
        .prepare("SELECT path, track_id, container, scanned_at FROM scanned_files WHERE root_id = ?1")?;
    let rows: Vec<(String, Option<i64>, Option<String>, i64)> = stmt
        .query_map(params![root_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let around = moved::root_around(lib, root_id)?;
    let (mut missing, mut forgotten) = (0, 0);
    for (path, track, container, scanned_at) in rows {
        // A set and not a list: every row was compared against every file,
        // which on a rescan of a large library is its size squared.
        if seen.contains(&path) {
            continue;
        }
        let place = container.as_deref().unwrap_or(&path);
        if unread.back.contains(place) || track.is_some_and(|id| unread.moving.contains(&id)) {
            continue;
        }
        // Under a folder, not the folder's own path: a link that does not
        // resolve is both, and a file it named is gone like any other.
        let under = |dir: &PathBuf| Path::new(place) != dir && Path::new(place).starts_with(dir);
        if unread.away.contains(place) || blocked.iter().any(under) {
            if let Some(id) = track {
                lib.db.execute("UPDATE tracks SET reachable = 0 WHERE id = ?1 AND reachable <> 0", params![id])?;
            }
            continue;
        }
        if let Some(id) = track {
            lib.db.execute("UPDATE tracks SET present = 0 WHERE id = ?1 AND present <> 0", params![id])?;
        }
        let before = lib.db.total_changes();
        // It may have moved out to where only the root around this one looks:
        // what tells it apart is left for the scan of that one.
        let left = match &around {
            Some(outer) if container.is_none() => lib.db.execute("UPDATE scanned_files SET root_id = ?2, scanned_at = ?3 WHERE path = ?1 AND inode IS NOT NULL", params![path, outer, moved::GONE])?,
            _ => 0,
        };
        if left == 0 {
            lib.db.execute("DELETE FROM scanned_files WHERE path = ?1", params![path])?;
        }
        if scanned_at == moved::GONE || track.is_none() {
            forgotten += lib.db.total_changes() - before;
        } else {
            missing += 1;
        }
    }
    Ok((missing, forgotten))
}

/// Every audio file under a folder, and the subfolders that could not be
/// opened.
/// I cancel between filesystem operations and complete records, never in a
/// transaction statement. A blocked filesystem read must return first.
#[derive(Clone, Default)]
pub struct ScanControl(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl ScanControl {
    pub fn stop(&self) { self.0.store(true, std::sync::atomic::Ordering::Relaxed); }
    pub fn stopped(&self) -> bool { self.0.load(std::sync::atomic::Ordering::Relaxed) }
}

pub fn count_controlled(root: &Path, containers: &dyn Containers, control: &ScanControl) -> Option<usize> {
    let count = walk_controlled(root, containers, control, &|_| {}).files.len();
    (!control.stopped()).then_some(count)
}

fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[cfg(test)]
mod classical_tests;

#[cfg(test)]
mod tests {
    use super::whole_date;

    #[test]
    fn a_date_is_kept_only_when_it_is_whole() {
        assert_eq!(whole_date(Some("1981-04-26")), Some("1981-04-26"));
        assert_eq!(whole_date(Some(" 1981-04-26T00:00:00Z")), Some("1981-04-26"), "the time is not the date");
        assert_eq!(whole_date(Some("1981")), None, "a year is kept as the year");
        assert_eq!(whole_date(Some("1981-13-02")), None);
        assert_eq!(whole_date(Some("1981/04/26")), None);
        assert_eq!(whole_date(Some("19ö1-04-26")), None, "no panic on a letter that is two bytes");
        assert_eq!(whole_date(None), None);
    }
}

/// True when a container has tracks listed.
fn has_present_tracks(lib: &Library, container: &str) -> rusqlite::Result<bool> {
    lib.db
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM scanned_files f JOIN tracks t ON t.id = f.track_id WHERE f.container = ?1 AND t.present = 1)")?
        .query_row(params![container], |r| r.get(0))
}

/// Hides the tracks a container cut, whole.
fn hide_container(lib: &Library, container: &str) -> rusqlite::Result<bool> {
    Ok(lib
        .db
        .prepare_cached("UPDATE tracks SET present = 0 WHERE present = 1 AND id IN (SELECT track_id FROM scanned_files WHERE container = ?1 AND track_id IS NOT NULL)")?
        .execute(params![container])?
        > 0)
}

/// Hides the track listed at a path.
fn hide_track(lib: &Library, source: i64, path: &str) -> rusqlite::Result<bool> {
    Ok(lib.db.prepare_cached("UPDATE tracks SET present = 0 WHERE source_id = ?1 AND external_id = ?2 AND present = 1")?.execute(params![source, path])? > 0)
}

/// Writes what a container holds when it differs from what was remembered.
fn set_claims(lib: &Library, container: &str, holds: &BTreeSet<String>, remembered: &BTreeSet<String>) -> rusqlite::Result<bool> {
    if holds == remembered {
        return Ok(false);
    }
    lib.db.prepare_cached("DELETE FROM container_claims WHERE container = ?1")?.execute(params![container])?;
    for file in holds {
        lib.db.prepare_cached("INSERT INTO container_claims (container, file) VALUES (?1, ?2)")?.execute(params![container, file])?;
    }
    Ok(true)
}

/// Hides what any other container had listed for a file this one holds now.
fn hide_rivals(lib: &Library, holder: &str, file: &str) -> rusqlite::Result<bool> {
    let rivals: Vec<String> = lib
        .db
        .prepare_cached("SELECT container FROM container_claims WHERE file = ?1 AND container <> ?2")?
        .query_map(params![file, holder], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut changed = false;
    for rival in rivals {
        changed |= hide_container(lib, &rival)?;
    }
    Ok(changed)
}

/// Lists again the audio a container let go of, when nothing else holds it:
/// in the same transaction that takes the container's tracks away.
fn relist_freed(lib: &Library, source: i64, claims: &crate::scan_claims::Claims, before: &BTreeSet<String>, now: &BTreeSet<String>) -> rusqlite::Result<bool> {
    let mut changed = false;
    for file in before.difference(now) {
        let held: bool = lib.db.prepare_cached("SELECT EXISTS (SELECT 1 FROM container_claims WHERE file = ?1)")?.query_row(params![file], |r| r.get(0))?;
        if held {
            continue;
        }
        for audio in claims.walked_of(file) {
            changed |= lib
                .db
                .prepare_cached(
                    "UPDATE tracks SET present = 1 WHERE source_id = ?1 AND external_id = ?2 AND present = 0
                     AND NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = tracks.id)",
                )?
                .execute(params![source, audio])?
                > 0;
        }
    }
    Ok(changed)
}
