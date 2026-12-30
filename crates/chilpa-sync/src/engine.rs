use crate::{conflict, invalid, state::Pending, transport::Transport, Cancellation, Plan, Progress,
    RelativePath, Result, State, Target};

fn marker() -> RelativePath { RelativePath::new(".chilpa-sync/identity.json").unwrap() }

pub fn inspect_target(transport: &mut dyn Transport, cancel: &Cancellation) -> Result<Option<Target>> {
    let Some(info) = transport.stat(&marker())? else { return Ok(None) };
    if info.directory || info.size > 4096 { return Err(invalid("damaged sync identity")); }
    struct Bounded(Vec<u8>);
    impl std::io::Write for Bounded {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if self.0.len().saturating_add(b.len()) > 4096 { return Err(std::io::Error::other("sync identity exceeds 4 KiB")); }
            self.0.extend_from_slice(b); Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let mut raw = Bounded(Vec::new());
    transport.read(&marker(), &mut raw, cancel)?;
    parse_target_identity(&raw.0).map(Some)
}

/// I validate the same bounded marker for read-only discovery and exclusive sessions.
pub fn parse_target_identity(bytes: &[u8]) -> Result<Target> {
    if bytes.len() > 4096 { return Err(invalid("sync identity exceeds 4 KiB")); }
    let target: Target = serde_json::from_slice(bytes).map_err(|_| invalid("damaged sync identity"))?;
    target.validate()?;
    Ok(target)
}

pub(crate) fn check_target(transport: &mut dyn Transport, target: &Target, cancel: &Cancellation) -> Result<()> {
    if inspect_target(transport, cancel)?.as_ref().map(|t| &t.id) != Some(&target.id) {
        return Err(conflict("the selected storage changed or disconnected"));
    }
    Ok(())
}

/// I write identity once per selected root, so ports, drive letters and MTP handles are irrelevant.
pub fn pair(state: &mut State, transport: &mut dyn Transport, name: &str, cancel: &Cancellation) -> Result<Target> {
    transport.set_cancellation(cancel);
    cancel.check()?;
    let target = if let Some(target) = inspect_target(transport, cancel)? { target } else {
        if state.target()?.is_some() { return Err(conflict("the paired storage identity is missing")); }
        if name.trim().is_empty() || name.len() > 256 { return Err(invalid("a sync storage needs a name of 1 to 256 bytes")); }
        let target = Target { version:1, id:crate::token(), name:name.trim().into() };
        let bytes = serde_json::to_vec(&target).map_err(|e| invalid(e.to_string()))?;
        transport.create_dir_all(&RelativePath::new(".chilpa-sync")?)?;
        let stage = RelativePath::new(format!(".chilpa-sync/identity-{}.tmp", crate::token()))?;
        transport.write_new(&stage, &mut bytes.as_slice(), bytes.len() as u64, cancel, &mut |_| ())?;
        let expected = crate::model::fingerprint(&mut bytes.as_slice(), cancel)?;
        if transport.fingerprint(&stage, cancel)?.as_ref() != Some(&expected) { return Err(conflict("storage identity failed verification")); }
        transport.rename_new(&stage, &marker())?;
        target
    };
    state.bind(&target)?;
    Ok(target)
}

/// I run one step where an operation lives: in the sync root, or on the whole storage.
pub(crate) fn scoped<T>(transport: &mut dyn Transport, storage: bool, step: impl FnOnce(&mut dyn Transport) -> Result<T>) -> Result<T> {
    if !storage { return step(transport); }
    let (mut step, mut output) = (Some(step), None);
    let reached = transport.with_storage(&mut |whole: &mut dyn Transport, _prefix: &RelativePath| -> Result<()> {
        if let Some(step) = step.take() { output = Some(step(whole)?); }
        Ok(())
    })?;
    if !reached { return Err(conflict("this storage cannot be reached outside its sync folder")); }
    output.ok_or_else(|| conflict("the storage step did not run"))
}

/// A size-only fingerprint names a file Chilpa never read: I compare its size, not its bytes.
fn observe(transport: &mut dyn Transport, path: &RelativePath, expected: Option<&crate::Fingerprint>, cancel: &Cancellation) -> Result<Option<crate::Fingerprint>> {
    if !expected.is_some_and(crate::Fingerprint::is_size_only) { return transport.fingerprint(path, cancel); }
    match transport.stat(path)? {
        Some(entry) if entry.directory => Err(conflict(format!("a directory occupies {path}"))),
        found => Ok(found.map(|entry| crate::Fingerprint::size_only(entry.size))),
    }
}

fn discard_stage(transport: &mut dyn Transport, pending: &Pending) -> Result<()> {
    if let Some(info) = transport.stat(&pending.stage)? {
        if info.directory { return Err(conflict("a directory occupies sync staging")); }
        transport.remove_file(&pending.stage)?;
    }
    Ok(())
}

/// A journaled step at the path the storage spells now. Its stage and backup sit beside its file,
/// so they follow the file's folder; a legacy journal keeps them in sync metadata.
fn spelled(spelling: &mut crate::spelling::Resolver, transport: &mut dyn Transport, pending: &Pending) -> Result<Pending> {
    let path = spelling.resolve(transport, &pending.operation.path)?;
    if path == pending.operation.path { return Ok(pending.clone()); }
    let beside = |sibling: &RelativePath| match (sibling.parent() == pending.operation.path.parent(), path.parent()) {
        (true, Some(folder)) => RelativePath::new(format!("{folder}/{}", sibling.filename())),
        _ => Ok(sibling.clone()),
    };
    Ok(Pending { stage: beside(&pending.stage)?, backup: beside(&pending.backup)?,
        operation: crate::state::Operation { path, ..pending.operation.clone() } })
}

/// I reconcile the journal against bytes on the device, including the crash window between
/// a successful rename and its local database commit. I never infer success from a lost reply.
pub fn recover(state: &mut State, transport: &mut dyn Transport, cancel: &Cancellation) -> Result<usize> {
    transport.set_cancellation(cancel);
    transport.end_review();
    let target = state.target()?.ok_or_else(|| invalid("pair a storage before recovery"))?;
    check_target(transport, &target, cancel)?;
    let mut recovered = 0;
    // One per scope: the sync root and the whole storage list different folders.
    let mut spelling = [crate::spelling::Resolver::default(), crate::spelling::Resolver::default()];
    for (position, journaled) in state.pending()? {
        cancel.check()?;
        check_target(transport, &target, cancel)?;
        let storage = journaled.operation.storage;
        // Another writer may have created a folder of this path in other case since the review.
        let pending = scoped(transport, storage, |t| spelled(&mut spelling[usize::from(storage)], t, &journaled))?;
        let operation = &pending.operation;
        // What leaves is recorded under the journal's path, where this profile's row is.
        let leaving = crate::state::Operation { desired: None, ..journaled.operation.clone() };
        let (actual, backup) = scoped(transport, storage, |t| Ok((observe(t, &operation.path, operation.previous.as_ref(), cancel)?,
            observe(t, &pending.backup, operation.previous.as_ref(), cancel)?)))?;
        if backup.is_some() && backup != operation.previous { return Err(conflict(format!("sync backup changed at {}", pending.backup))); }
        let wanted = operation.desired.as_ref().and_then(|m| m.fingerprint.as_ref());
        let published = match wanted {
            Some(wanted) => actual.as_ref() == Some(wanted),
            // A completed removal can have lost its backup already, just before journal cleanup.
            None => operation.desired.is_none() && actual.is_none(),
        };
        if published {
            state.published(if operation.desired.is_some() { operation } else { &leaving })?;
            scoped(transport, storage, |t| {
                t.published(&operation.path, cancel)?;
                if backup.is_some() { t.remove_file(&pending.backup)?; }
                discard_stage(t, &pending)
            })?;
        } else if actual == operation.previous && backup.is_none() {
            scoped(transport, storage, |t| discard_stage(t, &pending))?;
        } else if actual.is_none() && backup.is_some() {
            scoped(transport, storage, |t| { t.rename_new(&pending.backup, &operation.path)?; discard_stage(t, &pending) })?;
        } else if backup.is_none() {
            // Another writer filled the path before this step moved anything: a rename does not
            // replace an existing file (on a card without exclusive renames, only a writer racing
            // its check could be replaced), so this step never published. Its file stays; the next
            // review sees it.
            scoped(transport, storage, |t| discard_stage(t, &pending))?;
        } else {
            // This step moved its previous file aside and another writer refilled the path. The
            // backup holds only a file of this profile that was leaving, so the step ends here.
            state.published(&leaving)?;
            scoped(transport, storage, |t| { t.remove_file(&pending.backup)?; discard_stage(t, &pending) })?;
        }
        state.finished(position)?;
        recovered += 1;
    }
    Ok(recovered)
}

/// `approved_plan` binds the confirmation to this exact preview. Removal needs a separate
/// explicit approval, and it remains limited to paths recorded by this profile.
pub fn synchronize(state: &mut State, transport: &mut dyn Transport, plan: &Plan,
    approved_plan: &str, approve_removals: bool, cancel: &Cancellation, progress: &mut (dyn FnMut(Progress) + Send)) -> Result<()> {
    synchronize_with_verification(state, transport, plan, approved_plan, approve_removals, false, cancel, progress)
}

/// One approval for every removal: the single-computer path the diagnostic client keeps.
pub fn synchronize_with_verification(state: &mut State, transport: &mut dyn Transport, plan: &Plan,
    approved_plan: &str, approve_removals: bool, verify_copies: bool, cancel: &Cancellation,
    progress: &mut (dyn FnMut(Progress) + Send)) -> Result<()> {
    let approvals = crate::Approvals { managed: approve_removals, other: false, foreign: false };
    synchronize_with_approvals(state, transport, plan, approved_plan, approvals, verify_copies, cancel, progress).map(|_| ())
}

/// Each group of removals needs its own approval. Copied bytes are read back only when
/// requested; removing managed files never downloads audio.
///
/// A file that fails by itself is skipped and comes back in the list; a storage that fails, fills
/// up or disconnects stops the sync, whose journal then waits for `recover`.
pub fn synchronize_with_approvals(state: &mut State, transport: &mut dyn Transport, plan: &Plan,
    approved_plan: &str, approvals: crate::Approvals, verify_copies: bool, cancel: &Cancellation,
    progress: &mut (dyn FnMut(Progress) + Send)) -> Result<crate::Synced> {
    transport.set_cancellation(cancel);
    transport.end_review();
    let removals = plan.removals();
    if approved_plan != plan.id() || (removals.managed > 0 && !approvals.managed) || (removals.other > 0 && !approvals.other)
        || (removals.foreign > 0 && !approvals.foreign) {
        return Err(conflict("this sync preview has not been approved"));
    }
    if state.target()?.as_ref().map(|t| &t.id) != Some(&plan.target.id) || state.revision()? != plan.revision {
        return Err(conflict("the sync profile changed after this preview"));
    }
    check_target(transport, &plan.target, cancel)?;
    if let Some(shared) = &plan.shared { crate::registry::expect_revision(transport, shared.base_revision, cancel)?; }
    cancel.check()?;
    for source in plan.source_guards.iter().chain(plan.operations.iter().filter_map(|op| op.source.as_ref())) {
        cancel.check()?; source.check()?;
    }
    if plan.operations.is_empty() { return finish(state, transport, plan, &Left::default(), cancel).map(|()| crate::Synced::default()); }
    let free = transport.available_bytes()?;
    // What a remote source measures, rather than what its owner said, is what gets written.
    let sizes: Vec<u64> = plan.operations.iter().map(|op| match (&op.source, &op.desired) {
        (_, None) => 0,
        (Some(crate::model::Source::Remote { recipe }), Some(wanted)) => plan.render.as_deref().and_then(|render| render.arrived(recipe)).unwrap_or(wanted.size()),
        (_, Some(wanted)) => wanted.size(),
    }).collect();
    let steps = plan.operations.iter().zip(&sizes).map(|(op, size)| (*size, op.previous.as_ref().map_or(0, |previous| previous.size)));
    let reserve = if plan.operations.iter().any(|op| op.desired.is_some()) { crate::SPACE_RESERVE } else { 0 };
    let required = crate::transfer::peak(steps).saturating_add(reserve);
    if free < required { return Err(crate::Error::Space { required, available:free }); }
    let passes = if verify_copies { 2 } else { 1 };
    let (total_files, total_bytes) = (plan.actions().len(), sizes.iter().fold(0u64, |sum, size| sum.saturating_add(size.saturating_mul(passes))));
    let at = |completed_files: usize, path: &RelativePath, done_bytes: u64, transferred_bytes: u64, verifying: bool|
        Progress { completed_files, total_files, current_path:path.to_string(), transferred_bytes, verifying, done_bytes, total_bytes };
    for operation in &plan.operations {
        cancel.check()?;
        progress(at(0, &operation.path, 0, 0, false));
        if !scoped(transport, operation.storage, |t| matches_metadata(t, &operation.path, operation.previous.as_ref()))? {
            return Err(conflict(format!("device content changed after preview at {}", operation.path)));
        }
    }
    state.start(&plan.operations)?;
    let pending = state.pending()?;
    let mut left = Left::default();
    let (mut synced, mut emptied) = (crate::Synced::default(), std::collections::BTreeSet::new());
    let mut done = 0u64;
    for (index, (position, pending)) in pending.iter().enumerate() {
        cancel.check()?;
        check_target(transport, &plan.target, cancel)?;
        progress(at(index, &pending.operation.path, done, 0, false));
        let share = sizes[index].saturating_mul(passes);
        if pending.operation.storage {
            let operation = &pending.operation;
            // A removal outside the sync root: the same journal and steps, on the storage's own paths.
            scoped(transport, true, |t| {
                if !matches_metadata(t, &operation.path, operation.previous.as_ref())? {
                    return Err(conflict(format!("device content changed before publication at {}", operation.path)));
                }
                t.rename_new(&operation.path, &pending.backup)?;
                if t.stat(&operation.path)?.is_some() { return Err(conflict(format!("published device content failed verification at {}", operation.path))); }
                Ok(())
            })?;
            state.published(operation)?;
            scoped(transport, true, |t| { t.published(&operation.path, cancel)?; t.remove_file(&pending.backup) })?;
            state.finished(*position)?;
            progress(at(index + 1, &operation.path, done, 0, false));
            continue;
        }
        // What a skipped copy was to take the place of stays, and so does the cover beside it.
        if left.keeps(plan, index, &pending.operation) {
            state.finished(*position)?;
            left.untouched.insert(pending.operation.path.clone());
            synced.kept_removals += 1;
            progress(at(index + 1, &pending.operation.path, done, 0, false));
            continue;
        }
        let mut staged = pending.clone();
        if staged.operation.desired.is_some() {
            let rewritten = left.rewrite(plan, &mut staged.operation, cancel)?;
            let path = staged.operation.path.clone();
            let size = sizes[index];
            let outcome = crate::transfer::stage(transport, &mut staged, plan.render.as_deref(), verify_copies, cancel, &mut |bytes, verifying| {
                let read = if verifying { size.saturating_add(bytes) } else { bytes };
                progress(at(index, &path, done.saturating_add(read.min(share)), bytes, verifying));
            })?;
            // The source is checked once more where nothing on the storage has moved yet.
            let outcome = match (outcome, &staged.operation.source) {
                (crate::transfer::Staged::Ready, Some(source)) => match source.check() {
                    Ok(()) => crate::transfer::Staged::Ready,
                    Err(error) => crate::transfer::Staged::Failed(crate::SkipReason::Source, error),
                },
                (outcome, _) => outcome,
            };
            if let crate::transfer::Staged::Failed(reason, error) = outcome {
                cancel.check()?;
                // Without a registry nothing says later that the file is missing: the sync stops.
                if plan.shared.is_none() { return Err(error); }
                discard_stage(transport, pending)?;
                state.finished(*position)?;
                left.skip(plan, &path);
                if let Some(crate::Action::Copy { info, replaces, .. }) = plan.actions().get(index) {
                    synced.skipped.push(crate::Skipped { path:path.clone(), kind:info.kind, replaces:*replaces, title:info.title.clone(), artist:info.artist.clone(), reason, detail:error.to_string() });
                }
                done = done.saturating_add(share);
                progress(at(index + 1, &path, done, 0, false));
                continue;
            }
            // The journal holds a digest where it held the bytes of a playlist it no longer writes.
            if rewritten { staged.operation.source = None; }
        }
        // The real digest becomes durable before any destination or backup rename.
        if staged.operation.desired.is_some() { state.staged(*position, &staged)?; }
        let operation = &staged.operation;
        cancel.check()?;
        check_target(transport, &plan.target, cancel)?;
        if !matches_metadata(transport, &operation.path, operation.previous.as_ref())? {
            return Err(conflict(format!("device content changed before publication at {}", operation.path)));
        }
        if operation.previous.is_some() {
            if let Some(parent) = pending.backup.parent() { transport.create_dir_all(&parent)?; }
            transport.rename_new(&operation.path, &pending.backup)?;
        }
        if operation.desired.is_some() {
            if let Some(parent) = operation.path.parent() { transport.create_dir_all(&parent)?; }
            transport.rename_new(&pending.stage, &operation.path)?;
        }
        if !matches_metadata(transport, &operation.path, operation.desired.as_ref().and_then(|m| m.fingerprint.as_ref()))? {
            return Err(conflict(format!("published device content failed verification at {}", operation.path)));
        }
        state.published(operation)?;
        transport.published(&operation.path, cancel)?;
        if operation.previous.is_some() { transport.remove_file(&pending.backup)?; }
        state.finished(*position)?;
        if operation.desired.is_none() { emptied.extend(operation.path.parent()); }
        synced.written = synced.written.saturating_add(operation.desired.as_ref().map_or(0, |m| m.size()));
        done = done.saturating_add(share);
        progress(at(index + 1, &operation.path, done, operation.desired.as_ref().map_or(0, |m| m.size()), false));
    }
    finish(state, transport, plan, &left, cancel)?;
    if plan.shared.is_some() { sweep(transport, emptied); }
    Ok(synced)
}

/// What a sync that skipped files leaves as it was.
#[derive(Default)]
struct Left {
    /// Paths whose copy was skipped.
    skipped: std::collections::BTreeSet<RelativePath>,
    /// Those, and the removals that were not done because of them.
    untouched: std::collections::BTreeSet<RelativePath>,
    /// Folders, without case, where an older copy stayed.
    folders: std::collections::BTreeSet<String>,
}
impl Left {
    fn skip(&mut self, plan: &Plan, path: &RelativePath) {
        self.skipped.insert(path.clone());
        self.untouched.insert(path.clone());
        // Covers leave before the music beside them, so their folders are known from here on.
        let older = plan.shared.iter().flat_map(|shared| &shared.follows).filter(|(_, newer)| *newer == path);
        self.folders.extend(older.filter_map(|(older, _)| older.parent()).map(|folder| crate::fold_case(folder.as_str())));
    }
    fn keeps(&self, plan: &Plan, index: usize, operation: &crate::state::Operation) -> bool {
        if self.skipped.is_empty() || operation.desired.is_some() { return false; }
        if plan.shared.as_ref().and_then(|shared| shared.follows.get(&operation.path)).is_some_and(|newer| self.skipped.contains(newer)) { return true; }
        let folder = operation.path.parent().map(|folder| crate::fold_case(folder.as_str())).unwrap_or_default();
        self.folders.contains(&folder) && matches!(plan.actions().get(index),
            Some(crate::Action::Remove { info, .. }) if info.kind == crate::AssetKind::Cover && info.reason == crate::Reason::Unselected)
    }
    /// A playlist names no file this sync did not place. True when it had to change for that.
    fn rewrite(&self, plan: &Plan, operation: &mut crate::state::Operation, cancel: &Cancellation) -> Result<bool> {
        let (Some(crate::model::Source::Bytes(bytes)), Some(shared)) = (&operation.source, &plan.shared) else { return Ok(false) };
        if self.skipped.is_empty() { return Ok(false); }
        let older = |newer: &RelativePath| shared.follows.iter().find(|(_, path)| *path == newer).map(|(older, _)| older.clone());
        let Some(bytes) = crate::transfer::without(bytes, &self.skipped, older) else { return Ok(false) };
        if let Some(wanted) = &mut operation.desired { wanted.fingerprint = Some(crate::model::fingerprint(&mut bytes.as_slice(), cancel)?); }
        operation.source = Some(crate::model::Source::Bytes(bytes));
        Ok(true)
    }
}

/// Folders of music or playlists this sync took the last file from go too, the deepest first. The
/// storage refuses one that holds anything; one that stays harms nothing, so no answer is an error.
fn sweep(transport: &mut dyn Transport, emptied: std::collections::BTreeSet<RelativePath>) {
    for folder in emptied.into_iter().rev() {
        let mut folder = Some(folder);
        while let Some(path) = folder.filter(|path| path.under("Music") || path.under("Playlists")) {
            if !transport.remove_empty_dir(&path).unwrap_or(false) { break; }
            folder = path.parent();
        }
    }
}

fn finish(state: &mut State, transport: &mut dyn Transport, plan: &Plan, left: &Left, cancel: &Cancellation) -> Result<()> {
    match &plan.shared { Some(shared) => crate::plan::finish(state, transport, shared, &left.skipped, &left.untouched, cancel), None => Ok(()) }
}

pub(crate) fn matches_metadata(transport: &mut dyn Transport, path: &RelativePath, expected: Option<&crate::Fingerprint>) -> Result<bool> {
    Ok(match (transport.stat(path)?, expected) {
        (None, None) => true,
        (Some(info), Some(expected)) => !info.directory && info.size == expected.size,
        _ => false,
    })
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
