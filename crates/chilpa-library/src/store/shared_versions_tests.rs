//! One edition catalog per library file in the process, whichever connection
//! asks for it, and never one built inside a write transaction.

use super::Library;
use std::path::PathBuf;
use std::sync::Arc;

fn library(directory: &tempfile::TempDir, title: &str) -> (PathBuf, Library) {
    let path = directory.path().join("library.db");
    let writer = Library::open(&path).unwrap();
    writer.db.execute("INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default')", []).unwrap();
    writer.db.execute("INSERT INTO albums(id, title, album_artist, folder) VALUES (1, ?1, 'Artist', '/record')", [title]).unwrap();
    writer.db.execute("INSERT INTO tracks(id, source_id, external_id, title, album_id, added_at, duration_ms, bit_depth, sample_rate_hz)
        VALUES (1, 1, '/record/one.flac', 'One', 1, 1, 1000, 16, 44100)", []).unwrap();
    (path, writer)
}

fn revision(lib: &Library) -> i64 {
    lib.db.query_row("SELECT revision FROM version_catalog_revision", [], |r| r.get(0)).unwrap()
}

#[test]
fn every_connection_to_one_library_shares_one_catalog() {
    let directory = tempfile::tempdir().unwrap();
    let (path, writer) = library(&directory, "Record");
    let first = Library::open_read_only(&path).unwrap();
    let second = Library::open_read_only(&path).unwrap();
    let catalog = first.version_catalog().unwrap();
    assert!(Arc::ptr_eq(&catalog, &second.version_catalog().unwrap()));
    assert!(Arc::ptr_eq(&catalog, &writer.version_catalog().unwrap()));
    assert!(Arc::ptr_eq(&catalog, &Library::open_existing(&path).unwrap().version_catalog().unwrap()));
}

#[test]
fn a_new_revision_reaches_every_connection_and_lets_the_old_catalog_go() {
    let directory = tempfile::tempdir().unwrap();
    let (path, writer) = library(&directory, "Record");
    let first = Library::open_read_only(&path).unwrap();
    let second = Library::open_read_only(&path).unwrap();
    drop(first.version_catalog().unwrap());
    let old = Arc::downgrade(&second.version_catalog().unwrap());
    writer.db.execute("UPDATE albums SET title = 'Changed' WHERE id = 1", []).unwrap();
    let changed = first.version_catalog().unwrap();
    assert_eq!(changed.versions[&1].title, "Changed");
    assert!(old.upgrade().is_none(), "no connection keeps the catalog of an older revision");
    assert!(Arc::ptr_eq(&changed, &second.version_catalog().unwrap()));
}

#[test]
fn two_libraries_never_share_a_catalog() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (_, first) = library(&one, "Record");
    let (_, second) = library(&two, "Record");
    assert_eq!(revision(&first), revision(&second), "the same revision number in both");
    assert!(!Arc::ptr_eq(&first.version_catalog().unwrap(), &second.version_catalog().unwrap()));
}

#[test]
fn a_write_transaction_neither_reads_nor_publishes_the_shared_catalog() {
    let directory = tempfile::tempdir().unwrap();
    let (path, writer) = library(&directory, "Record");
    let reader = Library::open_read_only(&path).unwrap();
    let shared = reader.version_catalog().unwrap();
    writer.db.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(!Arc::ptr_eq(&shared, &writer.version_catalog().unwrap()), "a write transaction builds its own");
    writer.db.execute("UPDATE albums SET title = 'Rolled back' WHERE id = 1", []).unwrap();
    assert_eq!(writer.version_catalog().unwrap().versions[&1].title, "Rolled back");
    assert!(Arc::ptr_eq(&shared, &reader.version_catalog().unwrap()));
    writer.db.execute_batch("ROLLBACK").unwrap();
    // Another writer lands a different change under the revision number the
    // rolled back one had.
    Library::open_existing(&path).unwrap().db.execute("UPDATE albums SET title = 'Committed' WHERE id = 1", []).unwrap();
    assert_eq!(reader.version_catalog().unwrap().versions[&1].title, "Committed");
    assert_eq!(writer.version_catalog().unwrap().versions[&1].title, "Committed");
}

#[test]
fn a_reader_behind_a_newer_catalog_keeps_its_own_without_replacing_it() {
    let directory = tempfile::tempdir().unwrap();
    let (path, writer) = library(&directory, "Record");
    let behind = Library::open_read_only(&path).unwrap();
    let ahead = Library::open_read_only(&path).unwrap();
    behind.read_snapshot(|| {
        assert_eq!(behind.version_catalog().unwrap().versions[&1].title, "Record");
        writer.db.execute("UPDATE albums SET title = 'Changed' WHERE id = 1", []).unwrap();
        let newer = ahead.version_catalog().unwrap();
        assert_eq!(newer.versions[&1].title, "Changed");
        assert_eq!(behind.version_catalog().unwrap().versions[&1].title, "Record", "a snapshot reads what it saw");
        assert!(Arc::ptr_eq(&newer, &ahead.version_catalog().unwrap()), "an older snapshot does not replace a newer catalog");
    }).unwrap();
}

#[test]
fn the_catalog_goes_with_the_last_connection_that_asked_for_it() {
    let directory = tempfile::tempdir().unwrap();
    let (path, writer) = library(&directory, "Record");
    drop(writer);
    let first = Library::open_read_only(&path).unwrap();
    let second = Library::open_read_only(&path).unwrap();
    let catalog = first.version_catalog().unwrap();
    assert!(Arc::ptr_eq(&catalog, &second.version_catalog().unwrap()));
    let kept = Arc::downgrade(&catalog);
    drop(catalog);
    drop(first);
    assert!(kept.upgrade().is_some(), "another connection still reads it");
    drop(second);
    assert!(kept.upgrade().is_none(), "nothing keeps a catalog no connection can ask for");
}
