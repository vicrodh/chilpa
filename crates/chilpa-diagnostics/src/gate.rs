//! The last look at a whole text before it leaves, whichever way it leaves.
use crate::{secrets, shapes};
use std::{collections::VecDeque, sync::Mutex};

/// Lines of the bundle's own markup.
const MARKUP: [&str; 2] = ["<details><summary>chilpa diagnostics</summary>", "</details>"];
/// Rows whose four numbers are a library's version and not an address.
const VERSIONS: [&str; 4] = ["libc: ", "ALSA: ", "PipeWire: ", "PulseAudio: "];
/// The last rows a report gave with a name in them, such as a title: a word
/// with a slash in one is no path. A row that Chilpa did not write, or one
/// that a secret learned since is in, is not among them.
static NAMED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
const MOST_NAMED: usize = 256;

pub(crate) fn named(row: String) -> String {
    let mut rows = NAMED.lock().unwrap_or_else(|error| error.into_inner());
    if !rows.contains(&row) {
        rows.push_back(row.clone());
        if rows.len() > MOST_NAMED { rows.pop_front(); }
    }
    row
}

/// `text` without a secret Chilpa holds and without a word that is private by
/// its shape. A second time it changes nothing.
pub fn gate(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let named = NAMED.lock().unwrap_or_else(|error| error.into_inner()).clone();
    for line in secrets::take_out(&shapes::visible(text)).split_inclusive('\n') {
        let bare = line.trim_end();
        let version = VERSIONS.iter().find_map(|label| bare.strip_prefix(label)).is_some_and(|value| value.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.'));
        if MARKUP.contains(&bare) || version { out.push_str(line); continue; }
        let named = named.iter().any(|row| row == bare);
        for word in line.split_inclusive(char::is_whitespace) {
            let body = word.trim_end();
            match shapes::hidden(body) {
                Some("[path]") if named && !body.contains('\\') && !shapes::path_like(body) => out.push_str(word),
                Some("[identity]") if named && !shapes::mail_like(body) => out.push_str(word),
                Some(stand_in) => { out.push_str(stand_in); out.push_str(&word[body.len()..]); }
                None => out.push_str(word),
            }
        }
    }
    out
}

/// Whether a text that was reviewed can leave as it is. It cannot when
/// Chilpa learned one of its secrets since, or it did not come from here.
pub fn still_clean(text: &str) -> bool { gate(text) == text }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_reviewed_passes_unchanged() {
        let text = "<details><summary>chilpa diagnostics</summary>\n\nALSA: 1.2.15.3\n  startup.log\n    0.512s failed at browser.py:123 HTTP/1.1 503\n</details>\n";
        assert_eq!(gate(text), text);
        assert!(still_clean(text));
    }
    #[test]
    fn what_reached_the_text_some_other_way_does_not_leave() {
        for text in ["ALSA: 1.2.15.3 at 192.168.7.41\n", "open /home/ana/x\n", "ana@fixture.invalid", "https://fixture.invalid/x", "3f2b8c1e-5d4a-4e6f-9a7b-0c1d2e3f4a5b"] {
            assert!(!still_clean(text), "{text}");
            assert!(still_clean(&gate(text)), "{text}");
        }
        let text = "it said wobblefixture\n";
        assert!(still_clean(text));
        secrets::remember("wobblefixture");
        assert!(!still_clean(text), "learned after the review");
    }
}
