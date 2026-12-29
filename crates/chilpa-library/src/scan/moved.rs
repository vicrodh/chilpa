//! A file that turns up under another path, and the path it takes.
//!
//! What identifies it: the same inode, the same size, the same mtime to the
//! nanosecond, and its old path no longer holding it. Together that is a
//! file that was renamed. A hardlink shares an inode but leaves the old path
//! in place, so it does not count -- and it is not one file anyway.
//!
//! What this does NOT cover is a move to another filesystem, which gives the
//! file a new inode, nor a system that gives no inode. That takes reading
//! the file, and is a decision of its own; there it comes out as the track
//! of its new path and the old one goes missing. Nor does it cover two files
//! that swap names with the same size and the same mtime: a path whose size
//! and mtime are the ones recorded was not touched, which is what lets a
//! rescan look at nothing else, on shares that hand out new inodes too.
//!
//! When another file stands at the old path, the one recognised is either
//! the track, renamed, or a copy of it kept aside while its original was
//! replaced. The answer does not depend on how the files are named:
//!
//! 1. The file at the old path is itself recognised: files changed places,
//!    and this is a move.
//! 2. It is not, and the file that was at the new path was found under
//!    another name: tracks were renumbered to make room for a new one, and
//!    this is a move.
//! 3. Otherwise it is a copy. The track stays with the file at its path, and
//!    the copy is what any file at its own path is.
//!
//! What was at the new path may be found later in the scan, so a file in
//! doubt waits for all the others ([`Arrival::InDoubt`]). A file that is not
//! recognised, at a path that was scanned before, waits too: it may be the
//! same one written again, whose track it keeps, or a new one where a track
//! moved on from.
//!
//! Three limits, where nothing on disk tells what was meant:
//!
//! - One file renamed to a new name, or over another that is destroyed, with
//!   an unknown one left at its old path, reads as a copy.
//! - Copies that rotate, the older one renamed to make room for the newer,
//!   are a new track with the rest renumbered, and read as moves.
//! - A listed file renamed over another, with nothing left at its old path,
//!   is a move. Deleting a track and giving its name to the next one is the
//!   same on disk as putting a listed copy back over its original, whose
//!   history then stays with a missing track.
//!
//! The path a file takes can be another track's: one whose file was deleted
//! and kept its row for its history, or one whose file moved on in this same
//! scan. A path names one track, so that one stands aside ([`aside`]) with
//! all it has, and what was scanned of it goes along: its own file, read
//! later in the scan, is found by it like any other that moved.

use super::*;

/// What tells a file apart without reading it.
#[derive(Clone, Copy)]
pub(super) struct Stamp {
    pub mtime: i64,
    pub size: i64,
    pub inode: Option<i64>,
}

impl Stamp {
    pub fn of(meta: &std::fs::Metadata) -> Self {
        Self { mtime: mtime(meta), size: meta.len() as i64, inode: inode(meta) }
    }
}

/// The root being scanned and what the walk of it listed.
pub(super) struct Walked<'a> {
    pub source: i64,
    pub root: &'a Path,
    pub root_id: i64,
    /// In name order, as the walk gives them.
    pub files: &'a [PathBuf],
    pub blocked: &'a [PathBuf],
}

/// A row of `scanned_files` whose file is not where it was.
pub(super) struct Moved {
    row_id: i64,
    pub track_id: i64,
    replaced: Option<Replaced>,
}

/// What a file at a path that was new to the library, or changed, is.
pub(super) enum Arrival {
    /// No file the library knows under another name.
    Unknown,
    Moved(Moved),
    /// The same file as one whose old path was taken by an unknown one, and
    /// a copy unless what was at its own path turns up under another name.
    InDoubt,
}

/// The old path of a file, when another one stands there now.
struct Replaced {
    path: String,
    root_id: i64,
    by: Stamp,
}

/// What a file's old path holds.
enum Holds {
    /// The file still: there are two then, not one that walked.
    It,
    Another(Stamp),
    Nothing,
}

