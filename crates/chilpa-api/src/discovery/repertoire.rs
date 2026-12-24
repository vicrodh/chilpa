//! The pages of periods, performers and instruments, from what this reader has.
use super::works::Columns;
use crate::{library_sources::SourceIndex, Reader};
use chilpa_repertoire::{instruments, performers, periods};
use serde_json::{json, Value};

impl Reader {
    /// The "periods", the "performers" or the "instruments" of the library, a section each;
    /// `only` is the id of the one opened, which comes whole.
    pub fn repertoire_page(&self, kind: &str, only: &str) -> Value {
        let index = self.source_index().1;
        let page = if kind == "periods" {
            self.discovery_names_checked(true, &[], &index)
                .map(|people| periods::document(people, only, |name| self.lib.artist_artwork(name).ok().flatten().unwrap_or_default()))
        } else if kind == "performers" {
            performers::document(&self.lib, &self.classical_using(&index).0)
        } else {
            self.instruments_page(only, &index)
        };
        page.unwrap_or_else(|error| json!({"error": error, "sections": []}))
    }

    pub(crate) fn instruments_page(&self, only: &str, index: &SourceIndex) -> Result<Value, String> {
        let (genres, classical) = self.classical_using(index);
        self.read_ahead_classical_records(index, &classical);
        let (found, _) = self.compositions_ordered_using("", "", "", "", 0..usize::MAX, index, false, &genres, &classical, false, false, &mut Columns::default())?;
        let works: Vec<_> = found.into_iter().filter(|(work, of_genre)| classical.work(&work.composers, *of_genre)).map(|(work, _)| instruments::Work {
            key: work.key, title: work.title, composers: work.composers, instrumentation: work.instrumentation, recordings: work.recordings,
        }).collect();
        Ok(instruments::document(&works, &instruments::players(&self.lib, &genres)?, only))
    }
}
