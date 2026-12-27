//! The analyzer ends or becomes another version with several tracks inside.

use super::tests::*;
use super::*;
use crate::progress;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Condvar;

/// How one track inside `Stage` ends.
#[derive(Clone, Copy, Debug)]
enum End {
    /// Heard by this version, which it says or not.
    Heard(i64),
    Fails,
    Ends,
}

type Script = dyn Fn(&mut Inside) -> (i64, End) + Send + Sync;

/// An analyzer that holds the tracks inside until it is full or no more
/// come. Then `script` picks one and says how it ends.
struct Stage {
    concurrency: usize,
    says: bool,
    state: Mutex<Inside>,
    changed: Condvar,
    script: Box<Script>,
}

#[derive(Default)]
struct Inside {
    version: i64,
    /// In the order they came.
    waiting: Vec<i64>,
    /// The version each was handed to.
    handed: HashMap<i64, i64>,
    ended: HashMap<i64, End>,
    /// Every track that came, with how many there were then.
    seen: Vec<(i64, usize)>,
    turns: usize,
}

struct Shared(Arc<Stage>);

impl Analyzer for Shared {
    fn call(&self, method: &str, params: Value, _: Duration) -> Result<Value, Fault> {
        let stage = &self.0;
        match method {
            "analysis.status" => {
                let version = stage.state.lock().unwrap().version;
                Ok(json!({"enabled": true, "ready": true, "version": version, "concurrency": stage.concurrency}))
            }
            "analysis.begin" => {
                let track = params["sample_rate_hz"].as_i64().unwrap() - 8_000;
                let mut state = stage.state.lock().unwrap();
                let version = state.version;
                state.handed.insert(track, version);
                Ok(json!({"stream": track.to_string()}))
            }
            "analysis.finish" => {
                let track: i64 = params["stream"].as_str().unwrap().parse().unwrap();
                let mut state = stage.state.lock().unwrap();
                state.waiting.push(track);
                let beside = state.waiting.len();
                state.seen.push((track, beside));
                stage.changed.notify_all();
                let limit = Instant::now() + Duration::from_millis(60);
                loop {
                    if let Some(end) = state.ended.remove(&track) {
                        return match end {
                            End::Heard(version) => Ok(told(track, version, stage.says)),
                            End::Fails => Err(Fault::Said("the model failed".into())),
                            End::Ends => Err(Fault::Gone),
                        };
                    }
                    let full = state.waiting.len() == stage.concurrency;
                    if state.waiting.first() == Some(&track) && (full || Instant::now() >= limit) {
                        let (chosen, end) = (stage.script)(&mut state);
                        state.waiting.retain(|other| *other != chosen);
                        state.ended.insert(chosen, end);
                        state.turns += 1;
                        stage.changed.notify_all();
                        continue;
                    }
                    state = stage.changed.wait_timeout(state, Duration::from_millis(5)).unwrap().0;
                }
            }
            _ => Ok(json!({})),
        }
    }
}

/// The vector always carries the version, said or not.
fn told(track: i64, version: i64, says: bool) -> Value {
    let mut answer = features(track, Some(version));
    if !says {
        answer.as_object_mut().unwrap().remove("version");
    }
    answer
}

fn stage(concurrency: usize, says: bool, script: impl Fn(&mut Inside) -> (i64, End) + Send + Sync + 'static) -> Arc<Stage> {
    Arc::new(Stage { concurrency, says, state: Mutex::new(Inside { version: 1, ..Inside::default() }), changed: Condvar::new(), script: Box::new(script) })
}

fn faster(path: &Path, stage: &Arc<Stage>) -> Job {
    Job::start(path.to_path_buf(), Ask { pace: Pace::Faster, ..Ask::default() }, Shared(stage.clone()), sound)
}

fn heard_by(path: &Path, version: i64) -> Vec<i64> {
    numbers(path, &format!("SELECT track_id FROM sonic_results WHERE version = {version} ORDER BY 1"))
}

/// Finding 5: one falls, and the other comes back with another version.
#[test]
fn a_track_the_analyzer_ended_on_is_not_put_twice_in_line_by_a_new_version() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let stage = stage(2, true, |inside| {
        if inside.turns == 0 {
            return (inside.waiting[0], End::Ends);
        }
        inside.version = 2;
        (inside.waiting[0], End::Heard(2))
    });
    assert_eq!(ending(&faster(&path, &stage)), "done 5 0");
    assert_eq!(heard_by(&path, 2), [1, 2, 3, 4, 5]);
    assert!(numbers(&path, "SELECT track_id FROM sonic_failures WHERE version = 2").is_empty(), "the second never fell");
}

/// N7: three on their way when the version changes.
fn changes_with_three_on_their_way(says: bool) -> (tempfile::TempDir, PathBuf, String) {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 8);
    let stage = stage(4, says, |inside| {
        if inside.turns == 0 {
            inside.version = 2;
            return (*inside.waiting.last().unwrap(), End::Heard(2));
        }
        let track = inside.waiting[0];
        (track, End::Heard(inside.handed[&track]))
    });
    let said = ending(&faster(&path, &stage));
    (folder, path, said)
}

