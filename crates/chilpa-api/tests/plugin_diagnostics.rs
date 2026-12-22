//! A plugin and its helper that say everything they should not, followed to
//! every place a person can read, copy or send it. The work is done in a
//! child process, so what it prints is checked too; the upload goes to a
//! server of this test and nowhere else. Every value here is invented.
#![cfg(target_os = "linux")]

use chilpa_api::developer::{self, logs};
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

const ID: &str = "org.fixture.source";
const BROKEN: &str = "org.fixture.broken";
/// The helper's key, which Chilpa learns when it starts.
const KEY: &str = "Zq8vT2mWc5RyLp0sXe7bNd4GhKj9UaFo3iQ1tVxMzBw";

/// What must be nowhere, by the way it takes to try to get out.
const SENTINELS: &[&str] = &[
    KEY, "Zq8vT2mWc5Ry", // the key, whole and cut
    "stderrsentinel", "noticesentinel", "messagesentinel", "datasentinel", "helpersentinel", // unknown words
    "88123456", "jo.kestrel", "fixture.invalid", "jokestrel", "Kestrel", "192.168.7.41",
    "3f2b8c1e-5d4a-4e6f-9a7b-0c1d2e3f4a5b",
    "startupsentinel", "playbacksentinel", "previoussentinel", // in the logs that are read
    "connectionsentinel", "launchersentinel", "metricssentinel", "cookiesentinel", "loginsentinel", "othersentinel", // in the files that are not
];

const PLUGIN: &str = r#"#!/usr/bin/bash
printf 'token=\nstderrsentinel\n{"event":"login","user":{"id":88123456,"name":"Jo Kestrel"}}\nready after 3 attempts\n' >&2
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -E 's/.*"id":([0-9]+).*/\1/')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","method":"log","params":{"message":"password: noticesentinel"}}\n'
      printf '{"jsonrpc":"2.0","method":"log","params":{"message":"library request started"}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocol":1,"capabilities":{}}}\n' "$id" ;;
    *'"method":"library.list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"HTTP 503 from https://api.fixture.invalid/x?user_id=88123456 while loading the library for messagesentinel","data":{"kind":"service_outage","detail":"datasentinel"}}}\n' "$id" ;;
    *) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"method not found"}}\n' "$id" ;;
  esac
done
"#;

const HELPER: &str = r#"#!/bin/sh
printf 'listening key:%s\n{"key":"%s"}\nlisten 192.168.7.41:8096 helpersentinel\nbrowser started in 812 ms\n' KEY KEY >&2
printf '{"protocol":1,"port":12345,"key":"%s"}\n' KEY
cat >/dev/null
"#;

