use super::*;
use std::collections::HashSet;
use crate::{moods, progress, State};
use base64::Engine as _;
use chilpa_library::store::sonic::VECTOR_LENGTH;
use rusqlite::params;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::mpsc::RecvTimeoutError;

/// How the analyzer answers for one track.
#[derive(Clone, Copy)]
pub(crate) enum Answer {
    Hears,
    Fails,
    /// It ends, and is not there for that many calls.
    Ends(usize),
    /// It is turned off.
    TurnsOff,
    /// It answers, and from then on is this version.
    HearsAndBecomes(i64),
    Panics,
}

/// Answers as a plugin does. `finish` decides how each track goes, by its id
/// and by its place from 0 among those that got that far.
pub(crate) struct Fake {
    finish: Box<dyn Fn(i64, usize) -> Answer + Send + Sync>,
    pub(crate) version: AtomicI64,
    /// The version it comes back with after it ends.
    next: Option<i64>,
    /// Whether an answer says which version heard it.
    says: bool,
    pub(crate) concurrency: usize,
    asked: AtomicUsize,
    pub(crate) away: Mutex<usize>,
    off: AtomicBool,
    pub(crate) order: Arc<Mutex<Vec<i64>>>,
    /// Tracks on their way through it now, and the most there were.
    inside: Arc<(AtomicUsize, AtomicUsize)>,
}

pub(crate) fn fake(finish: impl Fn(i64, usize) -> Answer + Send + Sync + 'static) -> Fake {
    Fake {
        finish: Box::new(finish), version: AtomicI64::new(1), next: None, says: true, concurrency: 1, asked: AtomicUsize::new(0),
        away: Mutex::new(0), off: AtomicBool::new(false), order: Arc::default(), inside: Arc::default(),
    }
}

impl Analyzer for Fake {
    fn call(&self, method: &str, params: Value, _: Duration) -> Result<Value, Fault> {
        if self.off.load(Ordering::SeqCst) {
            return Err(Fault::Off);
        }
        {
            let mut away = self.away.lock().unwrap();
            if *away > 0 {
                *away -= 1;
                return Err(Fault::Gone);
            }
        }
        let version = self.version.load(Ordering::SeqCst);
        match method {
            "analysis.status" => Ok(json!({"enabled": true, "ready": true, "version": version, "concurrency": self.concurrency})),
            // The rate of the excerpt says which track it is.
            "analysis.begin" => {
                let now = self.inside.0.fetch_add(1, Ordering::SeqCst) + 1;
                self.inside.1.fetch_max(now, Ordering::SeqCst);
                Ok(json!({"stream": (params["sample_rate_hz"].as_i64().unwrap() - 8_000).to_string()}))
            }
            "analysis.append" => {
                let pcm = base64::engine::general_purpose::STANDARD.decode(params["pcm_i16_le"].as_str().unwrap()).unwrap();
                assert_eq!(pcm.len(), 1_600);
                Ok(json!({}))
            }
            "analysis.finish" => {
                let track: i64 = params["stream"].as_str().unwrap().parse().unwrap();
                self.order.lock().unwrap().push(track);
                let answer = (self.finish)(track, self.asked.fetch_add(1, Ordering::SeqCst));
                self.inside.0.fetch_sub(1, Ordering::SeqCst);
                match answer {
                    Answer::Hears => Ok(features(track, self.says.then_some(version))),
                    Answer::HearsAndBecomes(next) => {
                        self.version.store(next, Ordering::SeqCst);
                        Ok(features(track, self.says.then_some(version)))
                    }
                    Answer::Fails => Err(Fault::Said("the model failed".into())),
                    Answer::Ends(calls) => {
                        *self.away.lock().unwrap() = calls;
                        self.next.into_iter().for_each(|next| self.version.store(next, Ordering::SeqCst));
                        Err(Fault::Gone)
                    }
                    Answer::TurnsOff => {
                        self.off.store(true, Ordering::SeqCst);
                        Err(Fault::Off)
                    }
                    Answer::Panics => panic!("a broken helper"),
                }
            }
            _ => Ok(json!({})),
        }
    }
}

