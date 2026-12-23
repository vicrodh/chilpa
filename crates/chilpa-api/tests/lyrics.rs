//! A track's lyrics through the whole facade: what came with the file, what
//! its source has, and what the lyrics service finds.
//!
//! The service here is a stand-in that speaks the contract of
//! `chilpa_lyrics::service`; the source is a process plugin in bash. Nothing
//! leaves the machine.
//!
//! It is a single test because it points `XDG_DATA_HOME`, `XDG_CACHE_HOME`
//! and the service's address somewhere temporary, and those belong to the
//! whole process.
#![cfg(target_os = "linux")]

use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const OUTPUT: &str = "file:capture";
const PLUGIN_ID: &str = "com.test.lyrics";

/// A source in bash with three tracks: one it has lyrics for, one it has
/// none for, and one it fails on. `@ORIGIN@` is where their audio is.
const PLUGIN: &str = r#"#!/usr/bin/bash
while IFS= read -r line; do
  (
    id=$(printf '%s' "$line" | sed -E 's/.*"id":([0-9]+).*/\1/')
    answer() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$1"; }
    case "$line" in
      *'"method":"initialize"'*) answer '{"protocol":1,"capabilities":{"home":true,"library":["playlists"],"track_lyrics":1}}' ;;
      *'"method":"home"'*) answer '{"shelves":[]}' ;;
      *'"method":"library.list"'*) answer '{"items":[{"kind":"playlist","ref":"playlist:1","title":"Sung","tracks":3}],"total":1}' ;;
      *'"method":"playlist.get"'*) answer '{"playlist":{"kind":"playlist","ref":"playlist:1","title":"Sung"},"tracks":[{"kind":"track","ref":"track:found","title":"Source Found","artist":"Band","duration_ms":100},{"kind":"track","ref":"track:none","title":"Source None","artist":"Band","duration_ms":100},{"kind":"track","ref":"track:error","title":"Source Error","artist":"Band","duration_ms":100}]}' ;;
      *'"method":"track.resolve"'*) answer '{"url":"@ORIGIN@/audio.wav","format":{"codec":"wav"}}' ;;
      *'"method":"track.lyrics"'*)
        case "$line" in
          *'"ref":"track:found"'*)
            if [[ "$line" == *'"language":"fr"'* ]]; then
              answer '{"status":"found","lyrics":{"format":"document","document":{"schema":1,"timing":"line","lines":[{"start_ms":50,"text":"From the source"}],"layers":[{"kind":"translation","language":"fr","lines":[{"line":0,"text":"De la source"}]}]}},"fingerprint":{"duration_ms":100}}'
            else
              answer '{"status":"found","lyrics":{"format":"lrc","text":"[00:00.05]From the source"},"fingerprint":{"duration_ms":100}}'
            fi ;;
          *'"ref":"track:none"'*) answer '{"status":"none"}' ;;
          *) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"The session ended"}}\n' "$id" ;;
        esac ;;
      *'"method":"inspect"'*|*'"method":"tick"'*) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"No compatibility methods"}}\n' "$id" ;;
      *) answer '{}' ;;
    esac
  ) &
done
wait
"#;

