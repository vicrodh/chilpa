//! The themes marked as favorites, as the one line Settings keeps: their
//! slugs, with commas between them.

pub fn parse(line: &str) -> Vec<String> {
    line.split(',').map(str::trim).filter(|slug| !slug.is_empty()).map(str::to_string).collect()
}

/// The line with `slug` marked, or without it.
pub fn set(line: &str, slug: &str, on: bool) -> String {
    let mut slugs = parse(line);
    slugs.retain(|kept| kept != slug);
    if on && !slug.is_empty() && !slug.contains(',') {
        slugs.push(slug.to_string());
    }
    slugs.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_is_marked_once_and_unmarked() {
        let line = set("", "nord", true);
        let line = set(&line, "user:sea", true);
        assert_eq!(set(&line, "nord", true), "user:sea,nord");
        assert_eq!(parse(&set(&line, "nord", false)), ["user:sea"]);
        assert!(parse(" , ").is_empty());
    }
}
