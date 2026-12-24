//! What a composition is, read without the network: its form from the
//! printed title and its composer's period and years from a bundled table.
//! Each fact names where it came from, so values from external catalogues
//! (dates, instrumentation, a form stated by a catalogue) can join under the
//! same fields with their own source. The table is parsed once, on the first
//! composer or composition page, and holds under 512 entries.
pub use super::{composer_credited_as, composer_key, person_composer};
#[cfg(test)]
use super::composer;
#[cfg(test)]
use super::composers as table;
use serde_json::{json, Value};
use std::collections::HashSet;

fn key(name: &str) -> String { composer_key(name) }

pub fn period_label(period: &str) -> String {
    match period {
        "medieval" => chilpa_i18n::t("Medieval"),
        "renaissance" => chilpa_i18n::t("Renaissance"),
        "baroque" => chilpa_i18n::t("Baroque"),
        "classical" => chilpa_i18n::t("Classical period"),
        "romantic" => chilpa_i18n::t("Romantic"),
        "modern" => chilpa_i18n::t("Modern"),
        "contemporary" => chilpa_i18n::t("Contemporary"),
        _ => String::new(),
    }
}

pub use crate::work_titles::form_of;

pub fn form_label(form: &str) -> String {
    let text = match form {
        "tone_poem" => chilpa_i18n::mark("Tone poem"), "song_cycle" => chilpa_i18n::mark("Song cycle"), "prelude_fugue" => chilpa_i18n::mark("Prelude and fugue"), "symphony" => chilpa_i18n::mark("Symphony"),
        "concerto" => chilpa_i18n::mark("Concerto"), "sonata" => chilpa_i18n::mark("Sonata"), "quartet" => chilpa_i18n::mark("Quartet"), "quintet" => chilpa_i18n::mark("Quintet"), "trio" => chilpa_i18n::mark("Trio"), "duet" => chilpa_i18n::mark("Duet"),
        "suite" => chilpa_i18n::mark("Suite"), "partita" => chilpa_i18n::mark("Partita"), "prelude" => chilpa_i18n::mark("Prelude"), "fugue" => chilpa_i18n::mark("Fugue"), "toccata" => chilpa_i18n::mark("Toccata"),
        "fantasia" => chilpa_i18n::mark("Fantasia"), "cantata" => chilpa_i18n::mark("Cantata"), "oratorio" => chilpa_i18n::mark("Oratorio"), "mass" => chilpa_i18n::mark("Mass"), "requiem" => chilpa_i18n::mark("Requiem"),
        "passion" => chilpa_i18n::mark("Passion"), "motet" => chilpa_i18n::mark("Motet"), "opera" => chilpa_i18n::mark("Opera"), "operetta" => chilpa_i18n::mark("Operetta"), "aria" => chilpa_i18n::mark("Aria"), "song" => chilpa_i18n::mark("Song"),
        "madrigal" => chilpa_i18n::mark("Madrigal"), "chorale" => chilpa_i18n::mark("Chorale"), "overture" => chilpa_i18n::mark("Overture"), "variations" => chilpa_i18n::mark("Variations"), "etude" => chilpa_i18n::mark("Étude"),
        "nocturne" => chilpa_i18n::mark("Nocturne"), "waltz" => chilpa_i18n::mark("Waltz"), "mazurka" => chilpa_i18n::mark("Mazurka"), "polonaise" => chilpa_i18n::mark("Polonaise"), "ballade" => chilpa_i18n::mark("Ballade"),
        "impromptu" => chilpa_i18n::mark("Impromptu"), "scherzo" => chilpa_i18n::mark("Scherzo"), "rondo" => chilpa_i18n::mark("Rondo"), "minuet" => chilpa_i18n::mark("Minuet"), "march" => chilpa_i18n::mark("March"),
        "serenade" => chilpa_i18n::mark("Serenade"), "divertimento" => chilpa_i18n::mark("Divertimento"), "rhapsody" => chilpa_i18n::mark("Rhapsody"), "ballet" => chilpa_i18n::mark("Ballet"), "canon" => chilpa_i18n::mark("Canon"),
        "gigue" => chilpa_i18n::mark("Gigue"), "chaconne" => chilpa_i18n::mark("Chaconne"), "passacaglia" => chilpa_i18n::mark("Passacaglia"), "invention" => chilpa_i18n::mark("Invention"),
        "intermezzo" => chilpa_i18n::mark("Intermezzo"), "capriccio" => chilpa_i18n::mark("Capriccio"),
        _ => return String::new(),
    };
    chilpa_i18n::t(text)
}

/// One fact and where it came from: "title" (the printed work title) or
/// "composers" (the bundled composer table).
fn fact(value: &str, label: String, source: &str) -> Value {
    json!({"value": value, "label": label, "source": source})
}

/// The facts of a composition, for the table and its detail.
pub struct Facts {
    pub form: Option<Value>,
    pub period: Option<Value>,
    pub date: Option<Value>,
    pub instrumentation: Option<Value>,
}

pub fn facts(title: &str, composers: &[String]) -> Facts {
    let form = form_of(title).map(|form| fact(form, form_label(form), "title"));
    let period = composers.iter().find_map(|name| person_composer(name)).map(|known| fact(known.period, period_label(known.period), "composers"));
    Facts { form, period, date: None, instrumentation: None }
}

/// The facts of a work of the library: what it stores, and what its title and
/// composers say.
pub fn work_facts(work: &crate::store::compositions::Composition) -> Facts {
    let mut facts = facts(&work.title, &work.composers);
    if let Some(year) = work.composed_year {
        let label = year.to_string();
        facts.date = Some(json!({"value": label, "label": label, "source": "work"}));
    }
    if let Some(inst) = work.instrumentation.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        facts.instrumentation = Some(json!({"value": inst, "label": inst, "source": "work"}));
    }
    if facts.form.is_none() {
        if let Some(wt) = work.work_type.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            // "Prelude and Fugue" is the form a title names the same way.
            let named = wt.to_lowercase().replace([' ', '-'], "_");
            let normalized = if form_label(&named).is_empty() { form_of(wt).map_or(named, str::to_string) } else { named };
            let label = form_label(&normalized);
            let display = if label.is_empty() { wt.to_string() } else { label };
            facts.form = Some(json!({"value": normalized, "label": display, "source": "work"}));
        }
    }
    facts
}

/// Which composers and works are classical: a composer the library credits
/// on a record of the Classical family, or on a source item of it, and a
/// work with a track of a classical genre (the Classical switch). A name the
/// table knows, even written as the table writes it, is not enough. Reading
/// a source item's work from its title also takes a work by such a composer
/// as classical ([`Classical::work`]). Names are people as the library shows
/// them: "R. Williams" is not Vaughan Williams here.
#[derive(Default)]
pub struct Classical {
    genres: HashSet<String>,
    composers: HashSet<String>,
}

impl Classical {
    pub fn new(genres: &[String], composers: impl IntoIterator<Item = String>) -> Self {
        Self { genres: genres.iter().map(|genre| genre.to_lowercase()).collect(), composers: composers.into_iter().map(|name| key(&name)).collect() }
    }
    pub fn genre(&self, names: &[String]) -> bool { names.iter().any(|name| self.genres.contains(&name.to_lowercase())) }
    pub fn add_composers(&mut self, names: &[String]) { self.composers.extend(names.iter().map(|name| key(name))); }
    pub fn composer(&self, name: &str) -> bool { self.composers.contains(&key(name)) }
    pub fn work(&self, composers: &[String], genre: bool) -> bool { genre || composers.iter().any(|name| self.composer(name)) }
}

#[cfg(test)]
mod tests;
