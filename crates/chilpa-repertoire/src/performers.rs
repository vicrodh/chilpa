//! The people who play the library's classical works: conductors, soloists,
//! orchestras, choirs and ensembles, by what the recordings credit. The
//! page shows the most recorded of each; the lists it opens count with the
//! same rows, so the numbers of both are one.
use crate::{instruments::{self, Work}, titles};
use chilpa_library::store::{compositions::PAGE_SIZE, performers::Credit, query::fold};
use chilpa_library::Library;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

/// How many people a section shows before its "Explore".
pub const CAP: usize = 12;
/// More players of one instrument part than this on a recording that calls
/// none of them a soloist are an orchestra named one by one.
const PLAYERS: usize = 5;
const GROUPS: [&str; 3] = ["orchestra", "choir", "ensemble"];
/// The part of the soloists whose credits do not say what they play.
const UNSAID: &str = "other";
const VOICE: &str = "voice";
const VOICES: &[&str] = &["voice", "vocal", "vocals", "singer", "soprano", "mezzo soprano", "contralto", "countertenor", "tenor", "baritone", "bass baritone"];

/// The lists of people and the kind of page each one opens.
const LISTS: [(&str, &str); 3] = [("conductors", "conductor"), ("ensembles", "ensemble"), ("soloists", "soloist")];

/// The kind of the people in the list `list`, or nothing for another list.
pub fn kind_of(list: &str) -> Option<&'static str> { LISTS.iter().find(|(name, _)| *name == list).map(|(_, kind)| *kind) }

/// Whether `kind` is one of those people.
pub fn is_person(kind: &str) -> bool { LISTS.iter().any(|(_, known)| *known == kind) }

/// What the list `list` is called when its route's key asks for one part.
pub fn title(list: &str, key: &str) -> String {
    let part = serde_json::from_str::<Value>(key).ok().and_then(|key| key["role"].as_str().map(str::to_string)).unwrap_or_default();
    named(list, &part)
}

fn named(list: &str, part: &str) -> String {
    let name = match (list, part) {
        ("conductors", _) => chilpa_i18n::mark("Conductors"),
        ("ensembles", "orchestra") => chilpa_i18n::mark("Orchestras"),
        ("ensembles", "choir") => chilpa_i18n::mark("Choirs"),
        ("ensembles", "ensemble") => chilpa_i18n::mark("Ensembles"),
        ("ensembles", _) => chilpa_i18n::mark("Orchestras & Ensembles"),
        (_, VOICE) => chilpa_i18n::mark("Voice"),
        _ => return Some(instruments::label(part)).filter(|name| !name.is_empty()).unwrap_or_else(|| chilpa_i18n::t(chilpa_i18n::mark("Soloists"))),
    };
    chilpa_i18n::t(name)
}

/// The part of the soloists a credit puts its player in.
fn part(detail: &str) -> &'static str {
    if let Some(instrument) = titles::exactly(detail) { return titles::ids()[instrument]; }
    let plain = fold(detail).replace('-', " ");
    let sings = VOICES.contains(&plain.trim()) || plain.split_whitespace().any(|word| word == "vocals" || word == "vocal");
    if sings { VOICE } else { UNSAID }
}

/// One credit that counts: a soloist's part, or the role of a group.
struct Row { kind: &'static str, part: &'static str, credit: Credit }

/// The credits of the library's classical works, the players among them only
/// where the page of instruments takes them for the soloist of the work.
fn read(library: &Library, genres: &[String], roles: &[&str]) -> Result<Vec<Row>, String> {
    let failed = |error: &dyn std::fmt::Display| error.to_string();
    let players = if roles.contains(&"performer") { instruments::players(library, genres)? } else { Vec::new() };
    let mut works = Vec::new();
    if players.iter().any(|row| row.role == "performer") {
        library.visit_compositions_ordered("", "", false, genres, |work| works.push(Work { key: work.key, title: work.title, composers: work.composers, instrumentation: work.instrumentation, recordings: work.recordings }))
            .map_err(|error| failed(&error))?;
    }
    let featured = instruments::featured(&works, &players);
    let mut details: Vec<String> = Vec::new();
    if !featured.is_empty() { details = library.player_details().map_err(|error| failed(&error))?.into_iter().filter(|detail| titles::exactly(detail).is_some()).collect(); }
    let mut rows = Vec::new();
    library.classical_credits(roles, genres, &details, |credit| {
        let (kind, part) = match credit.role.as_str() {
            "conductor" => ("conductor", ""),
            "performer" if !featured.contains(&(credit.work.as_str(), credit.recording, "performer", credit.detail.as_str())) => return,
            "soloist" | "performer" => ("soloist", part(&credit.detail)),
            role => ("ensemble", GROUPS.into_iter().find(|known| *known == role).unwrap_or_default()),
        };
        rows.push(Row { kind, part, credit });
    }).map_err(|error| failed(&error))?;
    let mut desks: HashMap<(&str, i64), HashSet<&str>> = HashMap::new();
    for row in rows.iter().filter(|row| row.credit.role == "performer") { desks.entry((&row.credit.work, row.credit.recording)).or_default().insert(&row.credit.key); }
    let crowded: HashSet<(String, i64)> = desks.into_iter().filter(|(_, players)| players.len() > PLAYERS).map(|((work, recording), _)| (work.to_string(), recording)).collect();
    if !crowded.is_empty() { rows.retain(|row| row.credit.role != "performer" || !crowded.contains(&(row.credit.work.clone(), row.credit.recording))); }
    Ok(rows)
}

