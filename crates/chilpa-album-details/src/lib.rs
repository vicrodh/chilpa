//! What a record is made of beside its tracks: the people in it with
//! everything they did, its label, and where else it is written about. The
//! header's names and the roles they were read from are handed to it; the
//! label and the pictures chosen for people it reads in the library it is
//! given. It asks nothing of the network.

use chilpa_library::Library;
use serde_json::{json, Value};
use std::collections::HashSet;

/// A role as a lowercase word without separators: "Main-Artist" and
/// "mainArtist" are one.
fn key(role: &str) -> String {
    role.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Every role `credits` gives that person, each once and in its order. Being
/// the main artist is not said: the record's name already does.
fn roles<'a>(name: &str, credits: &'a [Value]) -> Vec<&'a str> {
    let name = name.to_lowercase();
    let mut seen = Vec::new();
    let mut found = Vec::new();
    for credit in credits.iter().filter(|credit| credit["name"].as_str().is_some_and(|other| other.trim().to_lowercase() == name)) {
        let given = credit["role"].as_str().into_iter().chain(credit["roles"].as_array().into_iter().flatten().filter_map(Value::as_str));
        for role in given {
            let key = key(role);
            if key.is_empty() || key == "mainartist" || seen.contains(&key) { continue; }
            seen.push(key);
            found.push(role);
        }
    }
    found
}

/// A record as the Details panel shows it: `{"id", "title", "people":
/// [{"name", "roles", "target", "key", "portrait"}], "label": {"name",
/// "target", "key"} | null, "sites": [{"name", "url"}]}`. An empty `target`
/// opens nothing.
pub struct Record<'a> {
    pub id: i64,
    pub title: &'a str,
    pub artist: &'a str,
    /// The header's names, each `{"name", "target", "key"}` with those
    /// `mark_joined` marked, and the credits that say what each did.
    pub links: &'a Value,
    pub credits: &'a Value,
}

impl Record<'_> {
    /// A record of the library. `word` is how a role is written.
    pub fn stored(&self, library: &Library, word: impl Fn(&str) -> String) -> Value {
        let name = library.album_label(self.id).ok().flatten().unwrap_or_default();
        let mut found = self.document(label(&name, label_page(&name)), word);
        dress(library, &mut found);
        found
    }

    /// A source's record as its card's `metadata` has it, for `finish` to
    /// end; a source that is turned off, `on` false, has no pages.
    pub fn carded(&self, plugin: &str, metadata: &Value, on: bool, word: impl Fn(&str) -> String) -> Value {
        let page = source_label_page(plugin, metadata["label_ref"].as_str().unwrap_or_default()).filter(|_| on);
        let mut found = self.document(label(metadata["label"].as_str().unwrap_or_default(), page), word);
        for person in found["people"].as_array_mut().into_iter().flatten().filter(|_| !on) {
            (person["target"], person["key"]) = (json!(""), json!(""));
        }
        found
    }

    fn document(&self, label: Value, word: impl Fn(&str) -> String) -> Value {
        let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
        json!({"id": self.id, "title": self.title, "people": people(&list(self.links), &list(self.credits), word), "label": label, "sites": sites(self.artist, self.title)})
    }
}

/// What the library adds to a source's record: the pictures chosen for its
/// people, and Chilpa's page of its label when the source has none and
/// `held` says that page shows the record.
pub fn finish(library: &Library, found: &mut Value, held: impl FnOnce(i64) -> bool) {
    dress(library, found);
    if found["label"]["target"] == "" && held(found["id"].as_i64().unwrap_or_default()) {
        let name = found["label"]["name"].as_str().unwrap_or_default().to_string();
        found["label"] = label(&name, label_page(&name));
    }
}

