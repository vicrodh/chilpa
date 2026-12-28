//! A profile of its own for a test of Collections: files, a library, and a
//! source that answers when it is told to.
use chilpa_api::{Chilpa, Found, FoundRow, NowPlaying, Post};
use chilpa_mixtapes::{store, ItemRef, Kind, NewItem, Origin};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub const SOURCE: &str = "com.test.slow";

/// Another that is the same in everything but its name.
pub const OTHER: &str = "com.test.other";

/// `album:slow` waits for a file called `go`, `album:late` and any that begins
/// so for one called `late`, and `album:down` fails until there is one called
/// `up`. The second track of `album:part` is not available. Its tracks have no
/// address to play from. What it is asked is written in a file called `asked`.
const PLUGIN: &str = r#"#!/usr/bin/bash
while IFS= read -r line; do
  printf '%s\n' "$line" >> /data/asked
  (
    id=$(printf '%s' "$line" | sed -E 's/.*"id":([0-9]+).*/\1/')
    tracks() { printf '{"jsonrpc":"2.0","id":%s,"result":{"tracks":[{"kind":"track","ref":"track:%s1","title":"%s 1"},{"kind":"track","ref":"track:%s2","title":"%s 2"}]}}\n' "$id" "$1" "$1" "$1" "$1"; }
    case "$line" in
      *'"method":"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"protocol":1,"capabilities":{"pages":true,"search":true}}}\n' "$id" ;;
      *'"method":"search"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"albums":[{"kind":"album","ref":"album:one","title":"Found","artist":"Someone","year":1999,"tracks":8,"release_type":"live","image":"https://cdn.test/one.jpg"}],"playlists":[{"kind":"playlist","ref":"playlist:one","title":"Listed","tracks":30}],"artists":[{"kind":"artist","ref":"artist:one","title":"Someone"}],"tracks":[{"kind":"track","ref":"track:one","title":"Song","artist":"Someone","album":"Found","album_ref":"album:one"}]}}\n' "$id" ;;
      *'"ref":"album:slow"'*) while [[ ! -f /data/go ]]; do sleep 0.05; done; tracks slow ;;
      *'"ref":"album:late'*) while [[ ! -f /data/late ]]; do sleep 0.05; done; tracks late ;;
      *'"ref":"album:part"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tracks":[{"kind":"track","ref":"track:part1","title":"part one"},{"kind":"track","ref":"track:part2","title":"part two","available":false}]}}\n' "$id" ;;
      *'"ref":"album:down"'*)
        if [[ -f /data/up ]]; then tracks down
        else printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"No answer"}}\n' "$id"; fi ;;
      *) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"Not here"}}\n' "$id" ;;
    esac
  ) &
done
"#;

type Job = Box<dyn FnOnce(&mut Chilpa) + Send>;

pub struct World {
    pub api: Chilpa,
    root: PathBuf,
    jobs: mpsc::Receiver<Job>,
    post: Post,
    /// How many answers have come back to the window's thread.
    pub answers: usize,
}