/// What it hears in a track: the score grows with the id, and the vector's
/// second number is the version.
pub(crate) fn features(track: i64, version: Option<i64>) -> Value {
    let level = track as f64 / 1_000.0;
    let mut vector = vec![0.0; VECTOR_LENGTH];
    (vector[0], vector[1]) = (1.0, version.unwrap_or(0) as f64);
    let mut answer = json!({"scores": {"mood_happy": 0.1, "mood_sad": level, "mood_relaxed": 0.1, "mood_aggressive": 0.1,
        "mood_party": 0.1, "danceability": 0.1}, "embedding": vector});
    if let Some(version) = version {
        answer["version"] = json!(version);
    }
    answer
}

/// A library of `tracks` files on disk, each by an artist of its own.
pub(crate) fn library(folder: &Path, tracks: i64) -> PathBuf {
    let path = folder.join("library.db");
    std::fs::create_dir(folder.join("m")).unwrap();
    let library = Library::open(&path).unwrap();
    let local = library.source_id("local", "default").unwrap();
    for id in 1..=tracks {
        let file = folder.join(format!("m/{id}.flac"));
        std::fs::write(&file, b"").unwrap();
        library
            .connection()
            .execute(
                "INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1 * 10000, 1)",
                params![id, local, file.to_str().unwrap(), format!("Track {id}"), format!("Artist {id}")],
            )
            .unwrap();
    }
    path
}

fn id_of(file: &Path) -> i64 {
    file.file_stem().unwrap().to_str().unwrap().parse().unwrap()
}

pub(crate) fn sound(file: &Path) -> Option<(Vec<f32>, u32)> {
    Some((vec![0.1; 800], 8_000 + id_of(file) as u32))
}

/// One more file of the library, as a scan adds it.
pub(crate) fn add(path: &Path, folder: &Path, id: i64) {
    add_in(&Library::open_existing(path).unwrap(), folder, id);
}

/// The same by whoever has the library.
pub(crate) fn add_in(library: &Library, folder: &Path, id: i64) {
    let file = folder.join(format!("{id}.flac"));
    std::fs::write(&file, b"").unwrap();
    let local = library.source_id("local", "default").unwrap();
    library.connection().execute("INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1 * 10000, 1)",
        params![id, local, file.to_str().unwrap(), format!("Track {id}"), format!("Artist {id}")]).unwrap();
}

/// Writes down that a pass was asked for, as `Desk` does before it begins.
pub(crate) fn asked(path: &Path, scope: &Scope) {
    Library::open_existing(path).unwrap().ask_sonic_pass(scope).unwrap();
}

pub(crate) fn start(path: &Path, analyzer: Fake) -> Job {
    asked(path, &Scope::default());
    Job::start(path.to_path_buf(), Ask::default(), analyzer, sound)
}

/// Everything the job said until it ended.
pub(crate) fn heard(job: &Job) -> Vec<Progress> {
    let mut events = Vec::new();
    loop {
        match job.events.recv_timeout(Duration::from_secs(60)) {
            Ok(event) => events.push(event),
            Err(RecvTimeoutError::Disconnected) => return events,
            Err(RecvTimeoutError::Timeout) => panic!("the pass never ended"),
        }
    }
}

/// The last thing it said, in one word and with its reason or its counts.
pub(crate) fn ending(job: &Job) -> String {
    match heard(job).pop() {
        Some(Progress::Done { analyzed, failed }) => format!("done {analyzed} {failed}"),
        Some(Progress::Away { analyzed, failed, away, .. }) => format!("away {analyzed} {failed} {away}"),
        Some(Progress::Failed { reason, .. }) => format!("failed {reason}"),
        Some(Progress::Cancelled) => "cancelled".into(),
        Some(Progress::Skipped) => "skipped".into(),
        Some(Progress::NothingToResume) => "nothing".into(),
        Some(Progress::NotNow) => "not now".into(),
        _ => "no ending".into(),
    }
}

