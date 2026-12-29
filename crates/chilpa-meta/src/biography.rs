//! An artist's biography from Wikipedia: the article of the identity
//! MusicBrainz knows, never of a name alone.
use crate::{musicbrainz::get_within, portrait::{entity, identify, json}, text::{encode, is_uuid}, Failure, Net};
use serde_json::Value;

/// The longest text taken from an article.
pub const LONGEST: usize = 20_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Biography { pub text: String, pub url: String }

/// The article's title in the first of `languages` that has one.
fn article(entity: &Value, languages: &[String]) -> Option<(String, String)> {
    languages.iter().find_map(|language| {
        let title = entity["sitelinks"][format!("{language}wiki")]["title"].as_str()?;
        (!title.is_empty() && title.len() <= 512).then(|| (language.clone(), title.to_string()))
    })
}

/// The opening of the artist's article, in the first of `languages` that
/// has one. `id` is who the artist is when that is known already; if not, the
/// `records` the listener has of them tell them from others of that name.
pub fn wikipedia(net: &Net, name: &str, id: &str, records: &dyn Fn() -> Vec<String>, languages: &[String], stopped: &dyn Fn() -> bool) -> Result<Option<Biography>, Failure> {
    let id = if is_uuid(id) { id.to_ascii_lowercase() } else {
        let Some(id) = identify(net, name, records, stopped)? else { return Ok(None) };
        id
    };
    let links = get_within(net, &format!("https://musicbrainz.org/ws/2/artist/{id}?inc=url-rels&fmt=json"), None, stopped)?;
    let Some(entity) = entity(&links) else { return Ok(None) };
    let free = Net::free(net.http);
    let sites = languages.iter().map(|language| format!("{language}wiki")).collect::<Vec<_>>().join("|");
    let data = json(&free, &format!("https://www.wikidata.org/w/api.php?action=wbgetentities&format=json&props=sitelinks&sitefilter={}&ids={entity}", encode(&sites)))?;
    let Some((language, title)) = article(&data["entities"][&entity], languages) else { return Ok(None) };
    let page = json(&free, &format!("https://{language}.wikipedia.org/w/api.php?action=query&format=json&formatversion=2&prop=extracts&exintro=1&explaintext=1&redirects=1&titles={}", encode(&title)))?;
    let text: String = page["query"]["pages"][0]["extract"].as_str().unwrap_or_default().trim().chars().take(LONGEST).collect();
    Ok((!text.is_empty()).then(|| Biography { text, url: format!("https://{language}.wikipedia.org/wiki/{}", encode(&title.replace(' ', "_"))) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Http, Reply};
    use std::{sync::Mutex, time::Duration};

    const ID: &str = "5441c29d-3602-4898-b1a1-b77fa23b8e50";
    #[derive(Default)]
    struct Wire(Mutex<Vec<String>>);
    impl Http for Wire {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.0.lock().unwrap().push(url.into());
            let body = if url.contains("musicbrainz.org") {
                r#"{"relations":[{"type":"wikidata","url":{"resource":"https://www.wikidata.org/wiki/Q5383"}}]}"#
            } else if url.contains("wikidata.org") {
                r#"{"entities":{"Q5383":{"sitelinks":{"enwiki":{"title":"David Bowie"}}}}}"#
            } else { r#"{"query":{"pages":[{"extract":" English singer. "}]}}"# };
            Ok(Reply { status: 200, headers: Default::default(), body: body.into() })
        }
    }

    #[test]
    fn the_article_of_the_identity_is_read_in_the_first_language_that_has_one() {
        let wire = Wire::default();
        let found = wikipedia(&Net::free(&wire), "David Bowie", ID, &Vec::new, &["es".into(), "en".into()], &|| false).unwrap().unwrap();
        assert_eq!((found.text.as_str(), found.url.as_str()), ("English singer.", "https://en.wikipedia.org/wiki/David_Bowie"));
        assert!(wire.0.lock().unwrap()[2].starts_with("https://en.wikipedia.org/w/api.php?"));
        assert_eq!(wikipedia(&Net::free(&wire), "David Bowie", ID, &Vec::new, &["es".into()], &|| false).unwrap(), None, "no article in it");
    }
}
