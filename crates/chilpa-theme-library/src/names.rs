//! What a theme may be called. The names of Chilpa's own themes are taken
//! for good: a file that carries one comes in under a numbered name.

/// As long as the list shows without cutting much of it.
const MAX_CHARS: usize = 60;

/// Marks that turn the direction of the text around them: in a name they
/// would rearrange the line it is shown in.
fn turns_text(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The name on one line and within its length; `None` when nothing is left.
pub fn clean(name: &str) -> Option<String> {
    let plain: String = name.chars().filter(|c| !turns_text(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let line = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = line.chars().take(MAX_CHARS).collect();
    Some(short.trim_end().to_string()).filter(|name| !name.is_empty())
}

/// A name as it is compared: "tokyo-night", "Tokyo Night" and
/// "TOKYO  NIGHT" are one. A name of only symbols is itself.
pub fn key(name: &str) -> String {
    let letters: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    if letters.is_empty() { name.trim().to_lowercase() } else { letters }
}

/// The name, or the first of "name 2", "name 3"... nobody has.
pub fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    (2u32..)
        .map(|n| {
            let tail = format!(" {n}");
            let head: String = name.chars().take(MAX_CHARS - tail.len()).collect();
            format!("{}{tail}", head.trim_end())
        })
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_line_of_a_sane_length() {
        assert_eq!(clean("  My\n  theme\t"), Some("My theme".into()));
        assert_eq!(clean("a\u{202e}b"), Some("ab".into()));
        assert_eq!(clean(" \u{0} "), None);
        assert_eq!(clean(&"é".repeat(200)).unwrap().chars().count(), MAX_CHARS);
    }

    #[test]
    fn spelling_does_not_get_around_a_name() {
        assert_eq!(key("Tokyo Night"), key("tokyo-night"));
        assert_eq!(key("  NORD "), key("Nord"));
        assert_ne!(key("Nord"), key("Nord 2"));
        assert_ne!(key("***"), key("+++"));
    }

    #[test]
    fn a_taken_name_is_numbered_within_the_length() {
        let taken = |name: &str| ["nord", "nord2"].contains(&key(name).as_str());
        assert_eq!(free("Nord", taken), "Nord 3");
        assert_eq!(free("Mine", taken), "Mine");
        let long = "x".repeat(MAX_CHARS);
        let numbered = free(&long, |name| name == long);
        assert!(numbered.ends_with(" 2") && numbered.chars().count() == MAX_CHARS);
    }
}
