//! Which composers the Classical switch lists. A genre tag speaks of a
//! track, and a compilation carries one for the sake of a piece or two: an
//! anime's record is "Anime; Classical; J-Pop" on every track for the Bach
//! it has, and that makes nobody else on it a classical composer.

use super::person_composer;

/// Names that credit nobody: a traditional tune has no composer to list.
const NOBODY: &[&str] = &["traditional", "trad", "anonymous", "anonyme", "anonymus", "anonym", "unknown"];

/// Whether a track with `genres` makes the composer it credits, by the name
/// the library shows, a classical one. A track of the Classical family alone
/// does; one that is of another kind as well does only for a composer the
/// table knows.
pub fn stands<S: AsRef<str>>(name: &str, genres: &[S]) -> bool {
    let plain = name.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    !NOBODY.contains(&plain.as_str())
        && chilpa_genres::any_classical(genres)
        && (person_composer(name).is_some() || !chilpa_genres::any_other_family(genres))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_of_classical_alone_makes_its_composer_one() {
        assert!(stands("Michael Kamen", &["Classical"]));
        assert!(stands("Giulio Regondi", &["Classical", "Baroque", "My Sunday collection"]));
        for silent in ["Instrumental", "Piano", "Live", "Orchestral"] {
            assert!(stands("Giulio Regondi", &["Classical", silent]), "{silent} is no other kind of music");
        }
        assert!(!stands("Michael Kamen", &["Heavy Metal", "Rock"]));
        assert!(!stands::<&str>("Ludwig van Beethoven", &[]));
    }

    #[test]
    fn a_track_of_another_kind_too_makes_one_only_of_whom_the_table_knows() {
        for other in ["J-Pop", "Rock", "Soundtrack", "Anime", "Stage & Screen"] {
            assert!(!stands("Bart Howard", &["Classical", other]), "{other}");
            assert!(stands("Johann Sebastian Bach", &["Classical", other]), "{other}");
        }
    }

    #[test]
    fn a_tune_with_no_composer_lists_nobody() {
        for name in ["Traditional", "[traditional]", "Trad.", "Anonymous", "Anonyme"] {
            assert!(!stands(name, &["Classical"]), "{name}");
        }
    }
}
