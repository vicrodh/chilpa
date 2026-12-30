//! Syncs over several runs: recovery after another computer wrote a path this computer's
//! interrupted sync was going to fill, music whose file is away for one run, and music the
//! caller makes as it is copied.
use crate::transport::memory::Memory;
use crate::{recover, synchronize_with_approvals, Action, Approvals, AssetKind, Cancellation, Cover, Input, Instance, Plan, Request,
    State};

const ALL: Approvals = Approvals { managed: true, other: true, foreign: true };
const COVER: &str = "Chilpa/Music/Artist/Album/cover.jpg";

#[path = "skip_tests.rs"]
mod skip;

struct Computer { _profile: tempfile::TempDir, sources: tempfile::TempDir, state: State, instance: Instance }
impl Computer {
    fn new(card: &mut Memory, id: char, name: &str) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let mut state = State::open(&profile.path().join("sync.db")).unwrap();
        crate::pair(&mut state, card, "Card", &Cancellation::default()).unwrap();
        Self { _profile: profile, sources: tempfile::tempdir().unwrap(), state, instance: Instance::new(&id.to_string().repeat(32), name).unwrap() }
    }
    fn input(&self, title: &str, bytes: &[u8]) -> Input {
        let source = self.sources.path().join(format!("{title}.flac"));
        std::fs::write(&source, bytes).unwrap();
        Input { id: format!("{}:{title}", self.instance.name), source, artist: "Artist".into(), album: "Album".into(), title: title.into(), track_number: 1, position: None }
    }
    fn cover(&self, bytes: &[u8]) -> Cover {
        let source = self.sources.path().join(format!("art-{}.jpg", bytes.len()));
        std::fs::write(&source, bytes).unwrap();
        Cover { artist: "Artist".into(), album: "Album".into(), source }
    }
    fn review(&self, card: &mut Memory, inputs: &[Input], covers: &[Cover], remove: bool) -> Plan {
        let request = Request { instance: &self.instance, inputs, playlists: &[], covers, removals: &[], kept: &[], remove_unselected: remove, render: None };
        crate::review(&self.state, card, &request, &Cancellation::default(), &mut |_| ()).unwrap()
    }
    fn sync(&mut self, card: &mut Memory, plan: &Plan) -> crate::Result<Vec<crate::Skipped>> {
        synchronize_with_approvals(&mut self.state, card, plan, plan.id(), ALL, false, &Cancellation::default(), &mut |_| ()).map(|synced| synced.skipped)
    }
}

fn cover_copies(plan: &Plan) -> usize {
    plan.actions().iter().filter(|action| matches!(action, Action::Copy { info, .. } if info.kind == AssetKind::Cover)).count()
}
fn staging_left(card: &Memory) -> Vec<String> { card.files.keys().filter(|path| path.contains("/.chilpa-sync-")).cloned().collect() }

/// The first computer's sync stops on its first track with the album's cover still to place; the
/// second computer places that cover. The first one recovers, keeps the other cover and claims it.
#[test]
fn a_cover_another_computer_placed_after_this_sync_was_cut_is_kept_and_claimed() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let mut mini = Computer::new(&mut card, 'b', "mini");
    let desk_covers = [desk.cover(b"desk picture")];
    let desk_tracks = [desk.input("one", b"desk audio")];
    let plan = desk.review(&mut card, &desk_tracks, &desk_covers, false);
    assert_eq!(cover_copies(&plan), 1);
    // The checks before the journal report each operation once; the next report is the first track.
    let (stop, operations) = (Cancellation::default(), plan.actions().len());
    let mut reports = 0;
    let cut = synchronize_with_approvals(&mut desk.state, &mut card, &plan, plan.id(), ALL, false, &stop,
        &mut |_| { reports += 1; if reports > operations { stop.cancel() } });
    assert!(cut.is_err() && desk.state.interrupted().unwrap());
    assert!(!card.files.contains_key(COVER));
    let theirs = mini.review(&mut card, &[mini.input("two", b"mini audio")], &[mini.cover(b"mini's picture")], false);
    assert_eq!(cover_copies(&theirs), 1);
    mini.sync(&mut card, &theirs).unwrap();
    assert_eq!(card.files[COVER], b"mini's picture");
    assert_eq!(recover(&mut desk.state, &mut card, &Cancellation::default()).unwrap(), 2);
    assert!(!desk.state.interrupted().unwrap());
    assert_eq!(staging_left(&card), Vec::<String>::new());
    let again = desk.review(&mut card, &desk_tracks, &desk_covers, false);
    assert_eq!((cover_copies(&again), again.adopted()), (0, 1), "the other computer's cover is claimed, not copied over");
    desk.sync(&mut card, &again).unwrap();
    assert_eq!(card.files[COVER], b"mini's picture");
    let registry = crate::read_registry(&mut card, &Cancellation::default()).unwrap().unwrap();
    assert_eq!(registry.files[&crate::RelativePath::new("Music/Artist/Album/cover.jpg").unwrap()].claims.len(), 2);
}

