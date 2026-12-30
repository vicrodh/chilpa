//! I turn a review into the counts and sizes the window shows before a sync.
use super::{Service, Status};
use crate::device_sync::work::Ready;

impl Status {
    /// Whether the job this status began with is a sync or the recovery of one.
    pub(in crate::device_sync) fn syncing(&self) -> bool { matches!(self.job.as_str(), "transferring" | "recovering") }
    /// Most of the music this computer keeps there would leave: worth a second look.
    pub(in crate::device_sync) fn most_leaves(&self) -> bool { self.leaving >= 25 && self.leaving.saturating_mul(2) > self.leaving_of }
    pub(super) fn forget_review(&mut self) {
        (self.adopted, self.released, self.covers, self.kept_covers, self.duplicates, self.kept_staged) = (0, 0, 0, 0, 0, 0);
        (self.removals_managed, self.removals_other, self.removals_foreign) = (0, 0, 0);
        (self.copy_bytes, self.removal_bytes, self.available_after) = (0, 0, 0);
        (self.leaving, self.leaving_of, self.too_large_count, self.skipped_count, self.written, self.ejected) = (0, 0, 0, 0, 0, false);
        self.too_large.clear();
        self.skipped.clear();
        self.covers_missing.clear();
        self.left_out.clear();
        self.left_out_count = 0;
    }
}

impl Service {
    pub(super) fn summarize(&mut self, ready: &Ready) {
        use chilpa_sync::{Action, AssetKind, Reason};
        let plan = &ready.plan;
        let (mut copy, mut removal, mut covers, mut duplicates) = (0u64, 0u64, 0usize, 0usize);
        for action in plan.actions() {
            match action {
                Action::Copy { bytes, info, .. } => { copy = copy.saturating_add(*bytes); if info.kind == AssetKind::Cover { covers += 1; } }
                Action::Remove { bytes, info, .. } => { removal = removal.saturating_add(*bytes); if info.reason == Reason::Duplicate { duplicates += 1; } }
            }
        }
        let counts = plan.removals();
        let status = &mut self.status;
        (status.removals_managed, status.removals_other, status.removals_foreign) = (counts.managed, counts.other, counts.foreign);
        (status.adopted, status.released, status.kept_staged, status.kept_covers) = (plan.adopted(), plan.released(), plan.kept_staged(), plan.kept_covers());
        (status.covers, status.duplicates, status.copy_bytes, status.removal_bytes) = (covers, duplicates, copy, removal);
        status.available_after = plan.available_bytes().saturating_sub(copy).saturating_add(removal);
        status.covers_missing = ready.covers_missing.iter().take(20).cloned().collect();
        status.left_out = ready.left_out.iter().take(20).cloned().collect();
        status.left_out_count = ready.left_out.len();
        (status.leaving, status.leaving_of) = plan.leaving();
        status.too_large = plan.too_large().iter().take(20).map(|track| track.title.clone()).collect();
        status.too_large_count = plan.too_large().len();
    }
}
