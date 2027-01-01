use super::*;

fn names(list: &[&str]) -> Vec<String> { list.iter().map(|name| name.to_string()).collect() }

#[test]
fn a_part_title_names_its_whole_work() {
    assert_eq!(work_of_part("Symphony No. 5 in C minor, Op. 67: I. Allegro con brio"), Some("Symphony No. 5 in C minor, Op. 67"));
    assert_eq!(work_of_part("Prelude and Fugue No. 18 in G-Sharp Minor, BWV 887: II. Fugue"), Some("Prelude and Fugue No. 18 in G-Sharp Minor, BWV 887"));
    assert_eq!(work_of_part("Ja, mir hast du Arbeit gemacht, JLB 5: I. Ja, mir hast du Arbeit gemacht"), Some("Ja, mir hast du Arbeit gemacht, JLB 5"));
    assert_eq!(work_of_part("Nocturnes, Op. 9: No. 2 in E-Flat Major"), Some("Nocturnes, Op. 9"));
    assert_eq!(work_of_part("Die Walküre, WWV 86B: Act I: Vorspiel"), Some("Die Walküre, WWV 86B"));
    assert_eq!(work_of_part("Symphony No. 9 - IV. Presto"), Some("Symphony No. 9"));
}

#[test]
fn a_song_title_names_no_work() {
    for title in ["Wildest Dreams", "Run to the Hills - 2015 Remaster", "Lord of the Flies - Live", "22, Acacia Avenue",
        "Sonne (Live in Mexico City)", "Wagner: Das Rheingold, Scene 1: Weia! Waga!", "I Want You: She's So Heavy", "Part of Me: Reprise"] {
        assert_eq!(work_of_part(title), None, "{title}");
    }
}

#[test]
fn a_title_gives_a_work_only_with_a_composer_and_drops_a_printed_composer_name() {
    let title = "Wagner: Das Rheingold, WWV 86A: Scene 1. Weia! Waga!";
    assert_eq!(work_from_title(title, &names(&["Richard Wagner"])).as_deref(), Some("Das Rheingold, WWV 86A"));
    assert_eq!(work_from_title(title, &[]), None);
    assert_eq!(work_from_title("Ja, mir hast du Arbeit gemacht, JLB 5: II. Der Herr", &names(&["Johann Ludwig Bach"])).as_deref(), Some("Ja, mir hast du Arbeit gemacht, JLB 5"));
    assert_eq!(
        work_from_title("Rachmaninov: Piano Concerto No. 3 in D Minor, Op. 30: I. Allegro", &names(&["Sergei Rachmaninoff"])).as_deref(),
        Some("Piano Concerto No. 3 in D Minor, Op. 30")
    );
}

#[test]
fn a_lookup_does_not_propose_a_song_as_its_own_work() {
    assert_eq!(proposed_work("Wildest Dreams", "Wildest Dreams"), None);
    assert_eq!(proposed_work("Sonne", "Sonne (Live in Mexico City)"), None);
    assert_eq!(proposed_work("22 Acacia Avenue", "22, Acacia Avenue"), None);
    assert_eq!(proposed_work("Fear of the Dark", "Fear of the Dark - Live"), None);
    assert_eq!(proposed_work("", "Anything"), None);
}

#[test]
fn a_lookup_proposes_the_whole_work_of_a_part_and_keeps_numbered_works() {
    assert_eq!(proposed_work("Symphony no. 5 in C minor, op. 67: I. Allegro con brio", "Symphony No. 5: I. Allegro con brio").as_deref(),
        Some("Symphony no. 5 in C minor, op. 67"));
    assert_eq!(proposed_work("Ave verum corpus, K. 618", "Ave verum corpus, K. 618").as_deref(), Some("Ave verum corpus, K. 618"));
    assert_eq!(proposed_work("Gangland", "Total Eclipse").as_deref(), Some("Gangland"));
}

