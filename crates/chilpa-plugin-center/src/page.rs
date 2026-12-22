//! The settings page that is open, and asking its plugin again while it
//! waits for a sign-in without showing it.
use serde_json::{json, Value};
use std::{collections::HashSet, time::{Duration, Instant}};

/// How long a sign-in is waited for. Work a plugin only reports by its phase
/// has no such limit.
const LONGEST: Duration = Duration::from_secs(600);

/// The page and its turn. Whatever the user does with it starts another
/// turn, and an answer changes the page only in its own. It writes `form`,
/// `settings_id`, `settings_loading_id`, `wait` (how often the window asks,
/// and whether the wait is over) and `settled` (how many waits have ended).
#[derive(Default)]
pub struct Page { turn: u64, asked: HashSet<String>, until: Option<Instant>, failures: u32, told: String, settled: u64 }

/// How a page is waited for, or null when it is not.
fn wait_of(form: &Value) -> Value {
    let (waiting, phase) = (&form["wizard"]["waiting"], form["status"]["phase"].as_str().unwrap_or(""));
    match form["wizard"]["refresh_ms"].as_f64().filter(|ms| *ms > 0.0) {
        Some(ms) if *waiting == true => json!({"every":ms.clamp(1000.0, 5000.0) as u64,"over":false}),
        _ if matches!(phase, "pending" | "running" | "waiting") && *waiting != false => json!({"every":5000,"over":false}),
        _ => Value::Null,
    }
}

impl Page {
    /// Starts a turn: `id` is being read, or with none the page is gone.
    /// `keep` leaves its form in view meanwhile.
    pub fn turn(&mut self, state: &mut Value, id: Option<&str>, keep: bool) -> u64 {
        self.turn += 1;
        self.until = None;
        self.forgive(state);
        if !keep { state["form"] = Value::Null; }
        state["wait"] = wait_of(&state["form"]);
        state["settings_id"] = id.into();
        state["settings_loading_id"] = id.into();
        self.turn
    }

    /// Whether an answer is of this turn.
    pub fn counts(&self, turn: u64) -> bool { turn == self.turn }

    /// Shows an answer of this turn. Whether it ends a sign-in, so that the
    /// catalog is read again.
    pub fn show(&mut self, state: &mut Value, form: Value) -> bool {
        // Opening a page that is ready already ends nothing the window saw.
        let seen = !state["form"].is_null();
        let completed = state["form"]["status"]["phase"] != "ready" && form["status"]["phase"] == "ready";
        let front = state["form"]["wizard"]["waiting"] == true && form["wizard"]["waiting"] != true;
        if seen && (completed || front) {
            self.settled += 1;
            state["settled"] = json!({"number":self.settled,"front":front});
        }
        state["wait"] = wait_of(&form);
        if state["wait"].is_null() { self.until = None; }
        state["form"] = form;
        completed
    }

    /// The turn to ask a waiting plugin in; none while it owes an answer,
    /// while the user's own is on its way, or once the wait is over.
    pub fn ask(&mut self, state: &mut Value, id: &str, now: Instant) -> Option<u64> {
        if state["settings_id"] != id || !state["settings_loading_id"].is_null() || state["wait"].is_null() || state["wait"]["over"] == true { return None; }
        if state["form"]["wizard"]["waiting"] == true && now >= *self.until.get_or_insert(now + LONGEST) {
            state["wait"]["over"] = true.into();
            return None;
        }
        self.asked.insert(id.into()).then_some(self.turn)
    }

    /// Takes the answer to `ask`, as `show` does. One failure is kept quiet;
    /// the next is told beside the form, until an answer comes.
    pub fn answered(&mut self, state: &mut Value, id: &str, turn: u64, answer: Result<Value, String>) -> bool {
        self.asked.remove(id);
        if !self.counts(turn) { return false; }
        match answer {
            Ok(form) => { self.forgive(state); self.show(state, form) }
            Err(error) => {
                self.failures += 1;
                if self.failures > 1 { state["error"] = error.as_str().into(); self.told = error; }
                false
            }
        }
    }