pub(crate) fn numbers(path: &Path, sql: &str) -> Vec<i64> {
    let library = Library::open(path).unwrap();
    let mut stmt = library.connection().prepare(sql).unwrap();
    let rows = stmt.query_map([], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

pub(crate) fn analyzed(path: &Path) -> Vec<i64> {
    numbers(path, "SELECT track_id FROM sonic_results ORDER BY track_id")
}

/// How many the last pass saved and failed, how it ended and why.
pub(crate) fn last_run(path: &Path) -> (usize, usize, String, String) {
    let run = Library::open(path).unwrap().analysis_runs().unwrap().remove(0);
    (run.saved, run.failed, run.state, run.error)
}

#[test]
fn a_pass_saves_what_was_heard_and_counts_what_could_not_be_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let unreadable = |file: &Path| if id_of(file) == 2 { None } else { sound(file) };
    let job = Job::start(path.clone(), Ask::default(), fake(|_, _| Answer::Hears), unreadable);
    let events = heard(&job);
    assert!(matches!(events.first(), Some(Progress::Counted { total: 4 })));
    assert!(matches!(events.last(), Some(Progress::Done { analyzed: 3, failed: 1 })));
    assert_eq!(analyzed(&path), [1, 3, 4]);
    let run = &Library::open(&path).unwrap().analysis_runs().unwrap()[0];
    assert_eq!((run.id, run.analyzer.as_str(), run.state.as_str(), run.saved, run.failed), (job.run_id(), ANALYZER, "completed", 3, 1));
}

/// Every row of the listener's playlists, as text.
fn playlists(library: &Library) -> Vec<String> {
    ["SELECT id || '|' || coalesce(external_id, '-') || '|' || name || '|' || updated_at || '|' || coalesce(folder_id, '-') FROM playlists ORDER BY id",
     "SELECT playlist_id || '|' || position || '|' || coalesce(track_id, '-') FROM playlist_tracks ORDER BY playlist_id, position",
     "SELECT id || '|' || name FROM playlist_folders ORDER BY id"].iter().flat_map(|sql| {
        let mut stmt = library.connection().prepare(sql).unwrap();
        let rows = stmt.query_map([], |row| row.get::<_, String>(0)).unwrap();
        rows.map(Result::unwrap).collect::<Vec<_>>()
    }).collect()
}

fn entries(library: &Library, tracks: &[i64]) -> Vec<chilpa_library::PlaylistEntry> {
    let local = library.source_id("local", "default").unwrap();
    tracks.iter().map(|track| chilpa_library::PlaylistEntry { track_id: Some(*track), source_id: Some(local), external_id: String::new() }).collect()
}

/// Finding 1.
#[test]
fn a_whole_pass_changes_no_playlist() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 60);
    let library = Library::open(&path).unwrap();
    let local = library.source_id("local", "default").unwrap();
    let mine = library.create_playlist(local, "Mine", "").unwrap();
    library.set_playlist_entries(mine, &entries(&library, &[3, 4])).unwrap();
    library.connection().execute("INSERT INTO track_rollup (track_id, plays, last_played) VALUES (1, 5, 1)", []).unwrap();
    let before = playlists(&library);
    let events = heard(&start(&path, fake(|_, _| Answer::Hears)));
    assert!(matches!(events.last(), Some(Progress::Done { analyzed: 60, failed: 0 })));
    assert!(events.iter().filter(|event| matches!(event, Progress::Moods)).count() >= 2, "at fifty and at the end, with something in them");
    assert!(!library.sonic_moods().unwrap().is_empty());
    assert_eq!(playlists(&library), before);
}

/// Finding 2.
#[test]
fn three_tracks_that_always_fail_stop_one_pass_and_no_other() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 12);
    // They come first.
    Library::open(&path).unwrap().connection().execute("INSERT INTO track_rollup (track_id, plays) VALUES (5, 9), (6, 8), (7, 7)", []).unwrap();
    let bad = || fake(|track, _| if (5..=7).contains(&track) { Answer::Fails } else { Answer::Hears });
    assert_eq!(ending(&start(&path, bad())), "failed the model failed");
    assert!(analyzed(&path).is_empty());
    assert_eq!(ending(&start(&path, bad())), "done 9 3", "the rest goes first, and the third failure has nothing left to stop");
    assert_eq!(analyzed(&path), [1, 2, 3, 4, 8, 9, 10, 11, 12]);
    let third = bad();
    let order = third.order.clone();
    assert_eq!(ending(&start(&path, third)), "done 0 0");
    assert!(order.lock().unwrap().is_empty(), "nobody tries them again");
}

