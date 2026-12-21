//! The fields the editor edits, what each accepts and how it is written
//! down.
//!
//! Every value is text, in the form it is shown: a list is its values a
//! semicolon apart, a flag is "true" or "false", a number is its digits or
//! nothing.

use chilpa_library::sidecar::{join, split};

/// The most values a list takes, and the most characters a value of one.
const MOST_VALUES: usize = 64;
const LONGEST_VALUE: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// A text of up to that many characters.
    Text(usize),
    List,
    Flag,
    Advisory,
    Date,
    Number,
    Uuid,
    UuidList,
    Digits,
    /// A loudness gain in decibels, as tags write it: "-7.23 dB".
    Gain,
    /// A sample peak as a fraction of full scale: "0.987654".
    Peak,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Field {
    pub name: &'static str,
    pub kind: Kind,
    /// It cannot be left empty.
    pub required: bool,
}

const fn field(name: &'static str, kind: Kind, required: bool) -> Field {
    Field { name, kind, required }
}

/// A record's fields, in the order they are shown.
pub(crate) const ALBUM: [Field; 15] = [
    field("title", Kind::Text(512), true),
    field("album_artist", Kind::Text(512), true),
    field("album_artists", Kind::List, false),
    field("album_composers", Kind::List, false),
    field("compilation", Kind::Flag, false),
    field("date", Kind::Date, false),
    field("genres", Kind::List, false),
    field("catalog_number", Kind::Text(128), false),
    field("label", Kind::Text(256), false),
    field("musicbrainz_release_id", Kind::Uuid, false),
    field("musicbrainz_release_group_id", Kind::Uuid, false),
    field("musicbrainz_album_artist_ids", Kind::UuidList, false),
    field("discogs_release_id", Kind::Digits, false),
    field("replaygain_album_gain", Kind::Gain, false),
    field("replaygain_album_peak", Kind::Peak, false),
];

/// A track's.
pub(crate) const TRACK: [Field; 31] = [
    field("title", Kind::Text(512), true),
    field("artist_credit", Kind::Text(512), true),
    field("artists", Kind::List, false),
    field("track_number", Kind::Number, false),
    field("disc_number", Kind::Number, false),
    field("disc_subtitle", Kind::Text(512), false),
    field("work", Kind::Text(512), false),
    field("section", Kind::Text(512), false),
    field("movement", Kind::Text(512), false),
    field("movement_number", Kind::Number, false),
    field("movement_total", Kind::Number, false),
    field("work_type", Kind::Text(128), false),
    field("opus", Kind::Text(128), false),
    field("composers", Kind::List, false),
    field("composer_sort", Kind::List, false),
    field("musicbrainz_composer_ids", Kind::UuidList, false),
    field("musicbrainz_work_id", Kind::Uuid, false),
    field("musicbrainz_recording_work_id", Kind::Uuid, false),
    field("lyricists", Kind::List, false),
    field("arrangers", Kind::List, false),
    field("conductors", Kind::List, false),
    field("orchestras", Kind::List, false),
    field("ensembles", Kind::List, false),
    field("choirs", Kind::List, false),
    field("performers", Kind::List, false),
    field("musicbrainz_recording_id", Kind::Uuid, false),
    field("musicbrainz_track_id", Kind::Uuid, false),
    field("musicbrainz_artist_ids", Kind::UuidList, false),
    field("explicit", Kind::Advisory, false),
    field("replaygain_track_gain", Kind::Gain, false),
    field("replaygain_track_peak", Kind::Peak, false),
];

pub(crate) fn album(name: &str) -> Option<usize> {
    ALBUM.iter().position(|f| f.name == name)
}

pub(crate) fn track(name: &str) -> Option<usize> {
    TRACK.iter().position(|f| f.name == name)
}

/// Whether a field's values can have text replaced in them: words, and the
/// words of a list. Numbers, dates and identifiers cannot.
pub(crate) fn replaceable(kind: Kind) -> bool {
    matches!(kind, Kind::Text(_) | Kind::List)
}

