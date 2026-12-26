//! The sidebar's own destinations: their order and which are shown
//! (Settings > Navigation). A hidden one leaves the sidebar and the Menu
//! button only; its screen still opens from links, shortcuts and search.

use crate::navigation::Screen;
use crate::settings_rows::SettingsRow;
use crate::Chilpa;

/// The preference: ids in order, separated by commas, with a leading `-`
/// on the ones turned off.
pub(crate) const KEY: &str = "navigation.sidebar";
/// Whether the playlists are listed in the sidebar. Turning it off turns
/// their entry on, and back.
pub(crate) const PLAYLISTS: &str = "navigation.playlistsInSidebar";
/// The single switch Devices had before this list.
const LEGACY_DEVICES: &str = "navigation.devices";

/// The page of every playlist. Off until it is asked for, as the sidebar
/// already lists them.
const PLAYLISTS_ENTRY: &str = "playlistManager";
/// The listener's collections, an entry only while they are on.
const COLLECTIONS_ENTRY: &str = "collections";

/// Every destination, in the order a new profile shows them. The ids are
/// the screens' names.
/// "slopLists" is drawn only while an AI Lists plugin runs.
pub(crate) const ENTRIES: [&str; 16] = [
    "home", "library", "artists", "albums", "tracks", PLAYLISTS_ENTRY, COLLECTIONS_ENTRY, "labels", "genres", "tags", "slopLists",
    "composers", "compositions", "folders", "openMedia", "deviceSync",
];

fn entries(collections: bool) -> impl Iterator<Item = &'static str> {
    ENTRIES.into_iter().filter(move |id| collections || *id != COLLECTIONS_ENTRY)
}

