//! The words a line of a plugin may keep. A list of what is harmless, not of
//! what is private: a name, a title or a password nobody foresaw is not in it.
use std::{collections::HashSet, sync::LazyLock};

static WORDS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    include_str!("words.txt").lines().filter(|line| !line.starts_with('#') && !line.is_empty()).collect()
});

pub(crate) fn knows(word: &str) -> bool {
    WORDS.contains(word.to_ascii_lowercase().as_str())
}

/// An identifier in its words: `slot_given`, `TimeoutError`, `utf-8`.
pub(crate) fn parts(name: &str) -> Vec<&str> {
    let bytes = name.as_bytes();
    let (mut found, mut start) = (Vec::new(), 0);
    for at in 0..=bytes.len() {
        let ends = at == bytes.len() || !bytes[at].is_ascii_alphanumeric() || (at > start && {
            let (before, here) = (bytes[at - 1], bytes[at]);
            let next = bytes.get(at + 1).copied().unwrap_or(0);
            before.is_ascii_digit() != here.is_ascii_digit()
                || (before.is_ascii_lowercase() && here.is_ascii_uppercase())
                || (before.is_ascii_uppercase() && here.is_ascii_uppercase() && next.is_ascii_lowercase())
        });
        if ends {
            // Every byte below is ASCII or the name is cut at a boundary.
            if at > start { if let Some(part) = name.get(start..at) { found.push(part); } }
            start = if at < bytes.len() && !bytes[at].is_ascii_alphanumeric() { at + 1 } else { at };
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_identifier_is_read_as_its_words() {
        assert_eq!(parts("slot_given"), ["slot", "given"]);
        assert_eq!(parts("HTTPTimeoutError"), ["HTTP", "Timeout", "Error"]);
        assert_eq!(parts("browser.py"), ["browser", "py"]);
        assert_eq!(parts("utf-8"), ["utf", "8"]);
        assert_eq!(parts(""), Vec::<&str>::new());
    }
    #[test]
    fn the_list_is_sorted_lowercase_and_without_repeats() {
        let words: Vec<_> = include_str!("words.txt").lines().filter(|line| !line.starts_with('#')).collect();
        assert!(words.windows(2).all(|pair| pair[0] < pair[1]), "sorted and unique");
        assert!(words.iter().all(|word| word.bytes().all(|byte| byte.is_ascii_lowercase())));
    }
}
