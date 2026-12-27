//! Whether Collections is there at all.

use std::sync::OnceLock;

/// What Chilpa does when it is told nothing.
pub const ON_BY_DEFAULT: bool = false;

/// `1` turns Collections on and `0` turns it off, whatever the default.
const VARIABLE: &str = "CHILPA_COLLECTIONS";

/// Whether Collections is on. It is read once, so that no two places can
/// disagree while Chilpa runs. Off hides it and stops its work; what the
/// listener kept stays where it is.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| decided(std::env::var(VARIABLE).ok().as_deref()))
}

fn decided(said: Option<&str>) -> bool {
    match said {
        Some("1") => true,
        Some("0") => false,
        _ => ON_BY_DEFAULT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_and_zero_decide_and_anything_else_is_the_default() {
        assert!(decided(Some("1")));
        assert!(!decided(Some("0")));
        for said in [None, Some(""), Some("true"), Some("on"), Some(" 1"), Some("10")] {
            assert_eq!(decided(said), ON_BY_DEFAULT, "{said:?}");
        }
    }

    #[test]
    fn collections_ships_off() {
        assert!(!ON_BY_DEFAULT);
    }
}
