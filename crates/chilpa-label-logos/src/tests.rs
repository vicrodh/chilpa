use super::*;
use chilpa_meta::{Http, Reply};
use std::{sync::Mutex, time::Duration};

const FAMOUS: &str = "011d1192-6f65-45bd-85c4-0400dd45693e";
const NAMESAKE: &str = "df7d1c7f-ef95-425f-8eef-445b3d7bcbd9";

/// Two labels called Columbia, one called Kscope; the proxy as told.
struct Wire { free: bool, proxy: (u16, &'static str), asked: Mutex<Vec<String>> }
impl Http for Wire {
    fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
        self.asked.lock().unwrap().push(url.into());
        let (status, body) = if url.starts_with(fanart::LABELS) { (self.proxy.0, self.proxy.1.to_string()) }
            else if url.contains("/label?") && url.contains("columbia") { (200, format!(r#"{{"labels":[{{"id":"{NAMESAKE}","name":"Columbia"}},{{"id":"{FAMOUS}","name":"Columbia"}}]}}"#)) }
            else if url.contains("/label?") { (200, format!(r#"{{"labels":[{{"id":"{NAMESAKE}","name":"Kscope"}}]}}"#)) }
            else if url.contains("/release?") { (200, format!(r#"{{"releases":[{{"label-info":[{{"label":{{"id":"{FAMOUS}","name":"Columbia"}}}}]}}]}}"#)) }
            else if !self.free { (200, r#"{"relations":[]}"#.to_string()) }
            else if url.contains("/ws/2/label/") { (200, r#"{"relations":[{"type":"wikidata","url":{"resource":"https://www.wikidata.org/wiki/Q42"}}]}"#.to_string()) }
            else if url.contains("wbgetentities") { (200, r#"{"entities":{"Q42":{"claims":{"P18":[{"rank":"normal","mainsnak":{"datavalue":{"value":"Office.jpg"}}}],"P154":[{"rank":"normal","mainsnak":{"datavalue":{"value":"Logo.svg"}}}]}}}}"#.to_string()) }
            else if url.contains("Logo.svg") { (200, r#"{"query":{"pages":[{"imageinfo":[{"thumburl":"https://upload.wikimedia.org/wikipedia/commons/thumb/logo.png","descriptionurl":"https://commons.wikimedia.org/wiki/File:Logo.svg","extmetadata":{"LicenseShortName":{"value":"Public domain"}}}]}]}}"#.to_string()) }
            else { (500, String::new()) };
        Ok(Reply { status, headers: Default::default(), body: body.into_bytes() })
    }
}
const LOGO: (u16, &str) = (200, r#"{"logos":[{"url":"https://evil.example/x.png"},{"url":"https://assets.fanart.tv/logo.png"}]}"#);

fn looked(name: &str, proxy: (u16, &'static str), proxied: bool, records: &[(&str, &str)]) -> (Option<Portrait>, Answer, Vec<String>) {
    let wire = Wire { free: false, proxy, asked: Mutex::default() };
    let records = || records.iter().map(|(title, artist)| (title.to_string(), artist.to_string())).collect();
    let (logo, answer) = find(&Search { name, id: "", http: &wire, proxied, stopped: &|| false }, &records);
    (logo, answer, wire.asked.into_inner().unwrap())
}

#[test]
fn a_label_alone_in_its_name_shows_the_logo_the_proxy_lists() {
    let (logo, answer, asked) = looked("Kscope", LOGO, true, &[]);
    let logo = logo.unwrap();
    assert_eq!((logo.image.as_str(), logo.page.as_str()), ("https://assets.fanart.tv/logo.png", format!("https://fanart.tv/label/{NAMESAKE}").as_str()));
    assert_eq!((answer, asked.len()), (Answer::Known, 2));
}

#[test]
fn among_labels_of_one_name_a_record_says_which_and_without_one_there_is_no_logo() {
    let (logo, _, _) = looked("Columbia", LOGO, true, &[("Kind of Blue", "Miles Davis")]);
    assert_eq!(logo.unwrap().mbid, FAMOUS);
    let (logo, answer, asked) = looked("Columbia", LOGO, true, &[]);
    assert!(logo.is_none() && answer == Answer::Partial, "a record added later may tell");
    assert!(asked.iter().all(|url| !url.starts_with(fanart::LABELS)), "nobody's logo is asked for");
}

#[test]
fn a_none_is_kept_only_when_everybody_was_asked() {
    for (proxy, proxied, expected) in [((200, r#"{"logos":[]}"#), true, Answer::Known), (LOGO, false, Answer::Partial),
        ((404, r#"{"error":"Not found"}"#), true, Answer::Partial), ((502, "{}"), true, Answer::Silent)] {
        let (logo, answer, _) = looked("Kscope", proxy, proxied, &[]);
        assert!(logo.is_none());
        assert_eq!(answer, expected, "{proxy:?} {proxied}");
    }
}

#[test]
fn a_label_without_one_there_shows_its_free_logo_and_never_its_photograph() {
    let wire = Wire { free: true, proxy: (200, r#"{"logos":[]}"#), asked: Mutex::default() };
    let (logo, _) = find(&Search { name: "Kscope", id: "", http: &wire, proxied: true, stopped: &|| false }, &Vec::new);
    assert_eq!(logo.unwrap().image, "https://upload.wikimedia.org/wikipedia/commons/thumb/logo.png");
}
