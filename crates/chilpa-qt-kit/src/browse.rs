//! I share the Library filter, facets, snapshot and bounded page caches
//! across its views. State lives on the UI thread; Rc avoids copying ids.

use chilpa_api::{Facets, Filter, Snapshot, TrackOrder};
use cxx_qt_lib::QString;
use std::cell::RefCell;
use std::rc::Rc;

/// What the listener asked of the library: a filter, an order, and whether
/// one card stands for a record's versions and for its copies.
#[derive(Clone, Default, PartialEq)]
pub struct Asked {
    pub filter: Filter,
    pub order: TrackOrder,
    pub grouped: (bool, bool),
}

#[derive(Default)]
pub struct State {
    pub filter: Filter,
    pub order: TrackOrder,
    pub facets: Rc<Facets>,
    pub snapshot: Rc<Snapshot>,
    pub album_pages: Rc<RefCell<chilpa_api::PageCache<chilpa_api::Album>>>,
    pub track_pages: Rc<RefCell<chilpa_api::PageCache<Option<chilpa_api::TrackRow>>>>,
    pub page_revision: i32,
    /// What the snapshot answers, and which question that is: it moves when
    /// the listener chooses, never when the library does.
    asked: Asked,
    pub question: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn read<R>(f: impl FnOnce(&State) -> R) -> R {
    STATE.with(|s| f(&s.borrow()))
}

pub fn write<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// What a grid's rows are of, beside its own controls. The library's grid is
/// of the question asked and not of each reading: read again under an open
/// page, it keeps its rows and the page its place.
pub fn grid_context(kind: &QString, given: &QString) -> QString {
    if *kind == QString::from("library") { QString::from(&read(|state| state.question).to_string()) } else { given.clone() }
}

/// Installs a changed answer and resets row pages only if their identity moved.
pub fn publish(facets: Facets, snapshot: Snapshot, asked: Asked, revision: i32) -> Option<Rc<Facets>> {
    write(|state| {
        let chosen = state.asked != asked;
        // The switch of a grouping moves before the library is read by it: an
        // answer that brings nothing new may be from before, and leaves it asked.
        let grouped = std::mem::replace(&mut state.asked, asked).grouped;
        let ids_unchanged = state.snapshot.ids == snapshot.ids && state.snapshot.album_ids == snapshot.album_ids;
        if ids_unchanged && state.page_revision == revision {
            if state.facets.as_ref() == &facets && state.snapshot.totals == snapshot.totals {
                state.asked.grouped = grouped;
                return None;
            }
        } else {
            state.album_pages = Rc::default();
            state.track_pages = Rc::default();
            state.page_revision = revision;
        }
        if chosen { state.question += 1; }
        let facets = Rc::new(facets);
        state.facets = facets.clone();
        state.snapshot = Rc::new(snapshot);
        Some(facets)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(ids: &[i64]) -> Snapshot { Snapshot { album_ids: ids.to_vec(), ..Default::default() } }
    fn question() -> u64 { read(|state| state.question) }

    fn asked(genre: &str, order: TrackOrder, grouped: (bool, bool)) -> Asked {
        Asked { filter: Filter { genres: vec![genre.into()], ..Default::default() }, order, grouped }
    }

    /// A play that measured a track, a sync or a scan reads the library again:
    /// what the records answer is the same, whatever they are now. A filter
    /// or an order chosen that brings other records is another question.
    #[test]
    fn only_a_choice_asks_another_question() {
        let first = question();
        assert!(publish(Facets::default(), snapshot(&[1, 2]), Asked::default(), 1).is_some());
        assert_eq!(question(), first, "the first reading answers what the library starts with");
        assert!(publish(Facets::default(), snapshot(&[1, 2, 3]), Asked::default(), 2).is_some());
        assert_eq!(question(), first, "a refresh that brings a record asks nothing else");
        assert!(publish(Facets::default(), snapshot(&[1, 2, 3]), Asked::default(), 2).is_none(), "nothing changed");
        let jazz = |order| asked("Jazz", order, (false, false));
        assert!(publish(Facets::default(), snapshot(&[1, 2, 3]), jazz(TrackOrder::Artist), 2).is_none(), "a choice that changes nothing shown moves nothing");
        assert!(publish(Facets::default(), snapshot(&[1, 2, 3]), jazz(TrackOrder::Artist), 3).is_some());
        assert_eq!(question(), first, "nor does a refresh after it");
        assert!(publish(Facets::default(), snapshot(&[2]), jazz(TrackOrder::Year), 3).is_some());
        assert_ne!(question(), first, "another order is another list");
        let chosen = question();
        assert!(publish(Facets::default(), snapshot(&[1, 2, 3]), asked("Rock", TrackOrder::Year, (false, false)), 3).is_some());
        assert_ne!(question(), chosen, "and so is another filter");
    }

    /// Grouping versions or copies is the listener's choice too. A record kept
    /// apart from its card's menu is not: the library changed, and the page
    /// that shows it stays where it was.
    #[test]
    fn grouping_the_library_asks_another_question() {
        let of = |grouped| asked("Jazz", TrackOrder::Artist, grouped);
        publish(Facets::default(), snapshot(&[1, 2]), of((true, true)), 1);
        let first = question();
        assert!(publish(Facets::default(), snapshot(&[1, 2]), of((false, true)), 1).is_none(), "read before the switch was kept");
        assert_eq!(question(), first);
        assert!(publish(Facets::default(), snapshot(&[1, 2, 3]), of((false, true)), 2).is_some());
        let versions = question();
        assert_ne!(versions, first, "versions");
        publish(Facets::default(), snapshot(&[1, 2, 3, 4]), of((false, false)), 3);
        let copies = question();
        assert_ne!(copies, versions, "copies");
        publish(Facets::default(), snapshot(&[1, 2, 3, 4, 5]), of((false, false)), 4);
        assert_eq!(question(), copies, "a record kept apart");
    }
}
