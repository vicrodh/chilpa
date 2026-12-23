//! Smart playlists in the window: lists that are their rules. The work is
//! the facade's (`chilpa_api::Reader::smart_list_page` and its neighbours);
//! this crate draws it and keeps the one list on screen.

use chilpa_api::{TrackEntry, TrackRow};
use std::cell::RefCell;
use std::rc::Rc;

pub mod bridge {
    pub mod smart_lists;
}

thread_local! {
    /// The list on screen and the tracks its rules chose. Only one is kept,
    /// and leaving the page frees it.
    static SHOWN: RefCell<(i64, Rc<Vec<TrackRow>>)> = RefCell::new((0, Rc::default()));
}

/// The tracks of the smart playlist on screen that go with what is typed,
/// and how long they last, for the track list.
pub fn entries(id: i64, typed: &str) -> (Vec<TrackEntry>, u64) {
    let all = rows(id).iter().cloned().map(TrackEntry::Track).collect();
    chilpa_api::timed_entries(chilpa_api::entries_matching(all, typed), None)
}

/// The tracks of a smart playlist while it is the one on screen; none for
/// any other.
pub(crate) fn rows(id: i64) -> Rc<Vec<TrackRow>> {
    SHOWN.with(|shown| {
        let shown = shown.borrow();
        if shown.0 == id { shown.1.clone() } else { Rc::default() }
    })
}

pub(crate) fn show(id: i64, rows: Vec<TrackRow>) {
    SHOWN.with(|shown| *shown.borrow_mut() = (id, Rc::new(rows)));
}
