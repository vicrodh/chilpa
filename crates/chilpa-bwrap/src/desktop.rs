//! Lifecycle of an explicitly approved, unsandboxed desktop companion.
use crate::errors::{drain, Kept};
use serde_json::{json, Value};
use std::{io::{BufRead, BufReader, Read}, path::Path, process::{Child, ChildStdin, Command, Stdio}, sync::mpsc, time::{Duration, Instant}};

/// Closing the private input channel asks the helper to release its children.
pub struct Companion {
    child: Option<Child>,
    input: Option<ChildStdin>,
    port: u16,
    key: String,
}

impl Companion {
    /// The loopback port and private key the helper answered with.
    pub fn endpoint(&self) -> (u16, &str) { (self.port, &self.key) }
}

/// Why a helper was not started.
pub struct Refused {
    /// What the plugin is told.
    pub told: Value,
    /// The cause, for the log: the step, the system's error or how it ended.
    pub why: String,
}

impl Drop for Companion {
    fn drop(&mut self) {
        self.input.take();
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || {
                let until = Instant::now() + Duration::from_secs(12);
                while Instant::now() < until {
                    if child.try_wait().ok().flatten().is_some() { return; }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

fn program(folder: &Path, entry: &str) -> Option<std::path::PathBuf> {
    if entry.is_empty() || !Path::new(entry).components().all(|part| matches!(part, std::path::Component::Normal(_))) { return None; }
    let folder = folder.canonicalize().ok()?;
    // A Windows package carries the same entry with the executable's suffix.
    let entry = if cfg!(target_os = "windows") && Path::new(entry).extension().is_none() {
        std::borrow::Cow::Owned(format!("{entry}.exe"))
    } else { std::borrow::Cow::Borrowed(entry) };
    let executable = folder.join(entry.as_ref()).canonicalize().ok()?;
    (executable.starts_with(folder) && executable.is_file()).then_some(executable)
}

/// One bounded handshake on stdout. No provider credentials are logged or shown.
/// The remaining stdout is closed. What the helper of plugin `id` prints on
/// its standard error is heard like the plugin's own.
pub fn start(id: &str, folder: &Path, entry: &str, data: &Path, cache: &Path) -> Result<(Companion, Value), Refused> {
    let failure = |why: String| Refused { told: json!({"error":"desktop_start"}), why };
    if chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Flatpak && !host_access() {
        return Err(Refused { told: json!({"error":"desktop_permission",
            "command":"flatpak override --user --talk-name=org.freedesktop.Flatpak app.chilpa.Chilpa"}), why: "permission denied by the sandbox".into() });
    }
    if chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Snap {
        return Err(Refused { told: json!({"error":"desktop_unsupported_sandbox"}), why: "unsupported sandbox".into() });
    }
    let executable = program(folder, entry).ok_or_else(|| failure("the helper program is missing".into()))?;
    let io = |step: &str, error: std::io::Error| failure(format!("{step} failed: {}", error.raw_os_error().map_or_else(|| error.kind().to_string(), |code| format!("{} (os error {code})", error.kind()))));
    let errors = Kept::new().map_err(|error| io("pipe", error))?;
    let mut command = if chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Flatpak {
        let mut command = Command::new("flatpak-spawn");
        command.args(["--host", "--watch-bus"]);
        #[cfg(unix)]
        command.arg(format!("--forward-fd={}", std::os::fd::AsRawFd::as_raw_fd(&errors.reader)));
        command.arg(&executable);
        command
    } else { Command::new(&executable) };
    command.arg("--managed").arg("--data").arg(data).arg("--cache").arg(cache).args(["--port", "0"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(errors.writer.try_clone().map_err(|error| io("pipe", error))?);
    // The helper is a console program; started from a window it would open
    // a console of its own.
    #[cfg(target_os = "windows")]
    std::os::windows::process::CommandExt::creation_flags(&mut command, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    errors.give(&mut command);
    let spawned = command.spawn();
    #[cfg(windows)]
    errors.inherited(false);
    // Only the helper holds the writing end now, so its exit closes it.
    drop(command);
    let Kept { reader, writer } = errors;
    drop(writer);
    let mut child = spawned.map_err(|error| io("spawn", error))?;
    drain(id, "helper", reader);
    let stdout = child.stdout.take().ok_or_else(|| failure("no output".into()))?;
    let input = child.stdin.take();
    let mut owned = Companion { child: Some(child), input, port: 0, key: String::new() };
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout).take(8193).read_line(&mut line)
            .ok().filter(|size| *size <= 8192 && line.ends_with('\n'))
            .and_then(|_| serde_json::from_str::<Value>(&line).ok());
        let _ = sender.send(result);
    });
    // A freshly installed bundled runtime can take longer to load on macOS.
    let startup_seconds = if cfg!(target_os = "macos") { 30 } else { 8 };
    let asked = Instant::now();
    let reply = receiver.recv_timeout(Duration::from_secs(startup_seconds)).ok().flatten();
    if let Some(reply) = reply.filter(valid_reply) {
        owned.port = reply["port"].as_u64().unwrap_or_default() as u16;
        owned.key = reply["key"].as_str().unwrap_or_default().to_owned();
        return Ok((owned, reply));
    }
    // Startup never ran user work: reap immediately rather than retaining a reader.
    // One that ended closed its output a moment before.
    let mut ended = None;
    for _ in 0..10 {
        ended = owned.child.as_mut().and_then(|child| child.try_wait().ok().flatten());
        if ended.is_some() || asked.elapsed().as_secs() >= startup_seconds { break; }
        std::thread::sleep(Duration::from_millis(25));
    }
    if let Some(mut child) = owned.child.take() { let _ = child.kill(); let _ = child.wait(); }
    Err(failure(match (ended, asked.elapsed().as_secs() >= startup_seconds) {
        (Some(status), _) => format!("the helper process exited before it was ready, code={}", status.code().unwrap_or(-1)),
        (None, true) => format!("the helper was not ready in {startup_seconds} s"),
        (None, false) => "the helper response was invalid".into(),
    }))
}

fn host_access() -> bool {
    let Ok(mut child) = Command::new("flatpak-spawn").args(["--host", "--watch-bus", "true"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false; };
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if let Ok(Some(status)) = child.try_wait() { return status.success(); }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

fn valid_reply(reply: &Value) -> bool {
    reply["protocol"] == 1 && reply["port"].as_u64().is_some_and(|p| (1025..=65535).contains(&p))
        && reply["key"].as_str().is_some_and(|key| (32..=128).contains(&key.len())
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn a_helper_cannot_escape_its_package() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("helper"), b"x").unwrap();
        assert!(program(root.path(), "helper").is_some());
        assert!(program(root.path(), "../helper").is_none());
        assert!(program(root.path(), "/bin/sh").is_none());
        std::os::unix::fs::symlink("/bin/sh", root.path().join("escape")).unwrap();
        assert!(program(root.path(), "escape").is_none());
    }
    #[test]
    fn handshake_accepts_only_a_bounded_loopback_connection() {
        let mut reply = json!({"protocol":1,"port":12345,"key":"x".repeat(43)});
        assert!(valid_reply(&reply));
        reply["port"] = json!(80);
        assert!(!valid_reply(&reply));
        reply["port"] = json!(12345);
        reply["key"] = json!("not a key");
        assert!(!valid_reply(&reply));
    }
    #[cfg(target_os = "windows")]
    #[test]
    fn a_windows_package_names_its_helper_without_the_suffix() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("helper.exe"), b"x").unwrap();
        assert!(program(root.path(), "helper").is_some_and(|path| path.ends_with("helper.exe")));
        assert!(program(root.path(), "..\\helper").is_none());
        assert!(program(root.path(), "C:\\Windows\\System32\\cmd").is_none());
    }
    #[cfg(unix)]
    #[test]
    fn closing_the_owner_releases_the_helper_input() {
        let root = tempfile::tempdir().unwrap();
        let helper = root.path().join("helper");
        crate::test_program::write(&helper, "#!/bin/sh\nprintf '%s\\n' '{\"protocol\":1,\"port\":12345,\"key\":\"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\"}'\ncat >/dev/null\ntouch \"$3/closed\"\n");
        let (owner, _) = start("org.fixture.source", root.path(), "helper", root.path(), root.path()).ok().unwrap();
        assert!(!root.path().join("closed").exists());
        drop(owner);
        let until = Instant::now() + Duration::from_secs(3);
        while !root.path().join("closed").exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(root.path().join("closed").exists());
    }
    #[cfg(unix)]
    #[test]
    fn a_helper_keeps_its_errors_open_after_chilpa_is_gone() {
        let root = tempfile::tempdir().unwrap();
        // What it holds is the far end of its own errors, so a line printed
        // while it closes does not fail with this side's end closed.
        let helper = root.path().join("helper");
        crate::test_program::write(&helper, "#!/bin/sh\nprintf '%s\\n' '{\"protocol\":1,\"port\":12345,\"key\":\"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\"}'\ncat >/dev/null\n");
        let errors = Kept::new().unwrap();
        let mut command = Command::new(&helper);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(errors.writer.try_clone().unwrap());
        errors.give(&mut command);
        let mut child = command.spawn().unwrap();
        drop(command);
        drop(errors);
        let open = std::fs::read_dir(format!("/proc/{}/fd", child.id())).ok();
        if let Some(open) = open {
            let pipe = std::fs::read_link(format!("/proc/{}/fd/2", child.id())).unwrap();
            let ends = open.flatten().filter(|fd| std::fs::read_link(fd.path()).is_ok_and(|end| end == pipe)).count();
            assert_eq!(ends, 2, "both ends of its errors are open in the helper");
        }
        child.stdin.take();
        assert!(child.wait().unwrap().success());
    }
    #[cfg(unix)]
    #[test]
    fn a_helper_that_does_not_start_says_why() {
        let root = tempfile::tempdir().unwrap();
        let why = |script: &str| {
            crate::test_program::write(&root.path().join("helper"), script);
            start("org.fixture.source", root.path(), "helper", root.path(), root.path()).err().unwrap()
        };
        let refused = why("#!/bin/sh\nexit 3\n");
        assert_eq!(refused.told, json!({"error":"desktop_start"}), "the plugin is told what it always was");
        assert_eq!(refused.why, "the helper process exited before it was ready, code=3");
        assert_eq!(why("#!/bin/sh\necho '{}'\nexec sleep 5\n").why, "the helper response was invalid");
        assert!(why("#!/no/such/program\n").why.starts_with("spawn failed: "));
        std::fs::remove_file(root.path().join("helper")).unwrap();
        assert_eq!(start("org.fixture.source", root.path(), "helper", root.path(), root.path()).err().unwrap().why, "the helper program is missing");
    }
}
