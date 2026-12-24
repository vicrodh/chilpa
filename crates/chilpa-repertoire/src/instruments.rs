//! The library's works under the instruments they are for: the ones the
//! work's title names, the ones a catalogue scores it for, and the ones its
//! recordings credit a player of.
use crate::titles;
use chilpa_library::store::work_players::Played;
use chilpa_library::Library;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// How many works an instrument shows before its "Explore".
pub const CAP: usize = 6;
/// How many works the whole list of one instrument holds.
pub const WHOLE: usize = 20_000;
/// A recording that credits more instruments than a chamber group has is an
/// orchestra named player by player.
const GROUP: usize = 5;

/// One work of the library, as the compositions list has it.
#[derive(Clone, Debug, Default)]
pub struct Work {
    pub key: String,
    pub title: String,
    pub composers: Vec<String>,
    pub instrumentation: Option<String>,
    pub recordings: usize,
}

pub fn label(id: &str) -> String {
    let name = match id {
        "piano" => chilpa_i18n::mark("Piano"), "keyboard" => chilpa_i18n::mark("Keyboard instruments"), "harpsichord" => chilpa_i18n::mark("Harpsichord"), "clavichord" => chilpa_i18n::mark("Clavichord"),
        "organ" => chilpa_i18n::mark("Organ"), "celesta" => chilpa_i18n::mark("Celesta"), "accordion" => chilpa_i18n::mark("Accordion"),
        "violin" => chilpa_i18n::mark("Violin"), "viola" => chilpa_i18n::mark("Viola"), "cello" => chilpa_i18n::mark("Cello"), "double_bass" => chilpa_i18n::mark("Double bass"),
        "viola_da_gamba" => chilpa_i18n::mark("Viola da gamba"), "viola_damore" => chilpa_i18n::mark("Viola d'amore"),
        "harp" => chilpa_i18n::mark("Harp"), "guitar" => chilpa_i18n::mark("Guitar"), "lute" => chilpa_i18n::mark("Lute"), "theorbo" => chilpa_i18n::mark("Theorbo"), "mandolin" => chilpa_i18n::mark("Mandolin"),
        "flute" => chilpa_i18n::mark("Flute"), "piccolo" => chilpa_i18n::mark("Piccolo"), "recorder" => chilpa_i18n::mark("Recorder"),
        "oboe" => chilpa_i18n::mark("Oboe"), "oboe_damore" => chilpa_i18n::mark("Oboe d'amore"), "english_horn" => chilpa_i18n::mark("English horn"),
        "clarinet" => chilpa_i18n::mark("Clarinet"), "basset_horn" => chilpa_i18n::mark("Basset horn"), "bassoon" => chilpa_i18n::mark("Bassoon"), "saxophone" => chilpa_i18n::mark("Saxophone"),
        "horn" => chilpa_i18n::mark("Horn"), "trumpet" => chilpa_i18n::mark("Trumpet"), "cornet" => chilpa_i18n::mark("Cornet"), "trombone" => chilpa_i18n::mark("Trombone"), "tuba" => chilpa_i18n::mark("Tuba"),
        "harmonica" => chilpa_i18n::mark("Harmonica"), "timpani" => chilpa_i18n::mark("Timpani"), "percussion" => chilpa_i18n::mark("Percussion"),
        "marimba" => chilpa_i18n::mark("Marimba"), "vibraphone" => chilpa_i18n::mark("Vibraphone"), "ondes_martenot" => chilpa_i18n::mark("Ondes Martenot"), "theremin" => chilpa_i18n::mark("Theremin"),
        _ => return String::new(),
    };
    chilpa_i18n::t(name)
}

/// Who plays what in the library's works. The credits are read once for
/// the names they use, and the works only when one of them is an instrument.
pub fn players(library: &Library, genres: &[String]) -> Result<Vec<Played>, String> {
    let named: Vec<String> = library.player_details().map_err(|error| error.to_string())?.into_iter().filter(|detail| titles::exactly(detail).is_some()).collect();
    if named.is_empty() { return Ok(Vec::new()); }
    library.work_players(genres, &named).map_err(|error| error.to_string())
}

/// What a catalogue scores a work for: its few soloists or players. The
/// winds and strings of an orchestra are not.
fn scored(text: &str) -> Vec<usize> {
    let mut found = Vec::new();
    for item in text.split([',', ';', '/', '+', '&', '\n']).flat_map(|item| item.split(" and ")) {
        let plain: String = item.trim().trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ').into();
        if let Some(instrument) = titles::exactly(&plain).filter(|instrument| !found.contains(instrument)) { found.push(instrument); }
    }
    if found.len() > if titles::section(text) { 2 } else { GROUP } { Vec::new() } else { found }
}

