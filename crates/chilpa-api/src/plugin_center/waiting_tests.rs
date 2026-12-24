//! A plugin that waits for a sign-in, asked again and again: the peer below
//! answers each call when the test says, in the order it says.
use super::*;
use std::{io::{BufRead as _, Write as _}, time::{Duration, Instant}};

struct Peer { calls: mpsc::Receiver<(u64, String)>, writer: std::io::PipeWriter }

impl Peer {
    fn call(&self, method: &str) -> u64 {
        let (id, called) = self.calls.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| panic!("{method} was not called"));
        assert_eq!(called, method);
        id
    }
    fn silent(&self) { assert!(self.calls.recv_timeout(Duration::from_millis(150)).is_err(), "nothing more is asked"); }
    fn answer(&mut self, id: u64, form: Value) { let _ = writeln!(self.writer, "{}", json!({"jsonrpc":"2.0","id":id,"result":form})); }
    fn fail(&mut self, id: u64) {
        writeln!(self.writer, "{}", json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"no answer from the account"}})).unwrap();
    }
}

struct Bench { center: PluginCenter, peers: Vec<Peer>, _root: tempfile::TempDir }

fn form(phase: &str, revision: u64) -> Value {
    json!({"revision":revision,"status":{"phase":phase},"wizard":{"waiting":phase != "ready","refresh_ms":5000},"values":{},
        "form":{"fields":[],"actions":[{"key":"cancel","label":"Cancel","fields":[]}]}})
}

/// Two plugins, the first one's settings open and waiting.
fn bench(phase: &str) -> Bench {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("plugins");
    let host = Plugins::new(root.clone()).unwrap();
    let peers = ["test.first", "test.second"].into_iter().map(|id| {
        let manifest = chilpa_plugin::Manifest::parse_for_runtime(
            &json!({"id":id,"name":"Fixture","version":"1.0.0","api_version":1,"kind":"source","runtime":"process"}).to_string(),
            chilpa_plugin::Runtime::Process).unwrap();
        let (client, (reader, writer)) = crate::natives::tests::channel();
        crate::natives::tests::started(&host.natives, manifest, &root, &client);
        let (sender, calls) = mpsc::channel();
        std::thread::spawn(move || for line in std::io::BufReader::new(reader).lines().map_while(Result::ok) {
            let Ok(call) = serde_json::from_str::<Value>(&line) else { continue };
            if let (Some(id), Some(method)) = (call["id"].as_u64(), call["method"].as_str()) { let _ = sender.send((id, method.to_string())); }
        });
        Peer { calls, writer }
    }).collect();
    let center = PluginCenter::start(Arc::new(Mutex::new(host)), root, crate::source_catalog::Catalog::new(), false);
    let mut bench = Bench { center, peers, _root: temporary };
    bench.center.command("settings", json!({"id":"test.first"}));
    let id = bench.peers[0].call("settings.open");
    bench.peers[0].answer(id, form(phase, 1));
    bench.until(|view| view["form"]["revision"] == 1 && view["working"] == false);
    bench
}