impl Walked<'_> {
    /// What the file at `path` is. `left` is whether the track that was
    /// there moved on ([`LEFT`]).
    pub fn arrival(&self, lib: &Library, path: &str, file: Stamp, left: bool) -> rusqlite::Result<Arrival> {
        let Some(moved) = self.old_row(lib, path, file)? else { return Ok(Arrival::Unknown) };
        if let (false, Some(old)) = (left, &moved.replaced) {
            if self.old_row(lib, &old.path, old.by)?.is_none() {
                return Ok(Arrival::InDoubt);
            }
        }
        Ok(Arrival::Moved(moved))
    }

    /// The row of the file at `path` under the name it had. One whose old
    /// path is empty comes before one whose old path was taken.
    fn old_row(&self, lib: &Library, path: &str, file: Stamp) -> rusqlite::Result<Option<Moved>> {
        // Without an inode there is nothing to match on that is not a guess.
        let Some(inode) = file.inode else { return Ok(None) };
        let mut stmt = lib.db.prepare_cached(
            "SELECT f.id, f.path, f.track_id, f.root_id, r.path FROM scanned_files f JOIN roots r ON r.id = f.root_id
             WHERE f.inode = ?1 AND f.size = ?2 AND f.mtime = ?3 AND f.track_id IS NOT NULL ORDER BY f.id",
        )?;
        let mut rows = stmt.query(params![inode, file.size, file.mtime])?;
        let mut taken = None;
        while let Some(row) = rows.next()? {
            let old: String = row.get(1)?;
            let root_id: i64 = row.get(3)?;
            // An inode is a file's own within one tree. Two roots share one
            // when one is inside the other, and which of them a file was
            // recorded under is only which was scanned first.
            let one_tree = root_id == self.root_id
                || Path::new(&old).starts_with(self.root)
                || Path::new(path).starts_with(row.get::<_, String>(4)?);
            if !one_tree {
                continue;
            }
            let (row_id, track_id) = (row.get(0)?, row.get(2)?);
            match self.holds(Path::new(&old), file) {
                Holds::It => {}
                Holds::Nothing => return Ok(Some(Moved { row_id, track_id, replaced: None })),
                Holds::Another(by) if taken.is_none() => {
                    taken = Some(Moved { row_id, track_id, replaced: Some(Replaced { path: old, root_id, by }) });
                }
                Holds::Another(_) => {}
            }
        }
        Ok(taken)
    }

    fn holds(&self, old: &Path, file: Stamp) -> Holds {
        let Ok(meta) = std::fs::metadata(old) else { return Holds::Nothing };
        // Where case does not tell names apart the old name of a file whose
        // case was changed still opens it. The walk says how it is spelled.
        let listed = !old.starts_with(self.root)
            || self.files.binary_search_by(|listed| listed.as_path().cmp(old)).is_ok()
            || self.blocked.iter().any(|folder| old.starts_with(folder));
        if !listed || !meta.is_file() {
            return Holds::Nothing;
        }
        let now = Stamp::of(&meta);
        if (now.mtime, now.size) == (file.mtime, file.size) { Holds::It } else { Holds::Another(now) }
    }

    /// Gives a file that moved the path it is at now. Its track is the same
    /// one; whatever else had the path stands aside.
    pub fn take_path(&self, lib: &Library, moved: &Moved, path: &str, now: i64) -> rusqlite::Result<()> {
        stand_aside(lib, self.source, moved, path)?;
        readdress(lib, moved.track_id, path)?;
        lib.db.prepare_cached(
            "UPDATE tracks SET present = NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = ?1), reachable = 1 WHERE id = ?1",
        )?.execute(params![moved.track_id])?;
        // A removed track that stood aside and was found is there again for
        // when its album is brought back.
        lib.db.prepare_cached("UPDATE removed_tracks SET was_present = 1 WHERE track_id = ?1 AND was_present <> 1")?.execute(params![moved.track_id])?;
        lib.db.prepare_cached("UPDATE scanned_files SET path = ?2, root_id = ?3, scanned_at = ?4 WHERE id = ?1")?
            .execute(params![moved.row_id, path, self.root_id, now])?;
        // The file at the old path may be in doubt, and is settled by a later
        // scan when this one is stopped before: that the track moved on from
        // there is written down with the move.
        if let Some(old) = &moved.replaced {
            // The root that lists the path reads it next, and forgets this
            // if the file is gone by then (`mark_missing`).
            let root_id = if Path::new(&old.path).starts_with(self.root) { self.root_id } else { old.root_id };
            lib.db.prepare_cached("INSERT INTO scanned_files (root_id, path, mtime, size, scanned_at) VALUES (?1, ?2, ?3, ?3, ?4)")?
                .execute(params![root_id, old.path, LEFT, now])?;
        }
        Ok(())
    }
}

/// Frees `path` for the track of `moved`. The track that had it is missing
/// until its file is found, and keeps everything else.
fn stand_aside(lib: &Library, source: i64, moved: &Moved, path: &str) -> rusqlite::Result<()> {
    let other: Option<i64> = lib.db
        .prepare_cached("SELECT id FROM tracks WHERE source_id = ?1 AND external_id = ?2 AND id <> ?3")?
        .query_row(params![source, path, moved.track_id], |r| r.get(0))
        .optional()?;
    if let Some(id) = other {
        let place = aside(path, id);
        readdress(lib, id, &place)?;
        lib.db.prepare_cached("UPDATE tracks SET present = 0 WHERE id = ?1 AND present <> 0")?.execute(params![id])?;
        // Bringing its album back would list it, and no scan would ever look
        // at a file that is not there to take it off again.
        lib.db.prepare_cached("UPDATE removed_tracks SET was_present = 0 WHERE track_id = ?1 AND was_present <> 0")?.execute(params![id])?;
        lib.db.prepare_cached("UPDATE scanned_files SET path = ?2 WHERE path = ?1 AND track_id = ?3")?.execute(params![path, place, id])?;
    }
    // A row of no track says nothing about the file that is there now.
    lib.db.prepare_cached("DELETE FROM scanned_files WHERE path = ?1 AND id <> ?2")?.execute(params![path, moved.row_id])?;
    Ok(())
}

