//! The sort tags of the files a library read before it kept them, read in
//! the background after a scan, a round at a time.
//!
//! `artist_sort_pending` lists the tracks still to read and is the pass's
//! progress. A track leaves it once what its file says is known: its tags
//! were read, the file is not audio or is cut short (it is read whole the
//! next time it changes), or it has no file of its own. It stays while that
//! is not known: a file the system would not hand over (a disk, a share or a
//! permission said no), a file gone from a root that answers (the scan takes
//! it for missing), and every file of a root or track marked unreachable,
//! which is not opened at all. Each file is opened for its tags alone
//! (`chilpa_tags::tags_only`: no audio properties, no pictures), and only the
//! two sort columns are written; a scan that reads a file whole takes its
//! track off the list.
//!
//! A round that opens files and reads none of them asks their roots whether
//! they answer: a root that does not ends the pass, and one that does says
//! the fault is those files', so the pass goes on past them.

use crate::Library;
use rusqlite::params;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How many files a round opens before it writes what they said.
pub const SORT_TAG_ROUND: usize = 200;

/// How long a root has to answer before the pass takes it for gone.
const ROOT_ANSWER: Duration = Duration::from_secs(2);

/// How a pass asks a root whether it answers.
pub type RootProbe = fn(&Path) -> std::io::Result<()>;

/// A root answers when it is there and lists its folder.
fn ask_root(root: &Path) -> std::io::Result<()> {
    std::fs::metadata(root)?;
    std::fs::read_dir(root)?.next().transpose()?;
    Ok(())
}

/// Whether every root answers within `ROOT_ANSWER`. Each is asked on a
/// thread of its own: a share that hangs holds that thread, not the pass.
fn roots_answer(roots: &[String], probe: RootProbe) -> bool {
    let deadline = Instant::now() + ROOT_ANSWER;
    let (answered, answers) = mpsc::channel();
    for root in roots {
        let (answered, root) = (answered.clone(), PathBuf::from(root));
        let asked = std::thread::Builder::new().name("chilpa-roots".into()).spawn(move || {
            let _ = answered.send(probe(&root).is_ok());
        });
        if asked.is_err() {
            return false;
        }
    }
    roots.iter().all(|_| answers.recv_timeout(deadline.saturating_duration_since(Instant::now())) == Ok(true))
}

/// What a pass did with the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SortTagPass {
    /// The rounds it wrote.
    pub rounds: u64,
    /// The files whose tags it read.
    pub read: usize,
    /// The tracks it left waiting: a file that could not be opened, or one
    /// of a root that does not answer.
    pub kept: usize,
    /// A stop came before the end of the list.
    pub stopped: bool,
    /// A round opened files and could read none of them, and a root that
    /// holds them did not answer: the rest of the list waits for the next
    /// scan.
    pub gave_up: bool,
}

/// What became of one waiting track.
enum Outcome {
    /// Its file was read: the sort tags of its artist and of its record.
    Read(String, String),
    /// There is nothing to wait for: no file of its own, or one that is not
    /// audio or is cut short.
    Settled,
    /// It waits; `refused` when its file was opened and the system said no.
    Kept { refused: bool },
}

/// One round: the last track it came to, and what became of each.
struct Round {
    last: i64,
    outcomes: Vec<(i64, Outcome)>,
    /// It came to the end of the list.
    end: bool,
    stopped: bool,
    /// The roots of the files the system would not hand over, once each.
    refused_roots: Vec<String>,
}

impl Round {
    fn count(&self, which: impl Fn(&Outcome) -> bool) -> usize {
        self.outcomes.iter().filter(|(_, outcome)| which(outcome)).count()
    }
}

/// A waiting track as the round finds it.
struct Waiting {
    id: i64,
    /// Its file, while the track and the file are both listed.
    path: Option<String>,
    /// The file that holds it, for a track inside another file.
    container: Option<String>,
    artist: String,
    credit: String,
    /// Neither the track nor its root is marked unreachable.
    reachable: bool,
    /// The root its file is under.
    root: Option<String>,
}

/// Two names as `NOCASE` matches them.
fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// What a file's tags say for the track: a tag is taken only while the file
/// names the artist the library keeps for the track. When a sidecar or an
/// edit renamed it, the tag belongs to the old name.
fn sorts_of(tags: &chilpa_tags::Tags, artist: &str, credit: &str) -> (String, String) {
    let artist_sort = tags.artist_sort.clone().filter(|_| same(&tags.artist_line(), artist)).unwrap_or_default();
    let album_sort = tags
        .album_artist_sort
        .clone()
        .filter(|_| tags.album_artist.as_deref().is_some_and(|named| same(named, credit)))
        .unwrap_or_default();
    (artist_sort.trim().to_string(), album_sort.trim().to_string())
}

impl Library {
    /// How many tracks still wait for their sort tags.
    pub fn sort_tags_pending(&self) -> rusqlite::Result<usize> {
        self.db.prepare_cached("SELECT count(*) FROM artist_sort_pending")?.query_row([], |r| r.get::<_, i64>(0)).map(|n| n as usize)
    }