/// A replace or removal of this computer's cover stops after the old cover moved aside; another
/// computer then places its own cover there. Recovery ends this step and keeps the new cover.
#[test]
fn a_cover_step_cut_after_its_file_moved_aside_ends_when_another_computer_refilled_the_path() {
    for replace in [true, false] {
        let mut card = Memory::new("Chilpa");
        let mut desk = Computer::new(&mut card, 'a', "desk");
        let mut mini = Computer::new(&mut card, 'b', "mini");
        let tracks = [desk.input("one", b"shared audio")];
        let first = desk.review(&mut card, &tracks, &[desk.cover(b"old cover")], false);
        desk.sync(&mut card, &first).unwrap();
        let (step_tracks, step_covers) = if replace { (tracks.to_vec(), vec![desk.cover(b"a new, larger cover")]) } else { (Vec::new(), Vec::new()) };
        let step = desk.review(&mut card, &step_tracks, &step_covers, !replace);
        assert_eq!(cover_copies(&step), usize::from(replace), "replace: {replace}");
        card.lose_rename_from = Some(COVER.into());
        assert!(desk.sync(&mut card, &step).is_err(), "replace: {replace}");
        assert!(desk.state.interrupted().unwrap() && !card.files.contains_key(COVER), "replace: {replace}");
        let theirs = mini.review(&mut card, &[mini.input("one", b"shared audio")], &[mini.cover(b"mini's picture")], false);
        assert_eq!((cover_copies(&theirs), theirs.adopted()), (1, 1), "replace: {replace}");
        mini.sync(&mut card, &theirs).unwrap();
        recover(&mut desk.state, &mut card, &Cancellation::default()).unwrap();
        assert!(!desk.state.interrupted().unwrap());
        assert_eq!(staging_left(&card), Vec::<String>::new(), "replace: {replace}");
        assert_eq!(card.files[COVER], b"mini's picture", "replace: {replace}");
        let again = desk.review(&mut card, &step_tracks, &step_covers, !replace);
        assert_eq!((cover_copies(&again), again.deletion_count()), (0, 0), "replace: {replace}");
        desk.sync(&mut card, &again).unwrap();
        assert_eq!(card.files[COVER], b"mini's picture", "replace: {replace}");
        assert!(card.files.keys().any(|path| path.ends_with(".flac")), "the other computer still wants the music");
    }
}

/// A track whose file is not at hand keeps its copy on the storage, though unselected music
/// leaves; without that word it leaves with the rest.
#[test]
fn a_track_whose_file_is_away_keeps_its_copy_when_unselected_music_leaves() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let (one, two) = (desk.input("one", b"first audio"), desk.input("two", b"second audio"));
    let plan = desk.review(&mut card, &[one.clone(), two.clone()], &[], true);
    desk.sync(&mut card, &plan).unwrap();
    let removed = |plan: &Plan| plan.actions().iter().filter(|action| matches!(action, Action::Remove { .. })).count();
    let kept = [two.id.clone()];
    let request = Request { instance: &desk.instance, inputs: std::slice::from_ref(&one), playlists: &[], covers: &[], removals: &[],
        kept: &kept, remove_unselected: true, render: None };
    let plan = crate::review(&desk.state, &mut card, &request, &Cancellation::default(), &mut |_| ()).unwrap();
    assert_eq!(removed(&plan), 0, "the copy of a track whose file is away stays");
    assert_eq!(removed(&desk.review(&mut card, &[one], &[], true)), 1, "an unselected track leaves");
}