/// Where a track is kept whose path is another's now: beside it and of its
/// kind, so its record and its format read as before, under a name no walk
/// gives a file -- a walk puts one separator after a folder -- and that no
/// two tracks share.
fn aside(path: &str, track_id: i64) -> String {
    let path = Path::new(path);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!("{}//{track_id}-{name}", path.parent().unwrap_or(Path::new("")).display())
}

/// A track's address, in its row and in the playlists that hold it: they
/// tell a repeat by the address, and would take one track for the other.
fn readdress(lib: &Library, track_id: i64, path: &str) -> rusqlite::Result<()> {
    lib.db.prepare_cached("UPDATE tracks SET external_id = ?2 WHERE id = ?1")?.execute(params![track_id, path])?;
    lib.db.prepare_cached("UPDATE playlist_tracks SET external_id = ?2 WHERE track_id = ?1 AND external_id <> ?2")?.execute(params![track_id, path])?;
    Ok(())
}

/// The mtime and size of a path whose track moved on while another file
/// stands there, in a row of no track, until that file is settled. No file
/// has them, and the row stands for none: nothing lists or counts it.
pub(crate) const LEFT: i64 = -1;

/// When a file was scanned, once the scan of its root took it for gone and
/// left its row to the scan of the root around it.
pub(super) const GONE: i64 = -1;

/// The nearest other root a root is inside of.
pub(super) fn root_around(lib: &Library, root_id: i64) -> rusqlite::Result<Option<i64>> {
    let roots = lib.roots()?;
    let Some(own) = roots.iter().find(|root| root.id == root_id) else { return Ok(None) };
    Ok(roots.iter()
        .filter(|root| root.id != root_id && own.path.starts_with(&root.path))
        .max_by_key(|root| root.path.components().count())
        .map(|root| root.id))
}

/// Does what one file needs, whole or not at all. `None` when the library
/// refuses it: a rule of its tables does not allow what was asked, which is
/// that file's trouble, and the rest of the scan goes on. Any other error is
/// the database's and ends the scan.
pub(super) fn one_file<T>(lib: &Library, file: &Path, work: impl FnOnce() -> rusqlite::Result<T>) -> rusqlite::Result<Option<T>> {
    lib.db.prepare_cached("SAVEPOINT one_file")?.execute([])?;
    match work() {
        Ok(done) => {
            lib.db.prepare_cached("RELEASE one_file")?.execute([])?;
            Ok(Some(done))
        }
        Err(error) if refused(&error) => {
            lib.db.execute_batch("ROLLBACK TO one_file; RELEASE one_file;")?;
            eprintln!("chilpa-scan: {} was left as it was: {error}", file.display());
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Whether an error is a rule of the tables that one record breaks, and not
/// the database failing.
fn refused(error: &rusqlite::Error) -> bool {
    error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation)
}

/// When a file was last written, in nanoseconds and not seconds: two
/// different versions of a file written within the same second would look
/// identical, and the scan would skip the change.
pub(super) fn mtime(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos() as i64).unwrap_or(0)
}

#[cfg(target_family = "unix")]
fn inode(meta: &std::fs::Metadata) -> Option<i64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.ino() as i64)
}

#[cfg(not(target_family = "unix"))]
fn inode(_: &std::fs::Metadata) -> Option<i64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where case does not tell names apart, the old name of a renamed file
    /// still opens it. No such volume is at hand in a test, so the walk is
    /// given by hand: a name that opens the file and that it does not list. The
    /// two names differ in more than case, or a Mac makes one file of them.
    #[test]
    fn a_name_that_opens_the_file_and_is_not_listed_is_not_another_file() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("One.wav"), dir.path().join("Two.wav"));
        std::fs::write(&old, b"music").unwrap();
        std::fs::hard_link(&old, &new).unwrap();
        let meta = std::fs::metadata(&new).unwrap();
        let still = |files: &[PathBuf], blocked: &[PathBuf]| {
            matches!(Walked { source: 1, root: dir.path(), root_id: 1, files, blocked }.holds(&old, Stamp::of(&meta)), Holds::It)
        };

        assert!(!still(std::slice::from_ref(&new), &[]), "one file, under one name");
        assert!(still(&[old.clone(), new.clone()], &[]), "two names listed are two files");
        assert!(still(std::slice::from_ref(&new), &[dir.path().to_path_buf()]), "a folder that was not listed whole says nothing");
        std::fs::write(&old, b"other music").unwrap();
        std::fs::remove_file(&new).unwrap();
        let walked = Walked { source: 1, root: dir.path(), root_id: 1, files: &[old.clone()], blocked: &[] };
        assert!(matches!(walked.holds(&old, Stamp::of(&meta)), Holds::Another(_)), "another file took the old name");
    }
}
