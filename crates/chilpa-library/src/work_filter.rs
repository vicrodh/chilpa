//! What a list of works can be narrowed by: its composer's period and its
//! form, as [`crate::classical::facts`] reads them.
use crate::{classical::facts::work_facts, store::compositions::Composition};
use serde_json::{json, Value};

const PERIODS: &[&str] = &["medieval", "renaissance", "baroque", "classical", "romantic", "modern", "contemporary"];

/// A work of a list, with what it is narrowed by.
pub struct Listed {
    pub work: Composition,
    /// Whether one of its tracks has a genre of the classical family.
    pub classical: bool,
    period: (String, String),
    form: (String, String),
}

impl Listed {
    pub fn new(work: Composition, classical: bool) -> Self {
        let facts = work_facts(&work);
        let pair = |fact: Option<Value>| fact.map(|fact| {
            let text = |field: &str| fact[field].as_str().unwrap_or_default().to_string();
            (text("value"), text("label"))
        }).unwrap_or_default();
        Self { period: pair(facts.period), form: pair(facts.form), work, classical }
    }
}

/// The periods and forms chosen; none of one keeps all of it.
#[derive(Clone, Copy, Default)]
pub struct Chosen<'a> {
    pub periods: &'a [String],
    pub forms: &'a [String],
}

impl Chosen<'_> {
    fn period(&self, work: &Listed) -> bool { self.periods.is_empty() || self.periods.contains(&work.period.0) }
    fn form(&self, work: &Listed) -> bool { self.forms.is_empty() || self.forms.contains(&work.form.0) }
    pub fn keeps(&self, work: &Listed) -> bool { self.period(work) && self.form(work) }

    /// The choices there are, each with how many works it would show beside
    /// what the other one keeps. One already chosen stays listed at zero.
    pub fn choices(&self, works: &[Listed]) -> Value {
        let mut periods = counted(works.iter().filter(|work| self.form(work)).map(|work| &work.period), works.iter().map(|work| &work.period), self.periods);
        periods.sort_by_key(|(value, ..)| PERIODS.iter().position(|known| known == value));
        let mut forms = counted(works.iter().filter(|work| self.period(work)).map(|work| &work.form), works.iter().map(|work| &work.form), self.forms);
        forms.sort_by(|a, b| chilpa_collate::natural(&a.1, &b.1));
        let list = |choices: Vec<(String, String, usize)>| choices.into_iter().map(|(value, label, count)| json!({"value": value, "label": label, "count": count})).collect::<Vec<_>>();
        json!({"periods": list(periods), "forms": list(forms)})
    }
}

fn counted<'a>(shown: impl Iterator<Item = &'a (String, String)>, all: impl Iterator<Item = &'a (String, String)>, chosen: &[String]) -> Vec<(String, String, usize)> {
    let mut found: Vec<(String, String, usize)> = Vec::new();
    let mut add = |(value, label): &(String, String), count: usize| {
        if value.is_empty() { return; }
        match found.iter_mut().find(|held| held.0 == *value) {
            Some(held) => held.2 += count,
            None => found.push((value.clone(), label.clone(), count)),
        }
    };
    for fact in shown { add(fact, 1); }
    for fact in all.filter(|fact| chosen.contains(&fact.0)) { add(fact, 0); }
    found
}