/// Every known entry exactly once, as `(id, shown)`: unknown and repeated
/// ids are dropped, missing ones are appended shown, and when none is
/// shown the first one is. A missing playlists' page comes in off, after
/// Tracks.
pub(crate) fn normalized(raw: &str, collections: bool) -> Vec<(&'static str, bool)> {
    let mut out: Vec<(&'static str, bool)> = Vec::new();
    for part in raw.split(',').map(str::trim) {
        let (shown, id) = match part.strip_prefix('-') {
            Some(id) => (false, id),
            None => (true, part),
        };
        if let Some(known) = entries(collections).find(|entry| *entry == id) {
            if !out.iter().any(|(seen, _)| *seen == known) {
                out.push((known, shown));
            }
        }
    }
    for id in entries(collections) {
        if out.iter().any(|(seen, _)| *seen == id) { continue; }
        if id == PLAYLISTS_ENTRY {
            let at = out.iter().position(|(seen, _)| *seen == "tracks").map_or(out.len(), |tracks| tracks + 1);
            out.insert(at, (id, false));
        } else {
            out.push((id, true));
        }
    }
    if !out.iter().any(|(_, shown)| *shown) {
        out[0].1 = true;
    }
    out
}

pub(crate) fn encoded(entries: &[(&str, bool)]) -> String {
    entries.iter().map(|(id, shown)| if *shown { id.to_string() } else { format!("-{id}") }).collect::<Vec<_>>().join(",")
}

/// What is written for a whole `layout`. While Collections is off the window
/// does not know its entry: it keeps the place and the state `was` had for
/// it, for when it is on again.
fn written(layout: &str, was: Option<&str>, collections: bool) -> String {
    let names = |raw: &&str| raw.split(',').any(|part| part.trim().trim_start_matches('-') == COLLECTIONS_ENTRY);
    let Some(was) = was.filter(|raw| !collections && names(raw)) else { return layout.to_string() };
    let (was, mut entries) = (normalized(was, true), normalized(layout, false));
    if let Some(at) = was.iter().position(|(id, _)| *id == COLLECTIONS_ENTRY) { entries.insert(at, was[at]); }
    encoded(&entries)
}

/// The layout as kept. Before it was ever kept: every entry in order, with
/// Devices off when its old switch was.
fn kept(collections: bool) -> Vec<(&'static str, bool)> {
    let window = chilpa_core::settings::load().window;
    if let Some(raw) = window.get(KEY) {
        return normalized(raw, collections);
    }
    let devices_off = window.get(LEGACY_DEVICES).is_some_and(|value| value == "false");
    entries(collections).map(|id| (id, id != PLAYLISTS_ENTRY && !(devices_off && id == "deviceSync"))).collect()
}

/// Where Chilpa opens when no tabs are brought back: the first entry shown,
/// or Home when that is Collections and it is off.
pub(crate) fn first_shown() -> Screen {
    opens_on(&kept(true), chilpa_mixtapes::on())
}

fn opens_on(layout: &[(&str, bool)], collections: bool) -> Screen {
    layout.iter().find(|(_, shown)| *shown).and_then(|(id, _)| Screen::named(id, collections)).unwrap_or(Screen::Home)
}

impl Chilpa {
    /// The sidebar's destinations for the window, normalized.
    pub fn sidebar_layout(&self) -> String {
        encoded(&kept(chilpa_mixtapes::on()))
    }

    /// Whether Collections is there: the one place the window asks.
    pub fn collections_on(&self) -> bool {
        chilpa_mixtapes::on()
    }

    fn keep_layout(&mut self, layout: &str) -> bool {
        let layout = written(layout, self.preference(KEY).as_deref(), chilpa_mixtapes::on());
        self.remember_preference_checked(KEY, &layout).is_ok()
    }

    /// Takes only a whole, normalized layout: the window always sends
    /// every entry, so anything else (none shown, an unknown id, a missing
    /// one) is refused rather than repaired.
    pub(crate) fn sidebar_entries_setting(&mut self, key: &str, value: &str) -> bool {
        if key == PLAYLISTS {
            if !matches!(value, "true" | "false") || self.remember_preference_checked(key, value).is_err() { return false; }
            let mut entries = kept(chilpa_mixtapes::on());
            for (id, shown) in &mut entries { if *id == PLAYLISTS_ENTRY { *shown = value == "false"; } }
            // The only entry shown stays, as anywhere else.
            return !entries.iter().any(|(_, shown)| *shown) || self.keep_layout(&encoded(&entries));
        }
        if key != KEY || encoded(&normalized(value, chilpa_mixtapes::on())) != value {
            return false;
        }
        self.keep_layout(value)
    }

    pub(crate) fn sidebar_entries_row(&self, row: &mut SettingsRow) -> bool {
        match row.key.as_str() {
            KEY => row.value = self.sidebar_layout(),
            PLAYLISTS => row.value = self.playlists_in_sidebar().to_string(),
            _ => return false,
        }
        true
    }

    /// The playlists' page is an entry of the sidebar, and goes by its name.
    pub(crate) fn playlists_entry_shown(&self) -> bool { kept(chilpa_mixtapes::on()).contains(&(PLAYLISTS_ENTRY, true)) }

    /// The sidebar lists the playlists.
    pub fn playlists_in_sidebar(&self) -> bool {
        self.preference(PLAYLISTS).as_deref() != Some("false")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(entries: &[(&str, bool)]) -> Vec<String> {
        entries.iter().map(|(id, shown)| if *shown { id.to_string() } else { format!("-{id}") }).collect()
    }

    #[test]
    fn every_entry_is_a_screen_the_navigation_knows() {
        for id in ENTRIES {
            assert_eq!(Screen::named(id, true).map(Screen::name), Some(id), "{id} is not a navigation screen");
        }
    }

    #[test]
    fn nothing_kept_is_every_entry_in_order_with_the_playlists_page_off() {
        for collections in [false, true] {
            assert_eq!(normalized("", collections), entries(collections).map(|id| (id, id != PLAYLISTS_ENTRY)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn collections_has_a_place_only_while_it_is_on() {
        let list = |collections| encoded(&normalized("", collections));
        assert_eq!(list(false), "home,library,artists,albums,tracks,-playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,deviceSync");
        assert_eq!(list(true), list(false).replace("-playlistManager,", "-playlistManager,collections,"));
        let saved = list(true).replace("collections", "-collections");
        assert_eq!((encoded(&normalized(&saved, false)), encoded(&normalized(&saved, true))), (list(false), saved));
    }

    #[test]
    fn collections_comes_back_where_it_was_after_an_edit_made_while_it_was_off() {
        for entry in ["collections", "-collections"] {
            let saved = format!("albums,{entry},home,library,artists,tracks,-playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,deviceSync");
            let shown = encoded(&normalized(&saved, false));
            assert!(!shown.contains("collections"));
            let edited = shown.replace("albums,home,library", "library,albums,-home");
            let kept = written(&edited, Some(&saved), false);
            assert_eq!(encoded(&normalized(&kept, false)), edited, "off, the list is the one the listener left");
            assert_eq!(encoded(&normalized(&kept, true)), edited.replace("library,", &format!("library,{entry},")));
            assert_eq!(written(&edited, Some(&kept), false), kept, "however many times it is edited");
        }
        let never = encoded(&normalized("", false));
        assert_eq!(written(&never, None, false), never);
        assert_eq!(written(&never, Some(&never), false), never, "one that never had it gets nothing");
        assert_eq!(written(&never, Some("collections"), true), never, "on, the window sends it itself");
    }

    #[test]
    fn a_start_on_collections_opens_home_while_it_is_off() {
        let layout = normalized("-home,collections,library", true);
        assert_eq!((opens_on(&layout, true), opens_on(&layout, false)), (Screen::Mixtapes, Screen::Home));
        let layout = normalized("-home,library,collections", true);
        assert_eq!((opens_on(&layout, true), opens_on(&layout, false)), (Screen::Library, Screen::Library));
    }

    #[test]
    fn unknown_and_repeated_ids_are_dropped_and_missing_ones_appended_shown() {
        for collections in [false, true] {
            let got = normalized("tracks,nowhere,-home,tracks,-genres", collections);
            assert_eq!(&ids(&got)[..4], ["tracks", "-playlistManager", "-home", "-genres"]);
            assert_eq!(got.len(), entries(collections).count(), "every entry exactly once");
            assert!(got[4..].iter().all(|(_, shown)| *shown), "a missing entry comes back shown: {got:?}");
        }
    }

    #[test]
    fn at_least_one_entry_stays_shown() {
        let all_off = ENTRIES.iter().map(|id| format!("-{id}")).collect::<Vec<_>>().join(",");
        for collections in [false, true] {
            let got = normalized(&all_off, collections);
            assert_eq!(got.iter().filter(|(_, shown)| *shown).count(), 1);
            assert_eq!(got[0], ("home", true));
        }
    }

    #[test]
    fn encoding_round_trips() {
        let raw = "albums,-home,library,artists,tracks,playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,-deviceSync";
        assert_eq!(encoded(&normalized(raw, false)), raw);
        let raw = raw.replace("labels", "labels,-collections");
        assert_eq!(encoded(&normalized(&raw, true)), raw);
    }

    #[test]
    fn a_layout_saved_before_tags_existed_shows_them_at_the_end() {
        let got = normalized("albums,-home,library,artists,tracks,genres,composers,compositions,folders,openMedia,-deviceSync", false);
        assert_eq!(&got[got.len() - 3..], [("labels", true), ("tags", true), ("slopLists", true)]);
    }

    #[test]
    fn a_layout_saved_before_ai_lists_existed_shows_them_at_the_end() {
        let got = normalized("albums,-home,library,artists,tracks,genres,tags,composers,compositions,folders,openMedia,-deviceSync", false);
        assert_eq!(&got[got.len() - 2..], [("labels", true), ("slopLists", true)]);
    }

    #[test]
    fn a_saved_entry_that_is_no_longer_one_leaves_no_row() {
        let got = normalized("albums,composers,compositions,periods,-instruments,folders", true);
        assert_eq!(&got[..4], [("albums", true), ("composers", true), ("compositions", true), ("folders", true)]);
        assert_eq!(got.len(), ENTRIES.len());
    }

    #[test]
    fn a_layout_saved_before_labels_existed_shows_them_at_the_end() {
        let got = normalized("albums,-home,library,artists,tracks,genres,tags,slopLists,composers,compositions,folders,openMedia,-deviceSync", false);
        assert_eq!(got.last(), Some(&("labels", true)));
    }

    #[test]
    fn a_layout_saved_before_collections_existed_shows_them_at_the_end() {
        let raw = "albums,-home,library,artists,tracks,-playlistManager,genres,labels,tags,slopLists,composers,compositions,folders,openMedia,-deviceSync";
        assert_eq!(encoded(&normalized(raw, true)), format!("{raw},collections"));
        assert_eq!(encoded(&normalized(raw, false)), raw);
    }
}