/// Runs a test in a process and a profile of its own: the switch and the
/// folders are read once in each.
pub fn isolated(name: &str, on: bool, run: impl FnOnce(World)) {
    if std::env::var("CHILPA_COLLECTIONS_TEST").as_deref() == Ok(name) { return run(World::new()); }
    // Apart from the temporary folder, which another test may move and remove.
    let profile = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .envs(chilpa_dirs::profile_environment(profile.path()))
        // The capture is written there, and no sound server is reached.
        .envs([("TMPDIR", profile.path()), ("XDG_RUNTIME_DIR", profile.path())])
        .envs([("CHILPA_COLLECTIONS_TEST", name), ("CHILPA_COLLECTIONS", if on { "1" } else { "0" })])
        .output().unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

impl World {
    fn new() -> Self {
        // The only output there is writes to a file.
        use chilpa_core::backends::{Fidelity, Stack, StackKind};
        let mut api = Chilpa::with_listed(
            vec![Stack { kind: StackKind::File, present: true, missing: String::new(), provider: String::new(), fidelity: Fidelity::Exact, caveat: String::new() }],
            vec![chilpa_core::Output { id: "file:capture".into(), label: String::new(), detail: String::new(), bit_perfect: true }],
        );
        api.remember("file:capture", false);
        Self::with(api)
    }

    /// Around a facade that was made already.
    pub fn with(mut api: Chilpa) -> Self {
        install(&mut api, SOURCE);
        let (sender, jobs) = mpsc::channel();
        let sender = Mutex::new(sender);
        let post: Post = Arc::new(move |job| { let _ = sender.lock().unwrap().send(job); });
        Self { api, root: std::env::temp_dir(), jobs, post, answers: 0 }
    }

    /// Installs the other source too.
    pub fn with_the_other(&mut self) { install(&mut self.api, OTHER); }

    pub fn library(&self) -> chilpa_library::Library { chilpa_library::Library::open(&chilpa_library::Library::default_path()).unwrap() }

    /// A file of so many seconds, in the library under its name.
    pub fn track(&self, name: &str, artist: &str, seconds: f64) -> NewItem { self.track_of(name, artist, seconds, 2) }

    /// The same, of so many channels.
    pub fn track_of(&self, name: &str, artist: &str, seconds: f64, channels: u16) -> NewItem {
        let path = self.path(name);
        let frame = u32::from(channels) * 2;
        let data = (seconds * 44_100.0) as u32 * frame;
        let mut bytes = Vec::from(*b"RIFF");
        bytes.extend((36 + data).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0");
        bytes.extend(channels.to_le_bytes());
        bytes.extend(44_100u32.to_le_bytes());
        bytes.extend((44_100 * frame).to_le_bytes());
        bytes.extend((frame as u16).to_le_bytes());
        bytes.extend(b"\x10\0data");
        bytes.extend(data.to_le_bytes());
        bytes.resize(44 + data as usize, 0);
        std::fs::write(&path, bytes).unwrap();
        let lib = self.library();
        lib.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, 1)",
            rusqlite::params![lib.source_id("local", "default").unwrap(), path, name, artist, (seconds * 1000.0) as i64]).unwrap();
        chilpa_mixtapes::refs::of_track(&lib, lib.connection().last_insert_rowid()).unwrap().unwrap()
    }

    /// A record of the library with these files in it.
    pub fn record(&self, title: &str, names: &[&str]) -> i64 { self.record_of(title, names, 0.1) }

    /// The same, of files of so many seconds.
    pub fn record_of(&self, title: &str, names: &[&str], seconds: f64) -> i64 {
        for name in names { self.track(name, "Ana", seconds); }
        // Last: a record without tracks goes when the library is opened.
        let lib = self.library();
        lib.connection().execute("INSERT INTO albums(title, album_artist, year) VALUES (?1, 'Ana', 1999)", [title]).unwrap();
        let record = lib.connection().last_insert_rowid();
        for name in names {
            lib.connection().execute("UPDATE tracks SET album_id = ?1 WHERE external_id = ?2", (record, self.path(name))).unwrap();
        }
        record
    }

    /// A picture of so many pixels a side.
    pub fn image(&self, name: &str, side: u32) -> PathBuf {
        let path = self.root.join(name);
        image::RgbImage::new(side, side).save(&path).unwrap();
        path
    }

    pub fn path(&self, name: &str) -> String { self.root.join(format!("{name}.wav")).display().to_string() }

    /// Keeps a collection of these.
    pub fn collection(&self, items: &[NewItem]) -> i64 { store::create(&self.library(), "Road trip", items, 0).unwrap() }

    /// Uses it as the window does, or only these items of it.
    pub fn use_it(&mut self, id: i64, items: &[i64], action: &str) {
        let steps = self.api.reader().unwrap().mixtape_steps(id, items).unwrap();
        self.api.use_mixtape(id, action, steps, self.post.clone());
    }

    pub fn post(&self) -> Post { self.post.clone() }

    /// Lets the source answer.
    pub fn tell(&self, word: &str) { self.tell_to(SOURCE, word); }
    pub fn tell_to(&self, source: &str, word: &str) { std::fs::write(chilpa_dirs::data().join("plugin-data").join(source).join(word), b"").unwrap(); }

    /// How many things the source was asked for.
    pub fn asked(&self) -> usize {
        std::fs::read_to_string(chilpa_dirs::data().join("plugin-data").join(SOURCE).join("asked")).unwrap().lines().count()
    }

    /// What a search in the source finds: a record, a playlist, an artist and
    /// a track of that record.
    pub fn search(&mut self) -> Vec<FoundRow> {
        self.api.search_source_catalogs("music", SOURCE);
        let limit = Instant::now() + Duration::from_secs(20);
        loop {
            self.turn();
            let rows: Vec<FoundRow> = ["albums", "playlists", "artists", "songs"].iter()
                .flat_map(|scope| self.api.unified_found_rows(&Found::default(), scope)).filter(|row| matches!(row, FoundRow::Remote(_))).collect();
            if rows.len() == 4 { return rows; }
            assert!(Instant::now() < limit, "the search found {rows:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Writes to a collection as the window does.
    pub fn tell_it(&mut self, command: serde_json::Value) -> serde_json::Value {
        serde_json::from_str(&self.api.write_mixtape(&command.to_string())).unwrap()
    }

    /// A collection's page, read as the window reads it.
    pub fn page(&self, id: i64) -> serde_json::Value { serde_json::from_str(&self.api.reader().unwrap().mixtape_page(id)).unwrap() }

    /// One turn of the window: what the facade has to say, and then what was
    /// sent to its thread.
    pub fn turn(&mut self) {
        self.api.poll();
        while let Ok(job) = self.jobs.try_recv() {
            job(&mut self.api);
            self.answers += 1;
        }
    }

    /// Waits until so many answers came back, and lets what follows happen.
    #[track_caller]
    pub fn answered(&mut self, answers: usize) {
        let limit = Instant::now() + Duration::from_secs(20);
        while self.answers < answers {
            assert!(Instant::now() < limit, "{} of {answers} answers came: queue={:?} now={:?}", self.answers, self.names(), self.api.now_playing());
            self.turn();
            std::thread::sleep(Duration::from_millis(10));
        }
        self.wait(0.2);
    }

    /// Lets the source answer and what follows happen, with nothing playing:
    /// the output is not written again. Asking whether it plays is not
    /// enough, as a minute of music is in the file in a moment.
    #[track_caller]
    pub fn tell_in_silence(&mut self, word: &str) {
        let written = || std::fs::metadata(chilpa_core::capture_path()).ok().map(|file| file.modified().unwrap());
        // What was stopped is let go of first.
        self.wait(0.3);
        let before = written();
        self.tell(word);
        self.settle();
        assert!(!self.api.now_playing().playing, "{:?}", self.api.now_playing());
        self.wait(0.3);
        assert_eq!(written(), before, "something was played");
        assert!(!self.api.now_playing().playing);
    }

    /// Turns for so many seconds.
    pub fn wait(&mut self, seconds: f64) {
        let limit = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < limit {
            self.turn();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[track_caller]
    pub fn until(&mut self, done: impl Fn(&Chilpa) -> bool) {
        let limit = Instant::now() + Duration::from_secs(20);
        while !done(&self.api) {
            assert!(Instant::now() < limit, "it did not happen: queue={:?} now={:?}", self.names(), self.api.now_playing());
            self.turn();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[track_caller]
    pub fn settle(&mut self) { self.until(|api| !api.queue_busy()); }

    /// The queue as it was filled: a file's name, or a source's track.
    pub fn names(&self) -> Vec<String> { names_of(self.api.queue_paths()) }

    pub fn plays(&self, id: i64) -> i64 { store::get(&self.library(), id).unwrap().unwrap().play_count }
}

fn install(api: &mut Chilpa, id: &str) {
    let folder = Chilpa::plugins_dir().join(id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.json"), format!(r#"{{"id": "{id}", "name": "Slow", "version": "0.1.0",
        "api_version": 1, "kind": "source", "runtime": "process", "capabilities": [{{"type":"register_source"}}]}}"#)).unwrap();
    std::fs::write(folder.join("plugin"), PLUGIN).unwrap();
    std::fs::set_permissions(folder.join("plugin"), std::fs::Permissions::from_mode(0o755)).unwrap();
    api.load_plugins();
    assert!(api.approve_plugin(id) > 0);
}

pub fn names_of(paths: &[String]) -> Vec<String> {
    paths.iter().map(|path| match chilpa_models::RemoteEntry::parse(path) {
        Some(entry) => entry.external_id,
        None => std::path::Path::new(path).file_stem().unwrap().to_string_lossy().into_owned(),
    }).collect()
}

/// Something of the source, kept by its reference.
pub fn streamed(kind: Kind, reference: &str) -> NewItem { streamed_by(SOURCE, kind, reference) }

/// The same, of that source.
pub fn streamed_by(source: &str, kind: Kind, reference: &str) -> NewItem {
    NewItem {
        target: ItemRef { kind, origin: Origin::Plugin, provider: "plugin".into(), instance: source.into(), reference: reference.into(), members: Vec::new() },
        title: reference.into(), artist: String::new(), cover: String::new(), year: None, tracks: None, source_name: "Slow".into(),
    }
}

pub fn ran_out(now: &NowPlaying) -> bool { !now.playing && now.path.is_empty() }
