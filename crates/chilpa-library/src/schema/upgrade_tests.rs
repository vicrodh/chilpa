use super::*;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn fixture(path: &Path) {
    let db = Connection::open(path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, VERSION as usize - 1);
    db.execute_batch("INSERT INTO sources(id,provider,instance) VALUES(1,'local','default');
        INSERT INTO albums(id,title,album_artist) VALUES(1,'Record','Artist');
        INSERT INTO tracks(id,source_id,external_id,title,album_id,added_at) VALUES(1,1,'/fixture','Song',1,1);").unwrap();
}

fn verify(path: &Path) {
    let current = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let copied = Connection::open_with_flags(backup_path(path), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(current.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), VERSION);
    assert_eq!(copied.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), VERSION - 1);
    for db in [current, copied] {
        assert_eq!(db.query_row("SELECT title FROM tracks WHERE id=1", [], |row| row.get::<_, String>(0)).unwrap(), "Song");
        assert_eq!(db.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0)).unwrap(), "ok");
    }
}

#[test]
fn concurrent_upgrades_keep_one_pre_upgrade_backup() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    fixture(&path);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let workers: Vec<_> = (0..2).map(|_| {
        let (path, barrier) = (path.clone(), barrier.clone());
        std::thread::spawn(move || {
            barrier.wait();
            upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
        })
    }).collect();
    for worker in workers { worker.join().unwrap(); }
    verify(&path);
}

#[test]
fn child_opens_current_library() {
    let Some(path) = std::env::var_os("CHILPA_TEST_UPGRADE_LIBRARY") else { return };
    let ready = std::env::var_os("CHILPA_TEST_UPGRADE_READY").unwrap();
    std::fs::write(ready, b"ready").unwrap();
    upgrade::run(Path::new(&path), &mut |_| {}, &upgrade::Stop::default()).unwrap();
}

struct Children(Vec<Child>);
impl Drop for Children {
    fn drop(&mut self) {
        for child in &mut self.0 { let _ = child.kill(); let _ = child.wait(); }
    }
}

#[test]
fn separate_processes_wait_and_reread_schema_before_publishing_a_backup() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    fixture(&path);
    let held = upgrade::lock(&path).unwrap();
    let mut children = Children(Vec::new());
    let mut signals = Vec::new();
    for at in 0..2 {
        let ready = directory.path().join(format!("child-{at}.ready"));
        children.0.push(Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "schema::upgrade_tests::child_opens_current_library", "--test-threads=1"])
            .env("CHILPA_TEST_UPGRADE_LIBRARY", &path)
            .env("CHILPA_TEST_UPGRADE_READY", &ready)
            .stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap());
        signals.push(ready);
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while signals.iter().any(|path| !path.exists()) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(signals.iter().all(|path| path.exists()), "both fixture processes must start within the deadline");
    std::thread::sleep(Duration::from_millis(60));
    assert!(children.0.iter_mut().all(|child| child.try_wait().unwrap().is_none()), "the advisory lock holds both openers");
    // Complete the upgrade while both openers are waiting. Their initial
    // version reads must not cause a version-56 copy to replace this backup.
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    upgrade::backup(&db, &path).unwrap();
    migrate_locked(&db).unwrap();
    drop(db);
    let before = std::fs::read(backup_path(&path)).unwrap();
    drop(held);
    let deadline = Instant::now() + Duration::from_secs(10);
    for child in &mut children.0 {
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() { break status; }
            assert!(Instant::now() < deadline, "fixture opener exceeded its deadline");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(status.success(), "fixture opener must finish successfully");
    }
    assert_eq!(std::fs::read(backup_path(&path)).unwrap(), before);
    verify(&path);
    assert!(!std::fs::read_dir(directory.path()).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with(".library-upgrade-")));
}

#[test]
fn current_schema_readers_do_not_create_an_upgrade_lock() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, VERSION as usize);
    drop(db);
    drop(crate::Library::open_read_only(&path).unwrap());
    drop(crate::Library::open(&path).unwrap());
    assert!(!directory.path().join("library.db.upgrade-lock").exists());
}

#[test]
fn backup_context_retains_extended_io_failure_codes() {
    let original = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR_FSYNC), Some("disk I/O error".into()));
    let error = upgrade::backup_error(Path::new("fixture.db.before-upgrade"), original);
    assert_eq!(error.sqlite_error().unwrap().extended_code, rusqlite::ffi::SQLITE_IOERR_FSYNC);
    assert!(error.to_string().contains("disk I/O error"));
    assert!(!error.to_string().contains("Make room"));
}

#[test]
fn an_existing_backup_is_replaced_by_a_complete_pre_upgrade_wal_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("listener's library.db");
    fixture(&path);
    let destination = backup_path(&path);
    let previous = Connection::open(&destination).unwrap();
    previous.execute_batch("CREATE TABLE previous(value INTEGER); INSERT INTO previous VALUES(83); PRAGMA user_version=54;").unwrap();
    drop(previous);
    let old_bytes = std::fs::read(&destination).unwrap();
    let writer = Connection::open(&path).unwrap();
    apply_pragmas(&writer).unwrap();
    writer.execute_batch("INSERT INTO tracks(id,source_id,external_id,title,album_id,added_at) VALUES(2,1,'/second','Recent song',1,2);").unwrap();
    let wal = directory.path().join("listener's library.db-wal");
    assert!(std::fs::metadata(&wal).unwrap().len() > 0, "the snapshot includes committed WAL data");
    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    assert_ne!(std::fs::read(&destination).unwrap(), old_bytes);
    let copied = Connection::open_with_flags(&destination, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(copied.query_row("SELECT title FROM tracks WHERE id=2", [], |row| row.get::<_, String>(0)).unwrap(), "Recent song");
    drop(copied);
    drop(writer);
    verify(&path);
    assert!(!std::fs::read_dir(directory.path()).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with(".library-upgrade-")));
}

#[test]
fn a_backup_failure_keeps_the_previous_backup_and_cleans_private_staging() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    fixture(&path);
    let destination = backup_path(&path);
    let previous = Connection::open(&destination).unwrap();
    previous.execute_batch("CREATE TABLE previous(value INTEGER); INSERT INTO previous VALUES(91); PRAGMA user_version=54;").unwrap();
    drop(previous);
    let old_bytes = std::fs::read(&destination).unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA query_only=ON").unwrap();
    let error = upgrade::backup(&db, &path).unwrap_err();
    assert_eq!(error.sqlite_error_code(), Some(rusqlite::ErrorCode::ReadOnly));
    assert_eq!(std::fs::read(&destination).unwrap(), old_bytes);
    assert_eq!(db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), VERSION - 1);
    assert!(!std::fs::read_dir(directory.path()).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with(".library-upgrade-")));
}

#[cfg(unix)]
#[test]
fn a_published_backup_keeps_private_temporary_file_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    fixture(&path);
    let template = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
    let expected = template.as_file().metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(expected & 0o077, 0, "temporary files exclude group and other access");
    drop(template);
    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    let actual = std::fs::metadata(backup_path(&path)).unwrap().permissions().mode() & 0o777;
    assert_eq!(actual, expected, "publication preserves the earlier private backup permissions");
    verify(&path);
}

