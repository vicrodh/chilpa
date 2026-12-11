//! What one page knows of its collection copy, built from the facade's
//! replies. No Qt here: `copy_model.rs` copies it to its properties.
use crate::collection_cache::CollectionCache;
use serde_json::{Value, json};
use std::collections::HashMap;

/// `rows` windows waiting at once, as many as the broker keeps per page.
const WINDOWS: usize = 4;
/// Rows per `rows` request; windows start at multiples of it.
pub(crate) const ROWS: usize = 100;
/// Error codes of the facade that are not messages.
const REPLACED: &str = "replaced";
const STALE: &str = "stale";

#[derive(Default)]
pub(crate) struct CopyState {
    pub count: i32,
    pub loaded: i32,
    pub complete: bool,
    pub limited: bool,
    pub updating: bool,
    /// The action as `Catalog::collection_action` gives it; empty means `{}`.
    action: String,
    pub column_result: String,
    /// The held action's lease, and the one pinned for a preview.
    pub lease: u64,
    pub preview: u64,
    /// The rows `entry` gives changed since `take_rows_changed`.
    rows_changed: bool,
    /// Rows read for the current count; `older` holds those of the count
    /// before it, with the same filters, shown until each is read again.
    pages: CollectionCache,
    older: CollectionCache,
    /// The copy position and `ref` of each stored row, by window.
    refs: HashMap<usize, Vec<(usize, String)>>,
    /// Bumped with each count; a `rows` answer asked under another is dropped.
    data: u64,
    window: (usize, usize),
    select: Option<u64>,
    /// Waiting `rows` requests: id, first row, and the `data` they were asked under.
    rows: Vec<(u64, usize, u64)>,
    /// The waiting column request and its echo (`field`, `search`, `cursor`).
    column: Option<(u64, Value)>,
    action_request: Option<u64>,
    walking: bool,
    /// The filters changed: the rows and count shown stay until the count
    /// asked for the new ones answers, with its first window.
    filters_pending: bool,
    walk_error: String,
    read_error: String,
}

impl CopyState {
    pub fn reset(&mut self) {
        *self = Self::default();
        self.rows_changed = true;
    }

    /// True while a request is unanswered or a walk this page asked for runs.
    pub fn busy(&self) -> bool {
        self.walking || self.select.is_some() || !self.rows.is_empty() || self.column.is_some() || self.action_request.is_some()
    }

    /// A walk's error first, then a read's.
    pub fn error(&self) -> &str {
        if self.walk_error.is_empty() { &self.read_error } else { &self.walk_error }
    }

    pub fn action(&self) -> &str {
        if self.action.is_empty() { "{}" } else { &self.action }
    }

    pub fn clear_action(&mut self) {
        self.lease = 0;
        self.action.clear();
    }

    /// The `ref` of the row read at copy `position`, to tell the facade which
    /// item an action means.
    pub fn reference(&self, position: usize) -> Option<String> {
        self.refs.values().flatten().find(|(at, _)| *at == position).map(|(_, reference)| reference.clone())
    }

    /// The rows read may hold moved items: each window is read again, and
    /// its rows stay on screen until then. Rows past a smaller count go.
    fn read_again(&mut self, count: usize) {
        for (first, rows) in self.pages.drain() {
            self.older.insert(first, rows, self.window);
        }
        self.older.truncate(count);
        self.prune();
        self.data += 1;
        self.rows_changed = true;
    }

    /// Stores a window of rows with their positions' refs. Rows asked under
    /// an older count only fill a window that shows nothing.
    fn store(&mut self, first: usize, rows: Vec<Value>, current: bool) {
        if !current && self.older.get(first).is_some() {
            return;
        }
        let refs = rows
            .iter()
            .filter_map(|row| Some((row["position"].as_u64()? as usize, row["ref"].as_str()?.to_string())))
            .collect();
        let rows = rows.into_iter().map(|row| row.to_string()).collect();
        if current {
            self.pages.insert(first, rows, self.window);
        } else {
            self.older.insert(first, rows, self.window);
        }
        self.refs.insert(first, refs);
        self.prune();
        self.rows_changed = true;
    }