    fn forgive(&mut self, state: &mut Value) {
        if !self.told.is_empty() && state["error"] == self.told.as_str() { state["error"] = Value::Null; }
        self.told.clear();
        self.failures = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(phase: &str) -> Value { json!({"status":{"phase":phase},"wizard":{"waiting":phase != "ready","refresh_ms":5000}}) }

    /// A page of `id`, read and waiting.
    fn opened(page: &mut Page, state: &mut Value, id: &str) {
        page.turn(state, Some(id), false);
        state["settings_loading_id"] = Value::Null;
        page.show(state, form("waiting"));
    }

    #[test]
    fn a_wait_goes_by_the_plugins_pace_or_by_its_phase() {
        for (phase, waiting, pace, every) in [
            ("ready", None, None, None), ("failed", None, None, None), ("expired", Some(true), None, None),
            ("pending", Some(false), None, None), ("waiting", Some(false), Some(2000), None),
            ("pending", Some(true), None, Some(5000)), ("pending", None, None, Some(5000)), ("running", Some(true), None, Some(5000)),
            ("waiting", Some(true), None, Some(5000)), ("waiting", Some(true), Some(2000), Some(2000)),
            ("anything", Some(true), Some(1), Some(1000)), ("running", Some(true), Some(60000), Some(5000)),
        ] {
            let mut form = json!({"status":{"phase":phase},"wizard":{}});
            if let Some(waiting) = waiting { form["wizard"]["waiting"] = waiting.into(); }
            if let Some(pace) = pace { form["wizard"]["refresh_ms"] = pace.into(); }
            assert_eq!(wait_of(&form)["every"].as_u64(), every, "{form}");
        }
    }

    #[test]
    fn ten_minutes_end_a_wait_and_every_turn_brings_a_new_one() {
        let (mut page, mut state, start) = (Page::default(), json!({}), Instant::now());
        opened(&mut page, &mut state, "a");
        let turn = page.ask(&mut state, "a", start).unwrap();
        page.answered(&mut state, "a", turn, Ok(form("waiting")));
        let late = start + LONGEST;
        for next in ["the same page again", "another plugin", "a window over the page"] {
            let id = state["settings_id"].as_str().unwrap().to_string();
            assert!(page.ask(&mut state, &id, late).is_none());
            assert_eq!(state["wait"]["over"], true, "before {next}");
            match next {
                "the same page again" => opened(&mut page, &mut state, "a"),
                "another plugin" => opened(&mut page, &mut state, "b"),
                _ => {
                    page.turn(&mut state, Some("b"), true);
                    assert!(!state["form"].is_null());
                    state["settings_loading_id"] = Value::Null;
                    page.show(&mut state, form("waiting"));
                }
            }
            assert_eq!(state["wait"]["over"], false, "{next}");
            let id = state["settings_id"].as_str().unwrap().to_string();
            let turn = page.ask(&mut state, &id, start).expect(next);
            page.answered(&mut state, &id, turn, Ok(form("waiting")));
        }
    }

    #[test]
    fn a_plugin_is_asked_once_at_a_time_and_only_for_the_page_in_view() {
        let (mut page, mut state, now) = (Page::default(), json!({}), Instant::now());
        opened(&mut page, &mut state, "a");
        assert!(page.ask(&mut state, "b", now).is_none());
        let turn = page.ask(&mut state, "a", now).unwrap();
        assert!(page.ask(&mut state, "a", now).is_none());
        page.turn(&mut state, Some("a"), true);
        assert!(!page.answered(&mut state, "a", turn, Ok(form("ready"))), "of the turn before");
        assert_eq!(state["form"], form("waiting"));
        assert!(page.ask(&mut state, "a", now).is_none(), "the user's own is on its way");
        state["settings_loading_id"] = Value::Null;
        assert!(page.ask(&mut state, "a", now).is_some());
    }

    #[test]
    fn a_failure_is_told_when_it_repeats_in_one_turn() {
        let (mut page, mut state, now) = (Page::default(), json!({"error":""}), Instant::now());
        let fail = |page: &mut Page, state: &mut Value| {
            let turn = page.ask(state, "a", now).unwrap();
            page.answered(state, "a", turn, Err("away".into()));
        };
        opened(&mut page, &mut state, "a");
        fail(&mut page, &mut state);
        opened(&mut page, &mut state, "a");
        fail(&mut page, &mut state);
        assert_eq!(state["error"], "", "one in each turn");
        fail(&mut page, &mut state);
        assert_eq!((&state["error"], &state["form"]), (&json!("away"), &form("waiting")));
        state["error"] = "another".into();
        let turn = page.ask(&mut state, "a", now).unwrap();
        page.answered(&mut state, "a", turn, Ok(form("waiting")));
        assert_eq!(state["error"], "another", "only what it told is taken back");
    }

    #[test]
    fn work_that_is_no_sign_in_is_asked_about_for_as_long_as_it_runs() {
        let (mut page, mut state, start) = (Page::default(), json!({}), Instant::now());
        opened(&mut page, &mut state, "a");
        let working = json!({"status":{"phase":"running"},"progress":{"done":1,"total":9}});
        page.show(&mut state, working.clone());
        for hours in 0..3 {
            let turn = page.ask(&mut state, "a", start + LONGEST * 6 * hours).expect("no limit");
            page.answered(&mut state, "a", turn, Ok(working.clone()));
        }
        assert_eq!(state["wait"]["over"], false);
    }

    #[test]
    fn opening_a_page_that_is_ready_ends_no_wait() {
        let (mut page, mut state) = (Page::default(), json!({}));
        page.turn(&mut state, Some("a"), false);
        assert!(page.show(&mut state, form("ready")), "its catalog is read, as always");
        assert!(state["settled"].is_null());
    }

    #[test]
    fn the_end_of_a_wait_is_counted_once() {
        let (mut page, mut state, now) = (Page::default(), json!({}), Instant::now());
        opened(&mut page, &mut state, "a");
        assert!(state["settled"].is_null());
        for completed in [true, false] {
            page.turn(&mut state, Some("a"), true);
            state["settings_loading_id"] = Value::Null;
            assert_eq!(page.show(&mut state, form("ready")), completed);
            assert_eq!(state["settled"], json!({"number":1,"front":true}));
        }
        assert!(page.ask(&mut state, "a", now).is_none());
    }
}