/// What the credits of a work add to its title, one recording at a time,
/// each with the row that says it.
fn credited<'a>(work: &Work, titled: bool, rows: &[&'a Played]) -> Vec<(usize, &'a Played)> {
    if titles::of_many(&work.title) { return Vec::new(); }
    let concerto = chilpa_library::work_titles::form_of(&work.title) == Some("concerto");
    let mut recordings: HashMap<i64, Vec<(usize, &Played)>> = HashMap::new();
    for row in rows {
        // Beside an orchestra a player is one of it, unless the credit says
        // soloist or the work is a concerto that names nobody.
        if row.grouped && row.role != "soloist" && (titled || !concerto) { continue; }
        // One movement's obbligato is not what the work is for.
        if row.tracks * 2 < row.of { continue; }
        let Some(instrument) = titles::exactly(&row.detail) else { continue };
        recordings.entry(row.recording).or_default().push((instrument, row));
    }
    recordings.into_values().filter(|found| found.iter().map(|(instrument, _)| instrument).collect::<HashSet<_>>().len() <= GROUP).flatten().collect()
}

/// The instruments a work is for by its title, or by what a catalogue says.
fn stated(work: &Work) -> HashSet<usize> {
    let mut found: HashSet<usize> = titles::of_title(&work.title, &work.composers).into_iter().collect();
    if let Some(text) = work.instrumentation.as_deref().filter(|_| !titles::of_many(&work.title)) { found.extend(scored(text)); }
    found
}

fn by_work(players: &[Played]) -> HashMap<&str, Vec<&Played>> {
    let mut credits: HashMap<&str, Vec<&Played>> = HashMap::new();
    for row in players { credits.entry(&row.work).or_default().push(row); }
    credits
}

/// The credits of `players` that make a work theirs, by work, recording,
/// role and what they play.
pub(crate) fn featured<'a>(works: &[Work], players: &'a [Played]) -> HashSet<(&'a str, i64, &'a str, &'a str)> {
    let credits = by_work(players);
    works.iter().filter_map(|work| Some((work, credits.get(work.key.as_str())?)))
        .flat_map(|(work, rows)| credited(work, !stated(work).is_empty(), rows)).map(|(_, row)| (row.work.as_str(), row.recording, row.role.as_str(), row.detail.as_str())).collect()
}