/// Finding 3, the pass's part: the version before is shown until this one
/// has as many.
#[test]
fn a_new_version_is_shown_when_it_catches_up_and_the_one_before_is_let_go() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 40);
    assert_eq!(ending(&start(&path, fake(|_, _| Answer::Hears))), "done 40 0");
    let library = Library::open(&path).unwrap();
    let versions = || (library.sonic_shown().unwrap().unwrap().version, numbers(&path, "SELECT DISTINCT version FROM sonic_results ORDER BY 1"));
    let second = |stop_at: usize| {
        let analyzer = fake(move |_, at| if at >= stop_at { Answer::Fails } else { Answer::Hears });
        analyzer.version.store(2, Ordering::SeqCst);
        analyzer
    };
    assert_eq!(ending(&start(&path, second(10))), "failed the model failed");
    assert_eq!(versions(), (1, vec![1, 2]));
    assert_eq!(ending(&start(&path, second(usize::MAX))), "done 30 0");
    assert_eq!(versions(), (2, vec![2]));
}

/// Finding 4.
#[test]
fn a_change_of_version_between_two_tracks_leaves_no_result_under_the_wrong_one() {
    for says in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 6);
        // It comes back as version 2 after it ends on the third.
        let mut analyzer = fake(|_, at| if at == 2 { Answer::Ends(3) } else { Answer::Hears });
        (analyzer.next, analyzer.says) = (Some(2), says);
        let events = heard(&start(&path, analyzer));
        assert!(matches!(events.last(), Some(Progress::Done { .. })));
        assert!(events.iter().filter(|event| matches!(event, Progress::Counted { .. })).count() == 2, "counted again for the second");
        assert_eq!(numbers(&path, "SELECT track_id FROM sonic_results WHERE version = 2 ORDER BY 1"), [1, 2, 3, 4, 5, 6], "says: {says}");
        assert!(wrong(&path, says).is_empty());
    }
}

/// The results whose vector was heard by another version than the one they
/// are kept under. The fake writes its version in the vector when it says it.
pub(crate) fn wrong(path: &Path, says: bool) -> Vec<i64> {
    let library = Library::open(path).unwrap();
    let mut wrong = Vec::new();
    for version in [1, 2, 3] {
        let model = Model::new(ANALYZER, version);
        library.sonic_vectors(&model, |track, vector| {
            if says && ((vector[1] / vector[0]).round() as i64) != version {
                wrong.push(track);
            }
        }).unwrap();
    }
    wrong
}

#[test]
fn a_change_of_version_with_no_restart_is_seen_when_saving() {
    for says in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 6);
        let mut analyzer = fake(|_, at| if at == 2 { Answer::HearsAndBecomes(2) } else { Answer::Hears });
        analyzer.says = says;
        // With version 1 on three tracks and 2 on the way, stop there.
        assert_eq!(ending(&start(&path, analyzer)).split(' ').next(), Some("done"));
        assert!(wrong(&path, says).is_empty());
        assert_eq!(numbers(&path, "SELECT track_id FROM sonic_results WHERE version = 2 ORDER BY 1"), [1, 2, 3, 4, 5, 6], "says: {says}");
        let runs = numbers(&path, "SELECT version FROM analysis_runs ORDER BY id");
        assert_eq!(runs, [1, 2], "the history has one version per run");
    }
}

/// Finding 6, after the migration has let the old lists go.
#[test]
fn a_list_the_analysis_wrote_once_stays_as_the_listener_left_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 30);
    let library = Library::open(&path).unwrap();
    let local = library.source_id("local", "default").unwrap();
    let put = library.create_playlist_folder("Mood", "accent").unwrap();
    // As the migration leaves them: with no key of the analysis'.
    let renamed = library.create_playlist(local, "Calm", "").unwrap();
    library.move_playlist_to_folder(renamed, Some(put)).unwrap();
    library.rename_playlist(renamed, "Sunday").unwrap();
    library.set_playlist_entries(renamed, &entries(&library, &[2])).unwrap();
    let deleted = library.create_playlist(local, "Happy", "").unwrap();
    library.delete_playlist(deleted).unwrap();
    let before = playlists(&library);
    assert_eq!(ending(&start(&path, fake(|_, _| Answer::Hears))), "done 30 0");
    assert_eq!(playlists(&library), before);
}

