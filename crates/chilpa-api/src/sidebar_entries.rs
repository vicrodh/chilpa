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

/// Every destination, in the order a new profile shows them. The ids are
/// the screens' names.
/// "slopLists" is drawn only while an AI Lists plugin runs.
pub(crate) const ENTRIES: [&str; 17] = [
    "home", "library", "artists", "albums", "tracks", PLAYLISTS_ENTRY, "labels", "genres", "tags", "slopLists",
    "composers", "compositions", "periods", "instruments", "folders", "openMedia", "deviceSync",
];

/// Every known entry exactly once, as `(id, shown)`: unknown and repeated
/// ids are dropped, missing ones are appended shown, and when none is
/// shown the first one is. A missing playlists' page comes in off, after
/// Tracks.
pub(crate) fn normalized(raw: &str) -> Vec<(&'static str, bool)> {
    let mut out: Vec<(&'static str, bool)> = Vec::new();
    for part in raw.split(',').map(str::trim) {
        let (shown, id) = match part.strip_prefix('-') {
            Some(id) => (false, id),
            None => (true, part),
        };
        if let Some(known) = ENTRIES.iter().find(|entry| **entry == id) {
            if !out.iter().any(|(seen, _)| seen == known) {
                out.push((known, shown));
            }
        }
    }
    for id in ENTRIES {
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

/// The layout as kept. Before it was ever kept: every entry in order, with
/// Devices off when its old switch was.
fn kept() -> Vec<(&'static str, bool)> {
    let window = chilpa_core::settings::load().window;
    if let Some(raw) = window.get(KEY) {
        return normalized(raw);
    }
    let devices_off = window.get(LEGACY_DEVICES).is_some_and(|value| value == "false");
    ENTRIES.iter().map(|id| (*id, *id != PLAYLISTS_ENTRY && !(devices_off && *id == "deviceSync"))).collect()
}

/// Where Chilpa opens when no tabs are brought back: the first entry shown.
pub(crate) fn first_shown() -> Screen {
    kept().into_iter().find(|(_, shown)| *shown).and_then(|(id, _)| Screen::from_name(id)).unwrap_or(Screen::Home)
}

impl Chilpa {
    /// The sidebar's destinations for the window, normalized.
    pub fn sidebar_layout(&self) -> String {
        encoded(&kept())
    }

    /// Takes only a whole, normalized layout: the window always sends
    /// every entry, so anything else (none shown, an unknown id, a missing
    /// one) is refused rather than repaired.
    pub(crate) fn sidebar_entries_setting(&mut self, key: &str, value: &str) -> bool {
        if key == PLAYLISTS {
            if !matches!(value, "true" | "false") || self.remember_preference_checked(key, value).is_err() { return false; }
            let mut entries = kept();
            for (id, shown) in &mut entries { if *id == PLAYLISTS_ENTRY { *shown = value == "false"; } }
            // The only entry shown stays, as anywhere else.
            return !entries.iter().any(|(_, shown)| *shown) || self.remember_preference_checked(KEY, &encoded(&entries)).is_ok();
        }
        if key != KEY || encoded(&normalized(value)) != value {
            return false;
        }
        self.remember_preference_checked(key, value).is_ok()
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
    pub(crate) fn playlists_entry_shown(&self) -> bool { kept().contains(&(PLAYLISTS_ENTRY, true)) }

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
            assert!(crate::navigation::Screen::from_name(id).is_some(), "{id} is not a navigation screen");
        }
    }

    #[test]
    fn nothing_kept_is_every_entry_in_order_with_the_playlists_page_off() {
        assert_eq!(normalized(""), ENTRIES.iter().map(|id| (*id, *id != PLAYLISTS_ENTRY)).collect::<Vec<_>>());
    }

    #[test]
    fn unknown_and_repeated_ids_are_dropped_and_missing_ones_appended_shown() {
        let got = normalized("tracks,nowhere,-home,tracks,-genres");
        assert_eq!(&ids(&got)[..4], ["tracks", "-playlistManager", "-home", "-genres"]);
        assert_eq!(got.len(), ENTRIES.len(), "every entry exactly once");
        assert!(got[4..].iter().all(|(_, shown)| *shown), "a missing entry comes back shown: {got:?}");
    }

    #[test]
    fn at_least_one_entry_stays_shown() {
        let all_off = ENTRIES.iter().map(|id| format!("-{id}")).collect::<Vec<_>>().join(",");
        let got = normalized(&all_off);
        assert_eq!(got.iter().filter(|(_, shown)| *shown).count(), 1);
        assert_eq!(got[0], ("home", true));
    }

    #[test]
    fn encoding_round_trips() {
        let raw = "albums,-home,library,artists,tracks,playlistManager,labels,genres,tags,slopLists,composers,compositions,periods,instruments,folders,openMedia,-deviceSync";
        assert_eq!(encoded(&normalized(raw)), raw);
    }

    #[test]
    fn a_layout_saved_before_tags_existed_shows_them_at_the_end() {
        let got = normalized("albums,-home,library,artists,tracks,genres,composers,compositions,periods,instruments,folders,openMedia,-deviceSync");
        assert_eq!(&got[got.len() - 3..], [("labels", true), ("tags", true), ("slopLists", true)]);
    }

    #[test]
    fn a_layout_saved_before_ai_lists_existed_shows_them_at_the_end() {
        let got = normalized("albums,-home,library,artists,tracks,genres,tags,composers,compositions,periods,instruments,folders,openMedia,-deviceSync");
        assert_eq!(&got[got.len() - 2..], [("labels", true), ("slopLists", true)]);
    }

    #[test]
    fn a_layout_saved_before_labels_existed_shows_them_at_the_end() {
        let got = normalized("albums,-home,library,artists,tracks,genres,tags,slopLists,composers,compositions,periods,instruments,folders,openMedia,-deviceSync");
        assert_eq!(got.last(), Some(&("labels", true)));
    }

    #[test]
    fn a_layout_saved_before_periods_and_instruments_shows_them_at_the_end() {
        let got = normalized("albums,-home,library,artists,tracks,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,-deviceSync");
        assert_eq!(&got[got.len() - 2..], [("periods", true), ("instruments", true)]);
    }
}