/// `text` with `find` replaced by `to`. `whole` replaces the value only when
/// it is `find`, ignoring the spaces around it; otherwise every occurrence
/// is replaced. `case` tells capitals apart. Letters are compared one by one,
/// so no character is ever cut in half.
pub(crate) fn substitute(text: &str, find: &str, to: &str, whole: bool, case: bool) -> String {
    if find.is_empty() {
        return text.to_string();
    }
    let same = |a: char, b: char| if case { a == b } else { a == b || a.to_lowercase().eq(b.to_lowercase()) };
    let needle: Vec<char> = find.chars().collect();
    if whole {
        let held: Vec<char> = text.trim().chars().collect();
        let wanted: Vec<char> = find.trim().chars().collect();
        let matches = held.len() == wanted.len() && held.iter().zip(&wanted).all(|(a, b)| same(*a, *b));
        return if matches { to.to_string() } else { text.to_string() };
    }
    let letters: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < letters.len() {
        let end = at + needle.len();
        if end <= letters.len() && letters[at..end].iter().zip(&needle).all(|(a, b)| same(*a, *b)) {
            out.push_str(to);
            at = end;
        } else {
            out.push(letters[at]);
            at += 1;
        }
    }
    out
}

pub(crate) fn label(name: &str, of_track: bool) -> String {
    let label = match name {
        "title" if of_track => chilpa_i18n::mark("Title"), "title" => chilpa_i18n::mark("Album"), "album_artist" => chilpa_i18n::mark("Album artist"), "album_artists" => chilpa_i18n::mark("Album artists"),
        "compilation" => chilpa_i18n::mark("Compilation"), "date" => chilpa_i18n::mark("Date"), "genres" => chilpa_i18n::mark("Genres"), "catalog_number" => chilpa_i18n::mark("Catalog number"), "label" => chilpa_i18n::mark("Label"),
        "musicbrainz_release_id" => chilpa_i18n::mark("MusicBrainz release"), "musicbrainz_release_group_id" => chilpa_i18n::mark("MusicBrainz release group"),
        "musicbrainz_album_artist_ids" => chilpa_i18n::mark("MusicBrainz album artists"), "discogs_release_id" => chilpa_i18n::mark("Discogs release"),
        "artist_credit" => chilpa_i18n::mark("Artist"), "artists" => chilpa_i18n::mark("Artists"), "track_number" => chilpa_i18n::mark("Track"), "disc_number" => chilpa_i18n::mark("Disc"), "disc_subtitle" => chilpa_i18n::mark("Disc subtitle"),
        "work" => chilpa_i18n::mark("Work"), "section" => chilpa_i18n::mark("Section"),
        "movement" => chilpa_i18n::mark("Movement"), "movement_number" => chilpa_i18n::mark("Movement number"),
        "movement_total" => chilpa_i18n::mark("Movement total"), "work_type" => chilpa_i18n::mark("Work type"),
        "opus" => chilpa_i18n::mark("Opus"), "album_composers" => chilpa_i18n::mark("Album composers"),
        "composers" => chilpa_i18n::mark("Composers"), "composer_sort" => chilpa_i18n::mark("Composer sort"),
        "musicbrainz_composer_ids" => chilpa_i18n::mark("MusicBrainz composers"),
        "musicbrainz_work_id" => chilpa_i18n::mark("MusicBrainz work"),
        "musicbrainz_recording_work_id" => chilpa_i18n::mark("MusicBrainz recording work"),
        "lyricists" => chilpa_i18n::mark("Lyricists"), "arrangers" => chilpa_i18n::mark("Arrangers"),
        "conductors" => chilpa_i18n::mark("Conductors"), "orchestras" => chilpa_i18n::mark("Orchestras"),
        "ensembles" => chilpa_i18n::mark("Ensembles"), "choirs" => chilpa_i18n::mark("Choirs"),
        "performers" => chilpa_i18n::mark("Performers"), "musicbrainz_recording_id" => chilpa_i18n::mark("MusicBrainz recording"),
        "musicbrainz_track_id" => chilpa_i18n::mark("MusicBrainz track"), "musicbrainz_artist_ids" => chilpa_i18n::mark("MusicBrainz artists"), "explicit" => chilpa_i18n::mark("Content advisory"),
        "replaygain_album_gain" => chilpa_i18n::mark("Album gain"), "replaygain_album_peak" => chilpa_i18n::mark("Album peak"),
        "replaygain_track_gain" => chilpa_i18n::mark("Track gain"), "replaygain_track_peak" => chilpa_i18n::mark("Track peak"), _ => chilpa_i18n::mark("Metadata"),
    };
    chilpa_i18n::t(label)
}