/// Finding 7, the folder.
#[test]
fn a_folder_taken_away_in_the_middle_counts_no_failure() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 12);
    let (files, base) = (folder.path().join("m"), path.clone());
    // On the third track, 4 to 9 leave: some from the disk only, and some from
    // the library as well.
    let reads = move |file: &Path| {
        if id_of(file) == 3 {
            (4..=9).for_each(|id| std::fs::remove_file(files.join(format!("{id}.flac"))).unwrap());
            Library::open(&base).unwrap().connection().execute("UPDATE tracks SET present = 0 WHERE id BETWEEN 7 AND 9", []).unwrap();
        }
        std::fs::metadata(file).ok().and_then(|_| sound(file))
    };
    let job = Job::start(path.clone(), Ask::default(), fake(|_, _| Answer::Hears), reads);
    assert_eq!(ending(&job), "away 6 0 3", "it waits for the ones the library still has");
    assert_eq!(analyzed(&path), [1, 2, 3, 10, 11, 12]);
    assert!(numbers(&path, "SELECT track_id FROM sonic_failures").is_empty());
}

#[test]
fn a_track_that_leaves_the_library_while_it_is_heard_is_not_a_failure() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 6);
    let base = path.clone();
    let analyzer = fake(move |track, _| {
        if (2..=4).contains(&track) {
            Library::open(&base).unwrap().connection().execute("DELETE FROM tracks WHERE id = ?1", [track]).unwrap();
        }
        if track == 4 { Answer::Fails } else { Answer::Hears }
    });
    assert_eq!(ending(&start(&path, analyzer)), "done 3 0");
    assert_eq!(analyzed(&path), [1, 5, 6]);
}

/// Keeps the library for itself while it lives.
pub(crate) struct Taken(Library);

impl Taken {
    pub(crate) fn of(path: &Path) -> Self {
        let library = Library::open(path).unwrap();
        library.connection().execute_batch("BEGIN IMMEDIATE").unwrap();
        Self(library)
    }
}

impl std::ops::Deref for Taken {
    type Target = Library;

    fn deref(&self) -> &Library {
        &self.0
    }
}

/// What was written meanwhile stays.
impl Drop for Taken {
    fn drop(&mut self) {
        let _ = self.0.connection().execute_batch("COMMIT");
    }
}

/// Finding 7, the library: taken for longer than SQLite waits, it is nobody's
/// failure. One that cannot be written for another reason is told of after two
/// tries, and is not the track's either.
#[test]
fn a_busy_library_is_waited_for_and_a_broken_one_is_blamed_on_no_track() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    let base = path.clone();
    let first = start(&path, fake(move |_, at| {
        if at == 1 {
            let taken = Taken::of(&base);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(400));
                drop(taken);
            });
        }
        Answer::Hears
    }));
    assert_eq!(ending(&first), "done 3 0");
    let other = tempfile::tempdir().unwrap();
    let broken = library(other.path(), 3);
    Library::open(&broken).unwrap().connection().execute_batch(
        "CREATE TRIGGER full BEFORE INSERT ON sonic_results WHEN (SELECT count(*) FROM sonic_results) = 1 BEGIN SELECT RAISE(ABORT, 'no room'); END").unwrap();
    let reason = chilpa_i18n::t_args("The library could not be written: {}", &["no room"]);
    assert_eq!(ending(&start(&broken, fake(|_, _| Answer::Hears))), format!("failed {reason}"));
    assert_eq!(analyzed(&broken), [1]);
    assert!(numbers(&broken, "SELECT track_id FROM sonic_failures").is_empty(), "nothing against the track");
}