#[derive(Default)]
struct Person<'a> { key: &'a str, name: &'a str, roles: BTreeSet<&'a str>, works: HashSet<&'a str>, recordings: HashSet<(&'a str, i64)>, albums: HashSet<i64> }

fn gather<'a>(rows: impl Iterator<Item = &'a Row>) -> Vec<Person<'a>> {
    let mut found: HashMap<&str, Person> = HashMap::new();
    for Row { credit, .. } in rows {
        let person = found.entry(&credit.key).or_insert_with(|| Person { key: &credit.key, name: &credit.name, ..Default::default() });
        if credit.name.as_str() < person.name { person.name = &credit.name; }
        person.roles.insert(&credit.role);
        person.works.insert(&credit.work);
        person.recordings.insert((&credit.work, credit.recording));
        person.albums.insert(credit.recording);
    }
    found.into_values().collect()
}

fn by_name(a: &Person, b: &Person) -> std::cmp::Ordering { chilpa_collate::natural(a.name, b.name).then_with(|| a.key.cmp(b.key)) }

fn entry(library: &Library, kind: &str, person: &Person) -> Value {
    json!({"kind": kind, "name": person.name, "entityKey": person.key, "works": person.works.len(), "recordings": person.recordings.len(),
        "albums": person.albums.len(), "roles": person.roles, "portrait": portrait(library, person.name)})
}

fn portrait(library: &Library, name: &str) -> String { library.artist_artwork(name).ok().flatten().unwrap_or_default() }

/// The page: a section per kind of performer that the library has, each with
/// the list its "Explore" opens. Soloists are apart by instrument where
/// their credits say one.
pub fn document(library: &Library, genres: &[String]) -> Result<Value, String> {
    let rows = read(library, genres, &["conductor", "soloist", "performer", "orchestra", "choir", "ensemble"])?;
    let mut parts: Vec<(&str, &str)> = vec![("conductors", ""), ("soloists", UNSAID)];
    let mut played: Vec<(String, &str)> = rows.iter().filter(|row| row.kind == "soloist" && row.part != UNSAID).map(|row| row.part).collect::<BTreeSet<_>>()
        .into_iter().map(|part| (named("soloists", part), part)).collect();
    played.sort_by(|a, b| chilpa_collate::natural(&a.0, &b.0));
    let apart = !played.is_empty();
    parts.extend(played.iter().map(|(_, part)| ("soloists", *part)));
    parts.extend(GROUPS.map(|part| ("ensembles", part)));
    let mut sections: Vec<Value> = parts.into_iter().filter_map(|(list, part)| {
        let kind = kind_of(list)?;
        let mut people = gather(rows.iter().filter(|row| row.kind == kind && row.part == part));
        if people.is_empty() { return None; }
        let total = people.len();
        people.sort_by(|a, b| b.recordings.len().cmp(&a.recordings.len()).then_with(|| by_name(a, b)));
        people.truncate(CAP);
        // Without parts, the list of soloists is all of them.
        let key = if part.is_empty() || part == UNSAID && !apart { String::new() } else { json!({"role": part}).to_string() };
        let over = if list == "soloists" && part != UNSAID { named(list, "") } else { String::new() };
        Some(json!({"id": if part.is_empty() { list } else { part }, "name": named(list, part), "over": over, "list": list, "key": key, "total": total,
            "people": people.iter().map(|person| entry(library, kind, person)).collect::<Vec<_>>()}))
    }).collect();
    // A list nobody of the classical works is in still opens, on everyone.
    for (list, roles, at) in [("conductors", &["conductor"][..], 0), ("ensembles", &GROUPS[..], usize::MAX)] {
        if sections.iter().any(|section| section["list"] == list) { continue; }
        let (_, total) = library.facet_roles(roles, "", "name", 0).map_err(|error| error.to_string())?;
        if total == 0 { continue; }
        sections.insert(at.min(sections.len()), json!({"id": list, "name": named(list, ""), "over": "", "list": list, "key": json!({"all": true}).to_string(), "total": total, "people": []}));
    }
    Ok(json!({"sections": sections}))
}