/// A short WAV that says what song it is, in its INFO chunk.
fn wave(title: &str, artist: &str) -> Vec<u8> {
    let frames = 4_410u32;
    let data = frames * 4;
    let mut info = b"INFO".to_vec();
    for (id, value) in [(b"INAM", title), (b"IART", artist)] {
        let mut text = value.as_bytes().to_vec();
        text.push(0);
        info.extend_from_slice(id);
        info.extend_from_slice(&(text.len() as u32).to_le_bytes());
        if text.len() % 2 == 1 {
            text.push(0);
        }
        info.extend_from_slice(&text);
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(4 + 24 + 8 + data + 8 + info.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&44_100u32.to_le_bytes());
    out.extend_from_slice(&176_400u32.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        let v = (i % 3_000) as i16;
        out.extend_from_slice(&v.to_le_bytes());
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"LIST");
    out.extend_from_slice(&(info.len() as u32).to_le_bytes());
    out.extend_from_slice(&info);
    out
}

fn song(dir: &Path, title: &str) -> String {
    let path: PathBuf = dir.join(format!("{title}.wav"));
    std::fs::write(&path, wave(title, "Someone")).unwrap();
    path.display().to_string()
}

/// The stand-in service: the questions it was asked, in order.
struct Service {
    origin: String,
    asked: Arc<Mutex<Vec<Value>>>,
    /// The translations asked for, as they came.
    translated: Arc<Mutex<Vec<Value>>>,
    romanized: Arc<Mutex<Vec<Value>>>,
    rejected: Arc<Mutex<Vec<Value>>>,
}

impl Service {
    fn asked_about(&self, title: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|q| q["track"]["title"] == title).count()
    }

    fn translations_asked(&self) -> usize {
        self.translated.lock().unwrap().len()
    }

    fn translation_question(&self, index: usize) -> Value {
        self.translated.lock().unwrap().get(index).cloned().unwrap_or_default()
    }

    fn question_about(&self, title: &str) -> Value {
        self.asked.lock().unwrap().iter().find(|q| q["track"]["title"] == title).cloned().unwrap_or_default()
    }
}

