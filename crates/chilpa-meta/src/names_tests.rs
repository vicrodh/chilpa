use super::*;
use crate::http::{Http, Pace, Reply};
use crate::release::ReleaseTrack;
use serde_json::json;
use std::sync::Mutex;

const PROKOFIEV: &str = "00000000-0000-0000-0000-0000000000a1";
const OZAWA: &str = "00000000-0000-0000-0000-0000000000a2";
const UNKNOWN: &str = "00000000-0000-0000-0000-0000000000a3";
const SUITE: &str = "00000000-0000-0000-0000-0000000000b1";
const FOUNDRY: &str = "00000000-0000-0000-0000-0000000000b2";

/// Answers as the two searches do, and keeps what it was asked.
struct Search { asked: Mutex<Vec<String>>, status: u16 }

impl Http for Search {
    fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
        self.asked.lock().unwrap().push(url.to_string());
        let body = if url.contains("/artist?") {
            json!({ "artists": [
                { "id": PROKOFIEV, "type": "Person", "name": "Сергей Сергеевич Прокофьев", "sort-name": "Prokofiev, Sergei Sergeyevich", "aliases": [
                    { "name": "Serge Prokofieff", "locale": null, "primary": null },
                    { "name": "Sergei Prokofiev", "locale": "en", "primary": true },
                    { "name": "Sergej Prokofjew", "locale": "de", "primary": true },
                ] },
                { "id": OZAWA, "type": "Person", "name": "小澤征爾", "sort-name": "Ozawa, Seiji" },
                { "id": UNKNOWN, "type": "Person", "name": "Неизвестный", "sort-name": "Неизвестный" },
            ] })
        } else {
            json!({ "works": [
                { "id": SUITE, "title": "Скифская сюита, соч. 20", "aliases": [
                    { "name": "Ala and Lolly", "locale": "en", "primary": null },
                    { "name": "Suite Scythe, op. 20", "locale": "fr", "primary": true },
                    { "name": "Scythian Suite, op. 20", "locale": "en", "primary": true },
                ] },
                { "id": FOUNDRY, "title": "Завод", "aliases": [
                    { "name": "Zavod", "locale": null, "primary": null },
                    { "name": "Die Eisengießerei, op. 19", "locale": "de", "primary": true },
                ] },
            ] })
        };
        Ok(Reply { status: self.status, headers: BTreeMap::new(), body: serde_json::to_vec(&body).unwrap() })
    }
}

static FREE: Pace = Pace::new(Duration::ZERO);
fn net(http: &Search) -> Net<'_> { Net { http, pace: &FREE, nap: |_| {} } }
fn search(status: u16) -> Search { Search { asked: Mutex::default(), status } }
fn wanted(script: Script, language: &str) -> Wanted { Wanted { script, language: language.into() } }

fn found() -> (Release, Heard) {
    let track = ReleaseTrack {
        title: "Весна".into(),
        work: "Скифская сюита, соч. 20".into(),
        composers: vec!["Сергей Сергеевич Прокофьев".into(), "Неизвестный".into()],
        composer_ids: vec![PROKOFIEV.into(), UNKNOWN.into()],
        conductors: vec!["小澤征爾".into(), "Antal Doráti".into()],
        performers: vec!["小澤征爾 (piano)".into()],
        ..ReleaseTrack::default()
    };
    let mut heard = Heard::default();
    heard.person("Сергей Сергеевич Прокофьев", PROKOFIEV);
    heard.person("Неизвестный", UNKNOWN);
    heard.person("小澤征爾", OZAWA);
    heard.person("Antal Doráti", "00000000-0000-0000-0000-0000000000a4");
    heard.work("Скифская сюита, соч. 20", SUITE);
    (Release { album_composers: vec!["Сергей Сергеевич Прокофьев".into()], tracks: vec![track], ..Release::default() }, heard)
}

#[test]
fn composers_performers_and_works_come_in_an_alphabet_the_listener_reads() {
    let (mut release, heard) = found();
    let http = search(200);
    spell(&net(&http), &mut release, &heard, &wanted(Script::Automatic, "es"), &|| false);
    let track = &release.tracks[0];
    assert_eq!(track.work, "Scythian Suite, op. 20");
    assert_eq!(track.composers, ["Sergei Prokofiev", "Неизвестный"], "nothing is spelled out letter by letter");
    assert_eq!(track.composer_ids, [PROKOFIEV, UNKNOWN]);
    assert_eq!(track.conductors, ["Seiji Ozawa", "Antal Doráti"]);
    assert_eq!(track.performers, ["Seiji Ozawa (piano)"]);
    assert_eq!(track.title, "Весна", "a title is the record's own");
    assert_eq!(release.album_composers, ["Sergei Prokofiev"]);
    let asked = http.asked.lock().unwrap();
    assert_eq!(asked.len(), 2, "one search for the people, one for the works");
    assert!(!asked[0].contains("a4"), "who is in Latin already is not asked for");
}