/// The header also names a joined credit ("Ann, Bea") whole. Beside each of
/// its people, and without a role of its own, it is nobody else: it is
/// marked `joined` in the header's names, so the details leave it out and the
/// header does not count it among those it has no room for. `parts` are the
/// people a credit names.
pub fn mark_joined(links: &mut [Value], credits: &Value, mut parts: impl FnMut(&str) -> Vec<String>) {
    let named = |link: &Value| link["name"].as_str().unwrap_or_default().trim().to_lowercase();
    let credits = credits.as_array().map(Vec::as_slice).unwrap_or_default();
    let all: HashSet<String> = links.iter().map(named).collect();
    for link in links {
        let (name, whole) = (link["name"].as_str().unwrap_or_default(), named(link));
        let parts = parts(name);
        let named_apart = parts.len() > 1 && parts.iter().all(|part| part.to_lowercase() != whole && all.contains(&part.to_lowercase()));
        if named_apart && roles(name, credits).is_empty() { link["joined"] = json!(true); }
    }
}

fn dress(library: &Library, found: &mut Value) {
    let pictures = library.artist_pictures().unwrap_or_default();
    for person in found["people"].as_array_mut().into_iter().flatten() {
        if let Some(path) = person["name"].as_str().and_then(|name| pictures.of(name)) { person["portrait"] = json!(path); }
    }
}

/// The people of a record in the order of `links`, each `{"name", "target",
/// "key"}`. Someone without a page keeps an empty `target`.
fn people(links: &[Value], credits: &[Value], word: impl Fn(&str) -> String) -> Vec<Value> {
    links.iter().filter(|link| link["joined"] != true).filter_map(|link| {
        let name = link["name"].as_str().map(str::trim).filter(|name| !name.is_empty())?;
        let (target, key) = (link["target"].as_str().unwrap_or(""), link["key"].as_str().unwrap_or(""));
        let (target, key) = if key.is_empty() { ("", "") } else { (target, key) };
        let roles: Vec<String> = roles(name, credits).into_iter().map(&word).collect();
        Some(json!({"name": name, "roles": roles.join(", "), "target": target, "key": key, "portrait": ""}))
    }).collect()
}

/// A record's label, `Null` without one. `page` is where it opens.
fn label(name: &str, page: Option<(&str, String)>) -> Value {
    let name = name.trim();
    if name.is_empty() { return Value::Null; }
    let (target, key) = page.unwrap_or_default();
    json!({"name": name, "target": target, "key": key})
}

/// Chilpa's own page of a label, which gathers its records from everywhere.
fn label_page(name: &str) -> Option<(&'static str, String)> {
    Some(("labels", json!({"kind": "label", "name": name.trim()}).to_string()))
}

/// A source's own page of a label, when its reference names one.
fn source_label_page(plugin: &str, reference: &str) -> Option<(&'static str, String)> {
    let whole = ["artist:", "label:"].iter().any(|kind| reference.strip_prefix(kind).is_some_and(|rest| !rest.is_empty() && !rest.starts_with(':')));
    whole.then(|| ("source", format!("{plugin} native:{reference}")))
}

/// The sites that write about records, each with its search for this one.
/// Nothing is asked of them.
pub fn sites(artist: &str, title: &str) -> Vec<Value> {
    let (artist, title) = (artist.trim(), title.trim());
    if title.is_empty() { return Vec::new(); }
    let query = format!("{artist} {title}");
    let query = query.trim();
    let mut brainz = url::Url::parse("https://musicbrainz.org/search").unwrap();
    brainz.query_pairs_mut().append_pair("query", query).append_pair("type", "release").append_pair("method", "indexed");
    let mut discogs = url::Url::parse("https://www.discogs.com/search/").unwrap();
    discogs.query_pairs_mut().append_pair("q", query).append_pair("type", "release");
    let mut found = vec![json!({"name": "MusicBrainz", "url": brainz.as_str()}), json!({"name": "Discogs", "url": discogs.as_str()})];
    // Its address is the artist's and then the record's.
    if !artist.is_empty() {
        let mut last = url::Url::parse("https://www.last.fm/music/").unwrap();
        last.path_segments_mut().unwrap().pop_if_empty().push(artist).push(title);
        found.push(json!({"name": "Last.fm", "url": last.as_str()}));
    }
    found
}