/// What somebody typed, as it is kept.
pub(crate) fn normalize(kind: Kind, text: &str) -> String {
    match kind {
        Kind::Text(_) | Kind::Date | Kind::Number | Kind::Digits | Kind::Advisory => text.trim().to_string(),
        Kind::List => join(&split(text)),
        Kind::Flag => (text.trim() == "true").to_string(),
        Kind::Uuid => text.trim().to_lowercase(),
        Kind::UuidList => join(&split(&text.to_lowercase())),
        // Written the way tags write them, so every player reads it.
        Kind::Gain => decibels(text).map_or_else(|| text.trim().to_string(), |db| format!("{db:+.2} dB")),
        Kind::Peak => fraction(text).map_or_else(|| text.trim().to_string(), |peak| format!("{peak:.6}")),
    }
}

/// A gain as somebody types it: "-7.23", "-7.23 dB", "+1.5dB". Within what
/// a gain can be, so a typo of a hundred decibels is not taken.
fn decibels(text: &str) -> Option<f64> {
    let text = text.trim();
    let number = text.strip_suffix("dB").or_else(|| text.strip_suffix("db")).or_else(|| text.strip_suffix("DB")).unwrap_or(text).trim();
    number.parse::<f64>().ok().filter(|db| db.is_finite() && (-64.0..=64.0).contains(db))
}

/// A peak: zero or more, up to a few times full scale for clipped masters.
fn fraction(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|peak| peak.is_finite() && (0.0..=16.0).contains(peak))
}

/// Whether two values say the same. Two lists do in any order and any case,
/// and an id in any case.
pub(crate) fn same(kind: Kind, a: &str, b: &str) -> bool {
    match kind {
        Kind::Uuid => a.trim().eq_ignore_ascii_case(b.trim()),
        Kind::List | Kind::UuidList => {
            let sorted = |text: &str| {
                let mut values: Vec<String> = split(text).into_iter().map(|v| v.to_lowercase()).collect();
                values.sort();
                values
            };
            sorted(a) == sorted(b)
        }
        _ => a == b,
    }
}

/// A year, a year and a month, or a whole day.
pub(crate) fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if !matches!(bytes.len(), 4 | 7 | 10) {
        return false;
    }
    let shaped = bytes.iter().enumerate().all(|(i, b)| match i {
        4 | 7 => *b == b'-',
        _ => b.is_ascii_digit(),
    });
    if !shaped {
        return false;
    }
    let part = |from: usize, to: usize| text.get(from..to).and_then(|p| p.parse::<u32>().ok());
    let year = part(0, 4).is_some_and(|y| (1..=3000).contains(&y));
    let month = bytes.len() < 7 || part(5, 7).is_some_and(|m| (1..=12).contains(&m));
    let day = bytes.len() < 10 || part(8, 10).is_some_and(|d| (1..=31).contains(&d));
    year && month && day
}

/// The year a date starts with.
pub(crate) fn year_of(date: &str) -> Option<i32> {
    is_date(date).then(|| date.get(..4)?.parse().ok()).flatten()
}

fn is_uuid(text: &str) -> bool {
    chilpa_meta::text::is_uuid(text)
}