#[test]
fn catalogue_numbers_are_read_in_their_printed_forms() {
    for work in ["Symphony No. 5, Op. 67", "Op.67", "BWV 887", "Ave verum corpus, K. 618", "Cello Concerto in B minor, B. 191 (Op. 104)", "Duet, H. 598, Wq. 140",
        "Sinfonia in F Major, Fk. 67", "Souvenir de Florence, TH 118"] {
        assert!(has_catalogue(work), "{work}");
    }
    for work in ["Wildest Dreams", "No More Lies", "Vol. 2", "Plan 9"] {
        assert!(!has_catalogue(work), "{work}");
    }
}

#[test]
fn top_level_part_ordinal_reads_digit_and_letter_markers() {
    assert_eq!(top_level_part_ordinal("Symphony No. 5: I. Allegro"), Some(1));
    assert_eq!(top_level_part_ordinal("Symphony No. 5: III. Scherzo"), Some(3));
    assert_eq!(top_level_part_ordinal("Weihnachtsoratorium, BWV 248 - Teil 2: I. Sinfonia"), Some(2));
    assert_eq!(top_level_part_ordinal("St Matthew Passion, BWV 244, Pt. 2: No. 1, Chorus"), Some(2));
    assert_eq!(top_level_part_ordinal("Symphony No. 8 - Part Two: I. Poco adagio"), Some(2));
    assert_eq!(top_level_part_ordinal("Song - Live"), None);
}

#[test]
fn classical_sections_subletters_spelled_parts_and_initials_are_parsed() {
    assert_eq!(work_of_part("Symphony No. 3: IVa. Very slow"), Some("Symphony No. 3"));
    assert_eq!(work_of_part("Symphony No. 3: VIf. Tempo I"), Some("Symphony No. 3"));
    assert_eq!(work_of_part("I Want: Next"), None);
    assert_eq!(work_of_part("In. Context: Next"), None);
    assert_eq!(work_of_part("Nocturne, Op. 9, No. 2"), None);
    assert_eq!(work_of_part("Christmas Oratorio, BWV 248 - Teil 1: I. Chorus"), Some("Christmas Oratorio, BWV 248"));
    assert_eq!(
        work_from_title("J.S. Bach: Brandenburg Concerto No. 2 in F Major, BWV 1047: III. Allegro assai", &names(&["Johann Sebastian Bach"])).as_deref(),
        Some("Brandenburg Concerto No. 2 in F Major, BWV 1047")
    );
    assert_eq!(
        work_from_title("L. v. Beethoven - Symphony No. 5, Op. 67: I. Allegro con brio", &names(&["Ludwig van Beethoven"])).as_deref(),
        Some("Symphony No. 5, Op. 67")
    );

    let classical = names(&["Classical Composer"]);
    for (title, expected) in [
        ("Mass in B minor, BWV 232, I. Kyrie: No. 1, Kyrie eleison", "Mass in B minor, BWV 232"),
        ("St Matthew Passion, BWV 244, Pt. 1: No. 1, Chorus", "St Matthew Passion, BWV 244"),
        ("Symphony No. 8 - Part One: Hymnus", "Symphony No. 8"),
        ("Symphony No. 3 in D Minor, Erste Abteilung: I. Kräftig. Entschieden", "Symphony No. 3 in D Minor"),
        ("Symphony No. 3 in D Minor, Zweite Abteilung: II. Tempo di Menuetto", "Symphony No. 3 in D Minor"),
        ("Die Schöpfung, Erster Teil: I. Einleitung", "Die Schöpfung"),
        ("Messiah, First Part: I. Sinfony", "Messiah"),
        ("Lohengrin, WWV 75, Act I: Prelude", "Lohengrin, WWV 75"),
        ("Lohengrin, WWV 75, Act II Scene 2: Euch Lüften, die mein Klagen", "Lohengrin, WWV 75"),
        ("Die Zauberflöte, Akt 2: March of the Priests", "Die Zauberflöte"),
        ("Parsifal, Erster Aufzug: Vorspiel", "Parsifal"),
    ] {
        assert_eq!(work_from_part_or_movement(title, &classical, true).as_deref(), Some(expected), "{title}");
    }

    let artist = names(&["Pop Artist"]);
    for title in [
        "Song: Part One",
        "Cocaine, Part 2",
        "Hello, Act I",
        "Song, First Part",
        "Song: Erste Abteilung",
        "Symphony No. 8 - Part One: Hymnus",
        "Lohengrin, WWV 75, Act I: Prelude",
    ] {
        assert_eq!(work_of_part(title), None, "{title}");
        assert_eq!(work_from_title_classical(title, &artist, false), None, "{title}");
    }
}

