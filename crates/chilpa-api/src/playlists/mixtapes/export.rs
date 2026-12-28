//! A collection written to a playlist file. `chilpa-mixtapes` resolves its
//! items as `use_mixtape` does, and its tracks are read and written here, off
//! the window's thread.

use super::*;
use crate::playlist_export::{write_rows, Exported};
use crate::TrackRow;
use chilpa_mixtapes::export::{file_name, in_the_way, sheet, Sheet};
use chilpa_mixtapes::{resolve, Ready};
pub use chilpa_mixtapes::Resolved as MixtapeTracks;
use std::sync::Arc;

impl Chilpa {
    /// The name the save dialog suggests for a collection.
    pub fn mixtape_export_name(&mut self, id: i64, plain: bool) -> String {
        file_name(self.library(), id, plain)
    }

    /// Resolves a collection's items for a file: `chilpa_mixtapes::resolve`
    /// tells how. `None` while Collections is off.
    pub fn export_mixtape(&mut self, steps: Vec<Step>, post: Post, ready: Ready) -> Option<Arc<()>> {
        on().then(|| resolve(self, steps, &post, ready))
    }
}

impl Reader {
    /// Writes those tracks of a collection to `path`, as any list is. Nothing
    /// is written once nobody holds what `wanted` points to.
    pub fn write_mixtape_file(&self, id: i64, tracks: &[String], path: &Path, plain: bool, wanted: &Weak<()>) -> Exported {
        let failed = |error: String| Exported { error, ..Exported::default() };
        let sheet = match sheet(&self.lib, id, tracks) {
            Ok(sheet) => sheet,
            Err(error) => return failed(error),
        };
        let rows = match self.rows_to_export(&sheet, tracks) {
            Ok(rows) => rows,
            Err(error) => return failed(words::unread(&error)),
        };
        if let Some(error) = in_the_way(path, &chilpa_playlist_files::with_extension(path, plain)) { return failed(error); }
        if wanted.strong_count() == 0 { return Exported::default(); }
        write_rows(Some(&self.lib), (sheet.name, sheet.description, rows), path, plain)
    }

    /// Each track as the library has it, or as its source said it, or by what
    /// was kept with it. Nobody is asked for more.
    fn rows_to_export(&self, sheet: &Sheet, tracks: &[String]) -> rusqlite::Result<Vec<TrackRow>> {
        let paths: Vec<String> = tracks_of(tracks).iter().map(|path| path.display().to_string()).collect();
        Ok(self.lib.tracks_by_paths(&paths)?.into_iter().zip(paths).map(|(row, path)| {
            let mut row = match row {
                Some(row) => crate::browse::row_of(row),
                None => self.catalog.as_ref().and_then(|catalog| Remembered(catalog).row(&path)).unwrap_or_else(|| bare(&path)),
            };
            if let Some((title, artist)) = sheet.named(&path, &row.title) {
                (row.title, row.artist) = (title.clone(), artist.clone());
            }
            row
        }).collect())
    }
}

/// What nobody here knows: a file by its own tags, and an entry by nothing,
/// as only its source could say.
fn bare(path: &str) -> TrackRow {
    if chilpa_models::RemoteEntry::is_remote(path) { TrackRow { path: path.into(), ..TrackRow::default() } } else { crate::browse::file_row(path) }
}
