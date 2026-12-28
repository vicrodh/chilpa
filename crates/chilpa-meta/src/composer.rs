//! Which MusicBrainz artist a composer is, told by the tracks they wrote:
//! for a name nobody has alone, or that several share.
use crate::{musicbrainz::{get_within, API}, text::{encode, is_uuid, query_escape}, Failure, Net};
use serde_json::Value;
use std::collections::BTreeSet;

/// Tracks asked about before nobody can say.
const TRACKS: usize = 2;
const LARGEST_NAME: usize = 512;

fn words(name: &str) -> BTreeSet<String> {
    name.to_lowercase().split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect()
}

/// Whether two names can be one person's: the same words, or two of one of
/// them inside the other ("Arjen Lucassen", "Arjen Anthony Lucassen").
fn alike(one: &str, other: &str) -> bool {
    let (one, other) = (words(one), words(other));
    let (short, long) = if one.len() <= other.len() { (&one, &other) } else { (&other, &one) };
    !short.is_empty() && (one == other || short.len() > 1 && short.is_subset(long))
}

/// The title without what an edition adds to it: "(2011 Remaster)".
fn bare(title: &str) -> &str {
    let end = title.find(" (").into_iter().chain(title.find(" [")).min().unwrap_or(title.len());
    title[..end].trim()
}

fn works_url(name: &str, title: &str) -> String {
    let query = format!("work:\"{}\" AND artist:\"{}\"", query_escape(bare(title)), query_escape(name));
    format!("{API}/work?query={}&fmt=json&limit=10", encode(&query))
}

fn recordings_url(title: &str, artist: &str) -> String {
    let query = format!("recording:\"{}\" AND artist:\"{}\"", query_escape(bare(title)), query_escape(artist));
    format!("{API}/recording?query={}&fmt=json&limit=1", encode(&query))
}

/// The one person of that name among some relations; none when they are two.
fn credited<'a>(relations: impl Iterator<Item = &'a Value>, name: &str) -> Option<String> {
    let found: BTreeSet<&str> = relations.filter(|relation| {
        [&relation["artist"]["name"], &relation["target-credit"]].into_iter().filter_map(Value::as_str).any(|other| alike(name, other))
    }).filter_map(|relation| relation["artist"]["id"].as_str().filter(|id| is_uuid(id))).collect();
    (found.len() == 1).then(|| found.first().map(|id| id.to_string())).flatten()
}

fn relations(of: &Value) -> impl Iterator<Item = &Value> { of["relations"].as_array().into_iter().flatten() }

/// Who `name` is, from `tracks` they wrote, as (title, artist): the person of
/// that name MusicBrainz credits a work of that title to, or else the
/// recording of it by that artist.
pub fn identify(net: &Net, name: &str, tracks: &[(String, String)], stopped: &dyn Fn() -> bool) -> Result<Option<String>, Failure> {
    if words(name).is_empty() || name.len() > LARGEST_NAME { return Ok(None); }
    for (title, artist) in tracks.iter().filter(|(title, _)| !bare(title).is_empty() && title.len() <= LARGEST_NAME).take(TRACKS) {
        let works = get_within(net, &works_url(name, title), None, stopped)?;
        if let Some(id) = credited(works["works"].as_array().into_iter().flatten().flat_map(relations), name) { return Ok(Some(id)); }
        if artist.trim().is_empty() || artist.len() > LARGEST_NAME { continue; }
        let recordings = get_within(net, &recordings_url(title, artist), None, stopped)?;
        let Some(id) = recordings["recordings"][0]["id"].as_str().filter(|id| is_uuid(id)) else { continue; };
        let recording = get_within(net, &format!("{API}/recording/{id}?inc=artist-rels+work-rels+work-level-rels&fmt=json"), None, stopped)?;
        let written = relations(&recording).flat_map(|relation| relations(&relation["work"]));
        if let Some(id) = credited(relations(&recording).chain(written), name) { return Ok(Some(id)); }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Http, Reply};
    use serde_json::json;
    use std::{sync::Mutex, time::Duration};

    const POP: &str = "011d1192-6f65-45bd-85c4-0400dd45693e";
    const BROWN: &str = "df7d1c7f-ef95-425f-8eef-445b3d7bcbd9";

    struct Wire { works: Value, recording: Value, asked: Mutex<Vec<String>> }
    impl Http for Wire {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.asked.lock().unwrap().push(url.into());
            let body = if url.contains("/work?") { self.works.clone() } else if url.contains("/recording?") { json!({"recordings":[{"id":BROWN}]}) } else { self.recording.clone() };
            Ok(Reply { status: 200, headers: Default::default(), body: body.to_string().into_bytes() })
        }
    }
    fn by(id: &str, name: &str, credit: &str) -> Value { json!({"artist":{"id":id,"name":name},"target-credit":credit}) }
    fn asked(wire: &Wire, name: &str) -> Option<String> {
        identify(&Net::free(wire), name, &[("APT. (Remix)".into(), "Rose".into())], &|| false).unwrap()
    }

    #[test]
    fn a_work_says_which_one_of_that_name_it_is() {
        let wire = Wire { works: json!({"works":[{"relations":[by(POP, "Andrew Wells", ""), by(BROWN, "Brody Brown", "")]}]}), recording: json!({}), asked: Mutex::default() };
        assert_eq!(asked(&wire, "andrew wells").as_deref(), Some(POP));
        let urls = wire.asked.into_inner().unwrap();
        assert_eq!(urls.len(), 1);
        assert!(urls[0].contains("APT") && !urls[0].contains("Remix"), "{urls:?}");
    }

    #[test]
    fn a_name_nobody_has_is_the_one_credited_on_the_recording_of_that_artist() {
        let recording = json!({"relations":[by(POP, "Andrew Wells", ""), {"work":{"relations":[by(BROWN, "Brody Brown", "Christopher Brody Brown")]}}]});
        let wire = Wire { works: json!({"works":[]}), recording, asked: Mutex::default() };
        assert_eq!(asked(&wire, "Christopher Brody Brown").as_deref(), Some(BROWN));
        assert_eq!(asked(&wire, "Omer Fedi"), None, "others of that recording are not them");
    }

    #[test]
    fn two_people_of_that_name_settle_nothing_and_one_word_is_not_enough() {
        let two = [by(POP, "Andrew Wells", ""), by(BROWN, "Andrew Wells", "")];
        assert_eq!(credited(two.iter(), "Andrew Wells"), None);
        assert!(alike("Arjen Lucassen", "Arjen Anthony Lucassen") && alike("ヨーコ", "ヨーコ"));
        assert!(!alike("Rose", "Rose Tyler") && !alike("Michael Chapman", "Michael Jackson") && !alike("", ""));
        assert_eq!((bare("Our Song (LP Version)"), bare("(I Can't Get No) X"), bare("Prelude [Live]")), ("Our Song", "(I Can't Get No) X", "Prelude"));
    }
}