/// The same, when the storage lists the track's folder in another case or form than this computer
/// wrote it (macOS lists FAT and exFAT names decomposed): the registry takes the listed name.
#[test]
fn a_track_away_keeps_its_copy_when_the_storage_spells_its_folder_otherwise() {
    for listed in ["Chilpa/Music/Mana\u{301}", "Chilpa/Music/MAN\u{c1}"] {
        let mut card = Memory::new("Chilpa");
        let mut desk = Computer::new(&mut card, 'a', "desk");
        let one = desk.input("one", b"first audio");
        let two = Input { artist: "Man\u{e1}".into(), ..desk.input("two", b"second audio") };
        let plan = desk.review(&mut card, &[one.clone(), two.clone()], &[], true);
        desk.sync(&mut card, &plan).unwrap();
        let written: Vec<String> = card.files.keys().filter(|path| path.starts_with("Chilpa/Music/Man\u{e1}/")).cloned().collect();
        assert!(!written.is_empty());
        for path in written {
            let bytes = card.files.remove(&path).unwrap();
            card.put(&path.replacen("Chilpa/Music/Man\u{e1}", listed, 1), &bytes);
        }
        card.folders.retain(|folder| !folder.starts_with("Chilpa/Music/Man\u{e1}"));
        let kept = [two.id.clone()];
        let request = Request { instance: &desk.instance, inputs: std::slice::from_ref(&one), playlists: &[], covers: &[], removals: &[],
            kept: &kept, remove_unselected: true, render: None };
        let plan = crate::review(&desk.state, &mut card, &request, &Cancellation::default(), &mut |_| ()).unwrap();
        let removed = plan.actions().iter().filter(|action| matches!(action, Action::Remove { .. })).count();
        assert_eq!(removed, 0, "{listed}: the copy of a track whose file is away stays");
    }
}

/// A file the storage lists but this computer cannot open (on macOS, a name another system stored
/// decomposed) is passed over when it is not Chilpa's; when a registry row names it or a folder
/// holding it, the review stops instead of copying the music a second time beside it.
#[test]
fn a_name_this_computer_cannot_open_stops_the_review_only_when_chilpa_placed_it() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let one = desk.input("one", b"first audio");
    let plan = desk.review(&mut card, std::slice::from_ref(&one), &[], true);
    desk.sync(&mut card, &plan).unwrap();
    card.put("Chilpa/Music/Other/foreign.flac", b"foreign");
    card.unreadable.insert("Chilpa/Music/Other/foreign.flac".into());
    assert_eq!(desk.review(&mut card, std::slice::from_ref(&one), &[], true).actions().len(), 0, "a foreign name it cannot open is passed over");
    card.unreadable.insert("Chilpa/Music/Artist".into());
    let request = Request { instance: &desk.instance, inputs: std::slice::from_ref(&one), playlists: &[], covers: &[], removals: &[],
        kept: &[], remove_unselected: true, render: None };
    let error = crate::review(&desk.state, &mut card, &request, &Cancellation::default(), &mut |_| ()).err().expect("the review stops");
    assert!(matches!(&error, crate::Error::Conflict(text) if text.contains("Music/Artist")), "{error:?}");
}

/// Makes "<file bytes> as <title>" from the file a `made:` source names, and counts its opens.
#[derive(Default)]
struct Maker { opened: std::sync::atomic::AtomicUsize }
impl crate::Render for Maker {
    fn describe(&self, input: &Input) -> Option<std::io::Result<crate::Rendition>> {
        let file = std::path::PathBuf::from(input.source.to_str()?.strip_prefix("made:")?);
        Some(std::fs::metadata(&file).map(|meta| crate::Rendition { length: meta.len() + 4 + input.title.len() as u64,
            recipe: format!("{}|{}", file.display(), input.title), file, version: None, extension: "DSF".into() }))
    }
    fn open(&self, recipe: &str) -> std::io::Result<Box<dyn std::io::Read + Send>> {
        self.opened.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (file, title) = recipe.rsplit_once('|').unwrap();
        Ok(Box::new(std::io::Cursor::new([std::fs::read(file)?, b" as ".to_vec(), title.as_bytes().to_vec()].concat())))
    }
}

