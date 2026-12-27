//! Who stopped a pass, whatever comes after.

use super::tests::*;
use super::*;
use chilpa_library::store::sonic::VECTOR_LENGTH;

/// m1.
#[test]
fn a_pass_stopped_by_the_listener_and_then_by_chilpa_was_stopped_by_the_listener() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 9);
    let (analyzer, waiting, go) = gated(3);
    let job = start(&path, analyzer);
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    job.cancel();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        go.send(()).unwrap();
    });
    drop(job);
    assert_eq!(last_run(&path).2, "cancelled");
}
/// Has somebody else take the library when it is first asked how it is.
struct Takes(Fake, PathBuf, Mutex<Option<Sender<Taken>>>);

impl Analyzer for Takes {
    fn call(&self, method: &str, params: serde_json::Value, timeout: Duration) -> Result<serde_json::Value, Fault> {
        if let Some(give) = self.2.lock().unwrap().take() {
            give.send(Taken::of(&self.1)).unwrap();
        }
        self.0.call(method, params, timeout)
    }
}

/// Nothing is wrong with a library that is only taken.
#[test]
fn a_pass_stopped_before_it_could_write_that_it_began_was_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    asked(&path, &Scope::default());
    for resume in [false, true] {
        let (give, taken) = channel();
        let analyzer = Takes(fake(|_, _| Answer::Hears), path.clone(), Mutex::new(Some(give)));
        let job = Job::start(path.clone(), Ask { resume, ..Ask::default() }, analyzer, sound);
        let taken = taken.recv_timeout(Duration::from_secs(20)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        job.cancel();
        assert_eq!(ending(&job), "cancelled");
        drop(taken);
    }
    assert_eq!(numbers(&path, "SELECT count(*) FROM analysis_runs"), [0]);
}

/// The library is taken when the moods are worked out, and free by the time
/// the pass has left.
#[test]
fn the_moods_a_stopped_pass_could_not_write_are_worked_out_as_it_ends() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 10);
    let library = Library::open(&path).unwrap();
    library.wait_at_most(WAIT).unwrap();
    let (model, scope) = (Model::new(ANALYZER, 1), Scope::default());
    for id in 1..=10 {
        assert!(library.hear_now(id, &model, [0.1, id as f32 / 100.0, 0.1, 0.1, 0.1, 0.1], &[0.5; VECTOR_LENGTH]).unwrap());
    }
    let (sender, _events) = channel();
    let pass = Pass {
        db_path: path.clone(), ask: Ask::default(), scope: scope.clone().into(), analyzer: Box::new(fake(|_, _| Answer::Hears)), excerpt: Box::new(sound),
        patience: RETURN, sender, halt: Arc::new(Halt::new()), run_id: Arc::default(),
    };
    let mut going = Going {
        run: library.begin_analysis_run(ANALYZER, 1, None, 0).unwrap(), library: &library, scope: &scope, model: model.clone(), line: Line::new(Vec::new()),
        tally: Tally::default(), turns: 0, refused: None, done: 0, total: 0, analyzed: 0, failed: 0, away: 0, strikes: 0, struck: String::new(),
        rounds: Rounds { heard: 0, ended: Instant::now(), took: Duration::ZERO, stale: true },
    };
    let taken = Taken::of(&path);
    pass.halt.raise(By::Listener);
    pass.round(&mut going);
    assert_eq!(library.sonic_shelf().unwrap(), None);
    drop(taken);
    assert!(matches!(pass.end(going, Some(Stop::Cancelled)), Progress::Cancelled));
    assert_eq!(library.sonic_shelf().unwrap(), Some(model));
}