/// Why a value cannot be saved, in the user's language. Empty when it can.
/// `of_a_track` says whose field it is, for the words of what is missing.
pub(crate) fn invalid(field: &Field, of_a_track: bool, value: &str) -> String {
    if value.is_empty() {
        if !field.required {
            return String::new();
        }
        return match (of_a_track, field.name) {
            (false, "title") => chilpa_i18n::t("the record has no title"),
            (false, _) => chilpa_i18n::t("the record has no artist"),
            (true, "title") => chilpa_i18n::t("a track has no title"),
            (true, _) => chilpa_i18n::t("a track has no artist"),
        };
    }
    let too_long = |most: usize| chilpa_i18n::t_args("that is longer than {} characters", &[&most.to_string()]);
    match field.kind {
        Kind::Advisory if !matches!(value, "true" | "false") => chilpa_i18n::t("Choose Unknown, Clean or Explicit"),
        Kind::Text(most) if value.chars().count() > most => too_long(most),
        Kind::List | Kind::UuidList => {
            let values = split(value);
            if values.len() > MOST_VALUES {
                return chilpa_i18n::t_args("that is more than {} values", &[&MOST_VALUES.to_string()]);
            }
            if values.iter().any(|v| v.chars().count() > LONGEST_VALUE) {
                return too_long(LONGEST_VALUE);
            }
            if field.kind == Kind::UuidList && !values.iter().all(|v| is_uuid(v)) {
                return chilpa_i18n::t("that is not a MusicBrainz id");
            }
            String::new()
        }
        Kind::Date if !is_date(value) => {
            chilpa_i18n::t("a date is a year, a year and a month, or a full day: 1984, 1984-09, 1984-09-03")
        }
        Kind::Number if !value.parse::<u32>().is_ok_and(|n| (1..=9999).contains(&n)) => {
            chilpa_i18n::t("a number from 1 to 9999, or nothing")
        }
        Kind::Uuid if !is_uuid(value) => chilpa_i18n::t("that is not a MusicBrainz id"),
        Kind::Digits if !chilpa_meta::text::is_number(value) => chilpa_i18n::t("that is not a Discogs release number"),
        Kind::Gain if decibels(value).is_none() => chilpa_i18n::t("a gain in decibels from -64 to +64, like -7.23 dB"),
        Kind::Peak if fraction(value).is_none() => chilpa_i18n::t("a peak from 0 to 16, like 0.987654"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_has_text_replaced_in_one_step() {
        assert_eq!(substitute("Live in Berlin (Live)", "Live", "Vivo", false, true), "Vivo in Berlin (Vivo)", "every occurrence");
        assert_eq!(substitute("Feat. Somebody", "feat.", "feat.", false, false), "feat. Somebody", "capitals ignored unless asked");
        assert_eq!(substitute("Feat. Somebody", "feat.", "with", false, true), "Feat. Somebody", "asked, they count");
        assert_eq!(substitute(" The Band ", "the band", "Band, The", true, false), "Band, The", "the whole value, spaces around aside");
        assert_eq!(substitute("The Band Live", "the band", "x", true, false), "The Band Live", "a part is not the whole");
        assert_eq!(substitute("Çé Çé", "çé", "ok", false, false), "ok ok", "letters, not bytes");
        assert_eq!(substitute("İstanbul", "i̇", "I", false, false), "İstanbul", "a letter that lowers to two never matches half of it");
        assert_eq!(substitute("value", "", "x", false, false), "value", "nothing to find changes nothing");
    }

    #[test]
    fn a_gain_and_a_peak_are_kept_the_way_tags_write_them() {
        assert_eq!(normalize(Kind::Gain, " -7.234 "), "-7.23 dB");
        assert_eq!(normalize(Kind::Gain, "1.5dB"), "+1.50 dB");
        assert_eq!(normalize(Kind::Gain, "+0 dB"), "+0.00 dB");
        assert_eq!(normalize(Kind::Peak, "0.98765432"), "0.987654");
        assert_eq!(normalize(Kind::Gain, "loud"), "loud", "what is not a gain is kept to be refused");
        let gain = ALBUM[album("replaygain_album_gain").unwrap()];
        let peak = TRACK[track("replaygain_track_peak").unwrap()];
        assert!(invalid(&gain, false, "-7.23 dB").is_empty());
        assert!(invalid(&gain, false, "").is_empty(), "it can be left empty");
        assert!(!invalid(&gain, false, "-120 dB").is_empty(), "a hundred decibels is a typo");
        assert!(!invalid(&gain, false, "loud").is_empty());
        assert!(invalid(&peak, true, "1.000000").is_empty());
        assert!(!invalid(&peak, true, "-0.5").is_empty(), "a peak is never below silence");
        assert!(!replaceable(Kind::Gain) && !replaceable(Kind::Peak), "numbers take no text replacement");
    }

    #[test]
    fn the_fields_are_the_ones_a_sidecar_holds_in_the_same_order() {
        let names = |fields: &[Field]| fields.iter().map(|f| f.name).collect::<Vec<_>>();
        assert_eq!(names(&ALBUM), chilpa_library::sidecar::ALBUM_FIELDS);
        assert_eq!(names(&TRACK), chilpa_library::sidecar::TRACK_FIELDS);
    }

    #[test]
    fn a_date_is_a_year_a_month_or_a_day() {
        for date in ["1984", "1984-09", "1984-09-03", "0001", "3000-12-31"] {
            assert!(is_date(date), "{date}");
        }
        for date in ["", "84", "1984-9", "1984-13", "1984-00", "1984-09-32", "1984/09/03", "3001", "0000", "1984-09-03T00:00:00", "19840903"] {
            assert!(!is_date(date), "{date}");
        }
        assert_eq!(year_of("1984-09-03"), Some(1984));
        assert_eq!(year_of("sometime"), None);
    }

    #[test]
    fn what_is_typed_is_kept_tidy() {
        assert_eq!(normalize(Kind::Text(512), "  A title  "), "A title");
        assert_eq!(normalize(Kind::List, "Rock;Blues ; rock\nSoul"), "Rock; Blues; Soul");
        assert_eq!(normalize(Kind::Uuid, " 3D3207F9-C4C2-425C-A364-F359B4320805 "), "3d3207f9-c4c2-425c-a364-f359b4320805");
        assert_eq!(normalize(Kind::Flag, "true"), "true");
        assert_eq!(normalize(Kind::Flag, "yes"), "false");
    }

    #[test]
    fn a_list_is_the_same_in_any_order_and_any_case() {
        assert!(same(Kind::List, "Rock; Blues", "blues; ROCK"));
        assert!(!same(Kind::List, "Rock; Blues", "Rock"));
        assert!(!same(Kind::Text(512), "Rock", "rock"), "a title is not a list");
    }

    #[test]
    fn a_value_that_cannot_be_saved_says_why() {
        let of = |fields: &[Field], name: &str| *fields.iter().find(|f| f.name == name).unwrap();
        assert!(!invalid(&of(&ALBUM, "title"), false, "").is_empty());
        assert!(!invalid(&of(&ALBUM, "album_artist"), false, "").is_empty());
        assert!(invalid(&of(&ALBUM, "genres"), false, "").is_empty(), "what is not required may be empty");
        assert!(!invalid(&of(&ALBUM, "catalog_number"), false, &"x".repeat(129)).is_empty());
        assert!(invalid(&of(&ALBUM, "catalog_number"), false, &"ñ".repeat(128)).is_empty(), "characters, not bytes");
        assert!(!invalid(&of(&ALBUM, "date"), false, "1984-9-3").is_empty());
        assert!(!invalid(&of(&ALBUM, "discogs_release_id"), false, "r1234").is_empty());
        assert!(!invalid(&of(&ALBUM, "musicbrainz_release_id"), false, "1234").is_empty());
        assert!(!invalid(&of(&ALBUM, "musicbrainz_album_artist_ids"), false, "3d3207f9-c4c2-425c-a364-f359b4320805; nope").is_empty());
        assert!(!invalid(&of(&TRACK, "track_number"), true, "0").is_empty());
        assert!(!invalid(&of(&TRACK, "track_number"), true, "10000").is_empty());
        assert!(invalid(&of(&TRACK, "track_number"), true, "12").is_empty());
        let many = (0..65).map(|n| n.to_string()).collect::<Vec<_>>().join("; ");
        assert!(!invalid(&of(&TRACK, "composers"), true, &many).is_empty());
    }
}
