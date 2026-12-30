//! What a finished sync says and offers: what it copied, what it left out, and the next step.
use super::{failure, Outcome, Service, SkippedRow, Status, UiError};
use chilpa_i18n as i18n;
use chilpa_sync::{SkipReason, Synced};
use serde_json::{json, Value};

impl Service {
    pub(super) fn finish_sync(&mut self, synced: Synced) {
        let updates = synced.skipped.iter().filter(|file| file.replaces).count();
        let status = &mut self.status;
        status.updates = status.updates.saturating_sub(updates);
        status.copies = status.copies.saturating_sub(synced.skipped.len() - updates);
        status.removals = status.removals.saturating_sub(synced.kept_removals);
        let covers = synced.skipped.iter().filter(|file| file.kind == chilpa_sync::AssetKind::Cover).count();
        status.covers = status.covers.saturating_sub(covers);
        status.skipped_count = synced.skipped.len();
        status.skipped = synced.skipped.into_iter().take(200).map(|file| SkippedRow {
            title: [file.title, file.artist].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" · "),
            reason: i18n::t(match file.reason {
                SkipReason::Source => i18n::mark("The file on this computer could not be read or changed after the review."),
                SkipReason::Refused => i18n::mark("The storage does not accept this file's name or size."),
                SkipReason::Verification => i18n::mark("The copy did not match the original."),
            }),
            detail: file.detail,
            path: file.path.to_string(),
        }).collect();
        status.written = synced.written;
        status.completed = status.total;
        status.phase = "done".into();
        status.plan.clear();
    }
    /// The storage of the last sync, when this system can eject it.
    fn ejectable(&self) -> bool {
        self.status.phase == "done" && !self.status.ejected && self.status.destination.starts_with("volume:") && chilpa_devices::eject::supported()
    }
    pub(in crate::device_sync) fn ending(&self) -> Value {
        let status = &self.status;
        if !matches!(status.phase.as_str(), "done" | "ejecting") { return Value::Null; }
        let copied = if status.written == 0 { String::new() } else { i18n::t_args("{} copied", &[&crate::device_sync::bytes(status.written)]) };
        let next = if status.ejected { i18n::t("You can disconnect the storage now. If the player does not show the new music, update its music library.") }
            // A mounted storage has to be ejected first, also where only the system can do it.
            else if status.destination.starts_with("volume:") { i18n::t("Eject the storage before you disconnect it. If the player does not show the new music, update its music library.") }
            else { i18n::t("You can disconnect the player when no other program uses it. If it does not show the new music, update its music library.") };
        let skipped = if status.skipped_count == 0 { String::new() } else {
            i18n::tf("{} file was not copied. The next review tries it again.", "{} files were not copied. The next review tries them again.",
                status.skipped_count as i64, &[&status.skipped_count.to_string()])
        };
        json!({"copied":copied,"next":next,"skipped":skipped,"can_eject":self.ejectable()})
    }
    /// Hands the storage of the last sync back: written out, unmounted and safe to pull.
    pub fn eject(&mut self) -> Result<(), UiError> {
        self.idle()?;
        if !self.ejectable() { return Ok(()); }
        let (previous, storage) = (self.status.clone(), self.status.destination.clone());
        self.launch("ejecting", move |_, _, _| {
            let result = chilpa_devices::volumes::Volume::resolve(&storage).and_then(|volume| chilpa_devices::eject::eject(&volume));
            let error = result.err().map(|error| failure(i18n::mark("Chilpa could not eject the storage. Close what uses it and try again."), error));
            Ok(Outcome::Ejected(previous, storage, error))
        })
    }
    /// The end of the sync stays in view. The storage leaves the list here, so the connection
    /// change that follows finds nothing new and clears nothing.
    pub(super) fn finish_eject(&mut self, previous: Status, storage: &str, error: Option<UiError>) {
        self.status = previous;
        self.status.busy = false;
        self.status.error = error;
        if self.status.error.is_some() { return; }
        self.status.ejected = true;
        self.destinations.retain(|destination| destination.id != storage);
        self.align_destination();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_sync::work::{ChangeRow, Destination};
    use chilpa_sync::{AssetKind, RelativePath, Skipped};

    fn row(change: &'static str, path: &str) -> ChangeRow {
        ChangeRow { action: change.into(), change, playlist: false, kind: "media".into(), reason: String::new(), reason_label: String::new(), origin: String::new(),
            origin_label: String::new(), approval: String::new(), storage: false, title: String::new(), artist: String::new(), album: String::new(), size: String::new(), path: path.into() }
    }
    fn skipped(path: &str, replaces: bool) -> Skipped {
        Skipped { path: RelativePath::new(path).unwrap(), kind: AssetKind::Media, replaces, title: "Song".into(), artist: "Artist".into(), reason: SkipReason::Refused, detail: "too long".into() }
    }
    fn service() -> Service {
        let mut service = Service::new("absent-library".into(), "absent-profiles".into());
        service.rows = vec![row("copy", "Music/a"), row("update", "Music/b"), row("copy", "Music/c"), row("remove", "Music/d")];
        (service.status.copies, service.status.updates, service.status.removals, service.status.total) = (2, 1, 1, 4);
        service
    }

    #[test]
    fn the_end_counts_only_what_was_done_and_names_what_was_not() {
        let mut service = service();
        // Leaving the view lets go of the rows while the sync goes on.
        service.rows = Vec::new();
        service.finish_sync(Synced { skipped: vec![skipped("Music/b", true), skipped("Music/c", false)], kept_removals: 1, written: 1 << 20 });
        let status = service.status();
        assert_eq!((status.copies, status.updates, status.removals, status.skipped_count), (1, 0, 0, 2));
        assert_eq!((status.skipped[0].title.as_str(), status.skipped[0].path.as_str()), ("Song · Artist", "Music/b"));
        let ending = service.ending();
        assert_eq!(ending["copied"], "1.0 MiB copied");
        assert_eq!(ending["skipped"], "2 files were not copied. The next review tries them again.");
        assert_eq!(ending["can_eject"], false, "a player has nothing to eject");
        assert!(ending["next"].as_str().unwrap().starts_with("You can disconnect the player"));
        service.status.destination = "volume:card".into();
        assert!(service.ending()["next"].as_str().unwrap().starts_with("Eject the storage before"), "also where Chilpa cannot eject it");
    }

    #[test]
    fn a_kind_of_change_filters_the_list_and_the_same_one_clears_it() {
        let mut service = service();
        service.show_changes("copy");
        assert_eq!(service.change_page(0, 200).iter().map(|row| row.path.as_str()).collect::<Vec<_>>(), ["Music/a", "Music/c"]);
        assert_eq!((service.shown_count(), service.change_count(), service.shown_changes()), (2, 4, "copy"));
        service.show_changes("copy");
        assert_eq!(service.shown_count(), 4);
        service.show_changes("anything");
        assert_eq!(service.shown_count(), 4);
    }

    #[test]
    fn an_ejected_storage_leaves_the_list_and_the_end_stays() {
        let mut service = service();
        service.status.destination = "volume:card".into();
        service.destinations = vec![Destination { id: "volume:card".into(), name: String::new(), storage: String::new(), available: String::new(), capacity: String::new(), writable: true, profiles: Vec::new() }];
        service.finish_sync(Synced::default());
        let previous = service.status.clone();
        service.finish_eject(previous.clone(), "volume:card", Some(failure("busy", "")));
        assert!(!service.status.ejected && service.destinations.len() == 1 && service.status.error.is_some());
        service.finish_eject(previous, "volume:card", None);
        assert!(service.status.ejected && service.destinations.is_empty());
        assert_eq!((service.status.phase.as_str(), service.ending()["can_eject"].as_bool()), ("done", Some(false)));
    }
}
