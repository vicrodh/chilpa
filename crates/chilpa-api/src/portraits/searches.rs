//! The searches the listener starts for the pictures the library lacks:
//! label logos, composers and album covers. Each goes on its own, says how
//! far it is and stops when it is asked to. What they find stays with the
//! listener's data, out of the caches' reach.
use super::{Host as _, Lent, Sweep};
use crate::SettingsRow as Row;
use chilpa_library::Library;
use chilpa_missing_covers::{Host, Record, Search};
use std::path::PathBuf;

const LABELS: &str = "library.pictures.labels";
const COMPOSERS: &str = "library.pictures.composers";
const COVERS: &str = "library.pictures.covers";

/// One that ended stays, to say how it went. The folder is where covers wait
/// to be taken, also after the search that wrote them ended.
#[derive(Default)]
pub(crate) struct Searches { labels: Option<Sweep>, composers: Option<Sweep>, covers: Option<(Search, tempfile::TempDir)>, covered: usize }

/// How far one of them is.
#[derive(Clone, Copy)]
struct Told { running: bool, done: usize, total: usize, found: usize, stopped: bool }

impl Searches {
    fn told(&self, key: &str) -> Option<Told> {
        let of = |sweep: &Option<Sweep>| sweep.as_ref().map(|sweep| sweep.progress()).map(|now| Told { running: now.running, done: now.done, total: now.total, found: now.found, stopped: !now.running && now.done < now.total });
        match key {
            LABELS => of(&self.labels),
            COMPOSERS => of(&self.composers),
            COVERS => self.covers.as_ref().map(|(search, _)| search.progress()).map(|now| Told { running: now.running, done: now.done, total: now.total, found: self.covered, stopped: now.stopped }),
            _ => None,
        }
    }
    pub(crate) fn going(&self) -> bool { [LABELS, COMPOSERS, COVERS].into_iter().any(|key| self.told(key).is_some_and(|told| told.running)) }
}

/// What `read` gives of the library, on the caller's thread.
fn library<T>(what: &str, read: impl FnOnce(&Library) -> rusqlite::Result<Vec<T>>) -> Vec<T> {
    Library::open_read_only(&Library::default_path()).map_err(|error| error.to_string())
        .and_then(|library| read(&library).map_err(|error| error.to_string()))
        .unwrap_or_else(|error| { eprintln!("chilpa-pictures: the library's {what} could not be read: {error}"); Vec::new() })
}

struct Covers(crate::metadata::worker::Network, PathBuf);
impl Host for Covers {
    fn allowed(&self) -> bool { Lent.allowed() }
    fn http(&self) -> &dyn chilpa_meta::Http { &self.0 }
    fn keep(&self, record: i64, bytes: &[u8]) -> Option<PathBuf> {
        let (extension, ..) = crate::metadata::artwork::check(bytes).ok()?;
        let path = self.1.join(format!("{record}.{extension}"));
        std::fs::write(&path, bytes).ok().map(|()| path)
    }
}

impl crate::Chilpa {
    /// Starts the search of a button, or stops the one that runs.
    pub(crate) fn picture_search_maintenance(&mut self, key: &str) -> Option<String> {
        if ![LABELS, COMPOSERS, COVERS].contains(&key) { return None; }
        let running = self.picture_searches.told(key).is_some_and(|told| told.running);
        let refused = !running && (!super::allowed() || key == COVERS && self.metadata_lookups_off());
        let searches = &mut self.picture_searches;
        match key {
            LABELS => searches.labels = (!running && !refused).then(|| super::labels::logos().sweep(|| {
                let mut labels = library("labels", Library::labels_shown);
                labels.retain(|label| super::labels::lacks(label));
                labels
            })),
            COMPOSERS => searches.composers = (!running && !refused).then(|| super::composers::found().sweep(|| {
                let mut names = library("composers", Library::composers_without_picture);
                names.retain(|name| super::composers::found().held(name, "").is_none());
                names
            })),
            _ => {
                let folder = (!running && !refused).then(|| tempfile::tempdir().ok()).flatten();
                (searches.covered, searches.covers) = (0, folder.map(|folder| (Search::start(Covers(crate::metadata::worker::Network::new(), folder.path().into()), || {
                    library("records", Library::records_to_cover).into_iter()
                        .map(|record| Record { id: record.id, title: record.title, artist: record.artist, mbid: record.mbid, year: record.year }).collect()
                }), folder)));
            }
        }
        Some(if refused { chilpa_i18n::t("Online lookups are turned off, so nothing can be searched for.") } else { String::new() })
    }

