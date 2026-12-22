//! The end of the logs a desktop helper keeps beside its data, read when a
//! report is made. The same folder holds the helper's key and the browser
//! profile with the listener's session: three names are opened there and no
//! other, and the folder is never listed.
use crate::{foreign::{self, Carry}, plugins};
use std::{fs::File, io::{Read, Seek, SeekFrom}, path::Path};

const NAMES: [&str; 3] = ["startup.log", "playback.log", "playback.previous.log"];
const BYTES: u64 = 64 * 1024;
const LINES: usize = 60;

pub(crate) struct Tail { pub name: &'static str, pub lines: Vec<String> }

/// The helper's logs of plugin `id`, from Chilpa's data folder.
pub(crate) fn read(data: &Path, id: &str) -> Vec<Tail> {
    if !plugins::valid(id) { return Vec::new(); }
    let folder = data.join("plugin-desktop");
    let own = folder.join(id);
    let real = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir() && !link(&found));
    if !real(&folder) || !real(&own) { return Vec::new(); }
    NAMES.into_iter().filter_map(|name| {
        let lines = tail(&own.join(name))?;
        (!lines.is_empty()).then_some(Tail { name, lines })
    }).collect()
}

#[cfg(windows)]
fn link(found: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // Junctions and every other reparse point, not only symbolic links.
    found.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn link(found: &std::fs::Metadata) -> bool { found.file_type().is_symlink() }

/// Opens a regular file and nothing it could stand for.
fn open(path: &Path) -> Option<File> {
    let before = std::fs::symlink_metadata(path).ok()?;
    if !before.is_file() || link(&before) { return None; }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        // A link put there since is refused, and a pipe does not wait.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path).ok()?;
    let found = file.metadata().ok()?;
    if !found.is_file() || link(&found) { return None; }
    #[cfg(unix)] {
        use std::os::unix::fs::MetadataExt;
        // A second name of another file, such as the key beside it.
        if found.nlink() != 1 { return None; }
    }
    Some(file)
}

fn tail(path: &Path) -> Option<Vec<String>> {
    let mut file = open(path)?;
    let size = file.metadata().ok()?.len();
    let from = size.saturating_sub(BYTES);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut carry = Carry::default();
    let mut lines = text.split('\n').filter(|line| !line.trim().is_empty());
    // The first line of a cut file has lost its beginning: it is read only
    // for what it leaves pending.
    if from > 0 { if let Some(cut) = lines.next() { foreign::line(&mut carry, cut.trim_end()); } }
    let kept: Vec<String> = lines.filter_map(|line| foreign::line(&mut carry, line.trim_end())).collect();
    Some(kept[kept.len().saturating_sub(LINES)..].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(root: &Path) -> std::path::PathBuf {
        let own = root.join("plugin-desktop/org.fixture.source");
        std::fs::create_dir_all(own.join("profile")).unwrap();
        for name in ["key", "connection.json", "launcher.json", "metrics.json", "profile/logins.json", "profile/cookies.sqlite", "other.log", "startup.log.bak"] {
            std::fs::write(own.join(name), format!("ready {name} retry\n")).unwrap();
        }
        own
    }

    #[test]
    fn three_names_are_read_and_no_other() {
        let root = tempfile::tempdir().unwrap();
        let own = folder(root.path());
        assert!(read(root.path(), "org.fixture.source").is_empty(), "none of what is there is one of the three");
        std::fs::write(own.join("startup.log"), "2026-12-22 04:12:33 -0600\n   0.010s started pid=4821\n   8.000s failed error=TimeoutError: browser timed out\n").unwrap();
        std::fs::write(own.join("playback.log"), "2026-12-22T04:12:33Z {\"event\": \"capture_failed\", \"track\": \"385640363\"}\n").unwrap();
        let found = read(root.path(), "org.fixture.source");
        assert_eq!(found.iter().map(|tail| tail.name).collect::<Vec<_>>(), ["startup.log", "playback.log"]);
        assert_eq!(found[0].lines, ["0.010s started pid=4821", "8.000s failed error=TimeoutError: browser timed out"]);
        assert_eq!(found[1].lines, ["2026-12-22T04:12:33 {\"event\": \"capture_failed\", \"track\": \"xxx\"}"]);
        assert!(read(root.path(), "../plugin-desktop/org.fixture.source").is_empty());
    }

    #[test]
    fn a_long_log_is_read_from_its_end_and_a_cut_line_is_left_out() {
        let root = tempfile::tempdir().unwrap();
        let own = folder(root.path());
        std::fs::write(own.join("playback.log"), format!("{}\nretry last\n", "ready again\n".repeat(20_000))).unwrap();
        let found = read(root.path(), "org.fixture.source");
        assert_eq!(found[0].lines.len(), LINES);
        assert_eq!(found[0].lines.last().unwrap(), "retry last");
        std::fs::write(own.join("playback.log"), "retry ".repeat(20_000)).unwrap();
        assert!(read(root.path(), "org.fixture.source").is_empty(), "one line longer than what is read");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_a_second_name_and_a_pipe_are_not_read() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let own = folder(root.path());
        symlink(own.join("key"), own.join("startup.log")).unwrap();
        std::fs::hard_link(own.join("key"), own.join("playback.log")).unwrap();
        let pipe = std::ffi::CString::new(own.join("playback.previous.log").to_str().unwrap()).unwrap();
        // SAFETY: the path is a live C string.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        assert!(read(root.path(), "org.fixture.source").is_empty());
        // Nor through a folder that is a link.
        std::fs::remove_file(own.join("startup.log")).unwrap();
        std::fs::write(own.join("startup.log"), "ready\n").unwrap();
        assert_eq!(read(root.path(), "org.fixture.source").len(), 1);
        symlink(&own, root.path().join("plugin-desktop/org.fixture.other")).unwrap();
        assert!(read(root.path(), "org.fixture.other").is_empty());
    }
}
