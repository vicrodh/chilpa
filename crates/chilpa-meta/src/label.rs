//! Which MusicBrainz label a name on a record is. Many labels share a name,
//! so a name several carry is settled by a record known to be of it.
use crate::{musicbrainz::{get_within, API}, text::{encode, is_uuid, query_escape}, Failure, Net};
use serde_json::Value;

/// What a legal name adds to the one a label goes by.
const LEGAL: [&str; 17] = ["records", "record", "recordings", "recording", "label", "labels", "ltd", "limited", "inc", "llc",
    "gmbh", "co", "corp", "corporation", "bv", "ab", "the"];
/// Where a line stops naming the label and starts naming who licenses it.
const TERMS: [&str; 5] = ["under", "marketed", "distributed", "licensed", "manufactured"];
/// Records asked about before a name stays unsettled.
const RECORDS: usize = 2;

/// The name as people say it: "Earache Records Ltd" is "earache".
fn spoken(name: &str) -> String {
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let named = words.iter().skip(1).position(|word| TERMS.contains(word)).map_or(words.len(), |at| at + 1);
    let short: Vec<&str> = words[..named].iter().copied().filter(|word| !LEGAL.contains(word)).collect();
    if short.is_empty() { words.join(" ") } else { short.join(" ") }
}

fn plain(name: &str) -> String { name.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect() }

fn search_url(name: &str) -> String {
    let name = query_escape(&spoken(name));
    format!("{API}/label?query={}&fmt=json&limit=25", encode(&format!("label:\"{name}\" OR alias:\"{name}\"")))
}

fn record_url(name: &str, title: &str, artist: &str) -> String {
    let query = format!("release:\"{}\" AND artist:\"{}\" AND label:\"{}\"", query_escape(title), query_escape(artist), query_escape(&spoken(name)));
    format!("{API}/release?query={}&fmt=json&limit=10", encode(&query))
}

/// The labels found under that name or an alias, whatever a legal name adds,
/// each with whether it is spelled the same.
fn named(found: &Value, name: &str) -> Vec<(String, bool)> {
    let (exact, short) = (plain(name), spoken(name));
    found["labels"].as_array().into_iter().flatten().filter_map(|row| {
        let id = row["id"].as_str().filter(|id| is_uuid(id))?;
        let names: Vec<&str> = std::iter::once(&row["name"]).chain(row["aliases"].as_array().into_iter().flatten().map(|alias| &alias["name"]))
            .filter_map(Value::as_str).collect();
        let same = names.iter().any(|other| plain(other) == exact);
        (same || names.iter().any(|other| spoken(other) == short)).then(|| (id.to_string(), same))
    }).collect()
}

/// The label of that name most editions of a record came out on.
fn issuer(found: &Value, name: &str, among: &[String]) -> Option<String> {
    let short = spoken(name);
    let mut counted: Vec<(&str, usize)> = Vec::new();
    for label in found["releases"].as_array().into_iter().flatten().flat_map(|release| release["label-info"].as_array().into_iter().flatten()).map(|info| &info["label"]) {
        let Some(id) = label["id"].as_str().filter(|id| is_uuid(id)) else { continue; };
        let same = among.iter().any(|known| known == id) || among.is_empty() && label["name"].as_str().is_some_and(|other| spoken(other) == short);
        if !same { continue; }
        match counted.iter_mut().find(|(known, _)| *known == id) {
            Some((_, editions)) => *editions += 1,
            None => counted.push((id, 1)),
        }
    }
    // The first of the most common: MusicBrainz lists the best match first.
    counted.iter().rev().max_by_key(|(_, editions)| *editions).map(|(id, _)| id.to_string())
}

/// Which label a name is.
#[derive(Debug, PartialEq, Eq)]
pub enum Who {
    Label(String),
    /// MusicBrainz has none of that name.
    Nobody,
    /// Several, and nothing says which.
    Unsettled,
}

/// Which label `name` is: the only one of that name or, among several, the
/// one that released a record of `records`, as (title, artist), or the only
/// one spelled the same.
pub fn identify(net: &Net, name: &str, records: &dyn Fn() -> Vec<(String, String)>, stopped: &dyn Fn() -> bool) -> Result<Who, Failure> {
    if spoken(name).is_empty() || name.len() > 512 { return Ok(Who::Nobody); }
    let candidates = named(&get_within(net, &search_url(name), None, stopped)?, name);
    if let [(only, _)] = &candidates[..] { return Ok(Who::Label(only.clone())); }
    let among: Vec<String> = candidates.iter().map(|(id, _)| id.clone()).collect();
    for (title, artist) in records().iter().filter(|(title, artist)| !title.is_empty() && !artist.is_empty()).take(RECORDS) {
        let found = get_within(net, &record_url(name, title, artist), None, stopped)?;
        if let Some(id) = issuer(&found, name, &among) { return Ok(Who::Label(id)); }
    }
    let mut spelled = candidates.iter().filter(|(_, same)| *same);
    Ok(match (spelled.next(), spelled.next()) {
        (Some((id, _)), None) => Who::Label(id.clone()),
        _ if candidates.is_empty() => Who::Nobody,
        _ => Who::Unsettled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FAMOUS: &str = "011d1192-6f65-45bd-85c4-0400dd45693e";
    const NAMESAKE: &str = "df7d1c7f-ef95-425f-8eef-445b3d7bcbd9";

    #[test]
    fn a_legal_name_is_the_label_people_say() {
        for (written, said) in [("Earache Records Ltd", "earache"), ("RCA Records Label", "rca"), ("Moderbolaget, Ltd Under exclusive license to X", "moderbolaget"),
            ("The Record Label", "the record label"), ("Under", "under"), ("ポニーキャニオン", "ポニーキャニオン")] {
            assert_eq!(spoken(written), said);
        }
    }

    #[test]
    fn a_near_spelling_and_an_alias_count_and_the_same_spelling_is_told() {
        let found = json!({"labels":[{"id":FAMOUS,"name":"Peaceville Records"},{"id":NAMESAKE,"name":"Other","aliases":[{"name":"PEACEVILLE"}]}]});
        assert_eq!(named(&found, "Peaceville"), [(FAMOUS.into(), false), (NAMESAKE.into(), true)]);
        assert_eq!(named(&found, "Peaceville Records Ltd"), [(FAMOUS.into(), false), (NAMESAKE.into(), false)]);
        assert_eq!(named(&found, "Peace-Ville"), [(NAMESAKE.into(), true)], "the same letters, however they are parted");
        assert!(named(&found, "Kscope").is_empty());
    }

    #[test]
    fn a_record_says_which_label_of_that_name_it_is() {
        let edition = |id: &str, name: &str| json!({"label-info":[{"label":{"id":id,"name":name}},{"catalog-number":"X"}]});
        let found = json!({"releases":[edition(NAMESAKE, "Columbia"), edition(FAMOUS, "Columbia"), edition(FAMOUS, "Columbia")]});
        assert_eq!(issuer(&found, "Columbia", &[FAMOUS.into(), NAMESAKE.into()]).as_deref(), Some(FAMOUS));
        assert_eq!(issuer(&found, "Columbia", &[NAMESAKE.into()]).as_deref(), Some(NAMESAKE));
        assert_eq!(issuer(&found, "Columbia Records", &[]).as_deref(), Some(FAMOUS));
        assert_eq!(issuer(&found, "EMI", &[]), None, "another label's record says nothing");
    }
}