#[test]
fn classical_tempo_standalone_and_album_prefix_ignore_non_classical_tracks() {
    assert_eq!(
        work_from_title_classical("Partita No. 1, BWV 825: Allemande", &names(&["Johann Sebastian Bach"]), true).as_deref(),
        Some("Partita No. 1, BWV 825")
    );
    assert_eq!(
        work_from_title_classical("Nocturne in C minor", &names(&["Frédéric Chopin"]), true).as_deref(),
        Some("Nocturne in C minor")
    );
    assert_eq!(work_from_title_classical("Nocturne in C minor", &names(&["Pop Artist"]), false), None);
    assert_eq!(work_from_title_classical("Applause (Live at Hall, 2004)", &names(&["Gustav Mahler"]), true), None);

    let prefixes = common_album_work_prefixes(
        &[
            (1, "Pictures at an Exhibition: Promenade"),
            (2, "Pictures at an Exhibition: Gnomus"),
            (3, "Isolated Piece: Prelude"),
            (4, "Encore - Live"),
        ],
        &names(&["Modest Mussorgsky"]),
    );
    assert_eq!(prefixes.get(&1).map(String::as_str), Some("Pictures at an Exhibition"));
    assert_eq!(prefixes.get(&2).map(String::as_str), Some("Pictures at an Exhibition"));
    assert!(!prefixes.contains_key(&3));
    assert!(!prefixes.contains_key(&4));

    let live_prefixes = common_album_work_prefixes(
        &[
            (10, "Eine Alpensinfonie, Op. 64, TrV 233: Night (1) (Live)"),
            (11, "Eine Alpensinfonie, Op. 64, TrV 233: Sunrise (Live)"),
            (12, "Eine Alpensinfonie, Op. 64, Trv 233: Through Thickets (Live)"),
        ],
        &names(&["Richard Strauss"]),
    );
    assert_eq!(live_prefixes.get(&10).map(String::as_str), Some("Eine Alpensinfonie, Op. 64, TrV 233"));
    assert_eq!(live_prefixes.get(&11).map(String::as_str), Some("Eine Alpensinfonie, Op. 64, TrV 233"));
    assert_eq!(live_prefixes.get(&12).map(String::as_str), Some("Eine Alpensinfonie, Op. 64, TrV 233"));
}

#[test]
fn non_ascii_words_after_commas_do_not_panic() {
    assert_eq!(roman_with_sub_letter("daß", true), None);
    assert_eq!(roman_with_sub_letter("Buß", true), None);
    assert_eq!(roman_with_sub_letter("Grüße", true), None);
    assert_eq!(work_from_title("Dank, König, dir, daß du zu richten kamst!", &[]), None);
    assert_eq!(work_from_title("Lohengrin: Dank, König, dir, daß du zu richten kamst!", &[]), None);
    assert_eq!(work_from_title("Work: Buß und Reu", &[]), None);
    assert_eq!(
        work_from_title_classical(
            "Wagner: Lohengrin, WWV 75, Act I Scene 1: Dank, König, dir, daß du zu richten kamst!",
            &names(&["Richard Wagner"]),
            true,
        ).as_deref(),
        Some("Lohengrin, WWV 75")
    );
}

#[test]
fn non_classical_titles_with_a_songwriter_credit_name_no_work() {
    let pop = names(&["Jane Writer"]);
    for title in [
        "Album - Intro", "Track (Live)", "Interlude: Allegro", "J.J. Cale - Cocaine",
        "Kill Em All: Intro", "Dreams - Live", "Song: Part One", "Cocaine, Part 2", "Hello, Act I",
    ] {
        assert_eq!(work_from_title_classical(title, &pop, false), None, "{title}");
    }
}

