//! One copy, from its source to its staged file, and what a sync does with a file it cannot copy.
use crate::{conflict, invalid, model::Source, state::Pending, transport::Transport, AssetKind, Cancellation, Error, RelativePath, Render, Result};
use std::collections::BTreeSet;

/// Why a file stayed out of a sync that went on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// The file on this computer could not be read, or changed while it was.
    Source,
    /// The storage does not take a file of this name or size.
    Refused,
    /// What the storage gives back is not what was sent.
    Verification,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub path: RelativePath,
    pub kind: AssetKind,
    /// It was to take the place of an older copy.
    pub replaces: bool,
    pub title: String,
    pub artist: String,
    pub reason: SkipReason,
    pub detail: String,
}

/// What an approved sync did beyond its plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub skipped: Vec<Skipped>,
    /// Removals not done, because what was to take the file's place was skipped.
    pub kept_removals: usize,
    /// Bytes copied to stay, each file once.
    pub written: u64,
}

pub(crate) enum Staged { Ready, Failed(SkipReason, Error) }

/// Only an answer about this one file. A full, read-only or disconnected storage stops the sync.
fn refused(error: &Error) -> bool {
    use std::io::ErrorKind::{FileTooLarge, InvalidFilename, InvalidInput};
    matches!(error, Error::Io(error) if matches!(error.kind(), FileTooLarge | InvalidFilename | InvalidInput))
}

/// Writes the staged file and gives `pending` the digest of what was read. A failure of the source
/// or of this file alone comes back as `Failed`; any other one is the storage's and is an error.
/// `report` gets the bytes written, then, with `verify`, the bytes read back.
pub(crate) fn stage(transport: &mut dyn Transport, pending: &mut Pending, render: Option<&dyn Render>, verify: bool,
    cancel: &Cancellation, report: &mut (dyn FnMut(u64, bool) + Send)) -> Result<Staged> {
    let stage = pending.stage.clone();
    let operation = &mut pending.operation;
    let wanted = operation.desired.as_mut().ok_or_else(|| invalid("sync operation has nothing to copy"))?;
    let source = operation.source.as_ref().ok_or_else(|| invalid("sync operation has no source"))?;
    if let Some(parent) = stage.parent() {
        if let Err(error) = transport.create_dir_all(&parent) {
            return if refused(&error) { Ok(Staged::Failed(SkipReason::Refused, error)) } else { Err(error) };
        }
    }
    // A remote source is as long as what arrived, not as its owner said at review.
    if let Source::Remote { recipe } = source {
        if let Some(length) = render.and_then(|render| render.arrived(recipe)) {
            wanted.source_stamp = wanted.source_stamp.as_ref().map(|stamp| stamp.sized(length));
        }
    }
    let mut input = match source.reader(render) { Ok(input) => input, Err(error) => return Ok(Staged::Failed(SkipReason::Source, error)) };
    let mut hashed = crate::source::DigestReader::new(&mut input, cancel);
    let written = transport.write_new(&stage, &mut hashed, wanted.size(), cancel, &mut |bytes| report(bytes, false));
    cancel.check()?;
    let end = hashed.end();
    let digest = hashed.finish();
    // The storage only saw the reader stop: whose fault it was is known here.
    let source_fault = end == crate::source::End::Failed || digest.size > wanted.size()
        || (end == crate::source::End::Reached && digest.size != wanted.size());
    if let Err(error) = written {
        return if source_fault { Ok(Staged::Failed(SkipReason::Source, error)) }
            else if refused(&error) { Ok(Staged::Failed(SkipReason::Refused, error)) }
            else { Err(error) };
    }
    if let Err(error) = input.check() { return Ok(Staged::Failed(SkipReason::Source, error)); }
    if digest.size != wanted.size() || wanted.fingerprint.as_ref().is_some_and(|expected| expected != &digest) {
        return Ok(Staged::Failed(SkipReason::Source, conflict("sync source changed after review")));
    }
    wanted.fingerprint = Some(digest);
    let expected = wanted.fingerprint.as_ref();
    let valid = if verify { transport.verify(&stage, cancel, &mut |bytes| report(bytes, true))?.as_ref() == expected }
        else { crate::engine::matches_metadata(transport, &stage, expected)? };
    if !valid {
        return Ok(Staged::Failed(SkipReason::Verification, conflict(format!("transferred bytes failed verification at {}", operation.path))));
    }
    Ok(Staged::Ready)
}

/// A playlist without the tracks this sync skipped; one whose older copy stays names that copy.
/// `None` when it names none of them.
pub(crate) fn without(playlist: &[u8], skipped: &BTreeSet<RelativePath>, older: impl Fn(&RelativePath) -> Option<RelativePath>) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(playlist).ok()?;
    let (mut kept, mut changed) = (String::with_capacity(text.len()), false);
    for line in text.lines() {
        let named = line.strip_prefix("../").and_then(|path| RelativePath::new(path).ok()).filter(|path| skipped.contains(path));
        match named {
            None => { kept.push_str(line); kept.push('\n'); }
            Some(path) => {
                changed = true;
                if let Some(older) = older(&path) { kept.push_str(&format!("../{older}\n")); }
            }
        }
    }
    changed.then(|| kept.into_bytes())
}

/// The free bytes a sync needs before it starts, given what each step writes and then frees, in
/// order: an update holds both copies until the new one is in place.
pub(crate) fn peak(steps: impl Iterator<Item = (u64, u64)>) -> u64 {
    let (mut held, mut peak) = (0i128, 0i128);
    for (writes, frees) in steps {
        held += i128::from(writes);
        peak = peak.max(held);
        held -= i128::from(frees);
    }
    u64::try_from(peak).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_peak_counts_what_leaves_only_after_it_left() {
        assert_eq!(peak([(10, 0), (0, 10)].into_iter()), 10);
        assert_eq!(peak([(0, 10), (10, 0)].into_iter()), 0);
        assert_eq!(peak([(10, 8), (10, 8)].into_iter()), 12, "an update holds both copies for a while");
        assert_eq!(peak([(0, 4), (10, 0)].into_iter()), 6);
        assert_eq!(peak([].into_iter()), 0);
    }

    #[test]
    fn a_playlist_drops_a_skipped_track_or_names_its_older_copy() {
        let path = |text: &str| RelativePath::new(text).unwrap();
        let list = b"#EXTM3U\n../Music/a.flac\n../Music/b.flac\n../Music/a.flac\n";
        assert_eq!(without(list, &BTreeSet::from([path("Music/c.flac")]), |_| None), None);
        assert_eq!(without(list, &BTreeSet::from([path("Music/a.flac")]), |_| None).unwrap(), b"#EXTM3U\n../Music/b.flac\n");
        assert_eq!(without(list, &BTreeSet::from([path("Music/a.flac")]), |_| Some(path("Music/old.flac"))).unwrap(),
            b"#EXTM3U\n../Music/old.flac\n../Music/b.flac\n../Music/old.flac\n");
    }
}