    /// Gives the records the covers found since the last look, unless they
    /// got one in between.
    pub(crate) fn take_found_covers(&mut self) {
        while let Some((id, path)) = self.picture_searches.covers.as_ref().and_then(|(search, _)| search.take()) {
            let lacks = self.library().is_some_and(|library| library.lacks_cover(id).unwrap_or(false));
            if lacks && self.choose_album_art(id, Some(&path)) { self.picture_searches.covered += 1; }
            let _ = std::fs::remove_file(path);
        }
    }

    /// Whether anything of the Library page runs in the background.
    pub fn library_work_going(&mut self) -> bool { self.analysis_status().going() || self.picture_searches.going() }

    pub(crate) fn picture_search_row(&self, row: &mut Row) {
        let Some(told) = self.picture_searches.told(&row.key) else { return };
        let (done, total, found) = (told.done.to_string(), told.total.to_string(), told.found.to_string());
        if told.running {
            row.action = chilpa_i18n::t("Cancel");
            row.description = chilpa_i18n::t_args("Searched {} of {}, {} found", &[&done, &total, &found]);
            if told.total > 0 { row.value = (told.done as f64 / told.total as f64).to_string(); }
        } else if told.total == 0 {
            row.description = chilpa_i18n::t("None is missing.");
        } else if told.stopped {
            row.description = chilpa_i18n::t_args("Stopped at {} of {}, {} found: the service did not answer. Search again to go on.", &[&done, &total, &found]);
        } else {
            row.description = chilpa_i18n::t_args("Searched {} of {}, {} found", &[&done, &total, &found]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_found_goes_to_the_record_that_still_lacks_it() {
        if !crate::test_support::in_own_profile("portraits::searches::tests::a_cover_found_goes_to_the_record_that_still_lacks_it") { return; }
        struct Drawn(PathBuf);
        impl chilpa_meta::Http for Drawn {
            fn get(&self, _: &str, _: &str, _: std::time::Duration, _: usize) -> Result<chilpa_meta::Reply, String> {
                let mut bytes = std::io::Cursor::new(Vec::new());
                image::RgbImage::from_pixel(4, 4, image::Rgb([200, 0, 0])).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
                Ok(chilpa_meta::Reply { status: 200, headers: Default::default(), body: bytes.into_inner() })
            }
        }
        impl Host for Drawn {
            fn allowed(&self) -> bool { true }
            fn http(&self) -> &dyn chilpa_meta::Http { self }
            fn keep(&self, record: i64, bytes: &[u8]) -> Option<PathBuf> {
                let path = self.0.join(format!("{record}.png"));
                std::fs::write(&path, bytes).ok().map(|()| path)
            }
        }
        let mut api = crate::Chilpa::new();
        api.library().unwrap().connection().execute_batch(
            "INSERT INTO sources(id, kind, provider, instance, enabled) VALUES (90, 'local', 'local', 'x', 1);
             INSERT INTO albums(id, title, album_artist, mbid) VALUES (1, 'Bare', 'A', 'ca891d65-d9b0-4258-89f7-e6ba29d83767'), (2, 'Meanwhile', 'A', 'ca891d65-d9b0-4258-89f7-e6ba29d83767');
             INSERT INTO tracks(id, source_id, external_id, title, album_id, added_at) VALUES (1, 90, '/1', 'x', 1, 1), (2, 90, '/2', 'x', 2, 1);").unwrap();
        let records: Vec<Record> = api.library().unwrap().records_to_cover().unwrap().into_iter()
            .map(|record| Record { id: record.id, title: record.title, artist: record.artist, mbid: record.mbid, year: 0 }).collect();
        assert_eq!(records.len(), 2);
        api.library().unwrap().set_album_artwork(2, Some("/mine.png")).unwrap();
        let folder = tempfile::tempdir().unwrap();
        api.picture_searches.covers = Some((Search::start(Drawn(folder.path().into()), move || records), folder));
        for _ in 0..400 {
            let going = api.picture_searches.going();
            api.take_found_covers();
            if !going { break; }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let kept = PathBuf::from(api.chosen_album_art(1).expect("a cover of its own"));
        assert!(kept.is_file() && kept.starts_with(chilpa_dirs::data()), "{}", kept.display());
        assert_eq!(api.chosen_album_art(2).as_deref(), Some("/mine.png"));
        assert_eq!(api.picture_searches.covered, 1);
    }
}
