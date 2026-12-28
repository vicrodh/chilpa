//! Records heard lately that have no tag, themselves or on any track.

use crate::Result;
use chilpa_library::store::tags::HeardAlbum;
use chilpa_library::Library;

const RECORDS: usize = 5;
/// How many are looked at in one read.
const AT_ONCE: usize = 50;

/// Up to five, the one heard last first.
pub(crate) fn heard(library: &Library) -> Result<Vec<HeardAlbum>> {
    let mut found = Vec::new();
    let mut looked = 0;
    while found.len() < RECORDS {
        let next = library.albums_heard(looked, AT_ONCE)?;
        looked += next.len();
        let last = next.len() < AT_ONCE;
        found.extend(next.into_iter().filter(|album| !album.tagged));
        if last {
            break;
        }
    }
    found.truncate(RECORDS);
    Ok(found)
}
