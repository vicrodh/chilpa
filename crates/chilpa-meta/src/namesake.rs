//! Which of several artists of one name the listener has, told by the
//! records they have of that name.
use crate::{musicbrainz::{get_within, API}, text::{encode, is_uuid, query_escape}, Failure, Net};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Records asked about, all in one question.
pub const RECORDS: usize = 6;
const LARGEST: usize = 512;

fn plain(text: &str) -> String { text.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect() }

/// The title without what an edition adds to it: "(2011 Remaster)".
fn bare(title: &str) -> &str {
    let end = title.find(" (").into_iter().chain(title.find(" [")).min().unwrap_or(title.len());
    title[..end].trim()
}

fn records_url(name: &str, titles: &BTreeMap<String, &str>) -> String {
    let titles: Vec<_> = titles.values().map(|title| format!("releasegroup:\"{}\"", query_escape(title))).collect();
    let query = format!("artist:\"{}\" AND ({})", query_escape(name), titles.join(" OR "));
    format!("{API}/release-group?query={}&fmt=json&limit=50", encode(&query))
}

/// The one of `homonyms` that made more of `records` than any other; nobody
/// when none did, or when two made as many.
pub fn told(net: &Net, name: &str, homonyms: &BTreeSet<String>, records: &[String], stopped: &dyn Fn() -> bool) -> Result<Option<String>, Failure> {
    // An album that only has its artist's name tells nothing.
    let titles: BTreeMap<String, &str> = records.iter().map(|title| bare(title))
        .filter(|title| title.len() <= LARGEST && !plain(title).is_empty() && plain(title) != plain(name))
        .map(|title| (plain(title), title)).take(RECORDS).collect();
    if homonyms.is_empty() || titles.is_empty() { return Ok(None); }
    let found = get_within(net, &records_url(name, &titles), None, stopped)?;
    let mut made: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for group in found["release-groups"].as_array().into_iter().flatten() {
        let title = plain(bare(group["title"].as_str().unwrap_or_default()));
        if !titles.contains_key(&title) { continue; }
        for id in group["artist-credit"].as_array().into_iter().flatten().filter_map(|credit: &Value| credit["artist"]["id"].as_str()) {
            if is_uuid(id) && homonyms.contains(id) { made.entry(id).or_default().insert(title.clone()); }
        }
    }
    let most = made.values().map(BTreeSet::len).max().unwrap_or(0);
    let mut first = made.iter().filter(|(_, titles)| titles.len() == most);
    Ok(first.next().filter(|_| first.next().is_none()).map(|(id, _)| id.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::testing::Canned;
    use serde_json::json;

    const THRASH: &str = "18e9bfd5-db23-4bc1-be0f-5710e5d656e4";
    const POLISH: &str = "6c8acdfe-8c08-4737-ba24-a2c54c358652";
    const OTHER: &str = "a1327a38-f856-409e-bd6b-72ef0886c575";

    fn group(title: &str, id: &str) -> Value { json!({"title": title, "artist-credit": [{"artist": {"id": id}}]}) }
    fn asked(groups: Value, records: &[&str]) -> (Option<String>, Vec<String>) {
        let http = Canned::new().json(&json!({"release-groups": groups}).to_string());
        let homonyms = [THRASH, POLISH].map(String::from).into();
        let records: Vec<_> = records.iter().map(|title| title.to_string()).collect();
        (told(&Net::free(&http), "Exodus", &homonyms, &records, &|| false).unwrap(), http.asked())
    }

    #[test]
    fn the_records_say_which_artist_of_that_name_it_is() {
        let (who, urls) = asked(json!([group("Bonded by Blood", THRASH), group("Persona Non Grata", THRASH), group("Persona non grata", POLISH)]),
            &["Bonded by Blood (Remastered)", "Persona Non Grata"]);
        assert_eq!(who.as_deref(), Some(THRASH));
        assert_eq!(urls.len(), 1, "one question for all the records");
    }

    #[test]
    fn a_tie_a_stranger_or_another_title_says_nobody() {
        assert_eq!(asked(json!([group("Live", THRASH), group("Live", POLISH)]), &["Live"]).0, None);
        assert_eq!(asked(json!([group("Live", OTHER)]), &["Live"]).0, None);
        assert_eq!(asked(json!([group("Live at home", THRASH)]), &["Live"]).0, None);
    }

    #[test]
    fn without_records_nobody_is_asked() {
        assert_eq!(asked(json!([]), &["Exodus", "  "]), (None, Vec::new()));
    }
}