/// The page of `works`: a section per instrument in name order, or `only`
/// that one and whole. A longer section shows the works with the most
/// recordings; those shown are by composer and title.
pub fn document(works: &[Work], players: &[Played], only: &str) -> Value {
    let credits = by_work(players);
    let mut sections: Vec<Vec<usize>> = vec![Vec::new(); titles::ids().len()];
    for (at, work) in works.iter().enumerate() {
        let mut found = stated(work);
        let titled = !found.is_empty();
        if let Some(rows) = credits.get(work.key.as_str()) { found.extend(credited(work, titled, rows).into_iter().map(|(instrument, _)| instrument)); }
        for instrument in found { sections[instrument].push(at); }
    }
    let ordered = |a: &usize, b: &usize| {
        let (a, b) = (&works[*a], &works[*b]);
        chilpa_collate::natural(&a.composers.join(", "), &b.composers.join(", ")).then_with(|| chilpa_collate::natural(&a.title, &b.title)).then_with(|| a.key.cmp(&b.key))
    };
    let mut page: Vec<(String, Value)> = sections.into_iter().zip(titles::ids()).filter(|(found, id)| !found.is_empty() && (only.is_empty() || only == **id)).map(|(mut found, id)| {
        let total = found.len();
        found.sort_by(|a, b| works[*b].recordings.cmp(&works[*a].recordings).then_with(|| ordered(a, b)));
        found.truncate(crate::shown(total.min(WHOLE), !only.is_empty(), CAP));
        found.sort_by(ordered);
        let rows: Vec<Value> = found.into_iter().map(|at| json!({"name": works[at].title, "work": works[at].key, "composers": works[at].composers})).collect();
        let name = label(id);
        (name.clone(), json!({"id": id, "name": name, "total": total, "works": rows}))
    }).collect();
    page.sort_by(|a, b| chilpa_collate::natural(&a.0, &b.0));
    json!({"sections": page.into_iter().map(|(_, section)| section).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(title: &str, composer: &str) -> Work { Work { key: title.to_lowercase(), title: title.into(), composers: vec![composer.into()], recordings: 1, ..Default::default() } }
    fn played(title: &str, recording: i64, role: &str, detail: &str) -> Played {
        Played { work: title.to_lowercase(), recording, role: role.into(), detail: detail.into(), tracks: 4, of: 4, grouped: false }
    }
    /// "Instrument: work | work", a line per section.
    fn read(page: &Value) -> Vec<String> {
        page["sections"].as_array().unwrap().iter().map(|section| format!("{}: {}", section["name"].as_str().unwrap(),
            section["works"].as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap()).collect::<Vec<_>>().join(" | "))).collect()
    }

    #[test]
    fn works_go_under_what_their_titles_name_and_the_rest_are_absent() {
        let works = [work("Sonata for Violin and Piano", "César Franck"), work("Cello Suite No. 10", "Max Reger"), work("Cello Suite No. 2", "Max Reger"), work("Das Rheingold", "Richard Wagner")];
        assert_eq!(read(&document(&works, &[], "")), ["Cello: Cello Suite No. 2 | Cello Suite No. 10", "Piano: Sonata for Violin and Piano", "Violin: Sonata for Violin and Piano"]);
    }

    #[test]
    fn a_player_credited_on_the_recording_says_what_the_title_does_not() {
        let works = [work("Goldberg Variations, BWV 988", "Johann Sebastian Bach")];
        let page = document(&works, &[played("Goldberg Variations, BWV 988", 1, "performer", "harpsichord"), played("Goldberg Variations, BWV 988", 2, "soloist", "piano")], "");
        assert_eq!(read(&page), ["Harpsichord: Goldberg Variations, BWV 988", "Piano: Goldberg Variations, BWV 988"]);
    }

    #[test]
    fn the_players_of_an_orchestra_do_not_make_a_work_theirs() {
        let beside = |title: &str, role: &str, detail: &str| read(&document(&[work(title, "Somebody")], &[Played { grouped: true, ..played(title, 1, role, detail) }], ""));
        assert_eq!(beside("Ein Heldenleben", "performer", "violin"), [""; 0]);
        assert_eq!(beside("Ein Heldenleben", "soloist", "violin"), ["Violin: Ein Heldenleben"]);
        assert_eq!(beside("Concierto de Aranjuez", "performer", "guitar"), ["Guitar: Concierto de Aranjuez"]);
        assert_eq!(beside("Piano Concerto No. 1", "performer", "violin"), ["Piano: Piano Concerto No. 1"]);
        assert_eq!(read(&document(&[work("Symphony No. 5", "Somebody")], &[played("Symphony No. 5", 1, "soloist", "horn")], "")), [""; 0]);
        let roster: Vec<Played> = ["flute", "oboe", "clarinet", "bassoon", "horn", "trumpet"].iter().map(|detail| played("Night Music", 1, "performer", detail)).collect();
        assert_eq!(read(&document(&[work("Night Music", "Somebody")], &roster, "")), [""; 0]);
        assert_eq!(read(&document(&[work("Night Music", "Somebody")], &roster[..5], "")).len(), 5, "a wind quintet is five players");
    }

    #[test]
    fn the_continuo_of_a_sung_work_does_not_make_it_the_organs() {
        for title in ["Messiah, HWV 56", "Magnificat in D major", "Stabat Mater"] {
            assert_eq!(read(&document(&[work(title, "Somebody")], &[played(title, 1, "soloist", "organ"), played(title, 2, "performer", "harpsichord")], "")), [""; 0], "{title}");
        }
    }

    #[test]
    fn one_movement_with_a_player_is_not_the_whole_work() {
        let title = "Night Music";
        assert_eq!(read(&document(&[work(title, "Somebody")], &[Played { tracks: 1, of: 4, ..played(title, 1, "performer", "horn") }], "")), [""; 0]);
        assert_eq!(read(&document(&[work(title, "Somebody")], &[Played { tracks: 2, of: 4, ..played(title, 1, "performer", "horn") }], "")).len(), 1);
    }

    #[test]
    fn the_scoring_of_a_catalogue_is_used_when_known() {
        let scored = |title: &str, text: &str| read(&document(&[Work { instrumentation: Some(text.into()), ..work(title, "Somebody") }], &[], "")).iter().map(|line| line.split(':').next().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(scored("Contrasts", "violin, clarinet and piano"), ["Clarinet", "Piano", "Violin"]);
        assert_eq!(scored("Tzigane", "violin, orchestra"), ["Violin"]);
        assert_eq!(scored("Night Music", "2 flutes, 2 oboes, 2 horns, strings"), [""; 0]);
        assert_eq!(scored("Symphony No. 1", "piano, orchestra"), [""; 0]);
    }

    #[test]
    fn a_long_section_shows_the_most_recorded_and_explore_all_of_them() {
        let works: Vec<Work> = (1..=CAP + 3).map(|n| Work { recordings: n, ..work(&format!("Piano Sonata No. {n}"), "Somebody") }).collect();
        let page = document(&works, &[], "");
        assert_eq!((page["sections"][0]["total"].as_u64(), read(&page)), (Some(CAP as u64 + 3), vec!["Piano: Piano Sonata No. 4 | Piano Sonata No. 5 | Piano Sonata No. 6 | Piano Sonata No. 7 | Piano Sonata No. 8 | Piano Sonata No. 9".to_string()]));
        assert_eq!(document(&works, &[], "piano")["sections"][0]["works"].as_array().unwrap().len(), CAP + 3);
        assert_eq!(read(&document(&works, &[], "violin")), [""; 0]);
    }
}