fn at(path: &Path, version: usize) {
    let db = Connection::open(path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, version);
    db.execute_batch("INSERT INTO sources(id,provider,instance) VALUES(1,'local','default');
        INSERT INTO tracks(id,source_id,external_id,title,added_at) VALUES(1,1,'/fixture','Song',1);").unwrap();
}

fn version_of(path: &Path) -> i64 {
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
        .query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap()
}

fn heard(path: &Path, stop: &upgrade::Stop, mut also: impl FnMut(&upgrade::Progress)) -> (rusqlite::Result<()>, Vec<upgrade::Progress>) {
    let mut seen = Vec::new();
    let result = upgrade::run(path, &mut |progress| { also(progress); seen.push(*progress); }, stop);
    (result, seen)
}

fn staging_left(directory: &Path) -> bool {
    std::fs::read_dir(directory).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with(".library-upgrade-"))
}

#[test]
fn the_version_is_the_number_of_steps() {
    assert_eq!(STEPS.len() as i64, VERSION);
}

#[test]
fn pending_names_only_an_older_library_and_writes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    assert_eq!(upgrade::pending(&path), None, "no file");
    assert!(!path.exists(), "asking does not create it");
    at(&path, 40);
    assert_eq!(upgrade::pending(&path), Some(upgrade::Pending { from: 40, to: VERSION }));
    let current = directory.path().join("current.db");
    drop(crate::Library::open(&current).unwrap());
    assert_eq!(upgrade::pending(&current), None, "current");
    let newer = directory.path().join("newer.db");
    Connection::open(&newer).unwrap().pragma_update(None, "user_version", VERSION + 1).unwrap();
    assert_eq!(upgrade::pending(&newer), None, "newer is its opener's error to say");
    assert_eq!(version_of(&path), 40);
    assert!(!directory.path().join("library.db.upgrade-lock").exists());
    assert!(!backup_path(&path).exists());
}

#[test]
fn the_observer_hears_every_step_in_order_and_ends_at_one() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 50);
    let (result, seen) = heard(&path, &upgrade::Stop::default(), |_| {});
    result.unwrap();
    assert_eq!(seen[0].phase, upgrade::Phase::BackingUp);
    // A step in parts is heard once a part.
    let mut steps: Vec<_> = seen.iter().filter(|p| p.phase == upgrade::Phase::Step).map(|p| (p.version, p.step, p.steps)).collect();
    steps.dedup();
    assert_eq!(steps.iter().map(|p| p.0).collect::<Vec<_>>(), (51..=VERSION).collect::<Vec<_>>(), "every step, in order");
    assert_eq!(steps.iter().map(|p| p.1).collect::<Vec<_>>(), (1..=steps.len()).collect::<Vec<_>>());
    assert!(steps.iter().all(|p| p.2 == steps.len()));
    assert!(seen.windows(2).all(|pair| pair[0].fraction <= pair[1].fraction), "the bar never goes back: {seen:?}");
    let last = seen.last().unwrap();
    assert_eq!((last.phase, last.fraction), (upgrade::Phase::Finishing, 1.0));
    assert_eq!(version_of(&path), VERSION);
    assert_eq!(version_of(&backup_path(&path)), 50);
    assert!(!upgrade::marker_path(&path).exists(), "a completed upgrade leaves no marker");
}

#[test]
fn a_current_library_is_only_opened() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    drop(crate::Library::open(&path).unwrap());
    // Creating it took the lock; running over it must not.
    std::fs::remove_file(directory.path().join("library.db.upgrade-lock")).unwrap();
    let (result, seen) = heard(&path, &upgrade::Stop::default(), |_| {});
    result.unwrap();
    assert_eq!(seen.iter().map(|p| (p.phase, p.fraction)).collect::<Vec<_>>(), [(upgrade::Phase::Finishing, 1.0)]);
    assert!(!backup_path(&path).exists());
    assert!(!directory.path().join("library.db.upgrade-lock").exists());
}

#[test]
fn a_failed_step_keeps_the_copy_from_before_the_upgrade_for_the_next_attempt() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    // The last step fails: 55 and 56 commit, and nothing else writes after.
    rebuild::TROUBLE.with(|cell| cell.set(Some("SELECT missing FROM a_table_that_is_not_there;")));
    let (result, _) = heard(&path, &upgrade::Stop::default(), |_| {});
    rebuild::TROUBLE.with(|cell| cell.set(None));
    assert!(result.unwrap_err().to_string().contains("a_table_that_is_not_there"));
    assert_eq!(version_of(&path), 56, "the steps before the failure are kept");
    assert_eq!(version_of(&backup_path(&path)), 54);
    assert_eq!(upgrade::unfinished_copy(&path), Some((54, VERSION)));
    let copy = std::fs::read(backup_path(&path)).unwrap();
    let (result, seen) = heard(&path, &upgrade::Stop::default(), |_| {});
    result.unwrap();
    assert!(seen.iter().all(|p| p.phase != upgrade::Phase::BackingUp), "the copy at hand is not taken again");
    assert_eq!(std::fs::read(backup_path(&path)).unwrap(), copy, "the copy is still the one from before the upgrade");
    assert_eq!(version_of(&path), VERSION);
    assert!(!upgrade::marker_path(&path).exists());
}

#[test]
fn a_marker_left_by_a_completed_upgrade_is_ignored() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    at(&backup_path(&path), 53);
    // An upgrade from 53 to 54 died after its last step and before it removed its marker.
    std::fs::write(upgrade::marker_path(&path), "53 54").unwrap();
    assert_eq!(upgrade::unfinished_copy(&path), Some((53, 54)));
    let (result, seen) = heard(&path, &upgrade::Stop::default(), |_| {});
    result.unwrap();
    assert_eq!(seen[0].phase, upgrade::Phase::BackingUp, "that copy is not from this upgrade");
    assert_eq!(version_of(&backup_path(&path)), 54);
    assert!(!upgrade::marker_path(&path).exists());
}

#[test]
fn leftover_staging_folders_are_removed_before_the_copy() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    let leftover = directory.path().join(".library-upgrade-killed");
    std::fs::create_dir(&leftover).unwrap();
    std::fs::write(leftover.join("half"), b"a copy killed halfway").unwrap();
    heard(&path, &upgrade::Stop::default(), |_| {}).0.unwrap();
    assert!(!staging_left(directory.path()));
}

#[test]
fn a_held_upgrade_lock_is_waited_for_past_five_seconds_and_said() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    let held = upgrade::lock(&path).unwrap();
    let (said, phases) = std::sync::mpsc::channel();
    let worker = {
        let path = path.clone();
        std::thread::spawn(move || upgrade::run(&path, &mut |progress| { let _ = said.send(progress.phase); }, &upgrade::Stop::default()))
    };
    assert_eq!(phases.recv_timeout(Duration::from_secs(5)).unwrap(), upgrade::Phase::WaitingForOther);
    // The bounded wait of an opener gives up after five seconds; this one does not.
    std::thread::sleep(Duration::from_millis(5300));
    assert!(!worker.is_finished(), "still waiting");
    assert_eq!(version_of(&path), 54);
    drop(held);
    worker.join().unwrap().unwrap();
    assert_eq!(version_of(&path), VERSION);
}

#[test]
fn a_stop_between_steps_keeps_the_last_complete_version_and_the_copy() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 52);
    let stop = upgrade::Stop::default();
    let (result, _) = heard(&path, &stop, |progress| if progress.phase == upgrade::Phase::Step && progress.version == 54 { stop.request() });
    assert_eq!(result.unwrap_err().sqlite_error_code(), Some(rusqlite::ErrorCode::OperationInterrupted));
    assert_eq!(version_of(&path), 53, "the step that was asked to stop never began");
    let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(db.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0)).unwrap(), "ok");
    drop(db);
    assert_eq!(upgrade::unfinished_copy(&path), Some((52, VERSION)), "the marker still names the copy from before");
    let copy = std::fs::read(backup_path(&path)).unwrap();
    heard(&path, &upgrade::Stop::default(), |_| {}).0.unwrap();
    assert_eq!(std::fs::read(backup_path(&path)).unwrap(), copy);
    assert_eq!(version_of(&path), VERSION);
    assert!(!upgrade::marker_path(&path).exists());
}