    /// Refs live only as long as a window of rows that holds them.
    fn prune(&mut self) {
        let (pages, older) = (&self.pages, &self.older);
        self.refs.retain(|first, _| pages.get(*first).is_some() || older.get(*first).is_some());
    }

    #[cfg(test)]
    pub fn references(&self) -> usize {
        self.refs.values().map(Vec::len).sum()
    }

    pub fn take_rows_changed(&mut self) -> bool {
        std::mem::take(&mut self.rows_changed)
    }

    pub fn entry(&self, index: usize) -> &str {
        if index >= self.count.max(0) as usize {
            return "{}";
        }
        self.pages.get(index).or_else(|| self.older.get(index)).unwrap_or("{}")
    }

    /// A count for new filters is on its way.
    pub fn filters_pending(&self) -> bool {
        self.filters_pending
    }

    /// The first visible row: a count asks for its window with it.
    pub fn window_first(&self) -> usize {
        self.window.0
    }

    pub fn seek(&mut self, first: usize, last: usize) {
        self.window = (first, last.max(first).min(first.saturating_add(8 * ROWS - 1)));
    }

    /// New filters: nothing read so far applies to them, but it stays on
    /// screen until their count and first window arrive together; rows
    /// still on their way for the old filters are dropped.
    pub fn filters_changed(&mut self) {
        // The list goes to the top for a new set: its first window is read there.
        self.window = (0, self.window.1 - self.window.0);
        self.rows.clear();
        self.data += 1;
        self.read_error.clear();
        self.filters_pending = true;
    }

    /// Drops every row read: they belong to other filters.
    fn forget_rows(&mut self) {
        self.pages.clear();
        self.older.clear();
        self.refs.clear();
        self.data += 1;
        self.rows_changed = true;
    }

    pub fn asked_select(&mut self, request: u64) {
        self.select = Some(request);
    }

    pub fn asked_column(&mut self, request: u64, field: &str, search: &str, cursor: &str) {
        self.column = Some((request, json!({"field":field,"search":search,"cursor":cursor})));
        self.column_result.clear();
    }

    pub fn close_column(&mut self) {
        self.column = None;
        self.column_result.clear();
    }

    pub fn asked_action(&mut self, request: u64) {
        self.clear_action();
        self.action_request = Some(request);
    }

    pub fn action_waiting(&self) -> bool {
        self.action_request.is_some()
    }

    /// A walk was asked for (`true`) or left.
    pub fn filling(&mut self, on: bool) {
        self.walking = on;
        if on {
            self.walk_error.clear();
        }
    }

    /// The walk's state as the facade sees it now. `true` when the walk just
    /// ended: a last count is due, since the copy's recount may come after
    /// polling stops.
    pub fn walking(&mut self, now: bool) -> bool {
        // A walk the facade started again clears the last one's error.
        if now && !self.walking {
            self.walk_error.clear();
        }
        let ended = self.walking && !now;
        self.walking = now;
        ended
    }

    /// The first window to read: one the visible rows lack and not already
    /// asked for. `None` while the count for these filters is unknown.
    pub fn next_rows(&self) -> Option<usize> {
        let count = self.count.max(0) as usize;
        let (first, last) = self.window;
        if self.select.is_some() || self.rows.len() >= WINDOWS || first >= count {
            return None;
        }
        let last = last.min(count - 1);
        let mut start = first / ROWS * ROWS;
        while start <= last {
            let span = (start.max(first), (start + ROWS - 1).min(last));
            let asked = self.rows.iter().any(|(_, at, _)| *at == start);
            if !asked && self.pages.first_missing(span.0, span.1).is_some() {
                return Some(start);
            }
            start += ROWS;
        }
        None
    }

    pub fn asked_rows(&mut self, request: u64, first: usize) {
        self.rows.push((request, first, self.data));
    }