/// A page of the list of `kind`, or of one `part` of it, whose names have
/// `text`. `classical` keeps the people of the page of performers and counts
/// only their classical works; soloists are always those.
pub fn list(library: &Library, genres: &[String], list: &str, part: &str, text: &str, order: &str, page: usize, classical: bool) -> Value {
    let kind = kind_of(list).unwrap_or_default();
    let found = if classical || kind == "soloist" { chosen(library, genres, kind, part, text, order, page) } else {
        let roles: Vec<&str> = if kind == "conductor" { vec!["conductor"] } else { GROUPS.into_iter().filter(|role| part.is_empty() || *role == part).collect() };
        library.facet_roles(&roles, text, order, page).map_err(|error| error.to_string()).map(|(rows, total)| (rows.into_iter().map(|row| json!({
            "kind": kind, "name": row.name, "entityKey": row.entity_key, "works": row.works, "recordings": row.recordings,
            "albums": row.albums, "roles": row.roles, "portrait": portrait(library, &row.name)})).collect(), total))
    };
    match found {
        Ok((items, total)) => json!({"total": total, "items": items, "title": named(list, part)}),
        Err(error) => json!({"error": error, "items": [], "total": 0}),
    }
}

fn chosen(library: &Library, genres: &[String], kind: &str, part: &str, text: &str, order: &str, page: usize) -> Result<(Vec<Value>, usize), String> {
    let roles: &[&str] = match kind { "conductor" => &["conductor"], "ensemble" => &GROUPS, _ => &["soloist", "performer"] };
    let rows = read(library, genres, roles)?;
    let text = fold(text.trim());
    let mut people = gather(rows.iter().filter(|row| (part.is_empty() || row.part == part) && row.credit.key.contains(&text)));
    people.sort_by(by_name);
    match order {
        "albums" => people.sort_by_key(|person| std::cmp::Reverse(person.albums.len())),
        "name-desc" => people.reverse(),
        _ => {}
    }
    let total = people.len();
    Ok((people.iter().skip(page.saturating_mul(PAGE_SIZE)).take(PAGE_SIZE).map(|person| entry(library, kind, person)).collect(), total))
}

