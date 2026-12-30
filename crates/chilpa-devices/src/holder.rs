//! I name the program that keeps a USB player open and ask a desktop MTP service to let it go.
use crate::{conflict, invalid, Cancellation, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAX_PROCESSES: usize = 32_768;
const MAX_DESCRIPTORS: usize = 4_096;
#[cfg(target_os = "linux")]
const RELEASE_LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Holder { Kde, Gnome, Program { name: String } }

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Held { pub holder: Holder, pub node: PathBuf }

/// Program names as `/proc/<pid>/comm` reports them.
pub fn classify(comm: &str) -> Holder {
    match comm.trim() {
        "kiod6" | "kiod5" => Holder::Kde,
        "gvfsd-mtp" => Holder::Gnome,
        other => Holder::Program { name: other.to_owned() },
    }
}

/// I list this user's processes, other than this one, whose descriptors point at `node`.
pub fn holders_in(table: &Path, node: &Path) -> Vec<Holder> {
    let own = std::process::id().to_string();
    let Ok(entries) = std::fs::read_dir(table) else { return Vec::new() };
    let mut found = Vec::new();
    for entry in entries.flatten().take(MAX_PROCESSES) {
        let pid = entry.file_name().to_string_lossy().into_owned();
        if pid == own || pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) { continue; }
        let Ok(descriptors) = std::fs::read_dir(entry.path().join("fd")) else { continue };
        let holds = descriptors.flatten().take(MAX_DESCRIPTORS)
            .any(|descriptor| std::fs::read_link(descriptor.path()).is_ok_and(|target| target == node));
        if !holds { continue; }
        let holder = classify(&std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default());
        if !found.contains(&holder) { found.push(holder); }
    }
    found
}

#[cfg(target_os = "linux")]
pub fn find(node: &Path) -> Vec<Holder> { holders_in(chilpa_dirs::process_table(), node) }
// ADR-010 debt: other systems do not name the holder yet; the generic busy notice stays.
#[cfg(not(target_os = "linux"))]
pub fn find(_node: &Path) -> Vec<Holder> { Vec::new() }

/// KDE has no call that unloads its MTP module, so the whole kiod quits; it starts again on demand.
#[cfg(target_os = "linux")]
pub fn release(holder: &Holder) -> Result<()> {
    let attempts: &[&[&str]] = match holder {
        Holder::Kde => &[&["kquitapp6", "kiod6"], &["kquitapp5", "kiod5"]],
        Holder::Gnome => &[&["gio", "mount", "--unmount-scheme", "mtp"]],
        Holder::Program { .. } => return Err(invalid("only a desktop MTP service can be released")),
    };
    if attempts.iter().any(|args| run_for(args, RELEASE_LIMIT)) { Ok(()) }
    else { Err(conflict("the desktop MTP service did not let the player go")) }
}
#[cfg(not(target_os = "linux"))]
pub fn release(_holder: &Holder) -> Result<()> { Err(invalid("releasing a player is only available on Linux")) }

/// Runs one tool to its end, quietly, and says whether it succeeded in time.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn run_for<A: AsRef<std::ffi::OsStr>>(args: &[A], limit: Duration) -> bool {
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new(&args[0]).args(&args[1..])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(100)),
            _ => { let _ = child.kill(); let _ = child.wait(); return false; }
        }
    }
}

pub fn wait_free(node: &Path, limit: Duration, cancel: &Cancellation) -> Result<()> {
    #[cfg(target_os = "linux")]
    { wait_free_in(chilpa_dirs::process_table(), node, limit, cancel) }
    #[cfg(not(target_os = "linux"))]
    { let _ = (node, limit, cancel); Ok(()) }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn wait_free_in(table: &Path, node: &Path, limit: Duration, cancel: &Cancellation) -> Result<()> {
    let started = Instant::now();
    loop {
        cancel.check()?;
        if holders_in(table, node).is_empty() { return Ok(()); }
        if started.elapsed() >= limit { return Err(conflict("the player is still held by another program")); }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn known_desktop_services_are_named() {
        assert_eq!(classify("kiod6\n"), Holder::Kde);
        assert_eq!(classify("kiod5"), Holder::Kde);
        assert_eq!(classify("gvfsd-mtp\n"), Holder::Gnome);
        assert_eq!(classify("openmtp"), Holder::Program { name: "openmtp".into() });
    }

    #[test]
    fn only_processes_that_keep_the_node_open_are_reported() {
        let table = tempfile::tempdir().unwrap();
        let node = table.path().join("usb-node");
        std::fs::write(&node, b"").unwrap();
        let elsewhere = table.path().join("elsewhere");
        std::fs::write(&elsewhere, b"").unwrap();
        for (pid, comm, target) in [("101", "kiod6\n", &node), ("102", "plasmashell\n", &elsewhere), ("103", "kiod6\n", &node), ("self", "chilpa-qt\n", &node)] {
            let fd = table.path().join(pid).join("fd");
            std::fs::create_dir_all(&fd).unwrap();
            std::fs::write(table.path().join(pid).join("comm"), comm).unwrap();
            std::os::unix::fs::symlink(target, fd.join("7")).unwrap();
        }
        assert_eq!(holders_in(table.path(), &node), vec![Holder::Kde], "one entry per holder, pids only");
    }

    #[test]
    fn a_program_cannot_be_released_by_chilpa() {
        assert!(release(&Holder::Program { name: "openmtp".into() }).is_err());
    }

    #[test]
    fn a_free_node_is_free_at_once() {
        let table = tempfile::tempdir().unwrap();
        let node = table.path().join("usb-node");
        let started = std::time::Instant::now();
        assert!(wait_free_in(table.path(), &node, std::time::Duration::from_secs(5), &crate::Cancellation::default()).is_ok());
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }
}
