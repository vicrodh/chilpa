//! Moods in the window: the library by how it sounds. What it is and how it
//! goes are the facade's (`chilpa_api::Chilpa::moods`, `chilpa_api::Reader`);
//! this crate draws it and keeps the one mood on screen.

use chilpa_api::{TrackEntry, TrackRow};
use std::cell::RefCell;
use std::rc::Rc;

mod page;
pub mod bridge {
    pub mod mood;
    pub mod moods;
}

thread_local! {
    /// The mood on screen, by its track and key, and its tracks. Only one is
    /// kept, and leaving the page frees it.
    static SHOWN: RefCell<(i64, String, Rc<Vec<TrackRow>>)> = RefCell::default();
}

/// The tracks of the mood on screen, and how long they last, for the track
/// list; none of any other.
pub fn entries(track: i64, key: &str) -> (Vec<TrackEntry>, u64) {
    let rows = SHOWN.with(|shown| {
        let shown = shown.borrow();
        if (shown.0, shown.1.as_str()) == (track, key) { shown.2.clone() } else { Rc::default() }
    });
    chilpa_api::timed_entries(rows.iter().cloned().map(TrackEntry::Track).collect(), None)
}

fn show(track: i64, key: &str, rows: Vec<TrackRow>) {
    SHOWN.with(|shown| *shown.borrow_mut() = (track, key.to_owned(), Rc::new(rows)));
}

/// Frees the mood on screen, unless another took its place.
fn put_away(track: i64, key: &str) {
    SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        if (shown.0, shown.1.as_str()) == (track, key) { *shown = Default::default(); }
    });
}
