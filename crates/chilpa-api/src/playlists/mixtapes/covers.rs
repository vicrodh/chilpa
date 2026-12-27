//! The covers of what was removed from the collections, let go at a start.

use crate::{chosen_artwork, Chilpa};
use chilpa_library::Library;
use chilpa_mixtapes::{on, removed};
use std::time::Instant;

impl Chilpa {
    /// The library has just been opened, so nothing was removed in this run
    /// yet, and what was removed in another can no longer come back. Which
    /// items those are is read here; the rest happens on a thread of its own.
    pub(crate) fn release_removed_covers(&self) {
        let Some(lib) = self.library.as_ref().filter(|_| on()) else { return };
        let gone = match removed::items(lib) {
            Ok(gone) if gone.is_empty() => return,
            Ok(gone) => gone,
            Err(error) => return eprintln!("collections: the covers of what was removed could not be read: {error}"),
        };
        let spawned = std::thread::Builder::new().name("chilpa-removed-covers".into()).spawn(move || {
            let folder = chosen_artwork::folder();
            let released = Library::open_existing(&Library::default_path()).and_then(|lib| removed::release(&lib, &gone, |cover| {
                let began = Instant::now();
                chosen_artwork::let_go(&lib, &folder, cover);
                // As long again with the files free: taken and left without a
                // pause, a cover chosen in the window could wait for them all.
                std::thread::sleep(began.elapsed());
            }));
            // What was not forgotten waits for the next start.
            if let Err(error) = released { eprintln!("collections: the covers of what was removed were not let go: {error}"); }
        });
        if let Err(error) = spawned { eprintln!("collections: the covers of what was removed were not let go: {error}"); }
    }
}