#[test]
fn a_stop_before_the_copy_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    at(&backup_path(&path), 53);
    let previous = std::fs::read(backup_path(&path)).unwrap();
    let stop = upgrade::Stop::default();
    let (result, _) = heard(&path, &stop, |progress| if progress.phase == upgrade::Phase::BackingUp { stop.request() });
    assert_eq!(result.unwrap_err().sqlite_error_code(), Some(rusqlite::ErrorCode::OperationInterrupted));
    assert_eq!(version_of(&path), 54);
    assert_eq!(std::fs::read(backup_path(&path)).unwrap(), previous);
    assert!(!upgrade::marker_path(&path).exists());
    assert!(!staging_left(directory.path()));
}

fn listing(directory: &Path) -> Vec<String> {
    // The log and shared memory of a connection come and go with it.
    let mut names: Vec<String> = std::fs::read_dir(directory).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.ends_with("-wal") && !name.ends_with("-shm")).collect();
    names.sort();
    names
}

#[test]
fn every_opener_refuses_an_older_library_and_leaves_it_alone() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    let (files, bytes) = (listing(directory.path()), std::fs::read(&path).unwrap());
    let refused = crate::Library::open(&path).err().expect("an opener never upgrades");
    assert_eq!(refused.sqlite_error_code(), Some(rusqlite::ErrorCode::TypeMismatch));
    assert!(refused.to_string().contains("has to be updated first"), "{refused}");
    assert!(crate::Library::open_existing(&path).is_err());
    assert!(crate::Library::open_read_only(&path).is_err());
    let scan = crate::ScanJob::try_start_with(path.clone(), vec![directory.path().join("music")], None, std::sync::Arc::new(crate::scan::NoContainers)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !scan.poll().iter().any(|event| matches!(event, crate::ScanProgress::Failed(_))) {
        assert!(Instant::now() < deadline, "a scan of an older library fails instead of upgrading it");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(version_of(&path), 54);
    assert_eq!(listing(directory.path()), files, "no copy, marker or lock file");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn the_copy_from_before_a_failed_upgrade_can_be_put_back() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    // Step 56 creates this table: the upgrade commits 55 and stops at 56.
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE local_release_members(planted INTEGER);").unwrap();
    assert!(!upgrade::restorable(&path), "nothing to put back before an upgrade");
    heard(&path, &upgrade::Stop::default(), |_| {}).0.unwrap_err();
    assert!(upgrade::restorable(&path));
    let copy = std::fs::read(backup_path(&path)).unwrap();
    upgrade::restore(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), copy, "the library is the copy again");
    assert_eq!(version_of(&path), 54);
    // Opened for writing: the library set aside keeps its write-ahead mode
    // without a log of its own, and the SQLite a Mac ships does not open
    // that read-only.
    let aside: i64 = Connection::open(upgrade::failed_path(&path)).unwrap().query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
    assert_eq!(aside, 55, "the half-upgraded library is kept aside");
    assert!(backup_path(&path).exists(), "and the copy stays where it was");
    assert!(!upgrade::marker_path(&path).exists());
    assert!(!directory.path().join("library.db-wal").exists());
    assert!(!staging_left(directory.path()));
    assert!(!upgrade::restorable(&path));
    assert_eq!(upgrade::pending(&path), Some(upgrade::Pending { from: 54, to: VERSION }), "the next start upgrades it again");
}

#[test]
fn a_copy_is_not_put_back_over_a_library_no_step_changed() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    let stop = upgrade::Stop::default();
    heard(&path, &stop, |progress| if progress.phase == upgrade::Phase::Step { stop.request() }).0.unwrap_err();
    assert_eq!(upgrade::unfinished_copy(&path), Some((54, VERSION)));
    assert!(!upgrade::restorable(&path), "the library already is the copy");
    assert!(upgrade::restore(&path).is_err());
    assert_eq!(version_of(&path), 54);
    assert!(!upgrade::failed_path(&path).exists());
}

/// A library whose upgrade from 54 committed 55 and failed at 56, with its
/// copy from before at 54.
fn failed_at_56(path: &Path) {
    at(path, 54);
    // Step 56 creates this table.
    Connection::open(path).unwrap().execute_batch("CREATE TABLE local_release_members(planted INTEGER);").unwrap();
    heard(path, &upgrade::Stop::default(), |_| {}).0.unwrap_err();
    assert_eq!(version_of(path), 55);
}

/// The marker, where there is one, names a copy and a target: a kill never
/// leaves it empty or cut short.
fn marker_whole(path: &Path) -> bool {
    let marker = upgrade::marker_path(path);
    let Ok(text) = std::fs::read_to_string(&marker) else { return !marker.exists() };
    text.split_whitespace().take(2).filter(|number| number.parse::<i64>().is_ok()).count() == 2
}

/// Whether a file beside the library other than its copy, kept under a name
/// of the copy's, holds `bytes`.
fn kept_aside(path: &Path, bytes: &[u8]) -> bool {
    std::fs::read_dir(path.parent().unwrap()).unwrap().map(|entry| entry.unwrap().path()).any(|kept| {
        kept != backup_path(path) && kept.file_name().unwrap().to_string_lossy().starts_with("library.db.before-upgrade")
            && std::fs::read(&kept).unwrap() == bytes
    })
}

#[test]
fn a_copy_beside_a_marker_that_cannot_be_read_is_kept() {
    // What a kill inside a marker written in place left: the marker empty or
    // cut short, beside the copy from before the upgrade.
    for marker in ["", "5"] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.db");
        failed_at_56(&path);
        let copy = std::fs::read(backup_path(&path)).unwrap();
        std::fs::write(upgrade::marker_path(&path), marker).unwrap();
        Connection::open(&path).unwrap().execute_batch("DROP TABLE local_release_members;").unwrap();
        heard(&path, &upgrade::Stop::default(), |_| {}).0.unwrap();
        assert_eq!(version_of(&path), VERSION);
        assert!(kept_aside(&path, &copy), "marker {marker:?}: the copy from before the upgrade is kept: {:?}", listing(directory.path()));
    }
}

#[test]
fn a_kill_while_the_marker_is_rewritten_leaves_the_earlier_one_whole() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    failed_at_56(&path);
    let (marker, copy) = (std::fs::read(upgrade::marker_path(&path)).unwrap(), std::fs::read(backup_path(&path)).unwrap());
    // The same step fails again, and the run is killed while it records the
    // library it left in the marker.
    let ready = directory.path().join("marker-staged");
    let pause = std::ffi::OsString::from(format!("marker-staged={}", ready.display()));
    drop(child_until("schema::upgrade_tests::child_upgrades_until_killed",
        &[("CHILPA_TEST_UPGRADE_LIBRARY_KILLED", path.clone().into()), ("CHILPA_TEST_UPGRADE_PAUSE", pause)], &ready));
    assert_eq!(std::fs::read(upgrade::marker_path(&path)).unwrap(), marker, "the marker is still the earlier one, whole");
    assert_eq!(upgrade::unfinished_copy(&path), Some((54, VERSION)));
    // The next run keeps that copy and clears what the killed one staged.
    Connection::open(&path).unwrap().execute_batch("DROP TABLE local_release_members;").unwrap();
    heard(&path, &upgrade::Stop::default(), |_| {}).0.unwrap();
    assert!(kept_aside(&path, &copy));
    assert!(!listing(directory.path()).iter().any(|name| name.starts_with(".library-marker-")), "{:?}", listing(directory.path()));
}