/// Turned off in the middle.
#[test]
fn an_analyzer_turned_off_ends_the_pass_at_once_and_blames_no_track() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 8);
    let (turned, when) = channel();
    let turned = Mutex::new(turned);
    let job = start(&path, fake(move |_, at| {
        if at < 2 {
            return Answer::Hears;
        }
        turned.lock().unwrap().send(Instant::now()).unwrap();
        Answer::TurnsOff
    }));
    let reason = chilpa_i18n::t("Mood was turned off or removed.");
    assert_eq!(ending(&job), format!("failed {reason}"));
    assert!(when.recv().unwrap().elapsed() < Duration::from_secs(1));
    assert_eq!(last_run(&path), (2, 0, "failed".into(), reason));
    assert!(numbers(&path, "SELECT track_id FROM sonic_failures").is_empty());
}

#[test]
fn an_analyzer_turned_off_while_it_is_waited_for_ends_the_pass_too() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 8);
    let analyzer = Arc::new(fake(|_, at| if at == 1 { Answer::Ends(usize::MAX) } else { Answer::Hears }));
    struct Shared(Arc<Fake>);
    impl Analyzer for Shared {
        fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault> {
            self.0.call(method, params, timeout)
        }
    }
    let job = Job::start(path.clone(), Ask::default(), Shared(analyzer.clone()), sound);
    let limit = Instant::now() + Duration::from_secs(20);
    while *analyzer.away.lock().unwrap() == 0 && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(200));
    let turned = Instant::now();
    analyzer.off.store(true, Ordering::SeqCst);
    assert_eq!(ending(&job), format!("failed {}", chilpa_i18n::t("Mood was turned off or removed.")));
    assert!(turned.elapsed() < Duration::from_secs(1), "{:?}", turned.elapsed());
}

/// A panic outside the reading of the file.
#[test]
fn a_pass_that_breaks_ends_with_a_reason() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 5);
    let reason = chilpa_i18n::t("Something broke in the analysis. The log says what.");
    assert_eq!(ending(&start(&path, fake(|_, at| if at == 2 { Answer::Panics } else { Answer::Hears }))), format!("failed {reason}"));
    assert_eq!(last_run(&path), (2, 0, "failed".into(), reason.clone()));
    // And one on the pass's own thread, which asks for the status.
    struct Broken;
    impl Analyzer for Broken {
        fn call(&self, _: &str, _: Value, _: Duration) -> Result<Value, Fault> {
            panic!("a broken pass")
        }
    }
    assert_eq!(ending(&Job::start(path, Ask::default(), Broken, sound)), format!("failed {reason}"));
}

#[test]
fn a_file_that_breaks_the_decoder_is_one_more_that_cannot_be_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    let broken = |file: &Path| if id_of(file) == 2 { panic!("a broken file") } else { sound(file) };
    assert_eq!(ending(&Job::start(path, Ask::default(), fake(|_, _| Answer::Hears), broken)), "done 2 1");
}

#[test]
fn an_analyzer_that_ends_is_waited_for_and_the_pass_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    assert_eq!(ending(&start(&path, fake(|_, at| if at == 1 { Answer::Ends(4) } else { Answer::Hears }))), "done 3 1");
    assert_eq!(numbers(&path, "SELECT attempts FROM sonic_failures WHERE class = 'crashed'"), [1]);
}

#[test]
fn an_analyzer_that_never_comes_back_stops_the_pass_with_the_reason() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 4);
    let ends = fake(|_, at| if at == 1 { Answer::Ends(usize::MAX) } else { Answer::Hears });
    let job = Job::start_with(path.clone(), Ask::default(), Box::new(ends), Box::new(sound), Duration::from_millis(250));
    let reason = chilpa_i18n::t("the plugin is not running");
    assert_eq!(ending(&job), format!("failed {reason}"));
    assert_eq!(last_run(&path), (1, 1, "failed".into(), reason), "the other two are not failures of theirs");
}

#[test]
fn three_failures_in_a_row_stop_the_pass_and_unreadable_files_are_not_counted() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 30);
    // Two are heard and the analyzer then fails on every one, with files
    // that cannot be read in between.
    let odd = |file: &Path| if id_of(file) % 2 == 0 { None } else { sound(file) };
    let job = Job::start(path.clone(), Ask::default(), fake(|_, at| if at < 2 { Answer::Hears } else { Answer::Fails }), odd);
    assert_eq!(ending(&job), "failed the model failed");
    // Heard 1 and 3, failed 5, 7 and 9, could not read 2, 4, 6 and 8.
    assert_eq!(last_run(&path), (2, 7, "failed".into(), "the model failed".into()));
}

