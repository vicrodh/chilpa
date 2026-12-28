//! The sidebar's own destinations: their order and which are shown
//! (Settings > Navigation). A hidden one leaves the sidebar and the Menu
//! button only; its screen still opens from links, shortcuts and search.
//! The rules of a layout are `chilpa-sidebar`'s; here it is kept, and the
//! entries that can be absent are told apart.

use crate::navigation::Screen;
use crate::settings_rows::SettingsRow;
use crate::Chilpa;
use chilpa_mixtapes::sidebar::{absent, asked_for, listed};
use chilpa_sidebar::{encoded, Layout, Sidebar, PLAYLISTS as PLAYLISTS_ENTRY};

/// The preference: the layout, as `chilpa-sidebar` writes it.
pub(crate) const KEY: &str = "navigation.sidebar";
/// Whether the playlists are listed in the sidebar. Turning it off turns
/// their entry on, and back.
pub(crate) const PLAYLISTS: &str = "navigation.playlistsInSidebar";
/// Whether the collections are listed there too, above the playlists.
pub(crate) use chilpa_mixtapes::sidebar::KEY as COLLECTIONS;
/// The single switch Devices had before this list.
const LEGACY_DEVICES: &str = "navigation.devices";

/// The pages there are in this run, for the navigation. Those of Moods open
/// whether it is on or not, so nobody has to say.
pub(crate) fn current() -> Sidebar {
    present(false)
}

/// An entry that can be absent is there while its feature is on.
fn present(moods: bool) -> Sidebar {
    let optional = [(Screen::Mixtapes, chilpa_mixtapes::on()), (Screen::Moods, moods)];
    Sidebar::with(optional.into_iter().filter(|(_, on)| *on).map(|(screen, _)| screen.name()))
}

/// The layout as kept. Before it was ever kept: every entry in order, with
/// Devices off when its old switch was.
fn kept(sidebar: &Sidebar) -> Layout {
    let window = chilpa_core::settings::load().window;
    if let Some(raw) = window.get(KEY) {
        return sidebar.normalized(raw);
    }
    let devices_off = window.get(LEGACY_DEVICES).is_some_and(|value| value == "false");
    let mut layout = sidebar.normalized("");
    for (id, shown) in &mut layout { if devices_off && *id == "deviceSync" { *shown = false; } }
    layout
}

fn opens_on(layout: &[(&str, bool)], sidebar: &Sidebar) -> Screen {
    layout.iter().find(|(_, shown)| *shown).filter(|(id, _)| sidebar.ids().any(|there| there == *id))
        .and_then(|(id, _)| Screen::named(id, sidebar)).unwrap_or(Screen::Home)
}

impl Chilpa {
    /// The sidebar as it is now: Moods comes and goes while Chilpa runs.
    fn sidebar(&self) -> Sidebar {
        present(self.moods_on())
    }

    /// Where Chilpa opens when no tabs are brought back: the first entry
    /// shown, or Home when that one is absent.
    pub(crate) fn first_shown(&self) -> Screen {
        opens_on(&kept(&Sidebar::whole()), &self.sidebar())
    }

    /// The sidebar's destinations for the window, normalized.
    pub fn sidebar_layout(&self) -> String {
        encoded(&kept(&self.sidebar()))
    }

    /// Whether Collections is there: the one place the window asks.
    pub fn collections_on(&self) -> bool {
        chilpa_mixtapes::on()
    }

    fn keep_layout(&mut self, layout: &str) -> bool {
        let layout = self.sidebar().written(layout, self.preference(KEY).as_deref());
        self.remember_preference_checked(KEY, &layout).is_ok()
    }

    /// Takes only a whole, normalized layout: the window always sends
    /// every entry, so anything else (none shown, an unknown id, a missing
    /// one) is refused rather than repaired.
    pub(crate) fn sidebar_entries_setting(&mut self, key: &str, value: &str) -> bool {
        if key == PLAYLISTS {
            if !matches!(value, "true" | "false") || self.remember_preference_checked(key, value).is_err() { return false; }
            let mut entries = kept(&self.sidebar());
            for (id, shown) in &mut entries { if *id == PLAYLISTS_ENTRY { *shown = value == "false"; } }
            // The only entry shown stays, as anywhere else.
            return !entries.iter().any(|(_, shown)| *shown) || self.keep_layout(&encoded(&entries));
        }
        if key == COLLECTIONS {
            return !absent(key) && matches!(value, "true" | "false") && self.remember_preference_checked(key, value).is_ok();
        }
        key == KEY && self.sidebar().is_whole(value) && self.keep_layout(value)
    }

    pub(crate) fn sidebar_entries_row(&self, row: &mut SettingsRow) -> bool {
        match row.key.as_str() {
            KEY => row.value = self.sidebar_layout(),
            PLAYLISTS => row.value = self.playlists_in_sidebar().to_string(),
            COLLECTIONS if absent(COLLECTIONS) => row.control.clear(),
            COLLECTIONS => row.value = asked_for(self.preference(COLLECTIONS).as_deref()).to_string(),
            _ => return false,
        }
        true
    }

    /// The sidebar lists the collections, in the section of the playlists.
    pub fn collections_in_sidebar(&self) -> bool {
        listed(self.preference(COLLECTIONS).as_deref(), self.playlists_in_sidebar())
    }

    /// The playlists' page is an entry of the sidebar, and goes by its name.
    pub(crate) fn playlists_entry_shown(&self) -> bool { kept(&self.sidebar()).contains(&(PLAYLISTS_ENTRY, true)) }

    /// The sidebar lists the playlists.
    pub fn playlists_in_sidebar(&self) -> bool {
        self.preference(PLAYLISTS).as_deref() != Some("false")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_a_screen_the_navigation_knows() {
        let whole = Sidebar::whole();
        for id in whole.ids().chain(whole.pages()) {
            assert_eq!(Screen::named(id, &whole).map(Screen::name), Some(id), "{id} is not a navigation screen");
        }
    }

    #[test]
    fn a_start_on_collections_opens_home_while_it_is_off() {
        let (on, off) = (Sidebar::whole(), Sidebar::with([]));
        let layout = on.normalized("-home,collections,library");
        assert_eq!((opens_on(&layout, &on), opens_on(&layout, &off)), (Screen::Mixtapes, Screen::Home));
        let layout = on.normalized("-home,library,collections");
        assert_eq!((opens_on(&layout, &on), opens_on(&layout, &off)), (Screen::Library, Screen::Library));
    }

    /// Its page opens while it is off, but nobody finds it there on a start.
    #[test]
    fn a_start_on_moods_opens_home_while_it_is_off() {
        let (on, off) = (Sidebar::whole(), Sidebar::with([]));
        let layout = on.normalized("-home,moods,library");
        assert_eq!((opens_on(&layout, &on), opens_on(&layout, &off)), (Screen::Moods, Screen::Home));
    }
}