fn restore_leftovers(directory: &Path) -> bool {
    std::fs::read_dir(directory).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with(".library-restore-"))
}

fn intact(path: &Path) -> bool {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    db.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0)).unwrap() == "ok"
}

#[test]
fn a_copy_that_cannot_be_staged_leaves_the_library_in_place() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    failed_at_56(&path);
    upgrade::RESTORE_TROUBLE.with(|cell| cell.set(Some("copy")));
    let failed = upgrade::restore(&path);
    upgrade::RESTORE_TROUBLE.with(|cell| cell.set(None));
    assert!(failed.is_err());
    assert!(path.exists(), "the library is never moved before its copy is ready");
    assert_eq!(version_of(&path), 55);
    assert!(intact(&path));
    assert!(!upgrade::failed_path(&path).exists());
    assert!(!restore_leftovers(directory.path()));
    assert!(upgrade::restorable(&path), "and the copy can still be put back");
    upgrade::restore(&path).unwrap();
    assert_eq!(version_of(&path), 54);
}

#[test]
fn child_restores_until_killed() {
    let Some(path) = std::env::var_os("CHILPA_TEST_RESTORE_LIBRARY") else { return };
    upgrade::restore(Path::new(&path)).unwrap();
}

/// Starts a copy of this test binary running `test` with `variables`, and waits
/// until it writes `ready`.
fn child_until(test: &str, variables: &[(&str, std::ffi::OsString)], ready: &Path) -> Children {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", test, "--test-threads=1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    for (key, value) in variables { command.env(key, value); }
    let mut children = Children(vec![command.spawn().unwrap()]);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ready.exists() {
        assert!(Instant::now() < deadline, "the child never reached the point it pauses at");
        assert!(children.0[0].try_wait().unwrap().is_none(), "the child ended before the point it pauses at");
        std::thread::sleep(Duration::from_millis(10));
    }
    children
}

#[test]
fn a_kill_between_staging_and_the_swap_leaves_the_library_in_place() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    failed_at_56(&path);
    let ready = directory.path().join("staged");
    let pause = std::ffi::OsString::from(format!("staged={}", ready.display()));
    drop(child_until("schema::upgrade_tests::child_restores_until_killed",
        &[("CHILPA_TEST_RESTORE_LIBRARY", path.clone().into()), ("CHILPA_TEST_UPGRADE_PAUSE", pause)], &ready));
    assert!(path.exists(), "a kill before the swap leaves the library where it was");
    assert!(marker_whole(&path));
    assert_eq!(version_of(&path), 55);
    assert!(intact(&path));
    assert!(upgrade::restorable(&path));
    upgrade::restore(&path).unwrap();
    assert_eq!(version_of(&path), 54);
    assert!(!restore_leftovers(directory.path()), "what the killed one staged is cleared");
}

#[test]
fn a_missing_library_beside_its_marker_is_never_created_anew() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    failed_at_56(&path);
    // What a restore killed between moving the library aside and putting the
    // copy in its place would leave, where the filesystem has no hard links.
    std::fs::rename(&path, upgrade::failed_path(&path)).unwrap();
    assert!(crate::Library::open(&path).is_err(), "an opener does not create an empty library over it");
    assert!(!path.exists());
    assert!(upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).is_err(), "and the upgrade does not either");
    assert!(!path.exists());
    assert!(upgrade::restorable(&path), "what is left to do is putting the copy back");
    upgrade::restore(&path).unwrap();
    assert_eq!(version_of(&path), 54);
}

#[test]
fn a_busy_checkpoint_stops_the_restore_before_anything_moves() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE local_release_members(planted INTEGER);").unwrap();
    // A reader that began before the upgrade keeps the steps' frames in the
    // log: they cannot be folded into the file while it reads.
    let reader = Connection::open(&path).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let _: i64 = reader.query_row("SELECT count(*) FROM tracks", [], |row| row.get(0)).unwrap();
    heard(&path, &upgrade::Stop::default(), |_| {}).0.unwrap_err();
    assert!(upgrade::restore(&path).is_err(), "a log that cannot be emptied is not deleted from under its reader");
    assert!(!upgrade::failed_path(&path).exists(), "nothing was moved");
    assert_eq!(reader.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 54);
    reader.execute_batch("COMMIT").unwrap();
    drop(reader);
    assert_eq!(version_of(&path), 55);
    assert!(intact(&path));
}

#[test]
fn a_library_written_after_its_upgrade_failed_gets_a_new_copy() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    rebuild::TROUBLE.with(|cell| cell.set(Some("SELECT missing FROM a_table_that_is_not_there;")));
    let failed = heard(&path, &upgrade::Stop::default(), |_| {}).0;
    rebuild::TROUBLE.with(|cell| cell.set(None));
    failed.unwrap_err();
    assert_eq!(version_of(&path), 56);
    assert!(upgrade::restorable(&path));
    // An older build opens it and writes, for days.
    Connection::open(&path).unwrap().execute("INSERT INTO sources(provider, instance) VALUES ('local', 'later')", []).unwrap();
    assert!(!upgrade::restorable(&path), "a copy older than what the library now holds is never offered");
    let (result, seen) = heard(&path, &upgrade::Stop::default(), |_| {});
    result.unwrap();
    assert!(seen.iter().any(|p| p.phase == upgrade::Phase::BackingUp), "a new copy is taken");
    let copy = Connection::open_with_flags(backup_path(&path), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(copy.query_row("SELECT count(*) FROM sources WHERE instance = 'later'", [], |row| row.get::<_, i64>(0)).unwrap(), 1, "with what was written");
    assert_eq!(copy.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 56);
    drop(copy);
    let kept = directory.path().join("library.db.before-upgrade-54");
    assert_eq!(version_of(&kept), 54, "the copy from before the first attempt stays under its own name");
    assert_eq!(version_of(&path), VERSION);
}

#[test]
fn the_copy_its_marker_and_a_restored_library_are_synced_into_their_folder() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    Connection::open(&path).unwrap().execute_batch("CREATE TABLE local_release_members(planted INTEGER);").unwrap();
    let syncs = || upgrade::FOLDER_SYNCS.with(|cell| cell.get());
    let before = syncs();
    heard(&path, &upgrade::Stop::default(), |_| {}).0.unwrap_err();
    let failed = syncs();
    assert!(failed >= before + 3, "the copy's rename, its marker and the sealed marker: {}", failed - before);
    upgrade::restore(&path).unwrap();
    assert!(syncs() > failed, "and the library put back");
}

#[test]
fn running_over_a_current_library_removes_a_marker_left_beside_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    drop(crate::Library::open(&path).unwrap());
    // An upgrade died between its last step and removing its marker.
    std::fs::write(upgrade::marker_path(&path), "54 57").unwrap();
    heard(&path, &upgrade::Stop::default(), |_| {}).0.unwrap();
    assert!(!upgrade::marker_path(&path).exists());
}

#[test]
fn child_upgrades_until_killed() {
    let Some(path) = std::env::var_os("CHILPA_TEST_UPGRADE_LIBRARY_KILLED") else { return };
    upgrade::run(Path::new(&path), &mut |_| {}, &upgrade::Stop::default()).unwrap();
}