impl Bench {
    fn until(&self, ready: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let view = self.center.snapshot();
            if ready(&view) { return view; }
            assert!(Instant::now() < deadline, "never came: {view}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn revision(&self) -> u64 { self.center.view.snapshot_since(None).unwrap().0 }
    fn refresh(&self) { self.center.command("settings", json!({"id":"test.first","refresh":true})); }
    /// Time enough for an answer that must change nothing to have been read.
    fn settle(&self) -> Value { std::thread::sleep(Duration::from_millis(150)); self.center.snapshot() }
    fn reloads(&self) -> usize { self.center.refreshed.lock().unwrap().len() }
}

#[test]
fn an_equal_answer_publishes_nothing_from_the_question_to_the_end() {
    for phase in ["running", "waiting"] {
        let mut bench = bench(phase);
        let seen = bench.revision();
        for _ in 0..6 {
            bench.refresh();
            let id = bench.peers[0].call("settings.open");
            assert!(bench.center.view.snapshot_since(Some(seen)).is_none(), "asking shows nothing");
            bench.peers[0].answer(id, form(phase, 1));
            bench.settle();
            assert!(bench.center.view.snapshot_since(Some(seen)).is_none(), "nor does the same answer");
        }
    }
}

#[test]
fn a_plugin_is_asked_once_at_a_time() {
    let mut bench = bench("running");
    bench.refresh();
    let id = bench.peers[0].call("settings.open");
    bench.refresh();
    bench.refresh();
    bench.peers[0].silent();
    bench.peers[0].answer(id, form("running", 1));
    bench.settle();
    bench.refresh();
    bench.peers[0].call("settings.open");
}

#[test]
fn an_action_during_a_slow_question_is_served_and_outlives_its_answer() {
    for late_first in [true, false] {
        let mut bench = bench("running");
        bench.refresh();
        // Right behind it, with no time for the question to be sent.
        bench.center.command("submit", json!({"id":"test.first","submission":{"revision":1,"action":"cancel","values":{}}}));
        let mut calls = [bench.peers[0].calls.recv_timeout(Duration::from_secs(5)).unwrap(),
            bench.peers[0].calls.recv_timeout(Duration::from_secs(5)).expect("the action is not lost")];
        calls.sort_by_key(|(_, method)| method == "settings.submit");
        let ([question, action], late) = (calls.map(|(id, _)| id), form("running", 7));
        if late_first {
            bench.peers[0].answer(question, late);
            assert_ne!(bench.settle()["form"]["revision"], 7, "an answer from before the action");
            bench.peers[0].answer(action, form("pending", 2));
        } else {
            bench.peers[0].answer(action, form("pending", 2));
            bench.until(|view| view["form"]["revision"] == 2);
            bench.peers[0].answer(question, late);
        }
        assert_eq!(bench.settle()["form"]["revision"], 2);
    }
}

#[test]
fn an_answer_after_closing_changing_plugin_restarting_or_disabling_is_dropped() {
    for leave in ["settings_closed", "settings", "restart", "disable"] {
        let mut bench = bench("running");
        bench.refresh();
        let id = bench.peers[0].call("settings.open");
        bench.center.command(leave, json!({"id":if leave == "settings" { "test.second" } else { "test.first" }}));
        if leave == "settings" {
            let other = bench.peers[1].call("settings.open");
            bench.peers[1].answer(other, form("ready", 5));
            bench.until(|view| view["form"]["revision"] == 5);
        } else {
            bench.until(|view| view["settings_id"].is_null());
        }
        let before = bench.settle();
        assert_eq!(before["settings_id"].is_null(), leave != "settings", "{leave}");
        let reloads = bench.reloads();
        bench.peers[0].answer(id, form("ready", 9));
        let after = bench.settle();
        assert_eq!((after["form"].clone(), after["settings_id"].clone()), (before["form"].clone(), before["settings_id"].clone()), "{leave}");
        assert_eq!(bench.reloads(), reloads, "{leave}");
    }
}

#[test]
fn a_finished_wait_reloads_the_catalog_once() {
    let mut bench = bench("waiting");
    bench.refresh();
    let id = bench.peers[0].call("settings.open");
    bench.peers[0].answer(id, form("ready", 2));
    bench.until(|view| view["form"]["revision"] == 2);
    bench.refresh();
    bench.peers[0].silent();
    assert_eq!(*bench.center.refreshed.lock().unwrap(), ["test.first"]);
}

#[test]
fn a_failed_question_keeps_the_form_and_only_a_repeated_one_is_told() {
    let mut bench = bench("running");
    let seen = bench.revision();
    for told in [false, true] {
        bench.refresh();
        let id = bench.peers[0].call("settings.open");
        bench.peers[0].fail(id);
        let view = bench.settle();
        assert_eq!(view["form"]["revision"], 1);
        assert_eq!(view["error"].as_str().is_some_and(|error| !error.is_empty()), told, "{view}");
        assert_eq!(bench.center.view.snapshot_since(Some(seen)).is_some(), told);
    }
    bench.refresh();
    let id = bench.peers[0].call("settings.open");
    bench.peers[0].answer(id, form("running", 1));
    bench.until(|view| view["error"].is_null());
}

#[test]
fn the_last_of_two_actions_gives_the_page_and_the_first_still_counts() {
    for (last, submit_first) in [(0, true), (0, false), (1, true), (1, false)] {
        let mut bench = bench("running");
        bench.center.command("submit", json!({"id":"test.first","submission":{}}));
        let submit = bench.peers[0].call("settings.submit");
        bench.until(|view| view["busy"] == false);
        bench.center.command("settings", json!({"id":if last == 0 { "test.first" } else { "test.second" }}));
        let open = bench.peers[last].call("settings.open");
        for submitted in [submit_first, !submit_first] {
            let (peer, id, revision) = if submitted { (0, submit, 2) } else { (last, open, 3) };
            bench.peers[peer].answer(id, form("running", revision));
            bench.settle();
        }
        assert_eq!(bench.center.snapshot()["form"]["revision"], 3);
        assert_eq!(*bench.center.refreshed.lock().unwrap(), ["test.first"], "what was sent was taken");
    }
}

#[test]
fn a_refused_action_shows_why_beside_the_page_as_it_is_now() {
    let mut bench = bench("running");
    bench.center.command("submit", json!({"id":"test.first","submission":{}}));
    let id = bench.peers[0].call("settings.submit");
    bench.peers[0].fail(id);
    let id = bench.peers[0].call("settings.open");
    bench.peers[0].answer(id, form("running", 4));
    let view = bench.until(|view| view["form"]["revision"] == 4);
    assert_eq!((view["error"].as_str(), view["wait"]["every"].as_u64()), (Some("no answer from the account"), Some(5000)));
    assert_eq!(bench.reloads(), 0);
}

#[test]
fn a_worker_held_up_by_questions_still_takes_an_action() {
    let (center, received) = super::tests::quiet_center(false);
    for _ in 0..20 { center.command("settings", json!({"id":"test.first","refresh":true})); }
    center.command("submit", json!({"id":"test.first"}));
    assert_eq!(received.try_iter().map(|(action, _)| action).collect::<Vec<_>>(), ["settings_asked", "submit"]);
}