    /// Takes one reply of the facade. Replies for a route other than
    /// `route`, or for a request no longer awaited, change nothing.
    pub fn apply(&mut self, mut reply: Value, route: &str) {
        let request = reply["request"].as_u64().unwrap_or(0);
        match reply["kind"].as_str().unwrap_or_default() {
            "progress" if reply["route"] == route => {
                let number = |key: &str| reply[key].as_u64().unwrap_or(0).min(i32::MAX as u64) as i32;
                self.loaded = number("loaded");
                self.complete = reply["complete"] == true;
                self.limited = reply["limited"] == true;
                self.updating = reply["updating"] == true;
                if let Some(error) = reply["error"].as_str().filter(|error| !error.is_empty()) {
                    self.walk_error = error.to_string();
                }
            }
            "select" if request == 0 || self.select == Some(request) => {
                // Unasked counts wait while the asked one for new filters is due.
                if request == 0 && self.filters_pending {
                    return;
                }
                if request != 0 {
                    self.select = None;
                    self.read_error.clear();
                }
                self.count = reply["count"].as_u64().unwrap_or(0).min(i32::MAX as u64) as i32;
                if std::mem::take(&mut self.filters_pending) {
                    self.forget_rows();
                } else {
                    self.read_again(self.count as usize);
                }
                if let (Some(first), Some(rows)) = (reply["first"].as_u64(), reply.get_mut("rows").and_then(Value::as_array_mut)) {
                    let rows = std::mem::take(rows);
                    if !rows.is_empty() {
                        self.store(first as usize, rows, true);
                    }
                }
            }
            "rows" => {
                let Some(at) = self.rows.iter().position(|(id, _, _)| *id == request) else { return };
                let (_, first, data) = self.rows.remove(at);
                let rows = reply.get_mut("rows").and_then(Value::as_array_mut).map(std::mem::take).unwrap_or_default();
                self.store(first, rows, data == self.data);
                self.read_error.clear();
            }
            "column" if self.column.as_ref().is_some_and(|(id, _)| *id == request) => {
                // The echo is what was asked: the facade cuts a long search.
                let (_, echo) = self.column.take().expect("a waiting column");
                for key in ["field", "search", "cursor"] {
                    reply[key] = echo[key].clone();
                }
                self.column_result = reply.to_string();
            }
            "action" | "play" if self.action_request == Some(request) => {
                self.action_request = None;
                let action = reply.get_mut("action").map(Value::take).filter(Value::is_object).unwrap_or_else(|| json!({}));
                self.lease = action["lease"].as_u64().unwrap_or(0);
                self.action = action.to_string();
            }
            "error" if request != 0 => self.failed(request, reply["message"].as_str().unwrap_or_default()),
            _ => {}
        }
    }