/// An upgrade killed at `point`, and the attempt after it.
fn killed_at(point: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 54);
    let ready = directory.path().join(point);
    let pause = std::ffi::OsString::from(format!("{point}={}", ready.display()));
    drop(child_until("schema::upgrade_tests::child_upgrades_until_killed",
        &[("CHILPA_TEST_UPGRADE_LIBRARY_KILLED", path.clone().into()), ("CHILPA_TEST_UPGRADE_PAUSE", pause)], &ready));
    assert_eq!(version_of(&path), 54, "nothing of the library changed yet");
    assert!(marker_whole(&path));
    assert!(intact(&path));
    assert_eq!(version_of(&backup_path(&path)), 54, "the copy was published whole");
    (directory, path)
}

#[test]
fn a_kill_after_the_copy_is_published_and_before_its_marker_loses_nothing() {
    let (directory, path) = killed_at("published");
    assert!(!upgrade::marker_path(&path).exists());
    let (result, seen) = heard(&path, &upgrade::Stop::default(), |_| {});
    result.unwrap();
    assert!(seen.iter().any(|p| p.phase == upgrade::Phase::BackingUp), "without a marker the copy is taken again");
    assert_eq!(version_of(&backup_path(&path)), 54);
    assert_eq!(version_of(&path), VERSION);
    assert!(!upgrade::marker_path(&path).exists());
    assert!(!staging_left(directory.path()));
}

#[test]
fn a_kill_right_after_the_marker_keeps_both_copies_of_the_library_from_before() {
    let (directory, path) = killed_at("marked");
    assert_eq!(upgrade::unfinished_copy(&path), Some((54, VERSION)));
    let (result, seen) = heard(&path, &upgrade::Stop::default(), |_| {});
    result.unwrap();
    // The killed run never recorded the library it left, so its copy is
    // not trusted: it is kept aside and a new one is taken.
    assert!(seen.iter().any(|p| p.phase == upgrade::Phase::BackingUp));
    assert_eq!(version_of(&directory.path().join("library.db.before-upgrade-54")), 54);
    assert_eq!(version_of(&backup_path(&path)), 54);
    assert_eq!(version_of(&path), VERSION);
    assert!(!upgrade::marker_path(&path).exists());
}

#[test]
fn v66_on_disk_upgrades_to_an_index_for_addresses_and_the_step_runs_again_harmlessly() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    at(&path, 66);
    // Analyzed by a scan: statistics for every index but the new one.
    Connection::open(&path).unwrap().execute_batch("ANALYZE").unwrap();
    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    assert_eq!(version_of(&path), VERSION);

    let db = Connection::open(&path).unwrap();
    let indexed = |db: &Connection| -> i64 {
        db.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name = 'tracks_external_id'", [], |r| r.get(0)).unwrap()
    };
    let stats = |db: &Connection| -> (i64, String) {
        let rows = db.query_row("SELECT count(*) FROM sqlite_stat1", [], |r| r.get(0)).unwrap();
        (rows, db.query_row("SELECT stat FROM sqlite_stat1 WHERE idx = 'tracks_external_id'", [], |r| r.get(0)).unwrap())
    };
    assert_eq!(indexed(&db), 1);
    let analyzed = stats(&db);
    assert_eq!(analyzed.1, "1 1", "the index carries its own statistics");
    db.execute_batch(track_addresses::MIGRATION_V71).unwrap();
    assert_eq!(indexed(&db), 1, "run again, it builds nothing more");
    assert_eq!(stats(&db), analyzed);
    assert_eq!(db.query_row("SELECT title FROM tracks WHERE id = 1", [], |r| r.get::<_, String>(0)).unwrap(), "Song");
}