/// The page MusicBrainz has for that release; `None` when the text is not
/// one of its identifiers.
pub fn release(id: &str) -> Option<String> {
    let id = id.trim().to_ascii_lowercase();
    let groups: Vec<&str> = id.split('-').collect();
    let whole = groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12]) && id.chars().all(|c| c == '-' || c.is_ascii_hexdigit());
    whole.then(|| format!("https://musicbrainz.org/release/{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn someone(name: &str) -> Value { json!({"name": name, "target": "artist", "key": name}) }

    fn said(people: &[Value]) -> Vec<(&str, &str)> {
        people.iter().map(|who| (who["name"].as_str().unwrap(), who["roles"].as_str().unwrap())).collect()
    }

    #[test]
    fn each_person_comes_once_in_the_given_order_with_every_role() {
        let credits = [json!({"name": "Ann", "role": "conductor"}), json!({"name": "The Band", "role": "orchestra"}),
            json!({"name": "ann", "roles": ["main-artist", "soloist", "Conductor"]})];
        let found = people(&[someone("Ann"), someone("The Band"), someone("Cy")], &credits, str::to_uppercase);
        assert_eq!(said(&found), [("Ann", "CONDUCTOR, SOLOIST"), ("The Band", "ORCHESTRA"), ("Cy", "")]);
    }

    #[test]
    fn a_stored_record_has_its_label_and_the_pictures_chosen_for_its_people() {
        let library = Library::in_memory().unwrap();
        let source = library.source_id("local", "default").unwrap();
        let id = library.source_edition(source, "record", "Songs", "Ann", Some(2001)).unwrap();
        library.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id, label, added_at) VALUES (?1, '/m/1.flac', 'Song', 'Ann', ?2, 'Own', 0)",
            rusqlite::params![source, id]).unwrap();
        library.set_artist_artwork("bea", Some("/p/bea.png")).unwrap();
        let links = json!([{"name": "Ann", "target": "artist", "key": ""}, someone("Bea"), someone("  ")]);
        let found = Record { id, title: "Songs", artist: "Ann", links: &links, credits: &Value::Null }.stored(&library, str::to_string);
        assert_eq!(found["people"], json!([{"name": "Ann", "roles": "", "target": "", "key": "", "portrait": ""},
            {"name": "Bea", "roles": "", "target": "artist", "key": "Bea", "portrait": "/p/bea.png"}]), "someone without a page leads nowhere");
        assert_eq!(found["label"], json!({"name": "Own", "target": "labels", "key": r#"{"kind":"label","name":"Own"}"#}));
        assert_eq!((found["id"].as_i64(), found["title"].as_str(), found["sites"].as_array().map(Vec::len)), (Some(id), Some("Songs"), Some(3)));
    }

    #[test]
    fn a_joined_credit_goes_when_each_of_its_people_is_named() {
        let parts = |name: &str| name.split([',', '&']).map(|part| part.trim().to_string()).collect::<Vec<_>>();
        let marked = |credits: Value| {
            let mut links = [someone("Ann"), someone("bea"), someone("Ann, Bea"), someone("Ann & Cy")];
            mark_joined(&mut links, &credits, parts);
            let found = Record { id: 1, title: "Songs", artist: "Ann", links: &json!(links), credits: &credits }.carded("fixture", &Value::Null, true, str::to_string);
            let left = |list: &[Value], joined: bool| list.iter().filter(|who| joined || who["joined"] != true).map(|who| who["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
            assert_eq!(left(found["people"].as_array().unwrap(), true), left(&links, false), "the details and the header leave out the same ones");
            left(&links, false)
        };
        assert_eq!(marked(Value::Null), ["Ann", "bea", "Ann & Cy"], "Cy would go unnamed without theirs");
        assert_eq!(marked(json!([{"name": "Ann, Bea", "roles": ["main-artist"]}])), ["Ann", "bea", "Ann & Cy"], "whose record it is is no role");
        assert_eq!(marked(json!([{"name": "Ann, Bea", "role": "choir"}])), ["Ann", "bea", "Ann, Bea", "Ann & Cy"], "together they did something else");
    }

    #[test]
    fn a_sources_record_opens_its_own_pages_and_the_library_page_only_when_held() {
        let library = Library::in_memory().unwrap();
        let links = json!([someone("Ann")]);
        let record = Record { id: -7, title: "Songs", artist: "Ann", links: &links, credits: &Value::Null };
        let own = record.carded("fixture", &json!({"label": "Own", "label_ref": "label:4"}), true, str::to_string);
        assert_eq!(own["label"], json!({"name": "Own", "target": "source", "key": "fixture native:label:4"}));
        let mut kept = own.clone();
        finish(&library, &mut kept, |_| panic!("a page of its own is enough"));
        assert_eq!(kept, own);
        let bare = record.carded("fixture", &json!({"label": "Own"}), true, str::to_string);
        for (held, target) in [(false, ""), (true, "labels")] {
            let mut found = bare.clone();
            finish(&library, &mut found, |id| { assert_eq!(id, -7); held });
            assert_eq!(found["label"]["target"], target);
        }
        let off = record.carded("fixture", &json!({"label": "Own", "label_ref": "label:4"}), false, str::to_string);
        assert_eq!((off["people"][0]["target"].as_str(), off["label"]["target"].as_str()), (Some(""), Some("")), "turned off, it has no pages");
    }

    #[test]
    fn a_sources_label_has_a_page_only_by_a_whole_reference() {
        assert_eq!(source_label_page("fixture", "label:4"), Some(("source", "fixture native:label:4".to_string())));
        for wrong in ["", "label:", "label::", "album:4"] { assert_eq!(source_label_page("fixture", wrong), None); }
        assert_eq!(label_page(" Own "), Some(("labels", r#"{"kind":"label","name":"Own"}"#.to_string())));
    }

    #[test]
    fn a_label_keeps_its_name_without_a_page() {
        assert_eq!(label("  ", None), Value::Null);
        assert_eq!(label("Own", None), json!({"name": "Own", "target": "", "key": ""}));
        assert_eq!(label("Own", Some(("labels", "k".into()))), json!({"name": "Own", "target": "labels", "key": "k"}));
    }

    #[test]
    fn the_sites_keep_reserved_characters_of_the_names() {
        let found = sites("AC/DC", "A & B?#");
        let brainz = url::Url::parse(found[0]["url"].as_str().unwrap()).unwrap();
        assert_eq!(brainz.query_pairs().find(|(key, _)| key == "query").unwrap().1, "AC/DC A & B?#");
        assert_eq!(found[2]["url"], "https://www.last.fm/music/AC%2FDC/A%20&%20B%3F%23");
        assert!(sites("Someone", " ").is_empty(), "a record without a title is looked for nowhere");
        assert_eq!(sites("", "Alone").len(), 2, "the last one needs an artist");
    }

    #[test]
    fn only_a_whole_identifier_is_a_release() {
        let id = "6C5F3A1E-0b1c-4d2e-8f3a-9b0c1d2e3f40";
        assert_eq!(release(id).as_deref(), Some("https://musicbrainz.org/release/6c5f3a1e-0b1c-4d2e-8f3a-9b0c1d2e3f40"));
        for wrong in ["", "6c5f3a1e", "6c5f3a1e-0b1c-4d2e-8f3a-9b0c1d2e3f4z", "../search?query=x"] { assert_eq!(release(wrong), None); }
    }
}
