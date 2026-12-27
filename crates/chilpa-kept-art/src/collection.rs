//! What the cover of a collection is made of. `chilpa-mixtapes` knows its
//! items and keeps the cover chosen for it.
use crate::{subject, Subject, READ};
use chilpa_library::Library;
use chilpa_mixtapes::{document, on, store, words, Sources, StoreError};

/// The cover chosen for a collection. None while Collections is off.
pub fn collection_cover(lib: &Library, id: i64) -> Option<String> {
    if !on() { return None; }
    store::get(lib, id).ok()?.map(|mixtape| mixtape.cover).filter(|path| !path.is_empty())
}

/// Its name and the covers its items show today, or why they are not known,
/// as the listener reads it: a cover made then would take the place of one
/// nobody saw. There is no collection while Collections is off.
pub fn collection_subject(lib: &Library, id: i64, sources: &dyn Sources) -> Result<Subject, String> {
    let gone = || words::store_error(&StoreError::Gone);
    if !on() { return Err(gone()); }
    let unread = |error| words::unread(&error);
    let mixtape = store::get(lib, id).map_err(unread)?.ok_or_else(gone)?;
    let found = document::covers(lib, id, READ, sources).map_err(unread)?;
    Ok(subject(lib, mixtape.name, String::new(), found, Some(&mixtape.cover)))
}
