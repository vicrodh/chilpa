//! Writes the scripts the tests start.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Writes an executable script from a process of its own. Written from this
/// one, the file can be open in a child that another test's thread is
/// starting at that moment: a child keeps every descriptor until it runs
/// its program, and Linux refuses to run a file that is open for writing
/// ("Text file busy").
pub(crate) fn write(path: &Path, script: &str) {
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    writer.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    assert!(writer.wait().unwrap().success(), "the script was written");
}
