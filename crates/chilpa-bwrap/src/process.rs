//! What every process backend shares: the launcher contract and the handle on
//! a started process.

use crate::{Incompatible, NativePaths, Unavailable};
use chilpa_plugin::{bridge::BridgeError, native::NativeClient};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Child;
use std::sync::Arc;
#[cfg(unix)]
use std::sync::Mutex;

/// What a plugin reads before `initialize` to find its data folder.
pub(crate) const DATA_DIR_VARIABLE: &str = "CHILPA_PLUGIN_DATA_DIR";
/// glibc gives a new thread a heap of its own and rarely returns what it
/// frees there. A plugin that starts a thread per request kept tens of
/// megabytes free that way, so it shares two, as Chilpa's window does.
#[cfg(target_os = "linux")]
pub(crate) const HEAP_ARENAS: (&str, &str) = ("MALLOC_ARENA_MAX", "2");
/// What a plugin reads before `initialize` to find its cache folder.
pub(crate) const CACHE_DIR_VARIABLE: &str = "CHILPA_PLUGIN_CACHE_DIR";

/// What the plugin sends on its own, such as a log line or a host request.
pub type Notice = Box<dyn Fn(&str, &serde_json::Value) + Send + 'static>;

/// One way of starting process plugins on this system.
pub trait NativeLauncher: Send + Sync {
    /// Whether this backend can start a plugin here, checked without
    /// starting one.
    fn availability(&self) -> Result<(), Unavailable>;

    /// Whether the plugin in `folder` can run here, read from its program
    /// without starting it. Only a backend whose plugins run on another
    /// system than the host's has anything to check.
    fn preflight(&self, _folder: &Path) -> Result<(), Incompatible> {
        Ok(())
    }

    /// Starts the plugin confined to its folders, with the network or
    /// without it. It never starts one outside the sandbox.
    fn launch(&self, paths: &NativePaths, name: &str, memory_bytes: usize, network: bool, notice: Notice)
        -> Result<LaunchedNative, BridgeError>;

    /// Whether Chilpa can connect to a port a plugin listens on at the
    /// loopback. A backend that keeps its plugins off the loopback says no,
    /// and what such a plugin serves there is read through its channel.
    fn reaches_loopback(&self) -> bool {
        true
    }
}

/// A plugin a backend started.
pub struct LaunchedNative {
    pub client: Arc<NativeClient>,
    /// Its data and cache folders as the plugin sees them, which is what
    /// `initialize` names.
    pub guest_directories: (PathBuf, PathBuf),
    /// Where the plugin reaches its approved export folder, which is what
    /// `initialize` names as `export_dir`; none when no folder was handed
    /// over. It can be a `/proc/self/fd/` path, valid in the plugin and in
    /// the children that inherit its descriptor.
    pub export: Option<PathBuf>,
    /// The process behind the channel. It can end while its pipes stay open.
    pub process: Arc<dyn NativeProcess>,
}

/// The process behind a plugin's channel, apart from its pipes.
pub trait NativeProcess: Send + Sync {
    /// True until the process exits, whatever its pipes are doing.
    fn alive(&self) -> bool;
    /// Ends the process. Calling it again, or after it exited, does nothing.
    fn terminate(&self);
    /// Waits for the process to exit and reaps it. Call it after
    /// `terminate`; a second call returns at once.
    fn wait(&self);
}

/// The backend this system starts process plugins with.
pub fn launcher() -> Arc<dyn NativeLauncher> {
    #[cfg(target_os = "linux")]
    {
        // Inside Flatpak the host's bubblewrap is out of reach, and nothing
        // starts outside a sandbox: the portal, or no process plugins.
        if chilpa_dirs::sandbox() == chilpa_dirs::Sandbox::Flatpak {
            return crate::flatpak::shared();
        }
        Arc::new(crate::Bwrap)
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(crate::Seatbelt)
    }
    #[cfg(target_os = "windows")]
    {
        Arc::new(crate::AppContainer)
    }
}

/// A process this host spawned itself.
#[cfg(unix)]
pub(crate) struct ChildProcess {
    child: Mutex<Child>,
    /// The process leads its own group, and ending it ends the group.
    group: bool,
}

#[cfg(unix)]
impl ChildProcess {
    pub(crate) fn new(child: Child, group: bool) -> Self {
        Self { child: Mutex::new(child), group }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn id(&self) -> u32 {
        self.child.lock().unwrap_or_else(|e| e.into_inner()).id()
    }
}

#[cfg(unix)]
impl NativeProcess for ChildProcess {
    fn alive(&self) -> bool {
        self.child.lock().unwrap_or_else(|e| e.into_inner()).try_wait().is_ok_and(|status| status.is_none())
    }

    fn terminate(&self) {
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        // A reaped process's id can belong to another one: only a running
        // child, still unreaped under this lock, is signalled.
        if child.try_wait().ok().flatten().is_none() {
            if self.group {
                unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL); }
            }
            let _ = child.kill();
        }
    }

    fn wait(&self) {
        let _ = self.child.lock().unwrap_or_else(|e| e.into_inner()).wait();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    fn shell(script: &str) -> Child {
        Command::new("/bin/sh").args(["-c", script])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap()
    }

    #[test]
    fn a_process_that_exits_is_seen_before_its_pipes_close() {
        // The background command keeps the pipe after the shell exits.
        let mut child = shell("sleep 3 & exit 0");
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let process = Arc::new(ChildProcess::new(child, false));
        let ended = process.clone();
        let client = NativeClient::start(input, output, move || { ended.terminate(); ended.wait(); }, |_, _| {});
        let start = Instant::now();
        while process.alive() && start.elapsed() < Duration::from_secs(2) { std::thread::sleep(Duration::from_millis(10)); }
        assert!(!process.alive(), "the shell exited");
        assert!(client.alive(), "its pipe is still open, held by what it left behind");
        client.stop();
        assert!(!client.alive());
    }

    #[test]
    fn ending_and_waiting_twice_is_harmless() {
        let process = ChildProcess::new(shell("exec sleep 30"), false);
        assert!(process.alive());
        process.terminate();
        process.terminate();
        process.wait();
        process.wait();
        assert!(!process.alive());
        process.terminate();
    }
}