#[test]
fn v65_with_classical_data_upgrades_additively_to_v66() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 65);
    db.execute_batch(
        "INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
         INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');
         INSERT INTO albums(id, title, album_artist) VALUES(1, 'Figaro', 'Mozart');
         INSERT INTO composers(id, name) VALUES(1, 'Wolfgang Amadeus Mozart');
         INSERT INTO tracks(id, source_id, external_id, title, album_id, work, credit_roles, release_evidence_read, added_at)
             VALUES(1, 1, '/m/figaro/01.flac', 'Duettino', 1, 'The Marriage of Figaro', 'conductor\tSir Georg Solti', 1, 1);
         INSERT INTO tracks(id, source_id, external_id, title, album_id, work, credit_roles, release_evidence_read, added_at)
             VALUES(2, 1, '/m/pop/01.flac', 'Pop Song', NULL, '', '', 1, 1);
         INSERT INTO track_composers(track_id, composer_id) VALUES(1, 1);
         INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES(1, '/m/figaro/01.flac', 1, 1, 1, 1);
         INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES(1, '/m/pop/01.flac', 1, 1, 2, 1);",
    ).unwrap();
    drop(db);

    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    assert_eq!(version_of(&path), VERSION);

    let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    // Existing data stays intact.
    assert_eq!(db.query_row("SELECT name FROM composers WHERE id = 1", [], |r| r.get::<_, String>(0)).unwrap(), "Wolfgang Amadeus Mozart");
    assert_eq!(db.query_row("SELECT work FROM tracks WHERE id = 1", [], |r| r.get::<_, String>(0)).unwrap(), "The Marriage of Figaro");
    assert_eq!(db.query_row("SELECT credit_roles FROM tracks WHERE id = 1", [], |r| r.get::<_, String>(0)).unwrap(), "conductor\tSir Georg Solti");
    // Classical local track marked for re-read; unrelated track untouched.
    assert_eq!(db.query_row("SELECT release_evidence_read FROM tracks WHERE id = 1", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(db.query_row("SELECT release_evidence_read FROM tracks WHERE id = 2", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    // New additive tables and columns exist and accept queries.
    for table in ["composer_aliases", "works", "work_credits", "track_works"] {
        let count: i64 = db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap();
        assert_eq!(count, 0, "{table}");
    }
    // The open that ends the upgrade works the composers out: the record
    // names the composer of its one track.
    let record: (i64, String, String) = db
        .query_row("SELECT ac.album_id, c.name, ac.source FROM album_composers ac JOIN composers c ON c.id = ac.composer_id", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(record, (1, "Wolfgang Amadeus Mozart".to_string(), "rollup".to_string()));
    // V69 shows the conductor V65 kept until the file is read again.
    let credited: (String, String) = db.query_row("SELECT role, name FROM track_credits WHERE track_id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(credited, ("conductor".to_string(), "Sir Georg Solti".to_string()));
    let _: (Option<String>, Option<String>) = db.query_row("SELECT mbid, sort_name FROM composers WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let _: (Option<String>, Option<String>, Option<i64>, Option<i64>, Option<String>, Option<String>, Option<String>, Option<String>) = db.query_row(
        "SELECT section, movement, movement_number, movement_total, work_type, opus, work_mbid, recording_work_mbid FROM tracks WHERE id = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
    ).unwrap();
    // FTS5 track_search table was not dropped or broken.
    let _: i64 = db.query_row("SELECT count(*) FROM track_search", [], |r| r.get(0)).unwrap();
    assert!(intact(&path));
}

#[test]
fn a_v66_library_shows_the_roles_its_last_read_kept_until_the_files_are_read_again() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 66);
    db.execute_batch(
        "INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
         INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');
         INSERT INTO albums(id, title, album_artist) VALUES(1, 'Tannhauser', 'Richard Wagner');
         INSERT INTO composers(id, name) VALUES(1, 'Richard Wagner');
         INSERT INTO works(id, title, sort_title, work_key) VALUES(1, 'Tannhauser', 'tannhauser', 'tannhauser');
         -- Marked by V66 and not read since.
         INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, work, credit_roles, release_evidence_read, added_at)
             VALUES(1, 1, '/m/t/01.flac', 'Overture', 1, 1, 'Tannhauser', 'conductor\tSir Georg Solti\norchestra\tWiener Philharmoniker', 0, 1);
         -- Read since by a build that wrote no classical rows.
         INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, work, credit_roles, release_evidence_read, added_at)
             VALUES(2, 1, '/m/t/02.flac', 'Act I', 1, 2, 'Tannhauser', 'conductor\tAntal Doráti\nchoir\tWiener Staatsopernchor', 1, 1);
         -- Read by the current code: its file credits no roles any more.
         INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, work, credit_roles, release_evidence_read, added_at)
             VALUES(3, 1, '/m/t/03.flac', 'Act II', 1, 3, 'Tannhauser', 'ensemble\tGone Ensemble', 1, 1);
         INSERT INTO track_works(track_id, root_work_id, source) VALUES(3, 1, 'tag');
         -- A song with a composer and nothing classical: nothing to read again.
         INSERT INTO tracks(id, source_id, external_id, title, album_id, work, credit_roles, release_evidence_read, added_at)
             VALUES(4, 1, '/m/pop/01.flac', 'Song', NULL, '', '', 1, 1);
         -- A song with nothing to read again.
         INSERT INTO tracks(id, source_id, external_id, title, album_id, work, credit_roles, release_evidence_read, added_at)
             VALUES(5, 1, '/m/pop/02.flac', 'Other', NULL, '', '', 1, 1);
         INSERT INTO track_composers(track_id, composer_id) VALUES(1, 1), (2, 1), (3, 1), (4, 1);
         INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES
             (1, '/m/t/01.flac', 1, 1, 1, 1), (1, '/m/t/02.flac', 1, 1, 2, 1), (1, '/m/t/03.flac', 1, 1, 3, 1),
             (1, '/m/pop/01.flac', 1, 1, 4, 1), (1, '/m/pop/02.flac', 1, 1, 5, 1);",
    ).unwrap();
    drop(db);

    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    let lib = crate::Library::open(&path).unwrap();
    let album: i64 = lib.connection().query_row("SELECT album_id FROM tracks WHERE id = 1", [], |r| r.get(0)).unwrap();
    let roles = lib.album_role_credits(album).unwrap();
    let roles: Vec<(&str, &str)> = roles.iter().map(|(role, name)| (role.as_str(), name.as_str())).collect();
    assert_eq!(roles, [
        ("conductor", "Sir Georg Solti"),
        ("orchestra", "Wiener Philharmoniker"),
        ("conductor", "Antal Doráti"),
        ("choir", "Wiener Staatsopernchor"),
    ], "the roles a read wrote no rows for are shown; a track read since keeps what its file says");
    let key: String = lib.connection().query_row("SELECT entity_key FROM track_credits WHERE track_id = 2 AND role = 'conductor'", [], |r| r.get(0)).unwrap();
    assert_eq!(key, "antal dorati", "the same key a read gives, so the role filters find it");
    let read: Vec<i64> = lib.connection().prepare("SELECT release_evidence_read FROM tracks ORDER BY id").unwrap()
        .query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(read, [0, 0, 1, 1, 1], "only files with a work or roles no read wrote rows for are read again");
    assert_eq!(lib.connection().query_row("SELECT credit_roles FROM tracks WHERE id = 1", [], |r| r.get::<_, String>(0)).unwrap(),
        "conductor\tSir Georg Solti\norchestra\tWiener Philharmoniker", "the column stays as it was");
    drop(lib);
    assert!(intact(&path));
}

#[test]
fn a_v66_library_forgets_the_composer_identities_an_earlier_rule_gave_without_reading_a_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 66);
    db.execute_batch(
        "INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
         INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');
         -- What a V66 build left: a song credited to \"R. Williams\" with a
         -- lyricist, filed by initials under the symphony's composer, with
         -- the song's spelling as one of his.
         INSERT INTO composers(id, name, mbid, sort_name) VALUES(1, 'Ralph Vaughan Williams', '11111111-1111-4111-8111-111111111111', 'Vaughan Williams, Ralph');
         INSERT INTO composer_aliases(alias_folded, composer_id) VALUES('ralph vaughan williams', 1), ('r. williams', 1);
         INSERT INTO composers(id, name) VALUES(2, 'Plain Writer');
         INSERT INTO tracks(id, source_id, external_id, title, work, credit_roles, release_evidence_read, added_at)
             VALUES(1, 1, '/m/rvw/01.flac', 'Allegro', 'A Sea Symphony', '', 1, 1),
                   (2, 1, '/m/pop/01.flac', 'Angels', '', '', 1, 1),
                   (3, 1, '/m/pop/02.flac', 'Other', '', '', 1, 1);
         INSERT INTO works(id, title, sort_title, work_key) VALUES(1, 'A Sea Symphony', 'a sea symphony', 'a sea symphony');
         INSERT INTO track_works(track_id, root_work_id, source) VALUES(1, 1, 'tag');
         INSERT INTO track_composers(track_id, composer_id) VALUES(1, 1), (2, 1), (3, 2);
         INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES
             (1, '/m/rvw/01.flac', 1, 1, 1, 1), (1, '/m/pop/01.flac', 1, 1, 2, 1), (1, '/m/pop/02.flac', 1, 1, 3, 1);",
    ).unwrap();
    drop(db);

    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let aliases: i64 = db.query_row("SELECT count(*) FROM composer_aliases", [], |r| r.get(0)).unwrap();
    assert_eq!(aliases, 0, "no spelling an earlier rule gave a composer finds him any more");
    let identities: i64 = db.query_row("SELECT count(*) FROM composers WHERE mbid IS NOT NULL OR sort_name IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(identities, 0, "nor any id a file adopted under it");
    let read: Vec<i64> = db.prepare("SELECT release_evidence_read FROM tracks ORDER BY id").unwrap()
        .query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(read, [1, 1, 1], "the credits are seeded from the names the library has; no file is read again");
    let credits: i64 = db.query_row("SELECT count(*) FROM composer_credits", [], |r| r.get(0)).unwrap();
    assert_eq!(credits, 3);
    let names: Vec<String> = db.prepare("SELECT name FROM composers ORDER BY id").unwrap()
        .query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(names, ["Ralph Vaughan Williams", "Plain Writer"], "each row is kept by the person it names");
    drop(db);
    assert!(intact(&path));
}

