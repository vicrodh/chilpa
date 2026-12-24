//! What a save of the editor left on disk, told to the library whole: the
//! credits its form does not carry, and the discs that are one record now.

use super::*;

/// Reads the saved tracks again, each from its own file or from the image
/// that holds it, and puts the records they make together. Returns the
/// record of each track in `ids`' order.
///
/// A file that cannot be read now keeps what the save wrote down of it: the
/// next scan reads it. It reads files, so it is not for the window's thread.
pub fn settle_saved(lib: &Library, ids: &[i64], containers: &dyn Containers, cache: Option<&Path>) -> Result<Vec<i64>, String> {
    let mut saved: Vec<(i64, String)> = Vec::new();
    for id in ids {
        let row = lib.db.query_row(
            "SELECT t.id, t.external_id FROM tracks t JOIN sources s ON s.id = t.source_id WHERE t.id = ?1 AND s.provider = 'local'",
            [id], |r| Ok((r.get(0)?, r.get(1)?)));
        if let Ok(row) = row { saved.push(row); }
    }
    let mut images: BTreeSet<String> = BTreeSet::new();
    for (id, path) in &saved {
        match chilpa_models::inside::container_of(path) {
            Some(image) => { images.insert(image.to_owned()); }
            None => {
                if let Err(error) = reconcile_metadata_file(lib, *id, path, Path::new(path)) {
                    eprintln!("chilpa-library: a saved file was not read again: {error}");
                }
            }
        }
    }
    for image in images {
        if let Err(error) = image_again(lib, &image, containers, cache) {
            eprintln!("chilpa-library: a saved image was not read again: {error}");
        }
    }
    assemble_saved(lib, ids)
}

/// Puts together the records these tracks make, once their files were read
/// again. Returns the record of each, in `ids`' order.
pub fn assemble_saved(lib: &Library, ids: &[i64]) -> Result<Vec<i64>, String> {
    let said = |error: rusqlite::Error| error.to_string();
    lib.prepare_metadata_reconcile().map_err(said)?;
    for id in ids { lib.metadata_release_changed(*id).map_err(said)?; }
    lib.assemble_metadata_releases().map_err(said)?;
    ids.iter().map(|id| lib.db.query_row("SELECT coalesce(album_id, 0) FROM tracks WHERE id = ?1", [id], |r| r.get(0)).map_err(said)).collect()
}

/// One image a scan already listed, read as the scan reads it. What it
/// holds of other audio does not change with a save.
fn image_again(lib: &Library, image: &str, containers: &dyn Containers, cache: Option<&Path>) -> rusqlite::Result<()> {
    let listed: Option<(i64, i64)> = lib.db.query_row(
        "SELECT s.root_id, t.source_id FROM scanned_files s JOIN tracks t ON t.id = s.track_id WHERE s.container = ?1 LIMIT 1",
        [image], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((root_id, source)) = listed else { return Ok(()) };
    let tx = lib.write_transaction()?;
    let found = Found { lib, source, root_id, now: now_unix(), cache };
    let (mut report, mut readable, mut unread, mut homes) = (ScanReport::default(), HashSet::new(), Unread::default(), Homes::new());
    match found.container(Path::new(image), containers, &mut report, &mut readable, &mut unread, &mut homes)? {
        Cut::Listed | Cut::Unchanged => {
            crate::store::composer_identity::settle(&lib.db)?;
            tx.commit()
        }
        // The rows stay as they are: whether it is gone is a scan's to say.
        Cut::Nothing | Cut::Unreadable => Ok(()),
    }
}
