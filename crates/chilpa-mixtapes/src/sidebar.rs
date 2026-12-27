//! When the sidebar lists the collections.

/// The preference that asks for them.
pub const KEY: &str = "navigation.collectionsInSidebar";

/// A setting that is not there in this run: Settings has no row for it, and
/// nothing finds it.
pub fn absent(key: &str) -> bool { key == KEY && !crate::on() }

/// Whether the listener asked for them, by what was kept: not until then.
pub fn asked_for(kept: Option<&str>) -> bool { kept == Some("true") }

/// They go in the section of the playlists, and nowhere without it.
pub fn listed(kept: Option<&str>, playlists_there: bool) -> bool { crate::on() && playlists_there && asked_for(kept) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_listed_once_asked_for_and_only_with_the_playlists() {
        for kept in [None, Some(""), Some("false"), Some("1")] { assert!(!asked_for(kept), "{kept:?}"); }
        assert!(asked_for(Some("true")));
        assert_eq!(listed(Some("true"), true), crate::on());
        assert_eq!((absent(KEY), absent("navigation.playlistsInSidebar")), (!crate::on(), false));
        assert!(!listed(Some("true"), false) && !listed(None, true));
    }
}
