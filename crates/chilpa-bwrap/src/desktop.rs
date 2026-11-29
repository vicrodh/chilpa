//! Lifecycle of an explicitly approved, unsandboxed desktop companion.
use serde_json::{json, Value};
use std::{io::{BufRead, BufReader, Read}, path::Path, process::{Child, ChildStdin, Command, Stdio}, sync::mpsc, time::{Duration, Instant}};

/// Closing the private input channel asks the helper to release its children.
pub struct Companion {
    child: Option<Child>,
    input: Option<ChildStdin>,
    port: u16,
    key: String,
    /// On Windows the helper and what it starts run in a job that ends with
    /// Chilpa, so a browser it opened never outlives a Chilpa that crashed.
    #[cfg(target_os = "windows")]
    job: Option<std::os::windows::io::OwnedHandle>,
}

impl Companion {
    /// The loopback port and private key the helper answered with.
    pub fn endpoint(&self) -> (u16, &str) { (self.port, &self.key) }
}

impl Drop for Companion {
    fn drop(&mut self) {
        self.input.take();
        // The job outlives the wait: once the helper has had its time to
        // close its browser, whatever is left in the job ends with it.
        #[cfg(target_os = "windows")]
        let job = self.job.take();
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || {
                #[cfg(target_os = "windows")]
                let _job = job;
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
/// The remaining stdout is closed; helpers use stderr for non-sensitive diagnostics.
pub fn start(folder: &Path, entry: &str, data: &Path, cache: &Path) -> Result<(Companion, Value), Value> {
    let failure = || json!({"error":"desktop_start"});
    if chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Flatpak && !host_access() {
        return Err(json!({"error":"desktop_permission",
            "command":"flatpak override --user --talk-name=org.freedesktop.Flatpak app.chilpa.Chilpa"}));
    }
    if chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Snap { return Err(json!({"error":"desktop_unsupported_sandbox"})); }
    let executable = program(folder, entry).ok_or_else(failure)?;
    let mut command = if chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Flatpak {
        let mut command = Command::new("flatpak-spawn");
        command.args(["--host", "--watch-bus"]).arg(&executable);
        command
    } else { Command::new(&executable) };
    command.arg("--managed").arg("--data").arg(data).arg("--cache").arg(cache).args(["--port", "0"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // The helper is a console program; started from a window it would open
    // a console of its own.
    #[cfg(target_os = "windows")]
    std::os::windows::process::CommandExt::creation_flags(&mut command, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let mut child = command.spawn().map_err(|_| failure())?;
    #[cfg(target_os = "windows")]
    let job = match windows_job::holding(&child) {
        Some(job) => Some(job),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(failure());
        }
    };
    let stdout = child.stdout.take().ok_or_else(failure)?;
    let input = child.stdin.take();
    let mut owned = Companion { child: Some(child), input, port: 0, key: String::new(),
        #[cfg(target_os = "windows")]
        job };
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
    let reply = receiver.recv_timeout(Duration::from_secs(startup_seconds)).ok().flatten();
    if let Some(reply) = reply.filter(valid_reply) {
        owned.port = reply["port"].as_u64().unwrap_or_default() as u16;
        owned.key = reply["key"].as_str().unwrap_or_default().to_owned();
        return Ok((owned, reply));
    }
    // Startup never ran user work: reap immediately rather than retaining a reader.
    if let Some(mut child) = owned.child.take() { let _ = child.kill(); let _ = child.wait(); }
    Err(failure())
}

/// A job with no limit but its end: the helper starts a browser, which runs
/// many processes of its own.
#[cfg(target_os = "windows")]
mod windows_job {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};

    pub(super) fn holding(child: &std::process::Child) -> Option<OwnedHandle> {
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() { return None; }
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set = unsafe {
            SetInformationJobObject(job.as_raw_handle(), JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)
        };
        (set != 0 && unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } != 0).then_some(job)
    }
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
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let helper = root.path().join("helper");
        std::fs::write(&helper, "#!/bin/sh\nprintf '%s\\n' '{\"protocol\":1,\"port\":12345,\"key\":\"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\"}'\ncat >/dev/null\ntouch \"$3/closed\"\n").unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        let (owner, _) = start(root.path(), "helper", root.path(), root.path()).unwrap();
        assert!(!root.path().join("closed").exists());
        drop(owner);
        let until = Instant::now() + Duration::from_secs(3);
        while !root.path().join("closed").exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(root.path().join("closed").exists());
    }
}
