//! Settings kept without waiting for the disk.
//!
//! A preference is in force the moment it is kept: every read answers it. One
//! thread writes the file after, the last text only, however many were kept
//! meanwhile. A write that fails leaves the text here, where reads still find
//! it, and it goes again with the next one or at the end.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

struct Held { text: String, turn: u64, failed: bool }

#[derive(Default)]
struct Pending { files: HashMap<PathBuf, Held>, turn: u64 }

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static MOVED: Condvar = Condvar::new();
/// No thread could be started: what waits is written by whoever flushes.
static ALONE: AtomicBool = AtomicBool::new(false);
/// Whoever replaces a file holds this, so an older text never lands last.
/// Taken before `checked::WRITER`, never after it.
static DISK: Mutex<()> = Mutex::new(());

fn pending() -> MutexGuard<'static, Option<Pending>> { PENDING.lock().unwrap_or_else(|e| e.into_inner()) }

pub(super) fn disk() -> MutexGuard<'static, ()> { DISK.lock().unwrap_or_else(|e| e.into_inner()) }

/// What `file` will say, when it does not say it yet.
pub(super) fn held(file: &Path) -> Option<String> {
    pending().as_ref()?.files.get(file).map(|held| held.text.clone())
}

/// Which text of `file` waits, when one does.
pub(super) fn turn(file: &Path) -> Option<u64> { pending().as_ref()?.files.get(file).map(|held| held.turn) }

/// A whole text reached the disk under `disk()`: nothing is left to write.
pub(super) fn written(file: &Path) {
    if let Some(pending) = pending().as_mut() { pending.files.remove(file); }
    MOVED.notify_all();
}

pub(super) fn keep(file: &Path, text: String) {
    {
        let mut pending = pending();
        let pending = pending.get_or_insert_with(Pending::default);
        pending.turn += 1;
        let turn = pending.turn;
        for held in pending.files.values_mut() { held.failed = false; }
        pending.files.insert(file.to_path_buf(), Held { text, turn, failed: false });
    }
    MOVED.notify_all();
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let started = std::thread::Builder::new().name("chilpa-settings".into()).spawn(|| loop {
            let mut waiting = pending();
            while !waiting.as_ref().is_some_and(|p| p.files.values().any(|held| !held.failed)) {
                waiting = MOVED.wait(waiting).unwrap_or_else(|e| e.into_inner());
            }
            drop(waiting);
            write_one(super::checked::write);
        });
        if let Err(error) = started {
            ALONE.store(true, Ordering::Release);
            eprintln!("settings: they are written at the end only: {error}");
        }
    });
}

/// Writes one text that waits. Answers whether there was one.
fn write_one(write: impl FnOnce(&Path, &str) -> io::Result<()>) -> bool {
    let _disk = disk();
    let next = pending().as_ref().and_then(|p| p.files.iter().find(|(_, held)| !held.failed)
        .map(|(file, held)| (file.clone(), held.text.clone(), held.turn)));
    let Some((file, text, turn)) = next else { return false };
    let wrote = write(&file, &text);
    if let Err(error) = &wrote { eprintln!("settings: they could not be written: {error}"); }
    if let Some(pending) = pending().as_mut() {
        // A text kept while this one was written is still to be.
        if pending.files.get(&file).is_some_and(|held| held.turn == turn) {
            if wrote.is_ok() { pending.files.remove(&file); }
            else if let Some(held) = pending.files.get_mut(&file) { held.failed = true; }
        }
    }
    MOVED.notify_all();
    true
}

/// Waits until everything kept is on the disk, at most this long. Answers
/// whether it is.
pub fn flush(patience: Duration) -> bool {
    let until = Instant::now() + patience;
    let mut waiting = pending();
    // What failed before gets one more try.
    if let Some(pending) = waiting.as_mut() { for held in pending.files.values_mut() { held.failed = false; } }
    if ALONE.load(Ordering::Acquire) {
        drop(waiting);
        while write_one(super::checked::write) {}
        waiting = pending();
    }
    MOVED.notify_all();
    loop {
        let Some(files) = waiting.as_ref().map(|p| &p.files) else { return true };
        if files.is_empty() { return true; }
        if files.values().all(|held| held.failed) { return false; }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() { return false; }
        waiting = MOVED.wait_timeout(waiting, left).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// What waits is the process's: one test at a time holds it.
#[cfg(test)]
pub(super) fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::super::{checked, load_from};
    use super::*;

    const LONG: Duration = Duration::from_secs(20);


    fn kept(file: &Path, key: &str) -> Option<String> { load_from(file).window.get(key).cloned() }

    #[test]
    fn a_preference_is_in_force_while_the_disk_is_still_busy() {
        let _alone = alone();
        let dir = tempfile::tempdir().unwrap(); let file = dir.path().join("settings.conf");
        std::fs::write(&file, "ui.old = 1\n").unwrap();
        // The disk is busy with another write for as long as this is held.
        let busy = disk();
        let (done, answered) = std::sync::mpsc::channel();
        let other = file.clone();
        std::thread::spawn(move || {
            for turn in 0..50 { checked::keep_value_at(&other, "ui.panel", &turn.to_string()).unwrap(); }
            done.send((kept(&other, "ui.panel"), kept(&other, "ui.old"))).unwrap();
        });
        let read = answered.recv_timeout(Duration::from_secs(5)).expect("keeping a preference waited for the disk");
        assert_eq!(read, (Some("49".into()), Some("1".into())));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ui.old = 1\n", "nothing was written yet");
        assert!(!flush(Duration::from_millis(50)), "it says when it is not on the disk");
        drop(busy);
        assert!(flush(LONG));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ui.old = 1\nui.panel = 49\n");
        assert!(held(&file).is_none());
    }

    #[test]
    fn a_checked_write_carries_what_was_kept_before_it() {
        let _alone = alone();
        let dir = tempfile::tempdir().unwrap(); let file = dir.path().join("settings.conf");
        for round in 0..40 {
            let value = round.to_string();
            checked::keep_value_at(&file, "ui.kept", &value).unwrap();
            checked::update_value_at(&file, "ui.checked", |_| Ok((value.clone(), ()))).unwrap();
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(text.contains(&format!("ui.kept = {value}\n")) && text.contains(&format!("ui.checked = {value}\n")), "{text}");
        }
        assert!(flush(LONG));
        assert_eq!((kept(&file, "ui.kept"), kept(&file, "ui.checked")), (Some("39".into()), Some("39".into())));
    }

    #[test]
    fn a_write_that_fails_is_still_read_and_goes_at_the_end() {
        let _alone = alone();
        let dir = tempfile::tempdir().unwrap();
        // The folder's name is taken by a file, so nothing can be written in it.
        let folder = dir.path().join("config"); std::fs::write(&folder, "").unwrap();
        let file = folder.join("settings.conf");
        keep(&file, "ui.panel = open\n".into());
        assert!(!flush(LONG));
        assert_eq!(kept(&file, "ui.panel").as_deref(), Some("open"));
        std::fs::remove_file(&folder).unwrap();
        assert!(flush(LONG));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ui.panel = open\n");
    }

    #[test]
    fn a_damaged_file_is_not_replaced() {
        let _alone = alone();
        let dir = tempfile::tempdir().unwrap(); let file = dir.path().join("settings.conf");
        std::fs::write(&file, b"\xff").unwrap();
        assert!(checked::keep_value_at(&file, "ui.panel", "open").is_err());
        assert!(held(&file).is_none());
        assert_eq!(std::fs::read(&file).unwrap(), b"\xff");
    }
}
