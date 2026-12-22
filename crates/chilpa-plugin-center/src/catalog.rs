//! The rows a catalog gives the manager: which one stands for a plugin, and
//! which ones a search keeps.
use serde_json::{json, Value};

/// Whether a version replaces another; one that does not read replaces none.
pub fn newer(candidate: &str, installed: &str) -> bool {
    fn version(value: &str) -> Option<semver::Version> {
        let mut normalized = value.to_string();
        if value.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            for _ in value.split('.').count()..3 { normalized.push_str(".0"); }
        }
        semver::Version::parse(&normalized).ok()
    }
    match (version(candidate), version(installed)) { (Some(next), Some(current)) => next.cmp_precedence(&current).is_gt(), _ => false }
}

/// One row per plugin, whichever catalogs offer it: the highest version stays
/// as the row and the others go under `older`, for the second view. Versions
/// that are equal or that do not read keep the order the catalogs gave.
pub fn latest_per_plugin(rows: Vec<Value>) -> Vec<Value> {
    let mut groups: Vec<Vec<Value>> = Vec::new();
    for row in rows {
        match groups.iter_mut().find(|group| group[0]["id"] == row["id"]) {
            Some(group) => group.push(row),
            None => groups.push(vec![row]),
        }
    }
    groups.into_iter().map(|mut group| {
        let version = |row: &Value| row["version"].as_str().unwrap_or("").to_owned();
        for i in 1..group.len() {
            let mut at = i;
            while at > 0 && newer(&version(&group[at]), &version(&group[at - 1])) {
                group.swap(at, at - 1);
                at -= 1;
            }
        }
        let mut latest = group.remove(0);
        latest["older"] = json!(group);
        latest
    }).collect()
}

pub fn matches_filter(name: &str, description: &str, category: &str, state: &Value) -> bool {
    let query = state["query"].as_str().unwrap_or("");
    let selected = state["category"].as_str().unwrap_or("");
    (selected.is_empty() || category == selected)
        && (name.to_lowercase().contains(query) || description.to_lowercase().contains(query))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, version: &str, repository: &str) -> Value {
        json!({"id": id, "version": version, "repository_id": repository})
    }

    #[test]
    fn a_plugin_in_two_catalogs_is_one_row_with_the_rest_under_older() {
        let rows = latest_per_plugin(vec![
            row("one", "0.1.18", "native"), row("two", "1.0.0", "native"),
            row("one", "0.2.0", "third-party"), row("one", "0.1.9", "other"),
        ]);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0]["id"].as_str(), rows[0]["version"].as_str(), rows[0]["repository_id"].as_str()), (Some("one"), Some("0.2.0"), Some("third-party")));
        let older: Vec<_> = rows[0]["older"].as_array().unwrap().iter().map(|row| row["version"].as_str().unwrap()).collect();
        assert_eq!(older, ["0.1.18", "0.1.9"], "the newer of the rest comes first");
        assert!(rows[1]["older"].as_array().unwrap().is_empty());
    }

    #[test]
    fn versions_are_compared_as_numbers_not_as_text() {
        let rows = latest_per_plugin(vec![row("one", "0.9.0", "a"), row("one", "0.10.0", "b")]);
        assert_eq!(rows[0]["version"], "0.10.0");
    }

    #[test]
    fn equal_or_unreadable_versions_keep_the_catalogs_order() {
        let rows = latest_per_plugin(vec![row("one", "1.0.0", "a"), row("one", "1.0.0", "b"), row("one", "next", "c")]);
        assert_eq!(rows[0]["repository_id"], "a");
    }

    #[test]
    fn live_filters_combine_category_with_name_or_description() {
        let query = json!({"query":"radio", "category":"music"});
        assert!(matches_filter("Radio browser", "", "music", &query));
        assert!(matches_filter("Guest", "Live RADIO", "music", &query));
        assert!(!matches_filter("Radio browser", "", "tools", &query));
        assert!(!matches_filter("Guest", "Unrelated", "music", &query));
    }
}