/// Answers the contract by the title asked: "Slow" takes its time, "Missing"
/// has none, "Broken" fails, anything else is found. A translation is each
/// line with "Translated: " in front. It also hands out the audio of the
/// source's tracks.
fn serve() -> Service {
    let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let origin = format!("http://{}", server.server_addr().to_ip().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let translated = Arc::new(Mutex::new(Vec::new()));
    let romanized = Arc::new(Mutex::new(Vec::new()));
    let rejected = Arc::new(Mutex::new(Vec::new()));
    let audio = Arc::new(wave("", ""));
    for _ in 0..4 {
        let (server, asked, translated, romanized, rejected, audio) = (server.clone(), asked.clone(), translated.clone(), romanized.clone(), rejected.clone(), audio.clone());
        std::thread::spawn(move || {
            while let Ok(mut request) = server.recv() {
                if request.method() == &tiny_http::Method::Get {
                    let range = request.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.to_string());
                    let _ = match range.and_then(|r| chilpa_cast::media_server::range(&r, audio.len() as u64)) {
                        Some((start, length)) => {
                            let header = tiny_http::Header::from_bytes("Content-Range", format!("bytes {start}-{}/{}", start + length - 1, audio.len())).unwrap();
                            request.respond(tiny_http::Response::from_data(audio[start as usize..(start + length) as usize].to_vec()).with_status_code(206).with_header(header))
                        }
                        None => request.respond(tiny_http::Response::from_data(audio.to_vec())),
                    };
                    continue;
                }
                let mut body = String::new();
                let _ = request.as_reader().read_to_string(&mut body);
                let question: Value = serde_json::from_str(&body).unwrap_or_default();
                if request.url().ends_with("/v1/lyrics/reject") {
                    rejected.lock().unwrap().push(question);
                    let _ = request.respond(tiny_http::Response::from_string(r#"{"schema":1,"status":"rejected"}"#));
                    continue;
                }
                if request.url().ends_with("/v1/lyrics/translate") {
                    translated.lock().unwrap().push(question.clone());
                    let lines: Vec<Value> = question["lines"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .enumerate()
                        .map(|(i, text)| json!({"line": i, "text": format!("Translated: {}", text.as_str().unwrap_or_default())}))
                        .collect();
                    let answer = json!({"schema": 1, "status": "found", "layer": {"kind": "translation", "language": question["language"], "provider": "fixture", "lines": lines}});
                    let _ = request.respond(tiny_http::Response::from_string(answer.to_string()).with_status_code(200));
                    continue;
                }
                if request.url().ends_with("/v1/lyrics/romanize") {
                    romanized.lock().unwrap().push(question.clone());
                    let lines: Vec<Value> = question["lines"].as_array().unwrap().iter().enumerate()
                        .map(|(line, _)| json!({ "line": line, "text": "Tōkyō" })).collect();
                    let answer = json!({ "schema": 1, "status": "found", "layer": {
                        "kind": "romanization", "language": "ja-Latn-hepburn", "provider": "fixture", "lines": lines } });
                    let _ = request.respond(tiny_http::Response::from_string(answer.to_string()));
                    continue;
                }
                let title = question["track"]["title"].as_str().unwrap_or_default().to_string();
                asked.lock().unwrap().push(question.clone());
                let (status, answer) = if title.starts_with("Slow") {
                    std::thread::sleep(Duration::from_millis(1_200));
                    (200, found(&question))
                } else if title.starts_with("Missing") {
                    (200, json!({"schema": 1, "status": "none"}))
                } else if title.starts_with("Broken") {
                    (503, json!({"schema": 1, "error": "The lyrics providers could not be asked"}))
                } else {
                    (200, found(&question))
                };
                let _ = request.respond(tiny_http::Response::from_string(answer.to_string()).with_status_code(status));
            }
        });
    }
    Service { origin, asked, translated, romanized, rejected }
}

fn found(question: &Value) -> Value {
    let track = &question["track"];
    let alternate = question["preferences"]["providers"].as_array().is_some_and(|providers| !providers.iter().any(|p| p == "lrclib"));
    let text = format!("{} for {}", if alternate { "Another answer" } else { "From the service" }, track["title"].as_str().unwrap_or_default());
    let fingerprint = chilpa_lyrics::cache::result_id(&chilpa_lyrics::lrc::parse(&text));
    json!({"schema": 1, "status": "found", "document": {
        "schema": 1, "timing": "line",
        "lines": [{"start_ms": 50, "text": text}],
        "source": {"provider": if alternate { "qq" } else { "lrclib" }, "name": "Fixture Lyrics", "result_id":fingerprint,
            "claim": {"title": track["title"], "artist": track["artist"], "duration_ms": track["duration_ms"]}},
    }})
}

/// Plays one entry and waits for its lyrics: the text and who gave it.
/// `None` when none show in that time.
///
/// The capture plays the short track out before its lyrics arrive, and a
/// queue that runs out leaves the player empty. A stop-after mark on it
/// keeps it in view once it ends, so it stays the track the lyrics, the
/// cache and the source changes below are about.
fn lyrics_of(chilpa: &mut chilpa_api::Chilpa, path: &str, title: &str, wait: Duration) -> Option<(String, String)> {
    chilpa.play_tracks(&[path.to_string()], OUTPUT, false);
    assert!(chilpa.set_stop_after(Some(0)), "the track is held once it ends");
    let deadline = Instant::now() + wait;
    loop {
        let now = chilpa.poll();
        if now.title == title && !now.lyrics.is_empty() {
            return Some((now.lyrics.join("\n"), now.lyrics_source.clone()));
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Asks every source for the lyrics shown and waits for all: their ids, the
/// one shown with a star.
fn sources_of(chilpa: &mut chilpa_api::Chilpa, wait: Duration) -> Vec<String> {
    let shown: Value = serde_json::from_str(&chilpa.lyrics_json()).unwrap();
    assert!(chilpa.look_for_lyrics_sources(shown["revision"].as_str().unwrap()));
    let deadline = Instant::now() + wait;
    loop {
        let found: Value = serde_json::from_str(&chilpa.lyrics_sources_json()).unwrap();
        if found["looking"] == false {
            assert_eq!(found["failed"], false, "{found}");
            return found["sources"].as_array().unwrap().iter()
                .map(|source| format!("{}{}", source["id"].as_str().unwrap(), if source["current"] == true { "*" } else { "" })).collect();
        }
        assert!(Instant::now() < deadline, "the sources did not answer: {found}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Chooses one of the sources found and waits until its lyrics are shown.
fn switch_to(chilpa: &mut chilpa_api::Chilpa, id: &str, wait: Duration) {
    let shown: Value = serde_json::from_str(&chilpa.lyrics_json()).unwrap();
    assert!(chilpa.choose_lyrics_source(shown["revision"].as_str().unwrap(), id), "{id}");
    let deadline = Instant::now() + wait;
    loop {
        chilpa.poll();
        let found: Value = serde_json::from_str(&chilpa.lyrics_sources_json()).unwrap();
        if found["sources"].as_array().unwrap().iter().any(|source| source["id"] == id && source["current"] == true) { return; }
        assert!(Instant::now() < deadline, "{id} was not shown: {found}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn lyrics_come_from_the_file_the_source_or_the_service_in_that_order() {
    let dir = std::env::temp_dir().join(format!("chilpa-api-lyrics-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("music")).unwrap();
    let service = serve();
    std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    std::env::set_var("XDG_CACHE_HOME", dir.join("cache"));
    // The test changes a preference: it must not be the one of whoever runs it.
    std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
    std::env::set_var("CHILPA_LYRICS_SERVICE", &service.origin);
    let music = dir.join("music");
    let long = Duration::from_secs(10);

    let mut chilpa = chilpa_api::Chilpa::new();
    let said = |chilpa: &chilpa_api::Chilpa| serde_json::from_str::<Value>(&chilpa.lyrics_json()).unwrap_or_default();
    assert_eq!(chilpa.lyrics_json(), "", "with nothing playing there is nothing to say about lyrics");

    let rows = chilpa.settings_rows("integrations", &Default::default()).0;
    assert!(!rows.iter().any(|row| row.key == "integrations.lyrics.plugin"));
    assert_eq!(rows.iter().find(|row| row.key == "integrations.lyrics.translate").unwrap().value, "true");
    assert!(!rows.iter().any(|row| matches!(row.key.as_str(), "integrations.lyrics.provider.musixmatch" | "integrations.lyrics.provider.amll")));
    // I test lookups independently, then enable translation below.
    assert!(chilpa.adjust("integrations.lyrics.translate", "false"));

    // What came with the file wins, and nobody is asked.
    let local = song(&music, "Local Song");
    std::fs::write(music.join("Local Song.lrc"), "[00:00.05]From next door\n").unwrap();
    let (text, source) = lyrics_of(&mut chilpa, &local, "Local Song", long).expect("the file next to the track");
    assert_eq!(text, "From next door");
    assert_ne!(source, "Fixture Lyrics");
    assert_eq!(service.asked_about("Local Song"), 0, "a track with its own lyrics is not looked up");

    // A file with none is looked up at the service, with all that is known.
    let remote = song(&music, "Remote Song");
    let (text, source) = lyrics_of(&mut chilpa, &remote, "Remote Song", long).expect("the service has them");
    assert_eq!(text, "From the service for Remote Song");
    assert_eq!(source, "Fixture Lyrics", "the screen says who the service says gave them");
    assert_eq!(service.asked_about("Remote Song"), 1);
    let question = service.question_about("Remote Song");
    assert_eq!(question["preferences"]["providers"], json!(["lrclib", "netease", "qq", "kugou"]));
    assert_eq!(question["track"]["artist"], "Someone");
    assert_eq!(question["track"]["duration_ms"], 100, "the length goes with the names");
    assert!(question["preferences"]["language"].is_string(), "and the language a translation is wanted in");
    assert_eq!(said(&chilpa)["status"], "found");
    assert_eq!(said(&chilpa)["source"], "Fixture Lyrics");
    assert_eq!(said(&chilpa)["translation"], Value::Null, "these lyrics carry no translation");
    // The second time they come from Chilpa's own cache.
    lyrics_of(&mut chilpa, &remote, "Remote Song", long).expect("still there");
    assert_eq!(service.asked_about("Remote Song"), 1, "found lyrics are remembered");

    // I disabled translation above. On, lyrics that carry none in the
    // reader's language are sent to the service for one; it arrives after
    // the lyrics, in the same place, and is remembered with them.
    assert_eq!(service.translations_asked(), 0);
    let translate_row = |chilpa: &mut chilpa_api::Chilpa| chilpa.settings_rows("integrations", &Default::default()).0.into_iter().find(|row| row.key == "integrations.lyrics.translate").expect("the toggle is in Settings");
    assert_eq!(translate_row(&mut chilpa).value, "false", "the explicit opt-out is kept");
    assert!(chilpa.adjust("integrations.lyrics.translate", "true"), "the toggle takes its value from Settings");
    assert_eq!(translate_row(&mut chilpa).value, "true");
    let deadline = Instant::now() + long;
    loop {
        chilpa.poll();
        let now = said(&chilpa);
        if now["translation"] == 0 {
            assert_eq!(now["document"]["layers"][0]["lines"][0]["text"], "Translated: From the service for Remote Song");
            break;
        }
        assert!(Instant::now() < deadline, "the translation never arrived: {now}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(service.translations_asked(), 1);
    let question = service.translation_question(0);
    assert_eq!(question["lines"][0], "From the service for Remote Song", "the lines go as shown");
    assert!(question["language"].is_string(), "with the language wanted");
    lyrics_of(&mut chilpa, &remote, "Remote Song", long).expect("still there");
    let deadline = Instant::now() + long;
    while said(&chilpa)["translation"] != 0 {
        chilpa.poll();
        assert!(Instant::now() < deadline, "the remembered translation did not come back");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(service.translations_asked(), 1, "a translation is remembered");
    assert!(chilpa.adjust("integrations.lyrics.translate", "false"));
    assert_eq!(translate_row(&mut chilpa).value, "false");

    // Pronunciation is independently opt-in. Its generated layer preserves repeated lines and timing.
    let pronunciation = song(&music, "Pronunciation Song");
    std::fs::write(Path::new(&pronunciation).with_extension("ttml"), r#"<tt xmlns="http://www.w3.org/ns/ttml"
        xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xml:lang="ja"><body><div>
        <p begin="0.05" end="0.08">東京<span ttm:role="x-translation" xml:lang="en">Tokyo</span></p>
        <p begin="0.08" end="0.10">東京<span ttm:role="x-translation" xml:lang="en">Tokyo</span></p>
        </div></body></tt>"#).unwrap();
    assert_eq!(chilpa.settings_rows("integrations", &Default::default()).0.iter()
        .find(|row| row.key == "integrations.lyrics.romanize").unwrap().value, "false");
    lyrics_of(&mut chilpa, &pronunciation, "Pronunciation Song", long).expect("original Japanese lyrics");
    assert_eq!(said(&chilpa)["romanization"], Value::Null);
    assert!(service.romanized.lock().unwrap().is_empty());
    assert_eq!(said(&chilpa)["translation"], 0);
    let before_toggle = said(&chilpa)["document"].clone();
    assert!(chilpa.adjust("integrations.lyrics.romanize", "true"));
    assert_eq!(said(&chilpa)["status"], "found", "enrichment never blanks the visible lyrics");
    assert_eq!(said(&chilpa)["document"], before_toggle, "the toggle preserves translation and timing immediately");
    assert_eq!(said(&chilpa)["translation"], 0);
    let deadline = Instant::now() + long;
    loop {
        chilpa.poll();
        let current = said(&chilpa);
        if current["romanization"] == 1 {
            assert_eq!(current["document"]["lines"][0]["text"], "東京");
            assert_eq!(current["document"]["lines"][0]["start_ms"], 50);
            assert_eq!(current["document"]["lines"][1]["start_ms"], 80);
            assert_eq!(current["document"]["layers"][1]["lines"][1]["text"], "Tōkyō");
            assert_eq!(current["translation"], 0);
            assert_eq!(current["document"]["layers"][0], before_toggle["layers"][0]);
            break;
        }
        assert!(Instant::now() < deadline, "pronunciation did not arrive: {current}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(service.romanized.lock().unwrap().len(), 1);
    assert_eq!(service.romanized.lock().unwrap()[0]["lines"], json!(["東京", "東京"]));
    assert!(chilpa.adjust("integrations.lyrics.romanize", "false"));
    assert!(said(&chilpa)["romanization"].is_null());
    assert_eq!(said(&chilpa)["status"], "found");
    assert_eq!(said(&chilpa)["translation"], 0, "hiding pronunciation keeps the translation available");
    assert!(chilpa.adjust("integrations.offline", "true"));
    assert!(chilpa.adjust("integrations.lyrics.romanize", "true"));
    let deadline = Instant::now() + long;
    loop {
        chilpa.poll();
        if said(&chilpa)["romanization"] == 1 { break; }
        assert!(Instant::now() < deadline, "cached pronunciation did not return offline");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(service.romanized.lock().unwrap().len(), 1);
    assert!(chilpa.adjust("integrations.lyrics.romanize", "false"));
    assert!(chilpa.adjust("integrations.offline", "false"));
    lyrics_of(&mut chilpa, &remote, "Remote Song", long).expect("return to the prior track");

    // I can opt out completely, including the file and the cache.
    assert!(chilpa.adjust("integrations.lyrics.enabled", "false"));
    assert_eq!(chilpa.lyrics_json(), "");
    assert!(lyrics_of(&mut chilpa, &local, "Local Song", Duration::from_millis(200)).is_none());
    assert_eq!(chilpa.lyrics_json(), "");
    assert!(chilpa.poll().lyrics.is_empty());
    assert!(chilpa.adjust("integrations.lyrics.enabled", "true"));
    lyrics_of(&mut chilpa, &local, "Local Song", long).expect("local lyrics return after opting back in");
    assert!(chilpa.adjust("integrations.offline", "true"));
    assert!(!chilpa_api::network_allowed(&service.origin));
    assert!(lyrics_of(&mut chilpa, &local, "Local Song", long).is_some(), "local playback and lyrics work offline");
    assert!(lyrics_of(&mut chilpa, &remote, "Remote Song", long).is_some(), "cached lyrics work offline");
    assert_eq!(service.asked_about("Remote Song"), 1);
    let network: Value = serde_json::from_str(&chilpa.artist_network("Offline Artist")).unwrap();
    assert_eq!(network["enabled"], false);
    chilpa.cast_picker(true);
    assert_eq!(serde_json::from_str::<Value>(&chilpa.cast_json()).unwrap()["searching"], false);
    assert!(chilpa.adjust("integrations.offline", "false"));
    assert!(chilpa_api::network_allowed(&service.origin));
    assert!(chilpa.adjust("integrations.proxy.enabled", "false"));
    assert!(!chilpa_api::network_allowed("https://api.chilpa.app/lastfm"));
    assert!(chilpa.adjust("integrations.musicbrainz.enabled", "false"));
    assert!(!chilpa_api::network_allowed("https://musicbrainz.org/ws/2"));
    assert!(chilpa_api::network_allowed("https://example.org/music"));
    assert_eq!(serde_json::from_str::<Value>(&chilpa.artist_network("Offline Artist")).unwrap()["enabled"], false);
    assert!(chilpa.adjust("integrations.proxy.enabled", "true"));
    assert!(chilpa.adjust("integrations.musicbrainz.enabled", "true"));

    // Clearing the cache from Settings forgets them, and what plays is
    // looked up again at once.
    let said_after = chilpa.maintain("library.lyricsCache").expect("the lyrics take their own button");
    assert!(said_after.contains('1'), "it says how many it forgot: {said_after}");
    assert!(chilpa.maintain("library.nobodys").is_none(), "a button nobody takes is said to be nobody's");
    let deadline = Instant::now() + long;
    while service.asked_about("Remote Song") < 2 {
        chilpa.poll();
        assert!(Instant::now() < deadline, "the lyrics of what plays were not looked up again");
        std::thread::sleep(Duration::from_millis(20));
    }
    lyrics_of(&mut chilpa, &remote, "Remote Song", long).expect("found again");
    assert_eq!(service.asked_about("Remote Song"), 2, "and remembered again");

    // A track skipped before its lyrics arrive never shows them on the next.
    let slow = song(&music, "Slow Song");
    let quick = song(&music, "Quick Song");
    chilpa.play_tracks(&[slow], OUTPUT, false);
    let deadline = Instant::now() + long;
    while service.asked_about("Slow Song") == 0 {
        chilpa.poll();
        assert!(Instant::now() < deadline, "the slow song was never looked up");
        std::thread::sleep(Duration::from_millis(10));
    }
    let (text, _) = lyrics_of(&mut chilpa, &quick, "Quick Song", long).expect("the next track's lyrics");
    assert_eq!(text, "From the service for Quick Song");
    let until = Instant::now() + Duration::from_millis(1_800);
    while Instant::now() < until {
        let now = chilpa.poll();
        assert!(!now.lyrics.join("\n").contains("Slow Song"), "lyrics that arrived late were shown over another track");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Every source that has the lyrics is offered, and the listener switches
    // between them without a report.
    let changing = song(&music, "Changing Song");
    lyrics_of(&mut chilpa, &changing, "Changing Song", long).unwrap();
    let reports_before = service.rejected.lock().unwrap().len();
    assert_eq!(sources_of(&mut chilpa, long), ["lrclib*", "qq"], "the one shown is marked, and those without the song are not there");
    let asked = service.asked_about("Changing Song");
    for provider in ["qq", "lrclib", "qq"] {
        switch_to(&mut chilpa, provider, long);
        assert_eq!(said(&chilpa)["document"]["source"]["provider"], provider);
    }
    assert_eq!(sources_of(&mut chilpa, long), ["lrclib", "qq*"]);
    let (text, _) = lyrics_of(&mut chilpa, &changing, "Changing Song", long).unwrap();
    assert_eq!(text, "Another answer for Changing Song", "the one chosen is the one next time");
    assert_eq!(service.asked_about("Changing Song"), asked, "switching asks nobody again");
    assert_eq!(service.rejected.lock().unwrap().len(), reports_before);

    // Rejecting visible lyrics clears them, reports the original result
    // and requests another provider without changing saved preferences.
    let rejected = song(&music, "Rejected Song");
    lyrics_of(&mut chilpa, &rejected, "Rejected Song", long).unwrap();
    let original = said(&chilpa);
    assert!(chilpa.reject_lyrics(original["revision"].as_str().unwrap()));
    assert_eq!(said(&chilpa)["status"], "searching");
    assert!(chilpa.poll().lyrics.is_empty());
    let deadline = Instant::now() + long;
    loop {
        chilpa.poll();
        if said(&chilpa)["status"] == "found" { break; }
        assert!(Instant::now() < deadline, "the alternative lyrics never arrived: {}", said(&chilpa));
        std::thread::sleep(Duration::from_millis(20));
    }
    let alternative = said(&chilpa);
    assert_eq!(alternative["document"]["lines"][0]["text"], "Another answer for Rejected Song");
    assert_eq!(alternative["document"]["source"]["provider"], "qq");
    let report = service.rejected.lock().unwrap()[0].clone();
    assert_eq!(report["track"]["title"], "Rejected Song");
    assert_eq!(report["provider"], "lrclib");
    assert_eq!(report["fingerprint"], original["document"]["source"]["result_id"]);
    assert!(report.get("document").is_none(), "the report sends no lyric text");
    assert!(!chilpa.reject_lyrics(original["revision"].as_str().unwrap()), "the old panel cannot reject its replacement");
    lyrics_of(&mut chilpa, &rejected, "Rejected Song", long).unwrap();
    assert_eq!(service.asked_about("Rejected Song"), 2, "the alternative is cached");

    // "None" is remembered; a failure is asked again.
    for (title, twice) in [("Missing Song", 1), ("Broken Song", 2)] {
        let path = song(&music, title);
        for expected in [1, twice] {
            assert!(lyrics_of(&mut chilpa, &path, title, Duration::from_millis(900)).is_none(), "{title} has no lyrics to show");
            assert_eq!(service.asked_about(title), expected, "{title}");
            let status = if title == "Broken Song" { "failed" } else { "none" };
            assert_eq!(said(&chilpa)["status"], status, "{title}: a failed lookup stays distinct from confirmed absence");
        }
    }

    // A source's own tracks.
    let folder = chilpa_api::Chilpa::plugins_dir().join(PLUGIN_ID);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.json"), format!(r#"{{"id": "{PLUGIN_ID}", "name": "Sung Source", "version": "0.1.0",
        "api_version": 1, "kind": "source", "runtime": "process", "capabilities": [{{"type":"register_source"}},{{"type":"register_panel"}}]}}"#)).unwrap();
    std::fs::write(folder.join("plugin"), PLUGIN.replace("@ORIGIN@", &service.origin)).unwrap();
    std::fs::set_permissions(folder.join("plugin"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(chilpa.load_plugins(), 0, "nothing runs before it is approved");
    assert_eq!(chilpa.approve_plugin(PLUGIN_ID), 1);

    let deadline = Instant::now() + long;
    let playlist = loop {
        let sidebar: Value = serde_json::from_str(&chilpa.sidebar_playlists("")).unwrap();
        if let Some(id) = sidebar["playlists"].as_array().unwrap().iter().find(|p| p["name"] == "Sung").and_then(|p| p["id"].as_i64()) {
            break id;
        }
        assert!(Instant::now() < deadline, "the source's playlist did not reach the sidebar");
        std::thread::sleep(Duration::from_millis(50));
    };
    let rows = loop {
        let rows = chilpa.album_track_rows(playlist);
        if rows.len() == 3 {
            break rows;
        }
        assert!(Instant::now() < deadline, "the source's tracks did not load");
        std::thread::sleep(Duration::from_millis(50));
    };
    let path_of = |title: &str| rows.iter().find(|r| r.title == title).map(|r| r.path.clone()).unwrap();

    // The source has them: they win, though the service has lyrics too.
    let (text, source) = lyrics_of(&mut chilpa, &path_of("Source Found"), "Source Found", long).expect("the source's lyrics");
    assert_eq!(text, "From the source");
    assert_eq!(source, "Sung Source");
    assert_eq!(said(&chilpa)["translation"], Value::Null);

    // The plugin's own are one more to switch from, and back to.
    let reports_before = service.rejected.lock().unwrap().len();
    assert_eq!(sources_of(&mut chilpa, long), [&format!("{PLUGIN_ID}*"), "lrclib", "qq"]);
    switch_to(&mut chilpa, "lrclib", long);
    assert_eq!(said(&chilpa)["source"], "Fixture Lyrics");
    switch_to(&mut chilpa, PLUGIN_ID, long);
    assert_eq!(said(&chilpa)["source"], "Sung Source");
    assert_eq!(service.rejected.lock().unwrap().len(), reports_before);

    // Another language for the translation asks the source again, and the
    // translation it gives is the one offered.
    chilpa.remember_preference("ui.lyrics.translation", "fr");
    let deadline = Instant::now() + long;
    loop {
        chilpa.poll();
        let now = said(&chilpa);
        if now["translation"] == 0 {
            assert_eq!(now["document"]["layers"][0]["lines"][0]["text"], "De la source");
            break;
        }
        assert!(Instant::now() < deadline, "the translation never arrived: {now}");
        std::thread::sleep(Duration::from_millis(20));
    }
    // Back to the window's own language, and the source is asked once more;
    // the next track waits for that answer so it is not taken for its own.
    chilpa.remember_preference("ui.lyrics.translation", "auto");
    let deadline = Instant::now() + long;
    loop {
        chilpa.poll();
        let now = said(&chilpa);
        if now["status"] == "found" && now["translation"].is_null() {
            break;
        }
        assert!(Instant::now() < deadline, "the lyrics never came back in the first language: {now}");
        std::thread::sleep(Duration::from_millis(20));
    }

    // The source has none: the service's show.
    let (text, source) = lyrics_of(&mut chilpa, &path_of("Source None"), "Source None", long).expect("the service's lyrics");
    assert_eq!(text, "From the service for Source None");
    assert_eq!(source, "Fixture Lyrics");

    // The source fails: the service's show, and the track plays all the same.
    let (text, _) = lyrics_of(&mut chilpa, &path_of("Source Error"), "Source Error", long).expect("the service's lyrics");
    assert_eq!(text, "From the service for Source Error");
    assert!(chilpa.now_playing().error.is_empty(), "{}", chilpa.now_playing().error);

    chilpa.stop();
    let _ = std::fs::remove_dir_all(dir);
}