fn install(id: &str, capabilities: &str, plugin: &str) -> std::path::PathBuf {
    let folder = chilpa_api::Chilpa::plugins_dir().join(id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.json"), format!(r#"{{"id":"{id}","name":"Fixture","version":"0.1.9","api_version":1,"kind":"source","runtime":"process","capabilities":[{capabilities}]}}"#)).unwrap();
    program(&folder.join("plugin"), plugin);
    folder
}

fn program(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// What a helper keeps beside its data, with the first log a link to its key.
fn helper_folder(id: &str) -> std::path::PathBuf {
    let folder = chilpa_dirs::data().join("plugin-desktop").join(id);
    std::fs::create_dir_all(folder.join("profile")).unwrap();
    for (name, text) in [("key", KEY), ("connection.json", r#"{"key":"connectionsentinel"}"#), ("launcher.json", "ready launchersentinel"),
        ("metrics.json", "ready metricssentinel"), ("profile/cookies.sqlite", "ready cookiesentinel"), ("profile/logins.json", "ready loginsentinel"),
        ("other.log", "ready othersentinel")] {
        std::fs::write(folder.join(name), text).unwrap();
    }
    std::fs::write(folder.join("playback.log"), format!("2026-12-22T04:12:33Z {{\"event\": \"capture_failed\", \"error\": \"playbacksentinel\", \"key\": \"{KEY}\"}}\n")).unwrap();
    std::fs::write(folder.join("playback.previous.log"), "2026-12-21T04:12:33Z {\"event\": \"capture_started\", \"path\": \"C:\\\\Users\\\\Jo Kestrel\\\\previoussentinel\"}\n").unwrap();
    folder
}

/// Posts to a server of this test and gives back the address it received.
fn post_locally(body: &str, received: &Path) -> Option<(u16, Vec<u8>)> {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let place = server.local_addr().unwrap();
    let file = received.to_path_buf();
    let answering = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut request = BufReader::new(stream.try_clone().unwrap());
        let mut length = 0;
        loop {
            let mut line = String::new();
            request.read_line(&mut line).unwrap();
            if let Some(size) = line.strip_prefix("Content-Length: ") { length = size.trim().parse().unwrap(); }
            if line.trim().is_empty() { break; }
        }
        let mut body = vec![0; length];
        request.read_exact(&mut body).unwrap();
        std::fs::write(file, body).unwrap();
        stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"link\":\"https://bpa.st/FIXTURE\"}").unwrap();
    });
    let mut stream = std::net::TcpStream::connect(place).unwrap();
    write!(stream, "POST /api/v1/paste HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    answering.join().unwrap();
    let start = answer.windows(4).position(|four| four == b"\r\n\r\n").unwrap() + 4;
    Some((200, answer[start..].to_vec()))
}

/// The child: runs the plugins and leaves in `out` what each way out gives.
#[test]
fn fixture_child() {
    let Some(out) = std::env::var_os("CHILPA_DIAGNOSTICS_FIXTURE").map(std::path::PathBuf::from) else { return };
    logs::initialize();
    let folder = install(ID, r#"{"type":"register_source"},{"type":"network","domains":["fixture.invalid"]},{"type":"desktop_companion","entry":"helper"}"#, PLUGIN);
    program(&folder.join("helper"), &HELPER.replace("KEY", KEY));
    let own = helper_folder(ID);
    symlink(own.join("key"), own.join("startup.log")).unwrap();
    // One that never starts, whose helper left its log the last time.
    install(BROKEN, r#"{"type":"register_source"}"#, "#!/usr/bin/bash\necho 'cannot start: messagesentinel' >&2\nexit 3\n");
    std::fs::write(helper_folder(BROKEN).join("startup.log"), "2026-12-22 04:12:33 -0600\n   0.010s started pid=4821\n   8.000s failed error=TimeoutError: startupsentinel browser timed out\n").unwrap();

    let mut chilpa = chilpa_api::Chilpa::new();
    chilpa.load_plugins();
    chilpa.approve_plugin(ID);
    chilpa.approve_plugin(BROKEN);
    chilpa.native_call(ID, "library.list", json!({}), Duration::from_secs(5)).unwrap_err();
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until && !["ready after", "browser started", "cannot start", "library request"].iter().all(|said| logs::export().contains(said)) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let document = chilpa.developer_document("{}", "", "");
    let keep = |name: &str, text: &str| std::fs::write(out.join(name), text).unwrap();
    let shown = logs::document("all", "");
    keep("window", &shown);
    keep("copy-all", &logs::text_of(&shown));
    keep("export", &logs::export());
    keep("report", &developer::report(&document));
    developer::save_report(&out.join("saved-report"), &developer::report(&document)).unwrap();
    let bundle = developer::bundle(&document);
    keep("bundle", &bundle);
    assert_eq!(developer::upload_with(&bundle, |body| post_locally(body, &out.join("uploaded"))).as_deref(), Ok("https://bpa.st/FIXTURE"));
    // The body holds the reviewed text and nothing else of ours.
    let body: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("uploaded")).unwrap()).unwrap();
    assert_eq!(body["files"][0]["content"], bundle);
    // A text that did not come out clean does not leave.
    for refused in [format!("{bundle}{KEY}"), "open /home/jokestrel/x".into()] {
        assert!(developer::upload_with(&refused, |_| panic!("nothing is posted")).is_err());
        assert!(developer::save_report(&out.join("refused"), &refused).is_err());
    }
    // The file on the disk.
    let log = std::fs::read_to_string(chilpa_dirs::cache().join("diagnostics/application.log")).unwrap();
    keep("disk", &log);
}

#[test]
fn nothing_a_plugin_or_its_helper_says_gets_out_and_what_helps_does() {
    let root = tempfile::tempdir().unwrap();
    let out = root.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child.args(["--exact", "fixture_child", "--nocapture"]).env("CHILPA_DIAGNOSTICS_FIXTURE", &out);
    for (name, value) in chilpa_dirs::profile_environment(&root.path().join("profile")) { child.env(name, value); }
    let child = child.output().unwrap();
    let printed = format!("{}{}", String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
    assert!(child.status.success(), "{printed}");
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let outputs = ["window", "copy-all", "export", "report", "saved-report", "bundle", "uploaded", "disk"];
    for (name, text) in outputs.iter().map(|name| (*name, read(name))).chain([("terminal", printed)]) {
        for sentinel in SENTINELS { assert!(!text.contains(sentinel), "{name} has {sentinel}:\n{text}"); }
    }
    // Which plugin, what was asked, the code and why.
    for name in outputs {
        let text = read(name);
        for needed in [ID, "operation=library.list", "code=-32000", "kind=service_outage", "HTTP 503", "while loading the library"] {
            assert!(text.contains(needed), "{name} lacks {needed}:\n{text}");
        }
    }
    for name in ["report", "bundle"] {
        let text = read(name);
        for needed in ["Plugin org.fixture.source 0.1.9", "Plugin org.fixture.broken 0.1.9", "ready after 3 attempts", "plugin[org.fixture.source:helper] browser started in 812 ms",
            "library request started", "  playback.log\n", "\"event\": \"capture_failed\"", "  playback.previous.log\n", "operation=plugin.load", "failed error=TimeoutError"] {
            assert!(text.contains(needed), "{name} lacks {needed}:\n{text}");
        }
        // The one whose first log is a link has no such log; the other does.
        assert_eq!(text.matches("  startup.log\n").count(), 1, "{text}");
    }
}