#[test]
fn the_interface_decides_what_stays_and_which_name_comes_first() {
    let spelled = |script, language: &str| {
        let (mut release, heard) = found();
        spell(&net(&search(200)), &mut release, &heard, &wanted(script, language), &|| false);
        let track = release.tracks.remove(0);
        (track.work, track.composers[0].clone(), track.conductors[0].clone())
    };
    let own = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
    let (suite, prokofiev) = ("Скифская сюита, соч. 20", "Сергей Сергеевич Прокофьев");
    assert_eq!(spelled(Script::Automatic, "ru"), own(suite, prokofiev, "Seiji Ozawa"));
    assert_eq!(spelled(Script::Latin, "ru"), own("Scythian Suite, op. 20", "Sergei Prokofiev", "Seiji Ozawa"));
    assert_eq!(spelled(Script::Automatic, "ja"), own("Scythian Suite, op. 20", "Sergei Prokofiev", "小澤征爾"));
    assert_eq!(spelled(Script::Automatic, "zh_TW").2, "小澤征爾");
    assert_eq!(spelled(Script::Automatic, "de").1, "Sergej Prokofjew");
    assert_eq!(spelled(Script::Automatic, "fr").0, "Suite Scythe, op. 20");
    assert_eq!(spelled(Script::Original, "es"), own(suite, prokofiev, "小澤征爾"));
}

#[test]
fn nothing_is_asked_without_need_and_a_failure_changes_nothing() {
    let (release, heard) = found();
    let http = search(200);
    spell(&net(&http), &mut release.clone(), &heard, &wanted(Script::Original, "es"), &|| false);
    let mut plain = Heard::default();
    plain.person("Björk Guðmundsdóttir", PROKOFIEV);
    plain.work("Sonate № 2, Ⅲ", SUITE);
    spell(&net(&http), &mut release.clone(), &plain, &wanted(Script::Automatic, "es"), &|| false);
    assert!(http.asked.lock().unwrap().is_empty());

    let mut kept = release.clone();
    spell(&net(&search(503)), &mut kept, &heard, &wanted(Script::Automatic, "es"), &|| false);
    assert_eq!(kept, release);
}

#[test]
fn what_beets_matched_is_read_the_same_way() {
    let mut candidates: Vec<Candidate> = serde_json::from_value(json!([{
        "release": { "provider": "musicbrainz", "id": "r", "title": "S&M2", "credits": [], "date": "", "genres": [], "label": "", "catalog_number": "",
            "catalog_numbers": [], "country": "", "barcode": "", "discs": 1, "media_titles": [], "release_group_id": "", "url": "", "tracks": [] },
        "score": 90,
        "mappings": [
            { "track": 1, "index": 0, "composers": ["Сергей Сергеевич Прокофьев"], "composer_ids": [PROKOFIEV], "work": "Скифская сюита, соч. 20", "work_id": SUITE },
            { "track": 2, "index": 1, "composers": [], "work": "Завод", "work_id": FOUNDRY },
            // An older bridge, which gives no ids.
            { "track": 3, "index": 2, "composers": ["小澤征爾"], "work": "" },
        ],
    }])).unwrap();
    spell_candidates(&net(&search(200)), &mut candidates, &wanted(Script::Automatic, "es"), &|| false);
    let said: Vec<_> = candidates[0].mappings.iter().map(|m| (m.work.as_str(), m.composers.first().map_or("", String::as_str))).collect();
    assert_eq!(said, [("Scythian Suite, op. 20", "Sergei Prokofiev"), ("Die Eisengießerei, op. 19", ""), ("", "小澤征爾")]);
}

/// A release whose work and its composer are only read along the way.
struct Whole(Search);

impl Http for Whole {
    fn get(&self, url: &str, accept: &str, timeout: Duration, most: usize) -> Result<Reply, String> {
        let body = if url.contains("/release/") {
            json!({ "id": SUITE, "title": "S&M2", "media": [{ "position": 1, "tracks": [{ "position": 1, "title": "Scythian Suite", "recording": {
                "id": FOUNDRY, "title": "Scythian Suite", "relations": [
                    { "type": "performance", "work": { "id": SUITE, "title": "Скифская сюита, соч. 20" } },
                    { "type": "conductor", "artist": { "id": OZAWA, "name": "小澤征爾", "sort-name": "Ozawa, Seiji", "type": "Person" } },
                ] } }] }] })
        } else if url.contains("/work/") {
            json!({ "id": SUITE, "title": "Скифская сюита, соч. 20", "relations": [
                { "type": "composer", "artist": { "id": PROKOFIEV, "name": "Сергей Сергеевич Прокофьев", "sort-name": "Prokofiev, Sergei Sergeyevich" } },
            ], "aliases": [{ "name": "Scythian Suite, op. 20", "locale": "en", "primary": true }] })
        } else {
            return self.0.get(url, accept, timeout, most);
        };
        Ok(Reply { status: 200, headers: BTreeMap::new(), body: serde_json::to_vec(&body).unwrap() })
    }
}

#[test]
fn a_release_loaded_with_its_works_knows_who_to_ask_for() {
    let http = Whole(search(200));
    let net = Net { http: &http, pace: &FREE, nap: |_| {} };
    let mut works = crate::work_graph::GraphCache::default();
    let mut budget = crate::work_graph::Budget::per_release(&|| false);
    let mut release = musicbrainz::release_with_works(&net, SUITE, &mut works, &mut budget).unwrap();
    assert_eq!(release.tracks[0].composers, ["Сергей Сергеевич Прокофьев"]);
    spell(&net, &mut release, &works.heard, &wanted(Script::Automatic, "es"), &|| false);
    let track = &release.tracks[0];
    assert_eq!((track.work.as_str(), track.composers[0].as_str(), track.conductors[0].as_str()), ("Scythian Suite, op. 20", "Sergei Prokofiev", "Seiji Ozawa"));
    assert_eq!(http.0.asked.lock().unwrap().iter().filter(|url| url.contains("/work?")).count(), 0, "the work said what it is called when it was read");
    assert_eq!(release.album_composers, ["Sergei Prokofiev"]);
}