/// The tracks behind the page of one of those people.
pub fn tracks(library: &Library, genres: &[String], kind: &str, name: &str) -> Result<Vec<i64>, String> {
    let roles: &[&str] = match kind { "conductor" => &["conductor"], "ensemble" => &GROUPS, _ => &["soloist"] };
    let mut found = library.role_tracks(roles, name).map_err(|error| error.to_string())?;
    if kind == "soloist" {
        let key = fold(name.trim());
        found.extend(read(library, genres, &["soloist", "performer"])?.into_iter().filter(|row| row.credit.key == key).map(|row| row.credit.track));
        found.sort_unstable();
        found.dedup();
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_tags::{RoleCredit, Tags};

    /// A record of one track per line: genre, work, the credits by role
    /// ("soloist:Ann") and the players ("Bob (violin)").
    fn library(records: &[(&str, &str, &[&str], &[&str])]) -> Library {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        for (id, (genre, work, roles, performers)) in (1i64..).zip(records) {
            let album = lib.source_edition(source, &id.to_string(), &format!("Record {id}"), "Somebody", None).unwrap();
            lib.connection().execute(&format!("INSERT INTO tracks(id, source_id, external_id, title, album_id, added_at) VALUES({id}, {source}, '/m/{id}', 'Track', {album}, 1)"), []).unwrap();
            lib.set_track_genres(id, &[genre.to_string()]).unwrap();
            let roles = roles.iter().map(|credit| credit.split_once(':').unwrap()).map(|(role, name)| RoleCredit {
                role: ["conductor", "soloist", "orchestra", "choir", "ensemble"].into_iter().find(|known| *known == role).unwrap(), name: name.into() }).collect();
            let tags = Tags { work: Some(work.to_string()), composers: vec!["Somebody Else".into()], roles, performers: performers.iter().map(|name| name.to_string()).collect(), ..Default::default() };
            lib.save_track_classical_records(id, Some(album), &tags, "tag").unwrap();
        }
        lib.rebuild_composers().unwrap();
        lib
    }
    fn genres() -> Vec<String> { vec!["Classical".into()] }
    fn says(lib: &Library, name: &str, detail: &str) { assert!(lib.connection().execute(&format!("UPDATE track_credits SET role_detail = '{detail}' WHERE role = 'soloist' AND name = '{name}'"), []).unwrap() > 0); }
    fn people(rows: &Value) -> String { rows.as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap()).collect::<Vec<_>>().join(" | ") }
    /// "Section: person | person", a line per section.
    fn page(lib: &Library) -> Vec<String> {
        document(lib, &genres()).unwrap()["sections"].as_array().unwrap().iter().map(|section| format!("{}: {}", section["name"].as_str().unwrap(), people(&section["people"]))).collect()
    }

    #[test]
    fn the_sections_stand_in_order_and_a_person_is_in_each_they_have_credits_for() {
        let lib = library(&[
            ("Classical", "Mass", &["choir:Bach Choir", "orchestra:Bach Orchestra", "conductor:Karl Richter"], &[]),
            ("Classical", "Toccata", &["soloist:Karl Richter", "ensemble:The Consort"], &[]),
        ]);
        assert_eq!(page(&lib), ["Conductors: Karl Richter", "Soloists: Karl Richter", "Orchestras: Bach Orchestra", "Choirs: Bach Choir", "Ensembles: The Consort"]);
        assert_eq!(page(&library(&[("Classical", "Toccata", &["soloist:Ann"], &[])])), ["Soloists: Ann"]);
    }

    #[test]
    fn a_rock_band_and_the_conductor_of_a_film_score_are_not_there() {
        let lib = library(&[("Metal", "Song", &["ensemble:Loud Band"], &[]), ("Soundtrack", "Main Title", &["conductor:Studio Hand"], &[]), ("Classical", "Mass", &["conductor:Ann"], &[])]);
        assert_eq!(page(&lib), ["Conductors: Ann", "Orchestras & Ensembles: "], "the band is only behind the list of everyone");
        let all = |classical| people(&list(&lib, &genres(), "conductors", "", "", "name", 0, classical)["items"]);
        assert_eq!((all(true), all(false)), ("Ann".to_string(), "Ann | Studio Hand".to_string()));
    }

    #[test]
    fn the_most_recorded_come_first_and_then_by_natural_name() {
        let lib = library(&[("Classical", "One", &["ensemble:Quartet 10"], &[]), ("Classical", "Two", &["ensemble:Quartet 9"], &[]), ("Classical", "Three", &["ensemble:Winds"], &[]), ("Classical", "Four", &["ensemble:Winds"], &[])]);
        assert_eq!(page(&lib), ["Ensembles: Winds | Quartet 9 | Quartet 10"]);
    }

    #[test]
    fn a_long_section_is_cut_and_its_list_has_the_same_people_and_counts() {
        let names: Vec<String> = (1..=CAP + 3).map(|n| format!("conductor:Person {n}")).collect();
        let credits: Vec<[&str; 1]> = names.iter().map(|name| [name.as_str()]).collect();
        let records: Vec<(&str, &str, &[&str], &[&str])> = credits.iter().map(|credit| ("Classical", "Mass", &credit[..], &[][..])).collect();
        let lib = library(&records);
        let section = &document(&lib, &genres()).unwrap()["sections"][0];
        assert_eq!((section["people"].as_array().unwrap().len(), section["total"].as_u64()), (CAP, Some(CAP as u64 + 3)));
        let whole = list(&lib, &genres(), section["list"].as_str().unwrap(), "", "", "name", 0, true);
        assert_eq!(whole["total"], section["total"]);
        assert_eq!(people(&whole["items"]).split(" | ").nth(9), Some("Person 10"));
        assert_eq!(list(&lib, &genres(), "conductors", "", "PERSON 12", "name", 0, true)["total"], 1);
    }

    #[test]
    fn a_kind_of_group_opens_its_own_list() {
        let lib = library(&[("Classical", "Mass", &["choir:Bach Choir", "orchestra:Bach Orchestra"], &[]), ("Metal", "Song", &["orchestra:Studio Orchestra"], &[])]);
        let section = &document(&lib, &genres()).unwrap()["sections"][0];
        assert_eq!((section["list"].as_str(), section["key"].as_str()), (Some("ensembles"), Some(r#"{"role":"orchestra"}"#)));
        let only = |part, classical| people(&list(&lib, &genres(), "ensembles", part, "", "name", 0, classical)["items"]);
        assert_eq!((only("orchestra", true), only("orchestra", false), only("", true)), ("Bach Orchestra".into(), "Bach Orchestra | Studio Orchestra".into(), "Bach Choir | Bach Orchestra".into()));
        assert_eq!(title("ensembles", r#"{"role":"orchestra"}"#), "Orchestras");
        assert_eq!(title("ensembles", ""), "Orchestras & Ensembles");
    }

    #[test]
    fn soloists_are_apart_by_instrument_only_where_their_credits_say_one() {
        let lib = library(&[("Classical", "Piano Sonata No. 1", &["soloist:Ann"], &[]), ("Classical", "Aria", &["soloist:Bea"], &[]), ("Classical", "Suite", &["soloist:Cy"], &[])]);
        assert_eq!(page(&lib), ["Soloists: Ann | Bea | Cy"], "a title says nothing of who played");
        assert_eq!(document(&lib, &genres()).unwrap()["sections"][0]["key"], "");
        says(&lib, "Bea", "Soprano Vocals");
        says(&lib, "Cy", "Violoncello");
        assert_eq!(page(&lib), ["Soloists: Ann", "Cello: Cy", "Voice: Bea"]);
        let cello = &document(&lib, &genres()).unwrap()["sections"][1];
        assert_eq!((cello["over"].as_str(), cello["key"].as_str()), (Some("Soloists"), Some(r#"{"role":"cello"}"#)));
        assert_eq!(list(&lib, &genres(), "soloists", "cello", "", "name", 0, true)["total"], 1);
        assert_eq!(list(&lib, &genres(), "soloists", "other", "", "name", 0, true)["total"], 1);
        assert_eq!(list(&lib, &genres(), "soloists", "", "", "name", 0, true)["total"], 3);
        assert_eq!(title("soloists", r#"{"role":"voice"}"#), "Voice");
    }

    #[test]
    fn a_player_is_a_soloist_only_where_the_work_is_theirs() {
        let lib = library(&[
            ("Classical", "Night Music", &[], &["Ann (piano)"]),
            ("Classical", "Ein Heldenleben", &["orchestra:Town Orchestra"], &["Bob (violin)"]),
            ("Rock", "Piano Pieces", &[], &["Cy (piano)"]),
        ]);
        assert_eq!(page(&lib), ["Piano: Ann", "Orchestras: Town Orchestra"]);
        assert_eq!(tracks(&lib, &genres(), "soloist", "ANN").unwrap(), [1]);
        assert_eq!(tracks(&lib, &genres(), "soloist", "Bob").unwrap(), [0i64; 0]);
        let desk: Vec<String> = (1..=PLAYERS + 1).map(|n| format!("Player {n} (violin)")).collect();
        let desk: Vec<&str> = desk.iter().map(String::as_str).collect();
        assert_eq!(page(&library(&[("Classical", "Night Music", &[], &desk)])), [""; 0], "an orchestra named one by one");
        assert_eq!(page(&library(&[("Classical", "Night Music", &[], &desk[1..])])).len(), 1);
    }

    #[test]
    fn a_list_without_classical_people_still_opens_on_everyone() {
        let lib = library(&[("Soundtrack", "Main Title", &["conductor:Studio Hand", "orchestra:Studio Orchestra"], &[]), ("Classical", "Toccata", &["soloist:Ann"], &[])]);
        assert_eq!(page(&lib), ["Conductors: ", "Soloists: Ann", "Orchestras & Ensembles: "]);
        let section = &document(&lib, &genres()).unwrap()["sections"][0];
        assert_eq!((section["list"].as_str(), section["key"].as_str(), section["total"].as_u64()), (Some("conductors"), Some(r#"{"all":true}"#), Some(1)));
    }

    #[test]
    fn a_player_beside_the_soloist_of_the_same_instrument_is_not_one() {
        let lib = library(&[("Classical", "Violin Concerto", &["soloist:Ann", "orchestra:Town Orchestra"], &["Bob (violin)"])]);
        says(&lib, "Ann", "violin");
        assert_eq!(page(&lib), ["Violin: Ann", "Orchestras: Town Orchestra"]);
    }
}
