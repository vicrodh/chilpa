//! Composers, performers and works in an alphabet the listener reads.
//!
//! MusicBrainz keeps a person and a work under their own name, so what it
//! says of a record's composers and works can come in Cyrillic or in Han
//! while its sleeve says neither. It also keeps what they are called
//! elsewhere, which its relations leave out: that takes one search for the
//! people, and one for the works that were not read whole, only when some
//! name needs it.
//!
//! What a record credits on its sleeve is not touched, nor its titles.
//! Nothing is spelled out letter by letter: a name MusicBrainz has in no
//! other alphabet stays as it is.

use crate::beets::Candidate;
use crate::http::Net;
use crate::musicbrainz;
use crate::release::Release;
use crate::text::is_uuid;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// How many are asked for at once, which is what an address has room for.
const AT_ONCE: usize = 50;
/// How many a release may ask for: beyond it, they stay as they are.
const MOST: usize = 200;
/// How long the names may take, all the searches together.
const TIME: Duration = Duration::from_secs(30);
/// How often a search is made again when MusicBrainz is too busy, which it
/// is for searches more than for the rest.
const TRIES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Script {
    /// What the interface's own alphabet writes stays, the rest in Latin.
    #[default]
    Automatic,
    /// As MusicBrainz gives it.
    Original,
    Latin,
}

impl Script {
    pub fn from_name(name: &str) -> Self {
        match name {
            "original" => Self::Original,
            "latin" => Self::Latin,
            _ => Self::Automatic,
        }
    }
}

/// The alphabet that was chosen, and the language of the interface.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub script: Script,
    /// As the catalogs are named: "es", "zh_TW".
    pub language: String,
}

fn latin(letter: char) -> bool {
    matches!(u32::from(letter),
        0x00..=0x02FF | 0x1D00..=0x1DBF | 0x1E00..=0x1EFF | 0x2C60..=0x2C7F | 0xA720..=0xA7FF | 0xAB30..=0xAB6F
        | 0xFB00..=0xFB06 | 0xFF21..=0xFF5A
        // Numerals and signs made of letters: "Ⅱ", "№", "™".
        | 0x2070..=0x209C | 0x2100..=0x218F)
}

fn cyrillic(letter: char) -> bool {
    matches!(u32::from(letter), 0x0400..=0x052F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F)
}

fn kana(letter: char) -> bool {
    matches!(u32::from(letter), 0x3031..=0x3035 | 0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F)
}