/// Rows of one query, as strings, in the order it gives them.
fn rows_of(db: &Connection, sql: &str) -> Vec<String> {
    let mut statement = db.prepare(sql).unwrap();
    let columns = statement.column_count();
    statement
        .query_map([], |r| {
            (0..columns)
                .map(|at| r.get::<_, rusqlite::types::Value>(at).map(|value| format!("{value:?}")))
                .collect::<rusqlite::Result<Vec<_>>>()
                .map(|cells| cells.join("|"))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// Each track's composers, by name, in track order.
fn shelf_of(lib: &crate::Library) -> Vec<String> {
    rows_of(
        lib.connection(),
        "SELECT tc.track_id, c.name, c.mbid FROM track_composers tc JOIN composers c ON c.id = tc.composer_id ORDER BY tc.track_id, c.name",
    )
}

/// What a V65 library holds: an opera with its composer and a song with
/// two writers, linked as V65 linked them, by the name as written.
const V65_SHELF: &str = "
    INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
    INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');
    INSERT INTO albums(id, title, album_artist) VALUES(1, 'Figaro', 'Solti'), (2, 'Life thru a Lens', 'Robbie');
    INSERT INTO tracks(id, source_id, external_id, title, album_id, work, credit_roles, release_evidence_read, added_at)
        VALUES(1, 1, '/m/figaro/01.flac', 'Overture', 1, '', '', 1, 1),
              (2, 1, '/m/pop/01.flac', 'Angels', 2, '', '', 1, 1);
    INSERT INTO genres(id, name) VALUES(1, 'Opera'), (2, 'Pop');
    INSERT INTO track_genres(track_id, genre_id) VALUES(1, 1), (2, 2);
    INSERT INTO composers(id, name) VALUES(1, 'Wolfgang Amadeus Mozart'), (2, 'R. Williams'), (3, 'G. Chambers');
    INSERT INTO track_composers(track_id, composer_id) VALUES(1, 1), (2, 2), (2, 3);
    INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES
        (1, '/m/figaro/01.flac', 1, 1, 1, 1), (1, '/m/pop/01.flac', 1, 1, 2, 1);";

#[test]
fn a_v65_library_seeds_its_credits_from_its_names_and_rebuilds_like_a_new_one() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 65);
    db.execute_batch(V65_SHELF).unwrap();
    // V66 marks every file with a composer for its works and roles, and the
    // scan after it reads them; what is measured is that V69 marks none.
    db.execute_batch(super::compositions_v2::MIGRATION_V66).unwrap();
    db.execute_batch("PRAGMA user_version = 66; UPDATE tracks SET release_evidence_read = 1;").unwrap();
    drop(db);

    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    let upgraded = crate::Library::open(&path).unwrap();
    assert_eq!(
        rows_of(upgraded.connection(), "SELECT track_id, position, credit, mbid FROM composer_credits ORDER BY track_id, position"),
        [
            "Integer(1)|Integer(0)|Text(\"Wolfgang Amadeus Mozart\")|Null",
            "Integer(2)|Integer(0)|Text(\"R. Williams\")|Null",
            "Integer(2)|Integer(1)|Text(\"G. Chambers\")|Null",
        ],
        "one credit per link, spelled as the composer was"
    );
    assert_eq!(
        rows_of(upgraded.connection(), "SELECT release_evidence_read FROM tracks ORDER BY id"),
        ["Integer(1)", "Integer(1)"],
        "no file is read again for who composed it"
    );

    let fresh = crate::Library::in_memory().unwrap();
    fresh.connection().execute_batch(&V65_SHELF.replace("INSERT INTO composers(id, name) VALUES(1, 'Wolfgang Amadeus Mozart'), (2, 'R. Williams'), (3, 'G. Chambers');", "")
        .replace("INSERT INTO track_composers(track_id, composer_id) VALUES(1, 1), (2, 2), (2, 3);", "")).unwrap();
    fresh.set_track_composers(1, &["Wolfgang Amadeus Mozart".to_string()]).unwrap();
    fresh.set_track_composers(2, &["R. Williams".to_string(), "G. Chambers".to_string()]).unwrap();
    fresh.rebuild_composers().unwrap();
    assert_eq!(shelf_of(&upgraded), shelf_of(&fresh), "the upgraded library ends where a new one with the same credits does");
    drop(upgraded);
    assert!(intact(&path));
}

/// A V66 library with a classical track waiting for its read and a
/// composer with an id a V66 build gave.
const V66_WAITING: &str = "
    INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
    INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');
    INSERT INTO albums(id, title, album_artist) VALUES(1, 'Tannhauser', 'Richard Wagner');
    INSERT INTO composers(id, name, mbid) VALUES(1, 'Richard Wagner', '88888888-8888-4888-8888-888888888888');
    INSERT INTO tracks(id, source_id, external_id, title, album_id, work, credit_roles, release_evidence_read, added_at)
        VALUES(1, 1, '/m/t/01.flac', 'Overture', 1, 'Tannhauser', 'conductor\tSir Georg Solti', 0, 1);
    INSERT INTO track_composers(track_id, composer_id) VALUES(1, 1);
    INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES(1, '/m/t/01.flac', 1, 1, 1, 1);";

/// Runs the composer step on a library stopped at 66, as version `as_version`.
fn composer_step(db: &Connection, as_version: i64) {
    let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate).unwrap();
    tx.execute_batch(super::credit_backfill::MIGRATION_V69).unwrap();
    super::credit_backfill::backfill(&tx).unwrap();
    tx.pragma_update(None, "user_version", as_version).unwrap();
    tx.commit().unwrap();
}

/// What the composer step leaves in the tables it writes.
fn after_composer_step(db: &Connection) -> Vec<String> {
    let mut rows = rows_of(db, "SELECT 'credit', track_id, position, credit, mbid FROM composer_credits ORDER BY track_id, position");
    rows.extend(rows_of(db, "SELECT 'role', track_id, role, name FROM track_credits ORDER BY track_id, ordering"));
    rows.extend(rows_of(db, "SELECT 'read', id, release_evidence_read FROM tracks ORDER BY id"));
    rows.extend(rows_of(db, "SELECT 'composer', id, name, mbid FROM composers ORDER BY id"));
    rows
}

#[test]
fn the_composer_step_run_twice_changes_nothing_more() {
    let db = Connection::open_in_memory().unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 66);
    db.execute_batch(V66_WAITING).unwrap();
    composer_step(&db, 67);
    let once = after_composer_step(&db);
    assert!(once.iter().any(|row| row.starts_with("Text(\"credit\")")), "the step seeds the credits: {once:?}");
    composer_step(&db, 67);
    assert_eq!(after_composer_step(&db), once);
}

#[test]
fn the_composer_step_runs_the_same_under_another_number() {
    let at = |version: i64| {
        let db = Connection::open_in_memory().unwrap();
        apply_pragmas(&db).unwrap();
        stop_at(&db, 66);
        db.execute_batch(V66_WAITING).unwrap();
        db.pragma_update(None, "user_version", version - 1).unwrap();
        composer_step(&db, version);
        after_composer_step(&db)
    };
    assert_eq!(at(67), at(68), "the step does not depend on the number it runs as");
    assert!(!super::credit_backfill::MIGRATION_V69.to_lowercase().contains("user_version"));
}

#[test]
fn a_composer_step_cut_halfway_leaves_the_library_one_step_before_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 66);
    db.execute_batch(V66_WAITING).unwrap();
    // The roles are filled after the credits are seeded: failing there cuts
    // the step after its first half.
    db.execute_batch("CREATE TRIGGER cut BEFORE INSERT ON track_credits BEGIN SELECT RAISE(ABORT, 'cut'); END;").unwrap();
    drop(db);
    assert!(upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).is_err());
    let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    // The steps before it (playlist covers, the claims index) stay applied:
    // the composer step is 69, so the library stays at 68.
    assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 68);
    let seeded: i64 = db.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'composer_credits'", [], |r| r.get(0)).unwrap();
    assert_eq!(seeded, 0, "nothing the step wrote stays");
    assert_eq!(rows_of(&db, "SELECT name, mbid FROM composers"), ["Text(\"Richard Wagner\")|Text(\"88888888-8888-4888-8888-888888888888\")"]);
}

