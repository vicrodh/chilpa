//! The covers of what was removed from the collections, let go at a start.

use crate::{chosen_artwork, Chilpa};
use chilpa_mixtapes::{on, removed};

impl Chilpa {
    /// The library has just been opened, so nothing was removed in this run
    /// yet, and what was removed in another can no longer come back.
    pub(crate) fn release_removed_covers(&self) {
        let Some(lib) = self.library.as_ref().filter(|_| on()) else { return };
        let folder = chosen_artwork::folder();
        removed::release_aside(lib, move |lib, cover| chilpa_kept_art::let_go(lib, &folder, cover));
    }
}