    /// An error for `request`. "replaced" only ends the wait: a newer
    /// request of the same kind answers in its place.
    fn failed(&mut self, request: u64, message: &str) {
        let replaced = message == REPLACED;
        if self.select == Some(request) {
            self.select = None;
            if !replaced {
                self.read_error = message.to_string();
                // The old filters' rows must not pass for the new ones'.
                if std::mem::take(&mut self.filters_pending) {
                    self.count = 0;
                    self.forget_rows();
                }
            }
        } else if let Some(at) = self.rows.iter().position(|(id, _, _)| *id == request) {
            self.rows.remove(at);
            if !replaced {
                self.read_error = message.to_string();
            }
        } else if self.column.as_ref().is_some_and(|(id, _)| *id == request) {
            let (_, mut echo) = self.column.take().expect("a waiting column");
            if !replaced {
                echo["items"] = json!([]);
                echo["next"] = json!("");
                echo["more"] = json!(false);
                echo["error"] = json!(message);
                self.column_result = echo.to_string();
            }
        } else if self.action_request == Some(request) {
            self.action_request = None;
            self.action = match message {
                REPLACED => "{}".into(),
                STALE => json!({"stale":true}).to_string(),
                _ => json!({"error":message,"failed":true}).to_string(),
            };
            if message == STALE {
                self.read_again(self.count.max(0) as usize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTE: &str = "fixture native:base";

    fn counted(count: u64) -> CopyState {
        let mut state = CopyState::default();
        state.asked_select(1);
        state.apply(json!({"request":1,"kind":"select","count":count,"revision":1}), ROUTE);
        state
    }

    fn rows(first: usize, titles: &[&str]) -> Vec<Value> {
        titles.iter().enumerate().map(|(at, title)| json!({"title":title,"rowToken":format!("copy:{}", first + at)})).collect()
    }

    #[test]
    fn a_replaced_request_ends_the_wait_without_an_error() {
        let mut state = counted(10);
        state.asked_select(2);
        state.asked_column(3, "artist", "", "");
        state.asked_action(4);
        for request in [2, 3, 4] {
            state.apply(json!({"request":request,"kind":"error","message":"replaced"}), ROUTE);
        }
        assert!(!state.busy(), "nothing is awaited after the replies");
        assert_eq!(state.error(), "");
        assert_eq!(state.column_result, "", "a replaced column leaves the newer answer to come");
        assert_eq!(state.action(), "{}");
        assert_eq!(state.count, 10);
    }

    #[test]
    fn a_stale_list_play_asks_for_the_page_play() {
        let mut state = counted(10);
        state.asked_action(5);
        state.apply(json!({"request":5,"kind":"error","message":"stale"}), ROUTE);
        assert_eq!(state.action(), r#"{"stale":true}"#);
        assert!(!state.busy());
        assert_eq!(state.error(), "", "stale is not shown");
    }

    #[test]
    fn a_failed_action_fails_and_a_failed_read_shows_until_a_read_works() {
        let mut state = counted(10);
        state.asked_action(2);
        state.apply(json!({"request":2,"kind":"error","message":"The selected item is no longer available."}), ROUTE);
        let action: Value = serde_json::from_str(state.action()).unwrap();
        assert_eq!(action["failed"], true);
        assert_eq!(action["error"], "The selected item is no longer available.");
        assert_eq!(state.error(), "", "an action's error goes with the action");
        state.asked_select(3);
        state.apply(json!({"request":3,"kind":"error","message":"The collection copy could not be read."}), ROUTE);
        assert_eq!(state.error(), "The collection copy could not be read.");
        assert!(!state.busy(), "an error ends the wait");
        state.asked_select(4);
        state.apply(json!({"request":4,"kind":"select","count":3,"revision":2}), ROUTE);
        assert_eq!(state.error(), "");
    }

    #[test]
    fn a_play_or_action_answer_holds_its_lease() {
        let mut state = counted(10);
        state.asked_action(2);
        state.apply(json!({"request":2,"kind":"play","action":{"lease":9,"key":"fixture _collection-action:9","kind":"track","trackRow":1,"listed":true}}), ROUTE);
        assert_eq!(state.lease, 9);
        let action: Value = serde_json::from_str(state.action()).unwrap();
        assert_eq!((action["trackRow"].clone(), action["listed"].clone()), (json!(1), json!(true)));
        assert!(!state.busy());
    }

    #[test]
    fn replies_nobody_waits_for_change_nothing() {
        let mut state = counted(10);
        state.apply(json!({"request":7,"kind":"select","count":99,"revision":5}), ROUTE);
        state.apply(json!({"request":8,"kind":"column","items":[]}), ROUTE);
        state.apply(json!({"request":9,"kind":"action","action":{"lease":3}}), ROUTE);
        state.apply(json!({"request":0,"kind":"progress","route":"other native:x","loaded":5,"complete":true}), ROUTE);
        assert_eq!((state.count, state.column_result.as_str(), state.lease, state.loaded), (10, "", 0, 0));
    }

    #[test]
    fn the_visible_rows_are_asked_in_windows_of_a_hundred_four_at_a_time() {
        let mut state = counted(1000);
        state.seek(150, 950);
        let mut asked = Vec::new();
        while let Some(first) = state.next_rows() {
            state.asked_rows(asked.len() as u64 + 10, first);
            asked.push(first);
        }
        assert_eq!(asked, [100, 200, 300, 400]);
        assert!(state.busy());
        state.apply(json!({"request":10,"kind":"rows","first":100,"rows":rows(100, &["a"; 100])}), ROUTE);
        assert_eq!(state.next_rows(), Some(500));
        assert!(state.entry(120).contains("copy:120"));
        assert_eq!(state.entry(1000), "{}", "past the count there is no row");
    }

    #[test]
    fn no_rows_are_asked_until_the_filters_are_counted() {
        let mut state = counted(50);
        state.seek(0, 20);
        state.filters_changed();
        state.asked_select(2);
        assert_eq!(state.next_rows(), None);
        state.apply(json!({"request":2,"kind":"select","count":5,"revision":2}), ROUTE);
        assert_eq!(state.next_rows(), Some(0));
    }

    #[test]
    fn rows_of_the_last_count_show_until_read_again_and_late_rows_are_dropped() {
        let mut state = counted(3);
        state.seek(0, 10);
        state.asked_rows(2, 0);
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":rows(0, &["old", "old", "old"])}), ROUTE);
        assert!(state.take_rows_changed());
        state.asked_rows(3, 0);
        // The walk stored more rows: the copy counts again.
        state.apply(json!({"request":0,"kind":"select","count":5,"revision":2}), ROUTE);
        assert!(state.entry(1).contains("old"), "the rows read before stay until replaced");
        assert_eq!(state.entry(4), "{}");
        state.apply(json!({"request":3,"kind":"rows","first":0,"rows":rows(0, &["late"])}), ROUTE);
        assert!(!state.entry(0).contains("late"), "rows asked under the last count are not kept");
        assert_eq!(state.next_rows(), Some(0));
        state.filters_changed();
        assert!(state.entry(1).contains("old"), "other filters keep the old rows until their count comes");
    }

    #[test]
    fn a_walk_keeps_the_page_busy_and_asks_a_last_count_when_it_ends() {
        let mut state = counted(0);
        state.filling(true);
        assert!(state.busy());
        assert!(!state.walking(true));
        state.apply(json!({"request":0,"kind":"progress","route":ROUTE,"loaded":40,"complete":false,"limited":false,"updating":false,"error":""}), ROUTE);
        assert_eq!(state.loaded, 40);
        assert!(state.walking(false), "the walk ended");
        assert!(!state.busy());
        assert!(!state.walking(false), "it ends once");
        state.filling(true);
        state.filling(false);
        assert!(!state.busy(), "leaving the walk stops waiting for it");
    }

    #[test]
    fn a_walk_error_stays_until_the_next_walk() {
        let mut state = counted(0);
        state.filling(true);
        state.apply(json!({"request":0,"kind":"progress","route":ROUTE,"loaded":0,"complete":false,"error":"The collection could not be read."}), ROUTE);
        state.asked_select(2);
        state.apply(json!({"request":2,"kind":"select","count":0,"revision":2}), ROUTE);
        state.apply(json!({"request":0,"kind":"progress","route":ROUTE,"loaded":0,"complete":false,"error":""}), ROUTE);
        assert_eq!(state.error(), "The collection could not be read.");
        state.filling(true);
        assert_eq!(state.error(), "");
    }

    #[test]
    fn a_failed_column_answers_in_the_column_shape() {
        let mut state = counted(4);
        state.asked_column(2, "artist", "be", "100");
        assert!(state.busy());
        state.apply(json!({"request":2,"kind":"error","message":"The collection copy could not be read."}), ROUTE);
        let result: Value = serde_json::from_str(&state.column_result).unwrap();
        assert_eq!(result, json!({"field":"artist","search":"be","cursor":"100","items":[],"next":"","more":false,"error":"The collection copy could not be read."}));
        assert!(!state.busy());
    }

    #[test]
    fn a_reset_forgets_everything() {
        let mut state = counted(4);
        state.asked_action(2);
        state.filling(true);
        state.reset();
        assert!(!state.busy());
        assert_eq!((state.count, state.lease, state.action()), (0, 0, "{}"));
        assert!(state.take_rows_changed());
    }

    #[test]
    fn an_action_publishes_the_catalog_response_with_the_item_kind() {
        let mut state = counted(10);
        state.asked_action(2);
        let response = json!({"lease":9,"key":"fixture _collection-action:9","kind":"album","ref":"album:3","trackRow":-1,
            "cardId":4,"navigationKey":"fixture native:album:3","title":"Four","artist":"C","available":true});
        state.apply(json!({"request":2,"kind":"action","action":response.clone()}), ROUTE);
        assert_eq!(serde_json::from_str::<Value>(state.action()).unwrap(), response, "exactly what the window model publishes");
        assert_eq!(state.lease, 9);
    }

    #[test]
    fn the_action_starts_as_an_empty_object() {
        assert_eq!(CopyState::default().action(), "{}");
    }

    #[test]
    fn a_stale_action_reads_the_rows_again() {
        let mut state = counted(3);
        state.seek(0, 2);
        state.asked_rows(2, 0);
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":rows(0, &["a", "b", "c"])}), ROUTE);
        assert_eq!(state.next_rows(), None);
        state.asked_action(3);
        state.apply(json!({"request":3,"kind":"error","message":"stale"}), ROUTE);
        assert_eq!(state.action(), r#"{"stale":true}"#);
        assert_eq!(state.next_rows(), Some(0), "the rows that held the moved token are read again");
        assert!(state.entry(1).contains("copy:1"), "and shown until then");
    }

    #[test]
    fn the_same_count_with_other_rows_reads_them_again() {
        let mut state = counted(3);
        state.seek(0, 2);
        state.asked_rows(2, 0);
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":rows(0, &["old", "old", "old"])}), ROUTE);
        state.apply(json!({"request":0,"kind":"select","count":3,"revision":5}), ROUTE);
        assert_eq!(state.next_rows(), Some(0));
        state.asked_rows(3, 0);
        state.apply(json!({"request":3,"kind":"rows","first":0,"rows":rows(0, &["new", "new", "new"])}), ROUTE);
        assert!(state.entry(2).contains("new"));
    }

    #[test]
    fn a_column_answer_echoes_what_was_asked() {
        let mut state = counted(3);
        let search = "x".repeat(300);
        state.asked_column(2, "artist", &search, "");
        let cut: String = search.chars().take(256).collect();
        state.apply(json!({"request":2,"kind":"column","field":"artist","search":cut,"cursor":"","items":[],"next":"","more":false,"error":""}), ROUTE);
        let result: Value = serde_json::from_str(&state.column_result).unwrap();
        assert_eq!(result["search"], search.as_str());
        assert_eq!((result["field"].as_str(), result["cursor"].as_str()), (Some("artist"), Some("")));
    }

    #[test]
    fn a_row_reference_comes_from_the_rows_read() {
        let mut state = counted(3);
        state.seek(0, 2);
        state.asked_rows(2, 0);
        let read: Vec<Value> = (0..3).map(|at| json!({"ref":format!("track:{}", at + 5),"position":at + 5})).collect();
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":read}), ROUTE);
        assert_eq!(state.reference(6).as_deref(), Some("track:6"));
        assert_eq!(state.reference(1), None);
    }

    fn shown(state: &CopyState, last: usize) -> Vec<String> {
        (0..=last).map(|at| serde_json::from_str::<Value>(state.entry(at)).unwrap()["title"].as_str().unwrap_or("").to_string()).collect()
    }

    #[test]
    fn two_counts_in_a_row_keep_every_row_on_screen() {
        let mut state = counted(3);
        state.seek(0, 2);
        state.asked_rows(2, 0);
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":rows(0, &["a", "b", "c"])}), ROUTE);
        state.asked_rows(3, 0);
        state.apply(json!({"request":0,"kind":"select","count":3,"revision":2}), ROUTE);
        state.apply(json!({"request":0,"kind":"select","count":3,"revision":3}), ROUTE);
        assert_eq!(shown(&state, 2), ["a", "b", "c"], "no row goes blank between two counts");
        // Rows asked before the last count do not replace the rows shown;
        // the window is asked again.
        state.apply(json!({"request":3,"kind":"rows","first":0,"rows":rows(0, &["d"])}), ROUTE);
        assert_eq!(shown(&state, 2), ["a", "b", "c"]);
        assert_eq!(state.next_rows(), Some(0));
        state.asked_rows(4, 0);
        state.apply(json!({"request":0,"kind":"select","count":3,"revision":4}), ROUTE);
        assert_eq!(shown(&state, 2), ["a", "b", "c"]);
    }

    #[test]
    fn rows_of_the_latest_count_replace_the_old_ones() {
        let mut state = counted(3);
        state.seek(0, 2);
        state.asked_rows(2, 0);
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":rows(0, &["a", "b", "c"])}), ROUTE);
        state.apply(json!({"request":0,"kind":"select","count":3,"revision":2}), ROUTE);
        state.asked_rows(3, 0);
        state.apply(json!({"request":3,"kind":"rows","first":0,"rows":rows(0, &["x", "y", "z"])}), ROUTE);
        assert_eq!(shown(&state, 2), ["x", "y", "z"]);
        assert_eq!(state.next_rows(), None, "nothing is asked again");
    }

    #[test]
    fn a_count_that_shrinks_drops_the_tail() {
        let mut state = counted(3);
        state.seek(0, 2);
        state.asked_rows(2, 0);
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":rows(0, &["a", "b", "c"])}), ROUTE);
        state.apply(json!({"request":0,"kind":"select","count":1,"revision":2}), ROUTE);
        assert_eq!(state.entry(1), "{}");
        state.apply(json!({"request":0,"kind":"select","count":3,"revision":3}), ROUTE);
        assert_eq!(shown(&state, 2), ["a", "", ""], "rows past a smaller count do not come back");
    }

    #[test]
    fn a_reference_is_found_without_reading_the_rows_again() {
        let mut state = counted(200);
        state.seek(0, 199);
        for (request, first) in [(2, 0), (3, 100)] {
            state.asked_rows(request, first);
            let read: Vec<Value> = (first..first + 100).map(|at| json!({"ref":format!("track:{at}"),"position":at * 2})).collect();
            state.apply(json!({"request":request,"kind":"rows","first":first,"rows":read}), ROUTE);
        }
        assert_eq!(state.reference(398).as_deref(), Some("track:199"));
        assert_eq!(state.reference(399), None);
        assert_eq!(state.references(), 200, "one ref per row read, kept with it");
    }

    #[test]
    fn new_filters_keep_the_rows_and_count_until_their_first_window_comes() {
        let mut state = counted(3);
        state.seek(0, 2);
        state.asked_rows(2, 0);
        state.asked_rows(3, 100);
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":rows(0, &["a", "b", "c"])}), ROUTE);
        assert!(state.take_rows_changed());
        state.filters_changed();
        state.asked_select(4);
        assert!(!state.take_rows_changed(), "nothing on screen changes while the new count is asked");
        assert_eq!((state.count, shown(&state, 2)), (3, vec!["a".to_string(), "b".into(), "c".into()]));
        state.apply(json!({"request":3,"kind":"rows","first":100,"rows":rows(100, &["late"])}), ROUTE);
        state.apply(json!({"request":0,"kind":"select","count":9,"revision":3}), ROUTE);
        assert_eq!(state.count, 3, "a count nobody asked for waits for the answer");
        assert!(!state.take_rows_changed());
        state.apply(json!({"request":4,"kind":"select","count":2,"revision":4,"first":0,"rows":rows(0, &["x", "y"])}), ROUTE);
        assert_eq!(state.count, 2);
        assert_eq!(shown(&state, 1), ["x", "y"]);
        assert_eq!(state.entry(2), "{}");
        assert!(state.take_rows_changed(), "count and rows change together, once");
        assert_eq!(state.next_rows(), None, "the first window came with the count");
        assert!(!state.busy());
    }

    #[test]
    fn new_filters_whose_count_fails_show_nothing_of_the_old_ones() {
        let mut state = counted(3);
        state.seek(0, 2);
        state.asked_rows(2, 0);
        state.apply(json!({"request":2,"kind":"rows","first":0,"rows":rows(0, &["a", "b", "c"])}), ROUTE);
        state.filters_changed();
        state.asked_select(3);
        state.apply(json!({"request":3,"kind":"error","message":"The collection copy could not be read."}), ROUTE);
        assert_eq!((state.count, state.entry(0)), (0, "{}"));
        assert_eq!(state.error(), "The collection copy could not be read.");
    }

    #[test]
    fn a_count_with_its_first_window_keeps_the_other_windows_until_read_again() {
        let mut state = counted(200);
        state.seek(0, 199);
        for (request, first) in [(2, 0), (3, 100)] {
            state.asked_rows(request, first);
            state.apply(json!({"request":request,"kind":"rows","first":first,"rows":rows(first, &["old"; 100])}), ROUTE);
        }
        state.asked_select(4);
        state.apply(json!({"request":4,"kind":"select","count":200,"revision":2,"first":0,"rows":rows(0, &["new"; 100])}), ROUTE);
        assert!(state.entry(0).contains("new"));
        assert!(state.entry(150).contains("old"), "the other window stays until read again");
        assert_eq!(state.next_rows(), Some(100));
        assert_eq!(state.window_first(), 0);
    }

    #[test]
    fn new_filters_ask_their_first_window_from_the_top() {
        let mut state = counted(300);
        state.seek(150, 180);
        state.asked_rows(2, 100);
        state.apply(json!({"request":2,"kind":"rows","first":100,"rows":rows(100, &["old"; 100])}), ROUTE);
        state.filters_changed();
        assert_eq!(state.window_first(), 0, "a new filter set is read from the top, where the list goes");
        assert!(state.filters_pending());
        state.asked_select(3);
        state.apply(json!({"request":3,"kind":"select","count":150,"revision":3,"first":0,"rows":rows(0, &["new"; 100])}), ROUTE);
        assert!(!state.filters_pending());
        assert!(state.entry(0).contains("new"));
        assert_eq!(state.next_rows(), None, "the rows at the top came with the count");
    }

    #[test]
    fn far_down_the_old_rows_answer_until_the_new_count_arrives() {
        let mut state = counted(1200);
        state.seek(433, 462);
        state.asked_rows(2, 400);
        state.apply(json!({"request":2,"kind":"rows","first":400,"rows":rows(400, &["old"; 100])}), ROUTE);
        state.filters_changed();
        // The list still reads where it is: it seeks the same rows again.
        state.seek(433, 462);
        assert_eq!(state.next_rows(), None, "the old rows are there: nothing is read again");
        assert_eq!(state.count, 1200, "the old count stays");
        assert!((433..=462).all(|at| state.entry(at).contains("old")), "the old rows stay where the list is");
        state.asked_select(3);
        state.apply(json!({"request":3,"kind":"select","count":30,"revision":3,"first":0,"rows":rows(0, &["new"; 30])}), ROUTE);
        assert!(!state.filters_pending());
        assert_eq!(state.count, 30);
        assert!((0..30).all(|at| state.entry(at).contains("new")), "the new set's top rows answer at once");
        assert_eq!(state.entry(433), "{}", "nothing of the old set is kept");
    }
}