/// A track the caller makes goes on with the extension and the bytes it makes, only the copy
/// reads it, the next review leaves it be, and a change to its file copies it again.
#[test]
fn a_made_track_is_copied_as_made_and_again_when_its_file_changes() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let image = desk.sources.path().join("disc.iso");
    std::fs::write(&image, b"disc").unwrap();
    let track = Input { id: "desk:made".into(), source: format!("made:{}", image.display()).into(), artist: "Artist".into(),
        album: "Album".into(), title: "One".into(), track_number: 1, position: None };
    let maker = std::sync::Arc::new(Maker::default());
    let review = |desk: &Computer, card: &mut Memory| {
        let render = Some(maker.clone() as std::sync::Arc<dyn crate::Render>);
        let request = Request { instance: &desk.instance, inputs: std::slice::from_ref(&track), playlists: &[], covers: &[], removals: &[],
            kept: &[], remove_unselected: false, render };
        crate::review(&desk.state, card, &request, &Cancellation::default(), &mut |_| ()).unwrap()
    };
    let made = |card: &Memory| card.files.iter().filter(|(path, _)| path.ends_with(".dsf")).map(|(_, bytes)| bytes.clone()).collect::<Vec<_>>();
    let plan = review(&desk, &mut card);
    assert_eq!(maker.opened.load(std::sync::atomic::Ordering::Relaxed), 0, "a review only measures");
    desk.sync(&mut card, &plan).unwrap();
    assert_eq!(made(&card), [b"disc as One".to_vec()]);
    assert!(review(&desk, &mut card).actions().is_empty(), "an unchanged file leaves its copy be");
    std::fs::write(&image, b"disc, again").unwrap();
    let again = review(&desk, &mut card);
    desk.sync(&mut card, &again).unwrap();
    assert!(made(&card).contains(&b"disc, again as One".to_vec()), "{:?}", made(&card));
}

/// A track kept somewhere else: its version, what its owner says it measures, and its bytes once here.
struct Away { version: std::sync::Mutex<String>, said: u64, here: std::sync::Mutex<Option<Vec<u8>>> }
impl crate::Render for Away {
    fn describe(&self, _: &Input) -> Option<std::io::Result<crate::Rendition>> {
        Some(Ok(crate::Rendition { file: Default::default(), version: Some(self.version.lock().unwrap().clone()), length: self.said,
            extension: "flac".into(), recipe: "song".into() }))
    }
    fn open(&self, _: &str) -> std::io::Result<Box<dyn std::io::Read + Send>> {
        let bytes = self.here.lock().unwrap().clone().ok_or(std::io::ErrorKind::NotFound)?;
        Ok(Box::new(std::io::Cursor::new(bytes)))
    }
    fn arrived(&self, _: &str) -> Option<u64> { self.here.lock().unwrap().as_ref().map(|bytes| bytes.len() as u64) }
}

/// A remote track is reviewed without its bytes, copied by the length that arrived, left alone while
/// its version is the same, brought again when the copy is gone, and again when the version changes.
#[test]
fn a_remote_track_is_asked_for_only_when_the_storage_lacks_its_version() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let track = Input { id: "server:song".into(), source: "server".into(), artist: "Artist".into(), album: "Album".into(),
        title: "One".into(), track_number: 1, position: None };
    let away = std::sync::Arc::new(Away { version: std::sync::Mutex::new("v1".into()), said: 3, here: std::sync::Mutex::default() });
    let review = |desk: &Computer, card: &mut Memory| {
        let request = Request { instance: &desk.instance, inputs: std::slice::from_ref(&track), playlists: &[], covers: &[], removals: &[],
            kept: &[], remove_unselected: true, render: Some(away.clone()) };
        crate::review(&desk.state, card, &request, &Cancellation::default(), &mut |_| ()).unwrap()
    };
    let songs = |card: &Memory| card.files.iter().filter(|(path, _)| path.ends_with(".flac")).map(|(_, bytes)| bytes.clone()).collect::<Vec<_>>();
    let plan = review(&desk, &mut card);
    assert_eq!(plan.remote_recipes(), ["song"]);
    *away.here.lock().unwrap() = Some(b"longer than said".to_vec());
    desk.sync(&mut card, &plan).unwrap();
    assert_eq!(songs(&card), [b"longer than said".to_vec()]);
    *away.here.lock().unwrap() = None;
    let again = review(&desk, &mut card);
    assert!(again.actions().is_empty() && again.remote_recipes().is_empty(), "the same version is already there");
    let held = desk.state.remote_versions().unwrap();
    assert_eq!(held(&track, "v1"), Some((16, "flac".into())));
    assert_eq!(held(&track, "v2"), None);
    assert_eq!(held(&Input { title: "Renamed".into(), ..track.clone() }, "v1"), None);
    card.files.retain(|path, _| !path.ends_with(".flac"));
    let lost = review(&desk, &mut card);
    assert_eq!(lost.remote_recipes(), ["song"]);
    *away.here.lock().unwrap() = Some(b"sent anew".to_vec());
    desk.sync(&mut card, &lost).unwrap();
    assert_eq!(songs(&card), [b"sent anew".to_vec()]);
    *away.version.lock().unwrap() = "v2".into();
    let newer = review(&desk, &mut card);
    assert_eq!(newer.remote_recipes(), ["song"]);
    *away.here.lock().unwrap() = Some(b"second version".to_vec());
    desk.sync(&mut card, &newer).unwrap();
    assert_eq!(songs(&card), [b"second version".to_vec()], "the old version leaves");
}

