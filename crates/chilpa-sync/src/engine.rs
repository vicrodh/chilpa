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
    synchronize_with_approvals(state, transport, plan, approved_plan, approvals, verify_copies, cancel, progress)
}

/// Each group of removals needs its own approval. Copied bytes are read back only when
/// requested; removing managed files never downloads audio.
pub fn synchronize_with_approvals(state: &mut State, transport: &mut dyn Transport, plan: &Plan,
    approved_plan: &str, approvals: crate::Approvals, verify_copies: bool, cancel: &Cancellation,
    progress: &mut (dyn FnMut(Progress) + Send)) -> Result<()> {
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
    if plan.operations.is_empty() { return finish(state, transport, plan, cancel); }
    let free = transport.available_bytes()?;
    // What a remote source measures beyond what its owner said counts too.
    let longer = plan.operations.iter().filter_map(|op| match (&op.source, &op.desired) {
        (Some(crate::model::Source::Remote { recipe }), Some(wanted)) => plan.render.as_deref()?.arrived(recipe).map(|length| length.saturating_sub(wanted.size())),
        _ => None,
    }).fold(0u64, u64::saturating_add);
    let required = plan.required_bytes().saturating_add(longer);
    if free < required { return Err(crate::Error::Space { required, available:free }); }
    for operation in &plan.operations {
        cancel.check()?;
        progress(Progress { completed_files:0, total_files:plan.actions().len(), current_path:operation.path.to_string(), transferred_bytes:0, verifying:false });
        if !scoped(transport, operation.storage, |t| matches_metadata(t, &operation.path, operation.previous.as_ref()))? {
            return Err(conflict(format!("device content changed after preview at {}", operation.path)));
        }
    }
    state.start(&plan.operations)?;
    let pending = state.pending()?;
    for (index, (position, pending)) in pending.iter().enumerate() {
        cancel.check()?;
        check_target(transport, &plan.target, cancel)?;
        if pending.operation.storage {
            let operation = &pending.operation;
            progress(Progress { completed_files:index, total_files:plan.actions().len(), current_path:operation.path.to_string(), transferred_bytes:0, verifying:false });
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
            progress(Progress { completed_files:index + 1, total_files:plan.actions().len(), current_path:operation.path.to_string(), transferred_bytes:0, verifying:false });
            continue;
        }
        let mut staged = pending.clone();
        let operation = &mut staged.operation;
        progress(Progress { completed_files:index, total_files:plan.actions().len(), current_path:operation.path.to_string(), transferred_bytes:0, verifying:false });
        if let Some(wanted) = &mut operation.desired {
            let source = operation.source.as_ref().ok_or_else(|| invalid("sync operation has no source"))?;
            if let Some(parent) = pending.stage.parent() { transport.create_dir_all(&parent)?; }
            // A remote source is as long as what arrived, not as its owner said at review.
            if let crate::model::Source::Remote { recipe } = source {
                if let Some(length) = plan.render.as_deref().and_then(|render| render.arrived(recipe)) {
                    wanted.source_stamp = wanted.source_stamp.as_ref().map(|stamp| stamp.sized(length));
                }
            }
            let mut input = source.reader(plan.render.as_deref())?;
            let mut hashed = crate::source::DigestReader::new(&mut input, cancel);
            let written = transport.write_new(&pending.stage, &mut hashed, wanted.size(), cancel, &mut |bytes| {
                progress(Progress { completed_files:index, total_files:plan.actions().len(),
                    current_path:operation.path.to_string(), transferred_bytes:bytes, verifying:false });
            });
            cancel.check()?;
            written?;
            let digest = hashed.finish();
            input.check()?;
            if digest.size != wanted.size() || wanted.fingerprint.as_ref().is_some_and(|expected| expected != &digest) {
                return Err(conflict("sync source changed after review"));
            }
            wanted.fingerprint = Some(digest);
            let valid = if verify_copies {
                transport.fingerprint_with_progress(&pending.stage, cancel, &mut |bytes| {
                    progress(Progress { completed_files:index, total_files:plan.actions().len(), current_path:operation.path.to_string(), transferred_bytes:bytes, verifying:true });
                })?.as_ref() == wanted.fingerprint.as_ref()
            } else { matches_metadata(transport, &pending.stage, wanted.fingerprint.as_ref())? };
            if !valid {
                return Err(conflict(format!("transferred bytes failed verification at {}", operation.path)));
            }
        }
        // The real digest becomes durable before any destination or backup rename.
        if operation.desired.is_some() { state.staged(*position, &staged)?; }
        let operation = &staged.operation;
        cancel.check()?;
        check_target(transport, &plan.target, cancel)?;
        if !matches_metadata(transport, &operation.path, operation.previous.as_ref())? {
            return Err(conflict(format!("device content changed before publication at {}", operation.path)));
        }
        if let Some(source) = &operation.source { source.check()?; }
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
        progress(Progress { completed_files:index + 1, total_files:plan.actions().len(),
            current_path:operation.path.to_string(), transferred_bytes:operation.desired.as_ref().map_or(0, |m| m.size()), verifying:false });
    }
    finish(state, transport, plan, cancel)
}

fn finish(state: &mut State, transport: &mut dyn Transport, plan: &Plan, cancel: &Cancellation) -> Result<()> {
    match &plan.shared { Some(shared) => crate::plan::finish(state, transport, shared, cancel), None => Ok(()) }
}

fn matches_metadata(transport: &mut dyn Transport, path: &RelativePath, expected: Option<&crate::Fingerprint>) -> Result<bool> {
    Ok(match (transport.stat(path)?, expected) {
        (None, None) => true,
        (Some(info), Some(expected)) => !info.directory && info.size == expected.size,
        _ => false,
    })
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