#[test]
fn several_are_heard_at_a_time_and_never_more_than_the_analyzer_takes() {
    for (concurrency, pace, most) in [(8, Pace::Faster, 4), (2, Pace::Faster, 2), (8, Pace::Quiet, 1), (1, Pace::Faster, 1)] {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 24);
        let mut analyzer = fake(|_, _| {
            std::thread::sleep(Duration::from_millis(20));
            Answer::Hears
        });
        analyzer.concurrency = concurrency;
        let inside = analyzer.inside.clone();
        assert_eq!(ending(&Job::start(path.clone(), Ask { pace, ..Ask::default() }, analyzer, sound)), "done 24 0");
        assert_eq!(inside.1.load(Ordering::SeqCst), most);
        assert_eq!(analyzed(&path).len(), 24);
    }
}

/// The track that ends the analyzer is found among the ones it had, and none
/// of the others pays for it.
#[test]
fn of_several_the_analyzer_ended_on_only_the_culprit_is_blamed() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 12);
    struct Crash(Fake, Mutex<HashSet<String>>);
    // While track 6 is inside, everything inside ends with it.
    impl Analyzer for Crash {
        fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault> {
            if method == "analysis.begin" {
                let answer = self.0.call(method, params, timeout)?;
                self.1.lock().unwrap().insert(answer["stream"].as_str().unwrap().into());
                return Ok(answer);
            }
            if method == "analysis.finish" {
                std::thread::sleep(Duration::from_millis(30));
                let stream = params["stream"].as_str().unwrap().to_string();
                let mut inside = self.1.lock().unwrap();
                if stream == "6" {
                    inside.clear();
                }
                if !inside.remove(&stream) {
                    return Err(Fault::Gone);
                }
            }
            self.0.call(method, params, timeout)
        }
    }
    let mut analyzer = fake(|_, _| Answer::Hears);
    analyzer.concurrency = 4;
    let crash = Crash(analyzer, Mutex::default());
    assert_eq!(ending(&Job::start(path.clone(), Ask { pace: Pace::Faster, ..Ask::default() }, crash, sound)), "done 11 1");
    assert_eq!(numbers(&path, "SELECT track_id FROM sonic_failures"), [6]);
}

#[test]
fn dropping_a_pass_does_not_wait_for_an_analyzer_that_does_not_answer() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 2);
    let (reached, waiting) = channel();
    let reached = Mutex::new(reached);
    let stuck = fake(move |_, _| {
        let _ = reached.lock().unwrap().send(());
        std::thread::sleep(Duration::from_secs(8));
        Answer::Fails
    });
    let job = start(&path, stuck);
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    let start = Instant::now();
    drop(job);
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}

/// An analyzer that stops at a track until it is let go.
pub(crate) fn gated(at_track: usize) -> (Fake, Receiver<()>, Sender<()>) {
    let (reached, waiting) = channel();
    let (go, gate) = channel::<()>();
    let (reached, gate) = (Mutex::new(reached), Mutex::new(gate));
    let analyzer = fake(move |_, at| {
        if at == at_track {
            let _ = reached.lock().unwrap().send(());
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(20));
        }
        Answer::Hears
    });
    (analyzer, waiting, go)
}

#[test]
fn the_moods_are_worked_out_every_fifty_tracks_and_not_only_at_the_end() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 60);
    let (analyzer, waiting, go) = gated(50);
    let job = start(&path, analyzer);
    waiting.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(job.poll().iter().any(|event| matches!(event, Progress::Moods)), "said while the pass goes on");
    assert_eq!(moods(&Library::open(&path).unwrap()).unwrap()[0].tracks, 15, "and there to be played");
    go.send(()).unwrap();
    assert_eq!(ending(&job), "done 60 0");
}

