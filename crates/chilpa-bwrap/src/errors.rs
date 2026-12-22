//! What plugins and helpers print on their standard error. It is always read
//! to its end, so none of them waits on a full pipe, and handed line by line
//! to whoever Chilpa put in charge of it. Until then it is read and dropped:
//! it can hold anything, so it is never printed as it is.
use std::io::{BufRead, BufReader, Read};
use std::sync::OnceLock;

/// Receives the lines of one stream. `None` stands for a line that was too
/// long or not text, of which nothing is handed over.
pub type Listener = Box<dyn FnMut(Option<&str>) + Send>;
/// Makes the listener of one stream, from the plugin's id and which of its
/// parts it is: empty for the plugin itself.
pub type Listen = fn(&str, &'static str) -> Listener;

static LISTEN: OnceLock<Listen> = OnceLock::new();
/// Longest line handed over.
const LONGEST: usize = 8192;

/// Says who hears the standard error of every plugin started from now on.
/// The first one asked stays.
pub fn heard_by(listen: Listen) {
    let _ = LISTEN.set(listen);
}

/// Reads `errors` to its end, on a thread of its own.
pub(crate) fn drain(plugin: &str, part: &'static str, errors: impl Read + Send + 'static) {
    let mut listener = LISTEN.get().map(|listen| listen(plugin, part));
    let _ = std::thread::Builder::new().name("chilpa-native-err".into()).spawn(move || {
        lines(errors, |line| if let Some(listener) = &mut listener { listener(line) });
    });
}

fn lines(errors: impl Read, mut each: impl FnMut(Option<&str>)) {
    let mut errors = BufReader::new(errors);
    let (mut line, mut over) = (Vec::new(), false);
    loop {
        let piece = match errors.fill_buf() {
            Ok(piece) => piece,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => &[],
        };
        let ended = piece.is_empty();
        let end = piece.iter().position(|byte| *byte == b'\n');
        let taken = &piece[..end.unwrap_or(piece.len())];
        // A line over the limit is dropped whole: a piece of it could hold a
        // secret without the name that tells what it is.
        over |= line.len() + taken.len() > LONGEST;
        if over { line.clear(); } else { line.extend_from_slice(taken); }
        let used = taken.len() + usize::from(end.is_some());
        errors.consume(used);
        if end.is_none() && !ended { continue; }
        if over { each(None); } else if !line.is_empty() { each(std::str::from_utf8(&line).ok().map(str::trim_end)); }
        line.clear();
        over = false;
        if ended { break; }
    }
}

/// A pipe for a helper's standard error whose far end the helper also keeps.
/// It outlives Chilpa for the seconds it takes to close its browser: with
/// nobody at the other end its next line would end it halfway.
pub(crate) struct Kept { pub reader: std::io::PipeReader, pub writer: std::io::PipeWriter }

impl Kept {
    #[cfg(unix)]
    pub(crate) fn new() -> std::io::Result<Self> {
        let (reader, writer) = std::io::pipe()?;
        Ok(Self { reader, writer })
    }

    /// Windows makes a pipe of 4 KiB unless asked. The rest of what a helper
    /// says after Chilpa is gone has to fit in it.
    #[cfg(windows)]
    pub(crate) fn new() -> std::io::Result<Self> {
        use std::os::windows::io::FromRawHandle;
        let (mut reader, mut writer) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: both are places for a handle, owned here from then on.
        unsafe {
            if windows_sys::Win32::System::Pipes::CreatePipe(&mut reader, &mut writer, std::ptr::null(), 64 * 1024) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self { reader: std::io::PipeReader::from_raw_handle(reader), writer: std::io::PipeWriter::from_raw_handle(writer) })
        }
    }

    /// Makes `command` start with the far end open too.
    #[cfg(unix)]
    pub(crate) fn give(&self, command: &mut std::process::Command) {
        use std::os::{fd::AsRawFd, unix::process::CommandExt};
        let fd = self.reader.as_raw_fd();
        // SAFETY: fcntl is async-signal-safe, and the descriptor is open in
        // the child until it runs its program.
        unsafe {
            command.pre_exec(move || if libc::fcntl(fd, libc::F_SETFD, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
    }

    /// A handle is inherited by every process started while it is marked;
    /// `kept` ends that once the helper has started.
    #[cfg(windows)]
    pub(crate) fn give(&self, _: &mut std::process::Command) { self.inherited(true); }

    #[cfg(windows)]
    pub(crate) fn inherited(&self, yes: bool) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
        // SAFETY: the handle is open for as long as `self` is.
        unsafe { SetHandleInformation(self.reader.as_raw_handle(), HANDLE_FLAG_INHERIT, if yes { HANDLE_FLAG_INHERIT } else { 0 }); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(bytes: impl AsRef<[u8]> + Send + 'static) -> Vec<Option<String>> {
        let mut found = Vec::new();
        lines(std::io::Cursor::new(bytes), |line| found.push(line.map(str::to_string)));
        found
    }

    #[test]
    fn a_line_over_the_limit_is_dropped_whole_and_the_next_one_is_heard() {
        // A cut could leave the name of a secret in one piece and its value
        // in the next.
        for before in [LONGEST - 6, LONGEST - 3, LONGEST, 40_000] {
            let found = heard(format!("{}token=sentinel\nnext\n", "x".repeat(before)));
            assert_eq!(found, [None, Some("next".into())], "{before}");
        }
        assert_eq!(heard("y".repeat(LONGEST)), [Some("y".repeat(LONGEST))]);
    }

    #[test]
    fn bytes_that_are_no_text_are_not_guessed_at() {
        assert_eq!(heard(b"one\r\n\n\xff\xfe\ntwo".to_vec()), [Some("one".into()), None, Some("two".into())]);
    }

    #[cfg(unix)]
    #[test]
    fn a_plugin_that_nobody_hears_is_still_read_to_its_end() {
        let mut child = std::process::Command::new("/bin/sh").args(["-c", "i=0; while [ $i -lt 3000 ]; do echo 'a line long enough to fill a pipe if nobody were reading it' >&2; i=$((i+1)); done; echo done"])
            .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        drain("org.fixture.source", "", child.stderr.take().unwrap());
        assert!(child.wait_with_output().unwrap().stdout.starts_with(b"done"));
    }
}