#[test]
fn a_new_version_hears_what_was_on_its_way_through_the_one_before() {
    let (_folder, path, said) = changes_with_three_on_their_way(true);
    assert!(said.starts_with("done"), "{said}");
    assert_eq!(heard_by(&path, 2), [1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(Library::open(&path).unwrap().sonic_shown().unwrap(), Some(Model::new(ANALYZER, 2)));
}

/// N8.
#[test]
fn a_result_that_does_not_say_its_version_is_kept_only_while_that_is_the_version() {
    let (_folder, path, said) = changes_with_three_on_their_way(false);
    assert!(said.starts_with("done"), "{said}");
    assert!(wrong(&path, true).is_empty(), "heard by the first and kept as the second's: {:?}", wrong(&path, true));
    assert_eq!(heard_by(&path, 2), [1, 2, 3, 4, 5, 6, 7, 8]);
}

/// N9: the two that may have ended it are heard alone, whatever comes back.
#[test]
fn the_suspects_stay_apart_through_a_new_version() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 8);
    // The two that fall come last in any new line.
    Library::open(&path).unwrap().connection().execute("INSERT INTO track_rollup (track_id, plays) VALUES (7, 9), (8, 8)", []).unwrap();
    let base = path.clone();
    let stage = stage(2, true, move |inside| {
        if inside.turns < 2 {
            return (inside.waiting[0], End::Ends);
        }
        if inside.turns == 2 {
            Library::open(&base).unwrap().connection().execute("DELETE FROM track_rollup", []).unwrap();
        }
        inside.version = 2;
        (inside.waiting[0], End::Heard(2))
    });
    assert!(ending(&faster(&path, &stage)).starts_with("done"));
    let seen = stage.state.lock().unwrap().seen.clone();
    let suspects: Vec<i64> = seen[..2].iter().map(|(track, _)| *track).collect();
    let again: Vec<usize> = (2..seen.len()).filter(|at| suspects.contains(&seen[*at].0)).collect();
    assert!(again.len() >= 2, "{seen:?}");
    for at in again {
        assert!(seen[at].1 == 1 && seen.get(at + 1).is_none_or(|next| next.1 == 1), "heard with company: {seen:?}");
    }
    assert_eq!(heard_by(&path, 2).len(), 8);
}

/// Rule 5: it ends, with a reason.
#[test]
fn an_analyzer_that_keeps_changing_its_version_ends_the_pass() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 6);
    let stage = stage(1, true, |inside| {
        // It would go on for ever: a test has to end.
        if inside.turns < 40 {
            inside.version = 3 - inside.version;
        }
        (inside.waiting[0], End::Heard(inside.version))
    });
    let reason = chilpa_i18n::t("The Mood plugin keeps changing its model. Analyze again later.");
    asked(&path, &Scope::default());
    assert_eq!(ending(&faster(&path, &stage)), format!("failed {reason}"));
    assert!(stage.state.lock().unwrap().turns <= 4);
    assert_eq!(progress(&Library::open(&path).unwrap(), false).unwrap().reason, reason);
}

/// Whatever happens to them, no track is lost and none is counted twice.
#[test]
fn no_order_of_ends_errors_and_new_versions_loses_a_track() {
    let mut bad = Vec::new();
    for seed in 1..=12u64 {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 14);
        let random = Mutex::new((seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), 0));
        let says = seed % 3 != 0;
        let stage = stage(1 + (seed % 4) as usize, says, move |inside| {
            let mut state = random.lock().unwrap();
            let mut below = |limit: u64| {
                state.0 ^= state.0 << 13;
                state.0 ^= state.0 >> 7;
                state.0 ^= state.0 << 17;
                state.0 % limit
            };
            let (changes, at, how) = (below(9) == 0, below(inside.waiting.len() as u64) as usize, below(16));
            if changes && state.1 < 2 {
                state.1 += 1;
                inside.version += 1;
            }
            let track = inside.waiting[at];
            (track, match how {
                0 => End::Ends,
                1 => End::Fails,
                _ => End::Heard(inside.handed[&track]),
            })
        });
        // Three failures in a row may stop it: then it is asked again. So it
        // is when the last answer of all left another version behind it.
        let mut said = String::new();
        let left = |version: i64| Library::open(&path).unwrap().sonic_pending(&Model::new(ANALYZER, version), &Scope::default()).unwrap();
        let pending = || left(stage.state.lock().unwrap().version).len();
        for _ in 0..8 {
            said = ending(&faster(&path, &stage));
            let version = numbers(&path, "SELECT version FROM analysis_runs ORDER BY id DESC LIMIT 1")[0];
            // One it failed on is heard again another time.
            let failed = numbers(&path, &format!("SELECT track_id FROM sonic_failures WHERE version = {version}"));
            let lost: Vec<i64> = left(version).into_iter().filter(|track| !failed.contains(track)).collect();
            if said.starts_with("done") && !lost.is_empty() {
                bad.push(format!("seed {seed}: {said}, and version {version} never heard {lost:?}"));
            }
            if said.contains("library") || pending() == 0 {
                break;
            }
        }
        let twice = numbers(&path, "SELECT count(*) FROM analysis_results GROUP BY run_id, track_id HAVING count(*) > 1");
        if pending() > 0 || !wrong(&path, true).is_empty() || !twice.is_empty() || said.contains("library") {
            bad.push(format!("seed {seed}: {said}, {} pending, wrong {:?}", pending(), wrong(&path, true)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