#[test]
fn a_stopped_pass_waits_for_the_listener_and_a_closed_one_goes_on_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 12);
    let resume = || Job::start(path.clone(), Ask { resume: true, ..Ask::default() }, fake(|_, _| Answer::Hears), sound);
    let state = || progress(&Library::open(&path).unwrap(), false).unwrap().state;
    assert_eq!((ending(&resume()), state()), ("nothing".into(), State::Never), "nobody ever asked for one");
    let stop = |how: fn(Job)| {
        let (analyzer, waiting, go) = gated(3);
        let ask = Ask { scope: Scope { folder: Some(folder.path().join("m").to_str().unwrap().into()), only_played: false }, ..Ask::default() };
        asked(&path, &ask.scope);
        let job = Job::start(path.clone(), ask, analyzer, sound);
        waiting.recv_timeout(Duration::from_secs(20)).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            go.send(()).unwrap();
        });
        how(job);
    };
    stop(|job| {
        job.cancel();
        assert_eq!(ending(&job), "cancelled");
    });
    // As `Desk` does.
    Library::open(&path).unwrap().pause_sonic_passes().unwrap();
    assert_eq!(analyzed(&path).len(), 4, "what was done stays");
    assert_eq!((ending(&resume()), state()), ("nothing".into(), State::Paused));
    stop(drop);
    assert_eq!(state(), State::Interrupted);
    assert_eq!(ending(&resume()), "done 4 0");
    assert_eq!((analyzed(&path).len(), state()), (12, State::Finished));
    assert_eq!(numbers(&path, "SELECT count(*) FROM analysis_runs WHERE folder IS NOT NULL"), [3], "for the folder it was asked for");
    assert_eq!(ending(&resume()), "nothing");
}

#[test]
fn a_library_analyzed_before_there_were_moods_gets_them_on_opening() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 30);
    let library = Library::open(&path).unwrap();
    for id in 1..=30 {
        library.hear_now(id, &Model::new(ANALYZER, 1), [0.1, id as f32 / 100.0, 0.1, 0.1, 0.1, 0.1], &[0.5; VECTOR_LENGTH]).unwrap();
    }
    let resume = || heard(&Job::start(path.clone(), Ask { resume: true, ..Ask::default() }, fake(|_, _| Answer::Hears), sound));
    assert!(matches!(resume()[..], [Progress::Moods, Progress::NothingToResume]));
    assert_eq!(library.sonic_moods().unwrap().len(), 9);
    assert!(matches!(resume()[..], [Progress::NothingToResume]), "once");
}

#[test]
fn resuming_says_nothing_when_the_analyzer_cannot_work() {
    let folder = tempfile::tempdir().unwrap();
    let path = library(folder.path(), 3);
    Library::open(&path).unwrap().ask_sonic_pass(&Scope::default()).unwrap();
    let off = fake(|_, _| Answer::Hears);
    off.off.store(true, Ordering::SeqCst);
    assert_eq!(ending(&Job::start(path.clone(), Ask { resume: true, ..Ask::default() }, off, sound)), "not now");
    struct Disabled;
    impl Analyzer for Disabled {
        fn call(&self, _: &str, _: Value, _: Duration) -> Result<Value, Fault> {
            Ok(json!({"enabled": false, "ready": false}))
        }
    }
    assert_eq!(ending(&Job::start(path.clone(), Ask { resume: true, ..Ask::default() }, Disabled, sound)), "not now");
    assert_eq!(ending(&Job::start(path, Ask::default(), Disabled, sound)), "skipped");
}

#[test]
fn the_moods_are_made_by_tracks_or_by_time_and_never_take_over_the_pass() {
    let start = Instant::now();
    let after = |heard, took, seconds| Rounds { heard, ended: start, took: Duration::from_millis(took), stale: true }.due(start + Duration::from_secs(seconds));
    assert!(!after(49, 0, 59) && after(50, 0, 0) && after(1, 0, 60));
    assert!(!after(0, 0, 600), "nothing new was heard");
    assert!(!after(50, 2_000, 39) && after(50, 2_000, 40), "two seconds of making are made up for with forty");
    assert!(!after(1, 5_000, 99) && after(1, 5_000, 100));
}