    /// Reads the sort tags of the waiting files and writes them, then works
    /// out again the keys of the artists they name. It goes through the list
    /// once, in the order of the tracks, a round at a time: a track that stays
    /// is not taken again by the next round. `stopped` is asked before each
    /// file is opened, and what was read before a stop is written.
    /// `committed` is told of each round written. A round that opened files
    /// and could read none asks their roots; one that does not answer within
    /// two seconds ends the pass.
    pub fn read_waiting_sort_tags(&self, stopped: &dyn Fn() -> bool, committed: &mut dyn FnMut()) -> rusqlite::Result<SortTagPass> {
        self.read_waiting_sort_tags_with(stopped, committed, ask_root)
    }

    /// `read_waiting_sort_tags`, with `probe` asking the roots.
    pub fn read_waiting_sort_tags_with(&self, stopped: &dyn Fn() -> bool, committed: &mut dyn FnMut(), probe: RootProbe) -> rusqlite::Result<SortTagPass> {
        let mut pass = SortTagPass::default();
        let mut after = i64::MIN;
        loop {
            let round = self.sort_tag_round(after, SORT_TAG_ROUND, stopped)?;
            let read = round.count(|outcome| matches!(outcome, Outcome::Read(..)));
            let refused = round.count(|outcome| matches!(outcome, Outcome::Kept { refused: true }));
            if !round.outcomes.is_empty() {
                pass.rounds += 1;
                committed();
            }
            pass.read += read;
            pass.kept += round.count(|outcome| matches!(outcome, Outcome::Kept { .. }));
            if round.stopped {
                pass.stopped = true;
                return Ok(pass);
            }
            if round.end {
                return Ok(pass);
            }
            if read == 0 && refused > 0 && !roots_answer(&round.refused_roots, probe) {
                pass.gave_up = true;
                return Ok(pass);
            }
            after = round.last;
        }
    }

    /// Up to `limit` waiting tracks after the track `after`: their files are
    /// opened, and what became of each is written.
    fn sort_tag_round(&self, after: i64, limit: usize, stopped: &dyn Fn() -> bool) -> rusqlite::Result<Round> {
        let waiting: Vec<Waiting> = self
            .db
            .prepare_cached(
                "SELECT p.track_id, CASE WHEN t.id IS NOT NULL THEN f.path END, f.container,
                        coalesce(t.artist, ''), coalesce(t.album_credit, ''),
                        coalesce(t.reachable, 1) <> 0 AND coalesce(r.reachable, 1) <> 0, r.path
                 FROM artist_sort_pending p
                 LEFT JOIN tracks t ON t.id = p.track_id
                 LEFT JOIN scanned_files f ON f.track_id = p.track_id
                 LEFT JOIN roots r ON r.id = f.root_id
                 WHERE p.track_id > ?1
                 ORDER BY p.track_id LIMIT ?2",
            )?
            .query_map(params![after, limit as i64], |r| {
                Ok(Waiting { id: r.get(0)?, path: r.get(1)?, container: r.get(2)?, artist: r.get(3)?, credit: r.get(4)?, reachable: r.get(5)?, root: r.get(6)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut round = Round { last: after, outcomes: Vec::with_capacity(waiting.len()), end: waiting.len() < limit, stopped: false, refused_roots: Vec::new() };
        // The files are opened outside the write lock: a slow disk does not
        // hold up the window's own writes.
        for track in waiting {
            let outcome = match (&track.path, &track.container) {
                // A track that is gone, or whose file is no longer listed,
                // has nothing to read; one inside another file was read
                // with it.
                (None, _) | (Some(_), Some(_)) => Outcome::Settled,
                (Some(_), None) if !track.reachable => Outcome::Kept { refused: false },
                (Some(path), None) => {
                    if stopped() {
                        round.stopped = true;
                        break;
                    }
                    match chilpa_tags::tags_only(Path::new(path)) {
                        Ok(tags) => {
                            let (artist_sort, album_sort) = sorts_of(&tags, &track.artist, &track.credit);
                            Outcome::Read(artist_sort, album_sort)
                        }
                        Err(error) if error.is_io() => {
                            if let Some(root) = track.root.as_ref().filter(|root| !round.refused_roots.contains(root)) {
                                round.refused_roots.push(root.clone());
                            }
                            Outcome::Kept { refused: true }
                        }
                        Err(_) => Outcome::Settled,
                    }
                }
            };
            round.last = track.id;
            round.outcomes.push((track.id, outcome));
        }
        round.end &= !round.stopped;
        if round.outcomes.is_empty() {
            return Ok(round);
        }
        let tx = self.own_transaction()?;
        for (id, outcome) in &round.outcomes {
            match outcome {
                Outcome::Read(artist_sort, album_sort) => {
                    let changed = tx
                        .prepare_cached("UPDATE tracks SET artist_sort = ?2, album_artist_sort = ?3 WHERE id = ?1 AND (artist_sort <> ?2 OR album_artist_sort <> ?3)")?
                        .execute(params![id, artist_sort, album_sort])?;
                    if changed > 0 {
                        tx.prepare_cached(
                            "INSERT INTO artist_sort_stale(name)
                             SELECT trim(artist) FROM tracks WHERE id = ?1 UNION ALL SELECT trim(album_credit) FROM tracks WHERE id = ?1",
                        )?
                        .execute([id])?;
                    }
                }
                Outcome::Settled => {}
                Outcome::Kept { .. } => continue,
            }
            tx.prepare_cached("DELETE FROM artist_sort_pending WHERE track_id = ?1")?.execute([id])?;
        }
        tx.finish()?;
        Ok(round)
    }
}