#[test]
fn explicit_work_tags_strip_section_suffixes_only_when_classical() {
    let mahler = "Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\"";
    for (work, expected_base, expected_ord) in [
        ("Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Erster Teil", mahler, 1),
        ("Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Zweiter Teil", mahler, 2),
        ("Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Zweiter Teil: Schlußszene aus \"Faust\"", mahler, 2),
        ("Symphony No. 3 in D Minor, Erste Abteilung", "Symphony No. 3 in D Minor", 1),
        ("Symphony No. 3 in D Minor, Zweite Abteilung", "Symphony No. 3 in D Minor", 2),
        ("St Matthew Passion, BWV 244, Pt. 1", "St Matthew Passion, BWV 244", 1),
        ("St Matthew Passion, BWV 244, Pt. 2", "St Matthew Passion, BWV 244", 2),
        ("Messiah, Part One", "Messiah", 1),
        ("Messiah, Part Two", "Messiah", 2),
        ("Christmas Oratorio, BWV 248 - Teil 2", "Christmas Oratorio, BWV 248", 2),
        ("Lohengrin, WWV 75: Act I", "Lohengrin, WWV 75", 1),
        ("Parsifal, Erster Aufzug", "Parsifal", 1),
        ("Das Wohltemperierte Klavier, 1. Teil", "Das Wohltemperierte Klavier", 1),
        ("Symphony No. 3, 2. Abteilung", "Symphony No. 3", 2),
        ("Parsifal, WWV 111 / Act 3", "Parsifal, WWV 111", 3),
        ("Die Walküre, WWV 86B / Dritter Akt", "Die Walküre, WWV 86B", 3),
        ("Tannhäuser, WWV 70 - Paris version / Act 1", "Tannhäuser, WWV 70 - Paris version", 1),
        ("Das Rheingold: Scene IV", "Das Rheingold", 4),
        ("Das Rheingold: Scene I. Vorspiel", "Das Rheingold", 1),
        ("Das Rheingold / Zweite Szene", "Das Rheingold", 2),
        ("Die Walküre, Act II Scene 1", "Die Walküre", 2),
    ] {
        assert_eq!(split_work_section(work), Some((expected_base, expected_ord)), "{work}");
        assert_eq!(work_without_section(work, true), expected_base, "{work}");
    }

    for unchanged in [
        "Symphony No. 5 in C minor, Op. 67",
        "Nocturne, Op. 9, No. 2",
        "Nocturnes, Op. 9: No. 2",
        "Act I",
        "A, Part 1",
        "The Well-Tempered Clavier, Book I, BWV 846–869",
        "The Well-Tempered Clavier, Book II, BWV 870–893",
        "Das Wohltemperierte Klavier, Teil 2, BWV 870–893",
        "Préludes, Book 1",
        "Années de pèlerinage, 2. Buch",
        "Scenes from Goethe's Faust",
        "Kyrie / Gloria",
    ] {
        assert_eq!(split_work_section(unchanged), None, "{unchanged}");
        assert_eq!(work_without_section(unchanged, true), unchanged, "{unchanged}");
    }

    for non_classical in ["Cocaine, Part 2", "Hello, Act I", "Symphony No. 8, Erster Teil"] {
        assert_eq!(work_without_section(non_classical, false), non_classical, "{non_classical}");
    }
}

#[test]
fn non_musical_titles_and_excluded_works_are_dropped() {
    for title in [
        "Applause",
        "Applause (Live From Philharmonie, Berlin 2005)",
        "Opening Applause [Live]",
        "Orchestra Tuning",
        "Applaus",
    ] {
        assert!(is_non_musical_title(title), "{title}");
        assert_eq!(proposed_work("Symphony No. 4", title), None, "{title}");
    }
    for title in ["Symphony No. 4", "Applause for the King", "Seven Early Songs"] {
        assert!(!is_non_musical_title(title), "{title}");
    }
    for work in [
        "Non-Royalty Bearing: Applause",
        "Non-Royalty Bearing - Tuning",
        "Non Royalty Bearing",
        "Applause",
        "Non-applicable",
        "Not Applicable",
        "Various Composers",
    ] {
        assert!(is_excluded_work(work), "{work}");
        assert_eq!(proposed_work(work, "Track"), None, "{work}");
    }
    assert!(!is_excluded_work("Symphony No. 4 in G major"));
    assert!(!is_excluded_work(""));
}