/// The same song from this computer and from a server ends as one file that serves both, and no
/// later review asks for it again. The space it needs is counted by what arrived.
#[test]
fn a_remote_track_equal_to_a_local_one_settles_on_one_file() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let folder = tempfile::tempdir().unwrap();
    let local = folder.path().join("one.flac");
    std::fs::write(&local, b"the same bytes").unwrap();
    struct Mixed(Away);
    impl crate::Render for Mixed {
        fn describe(&self, input: &Input) -> Option<std::io::Result<crate::Rendition>> { if input.id == "server:song" { self.0.describe(input) } else { None } }
        fn open(&self, recipe: &str) -> std::io::Result<Box<dyn std::io::Read + Send>> { self.0.open(recipe) }
        fn arrived(&self, recipe: &str) -> Option<u64> { self.0.arrived(recipe) }
    }
    let input = |id: &str, source: std::path::PathBuf| Input { id: id.into(), source, artist: "Artist".into(), album: "Album".into(),
        title: "One".into(), track_number: 1, position: None };
    let both = [input("local:one", local), input("server:song", "server".into())];
    let render = std::sync::Arc::new(Mixed(Away { version: std::sync::Mutex::new("v1".into()), said: 0, here: std::sync::Mutex::new(Some(b"the same bytes".to_vec())) }));
    let review = |desk: &Computer, card: &mut Memory| crate::review(&desk.state, card, &Request { instance: &desk.instance, inputs: &both, playlists: &[], covers: &[],
        removals: &[], kept: &[], remove_unselected: true, render: Some(render.clone()) }, &Cancellation::default(), &mut |_| ()).unwrap();
    let plan = review(&desk, &mut card);
    desk.sync(&mut card, &plan).unwrap();
    for _ in 0..2 {
        let plan = review(&desk, &mut card);
        assert!(plan.remote_recipes().is_empty(), "its bytes are already there");
        desk.sync(&mut card, &plan).unwrap();
    }
    assert!(review(&desk, &mut card).actions().is_empty(), "it settles");
    assert_eq!(card.files.keys().filter(|path| path.ends_with(".flac")).count(), 1);
    assert_eq!(desk.state.remote_versions().unwrap()(&both[1], "v1").map(|(size, _)| size), Some(14));
}

/// A track of a record numbered by side is named as its sleeve numbers it, "A1", not by the order
/// the library keeps for it (side times a hundred plus the place).
#[test]
fn a_track_numbered_by_side_is_named_by_its_side_and_place() {
    let mut card = Memory::new("Chilpa");
    let mut desk = Computer::new(&mut card, 'a', "desk");
    let side = Input { track_number: 101, position: Some("A1".into()), ..desk.input("one", b"side a, first") };
    let plain = Input { track_number: 3, ..desk.input("three", b"third audio") };
    let plan = desk.review(&mut card, &[side, plain], &[], false);
    desk.sync(&mut card, &plan).unwrap();
    let names: Vec<&String> = card.files.keys().filter(|path| path.starts_with("Chilpa/Music/Artist/Album/")).collect();
    assert!(names.iter().any(|path| path.starts_with("Chilpa/Music/Artist/Album/A1 - one--")), "{names:?}");
    assert!(names.iter().any(|path| path.starts_with("Chilpa/Music/Artist/Album/03 - three--")), "{names:?}");
    assert!(!names.iter().any(|path| path.contains("/101 - ")), "{names:?}");
}