fn han(letter: char) -> bool {
    matches!(u32::from(letter), 0x3005..=0x3007 | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

fn is_latin(name: &str) -> bool {
    name.chars().all(|letter| !letter.is_alphabetic() || latin(letter))
}

impl Wanted {
    /// The language without its region: "zh" of "zh_TW".
    fn tongue(&self) -> &str {
        self.language.split(['_', '-']).next().unwrap_or_default()
    }

    /// Whether a name can stay as it is.
    pub fn keeps(&self, name: &str) -> bool {
        let own = |letter: char| match self.tongue() {
            "ru" => cyrillic(letter),
            "ja" => kana(letter) || han(letter),
            "zh" => han(letter),
            _ => false,
        };
        match self.script {
            Script::Original => true,
            Script::Latin => is_latin(name),
            Script::Automatic => name.chars().all(|letter| !letter.is_alphabetic() || latin(letter) || own(letter)),
        }
    }

    /// What a found person or work is called in Latin: its main name in the
    /// interface's language, then in English, then the name it is filed
    /// under or, for a work, its main name in whatever language has one.
    fn called(&self, found: &Value) -> Option<String> {
        let main = |tongue: Option<&str>| {
            found["aliases"].as_array().into_iter().flatten().find_map(|alias| {
                let name = alias["name"].as_str()?.trim();
                let primary = alias["primary"].as_bool().unwrap_or_else(|| alias["primary"].is_string());
                let locale = alias["locale"].as_str()?.split(['_', '-']).next()?;
                (primary && !name.is_empty() && is_latin(name) && tongue.is_none_or(|tongue| tongue == locale)).then(|| name.to_string())
            })
        };
        main(Some(self.tongue())).or_else(|| main(Some("en"))).or_else(|| {
            let Some(filed) = found["sort-name"].as_str().map(str::trim) else { return main(None) };
            if filed.is_empty() || !is_latin(filed) {
                return None;
            }
            // "Ozawa, Seiji" is a person; "Orchestra, The" is asked nothing.
            Some(match (found["type"].as_str(), filed.split(", ").collect::<Vec<_>>().as_slice()) {
                (Some("Person"), [last, first]) => format!("{first} {last}"),
                _ => filed.to_string(),
            })
        })
    }
}

/// The ids of the people and the works a release names, by the name used.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    people: BTreeMap<String, String>,
    works: BTreeMap<String, String>,
    /// Works that came with what they are called elsewhere, by id.
    read: BTreeMap<String, Value>,
}

impl Heard {
    pub fn person(&mut self, name: &str, id: &str) {
        note(&mut self.people, name, id);
    }

    pub fn work(&mut self, title: &str, id: &str) {
        note(&mut self.works, title, id);
    }

    /// A work read whole, with its aliases: nobody has to be asked for it.
    pub(crate) fn work_called(&mut self, title: &str, work: &Value) {
        let Some(id) = work["id"].as_str() else { return };
        self.work(title, id);
        if work["aliases"].is_array() {
            self.read.insert(id.trim().to_lowercase(), serde_json::json!({ "aliases": work["aliases"] }));
        }
    }

    /// The people of a recording's or a work's relations.
    pub(crate) fn relations(&mut self, of: &Value) {
        for relation in of["relations"].as_array().into_iter().flatten() {
            let artist = &relation["artist"];
            let credited = relation["target-credit"].as_str().filter(|name| !name.trim().is_empty());
            if let (Some(name), Some(id)) = (credited.or_else(|| artist["name"].as_str()), artist["id"].as_str()) {
                self.person(name, id);
            }
        }
    }

    /// Asks for what `wanted` does not keep. What cannot be found out, for
    /// whatever reason, is not in the answer.
    fn ask(&self, net: &Net, wanted: &Wanted, stopped: &dyn Fn() -> bool) -> Spelled {
        let until = Instant::now() + TIME;
        let search = |names: &BTreeMap<String, String>, entity: &str, field: &str, list: &str| {
            let missing: Vec<(&String, &String)> = names.iter().filter(|(name, _)| !wanted.keeps(name)).take(MOST).collect();
            let ids: Vec<&String> = missing.iter().map(|(_, id)| *id).filter(|id| !self.read.contains_key(*id)).collect::<BTreeSet<_>>().into_iter().collect();
            let mut called: BTreeMap<String, String> =
                missing.iter().filter_map(|(_, id)| Some(((*id).clone(), wanted.called(self.read.get(*id)?)?))).collect();
            for some in ids.chunks(AT_ONCE) {
                let query = some.iter().map(|id| format!("{field}:{id}")).collect::<Vec<_>>().join("%20OR%20");
                let url = format!("{}/{entity}?query={query}&fmt=json&limit={AT_ONCE}", musicbrainz::API);
                let answer = (0..TRIES).find_map(|_| musicbrainz::get_within(net, &url, Some(until), stopped).ok());
                let Some(answer) = answer else { break };
                for found in answer[list].as_array().into_iter().flatten() {
                    if let (Some(id), Some(name)) = (found["id"].as_str(), wanted.called(found)) {
                        called.insert(id.to_lowercase(), name);
                    }
                }
            }
            missing.into_iter().filter_map(|(name, id)| Some((name.clone(), called.get(id)?.clone()))).collect()
        };
        Spelled { people: search(&self.people, "artist", "arid", "artists"), works: search(&self.works, "work", "wid", "works") }
    }
}

fn note(names: &mut BTreeMap<String, String>, name: &str, id: &str) {
    let (name, id) = (name.trim(), id.trim().to_lowercase());
    if !name.is_empty() && is_uuid(&id) {
        names.entry(name.to_string()).or_insert(id);
    }
}

/// What each name is written as, for the ones that change.
#[derive(Default)]
struct Spelled {
    people: BTreeMap<String, String>,
    works: BTreeMap<String, String>,
}

impl Spelled {
    fn person(&self, name: &mut String) {
        if let Some(latin) = self.people.get(name.trim()) {
            *name = latin.clone();
            return;
        }
        // A performer comes with what they play: "Name (violin)".
        let Some(at) = name.rfind(" (") else { return };
        if let Some(latin) = self.people.get(name[..at].trim()) {
            *name = format!("{latin}{}", &name[at..]);
        }
    }

    fn work(&self, title: &mut String) {
        if let Some(latin) = self.works.get(title.trim()) {
            *title = latin.clone();
        }
    }
}

/// Writes the people and the works of a release as `wanted` asks. The ids
/// and everything else stay, and so does a name nothing was found for.
pub fn spell(net: &Net, release: &mut Release, heard: &Heard, wanted: &Wanted, stopped: &dyn Fn() -> bool) {
    let spelled = heard.ask(net, wanted, stopped);
    release.album_composers.iter_mut().for_each(|name| spelled.person(name));
    for track in &mut release.tracks {
        let roles = [&mut track.composers, &mut track.lyricists, &mut track.arrangers, &mut track.conductors,
            &mut track.orchestras, &mut track.ensembles, &mut track.choirs, &mut track.performers];
        roles.into_iter().flatten().for_each(|name| spelled.person(name));
        [&mut track.work, &mut track.section, &mut track.movement].into_iter().for_each(|title| spelled.work(title));
    }
}

/// The same for what beets matched, its candidates all together.
pub fn spell_candidates(net: &Net, candidates: &mut [Candidate], wanted: &Wanted, stopped: &dyn Fn() -> bool) {
    let mut heard = Heard::default();
    for mapping in candidates.iter().flat_map(|candidate| &candidate.mappings) {
        heard.work(&mapping.work, &mapping.work_id);
        mapping.composers.iter().zip(&mapping.composer_ids).for_each(|(name, id)| heard.person(name, id));
    }
    let spelled = heard.ask(net, wanted, stopped);
    for mapping in candidates.iter_mut().flat_map(|candidate| &mut candidate.mappings) {
        spelled.work(&mut mapping.work);
        mapping.composers.iter_mut().for_each(|name| spelled.person(name));
    }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
