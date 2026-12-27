//! The genres a plugin's Discover was last filtered by, put back when one
//! of its tabs is opened again without them. A plugin carries its filter
//! from tab to tab, so the filter is the plugin's and not a tab's: chosen on
//! one tab, it is there when the sidebar opens another.

/// Where a plugin keeps the genres its Discover was last filtered by.
pub fn preference(plugin: &str) -> String {
    format!("ui.source.{plugin}.discover.genres")
}

/// Where a tab kept them before they were the plugin's; still read, for a
/// filter chosen then and not chosen again since.
fn tab_preference(plugin: &str, tab: &str) -> String {
    format!("ui.source.{plugin}.discover.{tab}.genres")
}

/// `key` with the remembered genres appended when it names a Discover tab
/// with no genres. Any other key, and a tab opened with genres, stay as they
/// are. `kept` reads a preference.
pub fn remembered(key: &str, kept: impl Fn(&str) -> Option<String>) -> String {
    let Some((plugin, tab)) = key.split_once(" native:discover:") else { return key.to_string() };
    // A plugin may send a tab with its filter left empty: `discover:<tab>:`.
    let tab = tab.strip_suffix(':').unwrap_or(tab);
    if plugin.is_empty() || tab.is_empty() || tab.contains([':', '|']) {
        return key.to_string();
    }
    let genres = kept(&preference(plugin)).or_else(|| kept(&tab_preference(plugin, tab))).unwrap_or_default();
    let valid = !genres.is_empty() && genres.split(',').all(|id| !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-')));
    if valid { format!("{plugin} native:discover:{tab}:{genres}") } else { key.to_string() }
}

/// The reference a plugin's Discover opens on: its home, with the genres
/// it was last filtered by.
pub fn root(plugin: &str, kept: impl Fn(&str) -> Option<String>) -> String {
    let home = remembered(&format!("{plugin} native:discover:home"), kept);
    home.strip_prefix(&format!("{plugin} native:")).unwrap_or("discover:home").to_string()
}

/// The pages to warm or retry for a plugin: the root its Discover opens on
/// and, when that carries genres, the plain home Chilpa's Home reads.
pub fn warm_keys(plugin: &str, kept: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let home = format!("{plugin} native:discover:home");
    let root = format!("{plugin} native:{}", root(plugin, kept));
    if root == home { vec![home] } else { vec![root, home] }
}

impl crate::Chilpa {
    /// The reference this plugin's Discover opens on, read from the saved
    /// preferences.
    pub(crate) fn discover_root(&self, plugin: &str) -> String {
        root(plugin, |name| self.preference(name))
    }

    /// The key a route is made with: a Discover tab opened bare comes back
    /// with the genres it was last filtered by.
    pub fn route_key(&self, screen: crate::navigation::Screen, key: &str) -> String {
        match screen {
            crate::navigation::Screen::Source => remembered(key, |name| self.preference(name)),
            // Home has none: it may stand for a page that is not there.
            crate::navigation::Screen::Home => String::new(),
            _ => key.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(key: &str) -> Option<String> {
        (key == "ui.source.fixture.discover.genres").then(|| "12,40".to_string())
    }

    #[test]
    fn a_discover_tab_opened_bare_gets_its_genres_back() {
        assert_eq!(remembered("fixture native:discover:home", kept), "fixture native:discover:home:12,40");
    }

    #[test]
    fn genres_chosen_on_one_tab_come_back_on_another() {
        // Chosen on Editor's Picks; the sidebar opens Home.
        assert_eq!(remembered("fixture native:discover:editors", kept), "fixture native:discover:editors:12,40");
        assert_eq!(remembered("fixture native:discover:home", kept), "fixture native:discover:home:12,40");
    }

    #[test]
    fn a_filter_kept_by_a_tab_before_is_still_read_until_one_is_chosen_again() {
        let old = |key: &str| (key == "ui.source.fixture.discover.home.genres").then(|| "7".to_string());
        assert_eq!(remembered("fixture native:discover:home", old), "fixture native:discover:home:7");
        let cleared = |key: &str| match key {
            "ui.source.fixture.discover.genres" => Some(String::new()),
            "ui.source.fixture.discover.home.genres" => Some("7".to_string()),
            _ => None,
        };
        assert_eq!(remembered("fixture native:discover:home", cleared), "fixture native:discover:home", "a cleared filter stays cleared");
    }

    #[test]
    fn a_key_that_names_genres_or_another_page_is_left_alone() {
        for key in ["fixture native:discover:home:7", "fixture native:discover:home|recent", "fixture native:artist:42", "other native:discover:home"] {
            assert_eq!(remembered(key, kept), key);
        }
    }

    #[test]
    fn a_tab_sent_with_an_empty_filter_gets_the_genres() {
        assert_eq!(remembered("fixture native:discover:editors:", kept), "fixture native:discover:editors:12,40");
        assert_eq!(remembered("fixture native:discover:editors:", |_| None), "fixture native:discover:editors:");
    }

    #[test]
    fn the_root_carries_the_genres_the_plugin_was_left_with() {
        assert_eq!(root("fixture", kept), "discover:home:12,40");
        assert_eq!(root("fixture", |_| None), "discover:home");
        assert_eq!(root("fixture", |_| Some(String::new())), "discover:home", "a cleared filter stays cleared");
        assert_eq!(root("fixture", |_| Some("1,,2".into())), "discover:home");
        assert_eq!(root("other", kept), "discover:home", "another plugin's genres are not this one's");
    }

    #[test]
    fn warming_keeps_the_plain_home_chilpa_reads_too() {
        assert_eq!(warm_keys("fixture", kept), vec!["fixture native:discover:home:12,40".to_string(), "fixture native:discover:home".to_string()],
            "the root with genres and the plain home Chilpa's own Home reads");
        assert_eq!(warm_keys("other", kept), vec!["other native:discover:home".to_string()], "without genres the root is the plain home");
    }

    #[test]
    fn an_empty_or_odd_preference_changes_nothing() {
        assert_eq!(remembered("fixture native:discover:home", |_| Some(String::new())), "fixture native:discover:home");
        assert_eq!(remembered("fixture native:discover:home", |_| Some("1,,2".into())), "fixture native:discover:home");
        assert_eq!(remembered("fixture native:discover:home", |_| Some("a b".into())), "fixture native:discover:home");
    }
}