#[test]
fn a_track_read_since_v66_that_names_no_roles_is_neither_marked_nor_given_its_old_ones() {
    let db = Connection::open_in_memory().unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 66);
    db.execute_batch(
        "INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
         INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');
         INSERT INTO albums(id, title, album_artist) VALUES(1, 'Tannhauser', 'Richard Wagner');
         INSERT INTO composers(id, name, mbid) VALUES(1, 'Richard Wagner', '88888888-8888-4888-8888-888888888888');
         INSERT INTO works(id, title, sort_title, work_key) VALUES(1, 'Tannhauser', 'tannhauser', 'tannhauser');
         -- Read by a V66 build: its file names a work and no roles any more.
         INSERT INTO tracks(id, source_id, external_id, title, album_id, work, credit_roles, release_evidence_read, added_at)
             VALUES(1, 1, '/m/t/01.flac', 'Overture', 1, 'Tannhauser', 'ensemble\tGone Ensemble', 1, 1);
         INSERT INTO track_works(track_id, root_work_id, source) VALUES(1, 1, 'tag');
         INSERT INTO track_composers(track_id, composer_id) VALUES(1, 1);
         INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES(1, '/m/t/01.flac', 1, 1, 1, 1);",
    ).unwrap();
    composer_step(&db, 67);
    assert_eq!(rows_of(&db, "SELECT release_evidence_read FROM tracks"), ["Integer(1)"], "its file is not read again");
    assert!(rows_of(&db, "SELECT name FROM track_credits").is_empty(), "and the roles its file dropped do not come back");
}

#[test]
fn the_sort_keys_are_filled_on_upgrade_and_no_file_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 66);
    db.execute_batch(
        "INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
         INSERT INTO albums(id, title, album_artist, year) VALUES(1, 'Abbey Road', 'The Beatles', 1969), (2, 'Volume 10', '50 Cent', 2003);
         INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, added_at)
             VALUES(1, 1, '/m/01.flac', 'Come Together', 'The Beatles', 1, 1),
                   (2, 1, '/m/02.flac', '  Ángel', '50 Cent', 2, 1),
                   (3, 1, 'remote:3', 'Stream', 'The Beatles', 1, 1);
         UPDATE tracks SET release_evidence_read = 1;
         INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');
         INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES(1, '/m/01.flac', 1, 1, 1, 1), (1, '/m/02.flac', 1, 1, 2, 1);",
    ).unwrap();
    drop(db);

    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    assert_eq!(version_of(&path), VERSION);

    let db = Connection::open(&path).unwrap();
    let text = |sql: &str| db.query_row(sql, [], |r| r.get::<_, Option<String>>(0)).unwrap();
    assert_eq!(text("SELECT artist_key FROM albums WHERE id = 1"), Some(crate::default_key("The Beatles")));
    assert_eq!(text("SELECT title_key FROM albums WHERE id = 2"), Some(chilpa_collate::natural_key("Volume 10")));
    assert_eq!(text("SELECT artist_key FROM tracks WHERE id = 3"), Some(crate::default_key("The Beatles")));
    assert_eq!(text("SELECT title_key FROM tracks WHERE id = 2"), Some(chilpa_collate::natural_key("Ángel")), "a title's key leaves its spaces out");
    assert_eq!(text("SELECT sort_key FROM artist_keys WHERE name = 'the beatles'"), Some(crate::default_key("The Beatles")));
    let tags: (String, String) = db.query_row("SELECT artist_sort, album_artist_sort FROM tracks WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(tags, (String::new(), String::new()));
    let ids = |sql: &str| db.prepare(sql).unwrap().query_map([], |r| r.get::<_, i64>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>();
    assert_eq!(ids("SELECT track_id FROM artist_sort_pending ORDER BY 1"), [1, 2], "the scanned files wait for their sort tags alone");
    assert_eq!(ids("SELECT id FROM tracks WHERE release_evidence_read = 0"), Vec::<i64>::new(), "no file is read again whole");
    let old: i64 = db.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('albums_artist_sort_year_title', 'tracks_artist_sort')", [], |r| r.get(0)).unwrap();
    assert_eq!(old, 0);

    // Run again, on a library that already has all of it: nothing changes and
    // no file goes back on the list.
    db.execute("DELETE FROM artist_sort_pending WHERE track_id = 1", []).unwrap();
    let tx = rusqlite::Transaction::new_unchecked(&db, rusqlite::TransactionBehavior::Immediate).unwrap();
    super::artist_sort::upgrade(&tx).unwrap();
    tx.commit().unwrap();
    assert_eq!(ids("SELECT track_id FROM artist_sort_pending ORDER BY 1"), [2]);

    // What a Chilpa without these columns writes is filled in later: the
    // triggers use nothing but SQLite's own SQL.
    let bare = Connection::open(&path).unwrap();
    bare.execute_batch(
        "UPDATE albums SET title = 'Volume 2' WHERE id = 2;
         INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, added_at) VALUES(4, 1, '/m/03.flac', 'B10', 'The Cure', 2, 1);",
    ).unwrap();
    assert_eq!(text("SELECT title_key FROM albums WHERE id = 2"), None);
    assert_eq!(text("SELECT artist_key FROM tracks WHERE id = 4"), None);
    crate::sort_keys::settle(&db).unwrap();
    assert_eq!(text("SELECT title_key FROM albums WHERE id = 2"), Some(chilpa_collate::natural_key("Volume 2")));
    assert_eq!(text("SELECT artist_key FROM tracks WHERE id = 4"), Some(crate::default_key("The Cure")));
    drop((db, bare));
    assert!(intact(&path));
}

#[test]
fn a_track_inside_a_container_never_waits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    // A folder where the holding file is: opening it would fail and keep
    // the track waiting.
    let image = dir.path().join("disc.iso");
    std::fs::create_dir(&image).unwrap();
    let image = image.to_string_lossy().into_owned();
    let db = Connection::open(&path).unwrap();
    apply_pragmas(&db).unwrap();
    stop_at(&db, 66);
    db.execute_batch(
        "INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
         INSERT INTO albums(id, title, album_artist) VALUES(1, 'Record', 'Artist');
         INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');",
    ).unwrap();
    db.execute(
        "INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, added_at)
             VALUES(1, 1, '/m/01.flac', 'File', 'Artist', 1, 1), (2, 1, ?1 || '#2', 'Inside', 'Artist', 1, 1)",
        [&image],
    ).unwrap();
    db.execute(
        "INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at, container)
             VALUES(1, '/m/01.flac', 1, 1, 1, 1, NULL), (1, ?1 || '#2', 1, 1, 2, 1, ?1)",
        [&image],
    ).unwrap();
    drop(db);

    upgrade::run(&path, &mut |_| {}, &upgrade::Stop::default()).unwrap();
    let db = Connection::open(&path).unwrap();
    let waiting = |db: &Connection| db.prepare("SELECT track_id FROM artist_sort_pending ORDER BY 1").unwrap()
        .query_map([], |r| r.get::<_, i64>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>();
    assert_eq!(waiting(&db), [1], "only the file of its own waits");

    db.execute_batch("DELETE FROM artist_sort_pending; INSERT INTO artist_sort_pending(track_id) VALUES (2);").unwrap();
    drop(db);
    let lib = crate::Library::open(&path).unwrap();
    lib.read_waiting_sort_tags(&|| false, &mut || {}).unwrap();
    assert_eq!(waiting(lib.connection()), Vec::<i64>::new());
}
