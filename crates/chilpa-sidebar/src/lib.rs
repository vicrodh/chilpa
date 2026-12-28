//! The sidebar's destinations: their order, which are shown, and the text a
//! layout is saved as: ids in order, separated by commas, with a leading `-`
//! on the ones turned off.
//!
//! Some entries are there only while their feature is on. Which ones are
//! there now is told by whoever knows; these rules only know the ids.
//!
//! This crate has no Qt dependency and does not know about `Chilpa`.

/// The page of every playlist. Off until it is asked for, as the sidebar
/// already lists them.
pub const PLAYLISTS: &str = "playlistManager";

/// One destination, by its screen's name.
struct Entry {
    id: &'static str,
    /// It is there only while its feature is on.
    optional: bool,
    /// Its pages open while it is absent as well: the feature is turned on
    /// from there.
    open: bool,
    /// The other pages of that feature: they are there while it is.
    pages: &'static [&'static str],
}

const fn always(id: &'static str) -> Entry {
    Entry { id, optional: false, open: true, pages: &[] }
}

const fn optional(id: &'static str, pages: &'static [&'static str]) -> Entry {
    Entry { id, optional: true, open: false, pages }
}

/// In the list only while its feature is on, with pages that always open.
const fn listed(id: &'static str, pages: &'static [&'static str]) -> Entry {
    Entry { id, optional: true, open: true, pages }
}

/// Every destination, in the order a new profile shows them.
/// "slopLists" is drawn only while an AI Lists plugin runs.
const ENTRIES: &[Entry] = &[
    always("home"),
    always("library"),
    always("artists"),
    always("albums"),
    always("tracks"),
    always(PLAYLISTS),
    optional("collections", &["collection"]),
    always("labels"),
    always("genres"),
    listed("moods", &["mood"]),
    always("tags"),
    always("slopLists"),
    always("composers"),
    always("compositions"),
    always("folders"),
    always("openMedia"),
    always("deviceSync"),
];

/// The entries of a layout in order, each with whether it is shown.
pub type Layout = Vec<(&'static str, bool)>;

/// The destinations there are, and the rules over them.
pub struct Sidebar {
    entries: &'static [Entry],
    /// The optional entries that are there now.
    present: Vec<&'static str>,
}

impl Sidebar {
    /// The sidebar with these of its optional entries.
    pub fn with(present: impl IntoIterator<Item = &'static str>) -> Sidebar {
        Sidebar { entries: ENTRIES, present: present.into_iter().collect() }
    }

    /// The sidebar with every entry it can have.
    pub fn whole() -> Sidebar {
        Sidebar::with(ENTRIES.iter().map(|entry| entry.id))
    }

    /// The ids there are, in the order a new profile shows them.
    pub fn ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().filter(|entry| !self.is_absent(entry)).map(|entry| entry.id)
    }

    /// The other pages of the entries there are.
    pub fn pages(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().filter(|entry| !self.is_absent(entry)).flat_map(|entry| entry.pages).copied()
    }

    /// Whether the page of this name is there. Every page is, but an absent
    /// entry's own and the others of its feature, unless they are open.
    pub fn has(&self, page: &str) -> bool {
        !self.entries.iter().any(|entry| !entry.open && self.is_absent(entry) && (entry.id == page || entry.pages.contains(&page)))
    }

    fn is_absent(&self, entry: &Entry) -> bool {
        entry.optional && !self.present.contains(&entry.id)
    }

    /// Every entry there is exactly once: unknown and repeated ids are
    /// dropped, missing ones are appended shown, and when none is shown the
    /// first one is. A missing playlists' page comes in off, after Tracks, and
    /// a missing entry of a feature after the one it follows in a new profile.
    pub fn normalized(&self, raw: &str) -> Layout {
        let mut out = Layout::new();
        for part in raw.split(',').map(str::trim) {
            let (shown, id) = match part.strip_prefix('-') {
                Some(id) => (false, id),
                None => (true, part),
            };
            if let Some(known) = self.ids().find(|entry| *entry == id) {
                if !out.iter().any(|(seen, _)| *seen == known) {
                    out.push((known, shown));
                }
            }
        }
        for entry in self.entries.iter().filter(|entry| !self.is_absent(entry)) {
            let id = entry.id;
            if out.iter().any(|(seen, _)| *seen == id) { continue; }
            if id == PLAYLISTS {
                let at = out.iter().position(|(seen, _)| *seen == "tracks").map_or(out.len(), |tracks| tracks + 1);
                out.insert(at, (id, false));
            } else if entry.optional {
                let before = self.ids().take_while(|known| *known != id).filter_map(|known| out.iter().position(|(seen, _)| *seen == known)).last();
                out.insert(before.map_or(out.len(), |at| at + 1), (id, true));
            } else {
                out.push((id, true));
            }
        }
        if !out.iter().any(|(_, shown)| *shown) {
            out[0].1 = true;
        }
        out
    }

    /// Whether `raw` is a layout as this sidebar writes it: every entry
    /// there is, once, and at least one shown.
    pub fn is_whole(&self, raw: &str) -> bool {
        encoded(&self.normalized(raw)) == raw
    }

    /// What is saved for a whole `layout`. Whoever wrote it does not know the
    /// entries that are absent: each one `was` had keeps its place and its
    /// state, for when it is there again.
    pub fn written(&self, layout: &str, was: Option<&str>) -> String {
        let was = was.unwrap_or_default();
        let absent = self.absent_in(was);
        if absent.is_empty() { return layout.to_string(); }
        let known = Sidebar { entries: self.entries, present: self.present.iter().chain(&absent).copied().collect() };
        let mut entries = self.normalized(layout);
        // From the first to the last, so that the ones before each are
        // already in and it falls on the place it had.
        for (at, entry) in known.normalized(was).into_iter().enumerate() {
            if absent.contains(&entry.0) { entries.insert(at, entry); }
        }
        encoded(&entries)
    }

    /// The absent entries that `raw` names.
    fn absent_in(&self, raw: &str) -> Vec<&'static str> {
        let named = |id: &str| raw.split(',').any(|part| part.trim().trim_start_matches('-') == id);
        self.entries.iter().filter(|entry| self.is_absent(entry) && named(entry.id)).map(|entry| entry.id).collect()
    }
}

/// A layout as it is saved.
pub fn encoded(layout: &[(&str, bool)]) -> String {
    layout.iter().map(|(id, shown)| if *shown { id.to_string() } else { format!("-{id}") }).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests;
