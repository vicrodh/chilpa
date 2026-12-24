//! Which instruments a printed title names. A word is an instrument only
//! where a title says what the work is for: after "for" ("Sonata for Violin
//! and Piano"), before a form ("Cello Suite"), after a form ("Pièces de
//! clavecin") or inside a compound ("Klavierkonzert"). Elsewhere the same
//! word is a nickname, a surname or a story, and names nothing.
use chilpa_library::{store::query::fold, work_titles::form_of};
use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE: &str = include_str!("../data/instruments.tsv");

/// Sung works whose titles say no form.
const SUNG: &str = include_str!("../data/sung-works.txt");

const FORMS: &[&str] = &[
    "concerto", "concertos", "concerti", "concertino", "konzert", "konzerte", "konzertstuck", "konzertstucke", "concierto", "conciertos", "concert", "concerten",
    "sonata", "sonatas", "sonate", "sonaten", "sonates", "sonatina", "sonatinas", "sonatine", "sonatinen", "suite", "suites", "suiten", "partita", "partitas", "partiten",
    "duo", "duos", "duet", "duets", "duett", "duette", "trio", "trios", "quartet", "quartets", "quartett", "quartette", "quatuor", "kwartet",
    "quintet", "quintets", "quintett", "quintette", "kwintet", "sextet", "sextett", "septet", "octet", "nonet",
    "etude", "etudes", "etuden", "study", "studies", "caprice", "caprices", "piece", "pieces", "stuck", "stucke", "work", "works", "werk", "werke", "werken", "music", "musik", "muziek",
    "variations", "variationen", "fantasia", "fantasias", "fantasy", "fantasie", "fantasien", "phantasie", "rhapsody", "romance", "romances", "romanze", "romanzen",
    "impromptu", "impromptus", "prelude", "preludes", "fugue", "fugues", "toccata", "toccatas", "chorale", "chorales", "nocturne", "nocturnes", "waltz", "waltzes", "ballade", "ballades", "ballad",
    "symphony", "symphonies", "konsert", "соната", "концерт",
];
/// Forms that take their instrument after "de", "di" or "a".
const BEFORE: &[&str] = &["livre", "livres", "libro", "obras", "oeuvres", "concerts"];
const FOR: &[&str] = &["for", "fur", "fuer", "pour", "per", "para", "por", "voor", "для"];
const OF: &[&str] = &["de", "d", "di", "do", "a"];
const WITH: &[&str] = &["with", "mit", "avec", "con", "com", "met", "с"];
const AND: &[&str] = &["and", "und", "et", "e", "ed", "y", "en", "и"];
/// What stands between the instruments of a list and is none.
const BETWEEN: &[&str] = &[
    "or", "oder", "ou", "o", "the", "a", "an", "das", "die", "der", "den", "la", "le", "les", "el", "il", "un", "une", "ein", "eine", "een", "het",
    "one", "two", "three", "four", "five", "six", "eight", "zwei", "drei", "vier", "deux", "trois", "quatre", "due", "tre", "quattro", "dos", "tres", "cuatro", "twee", "drie", "двух", "трех",
    "solo", "soli", "solos", "unaccompanied", "alone", "allein", "seul", "seule", "obbligato", "obligato", "concertante", "accompaniment", "ad", "lib", "libitum",
    "orchestra", "orchester", "orchestre", "orquesta", "orkest", "orquestra", "оркестра", "оркестром", "string", "strings", "streicher", "cordes", "archi", "cuerdas", "strijkers", "continuo", "basso", "bc", "b", "c", "band", "winds", "wind",
    "voice", "stimme", "voix", "voce", "voz", "soprano", "tenor", "baritone", "bass", "alto", "chorus", "choir", "chor", "choeur", "coro", "chamber", "ensemble", "quartet",
    "left", "right", "hand", "hands", "electric", "prepared", "natural", "baroque", "amplified", "small", "large", "full",
];
/// After one of these, a title says what the recorded version is for.
const ARRANGED: &[&str] = &["arr", "arranged", "arrangement", "arrangiert", "arrange", "arreglo", "arreglado", "transcr", "transcribed", "transcription", "transkription", "trans", "version", "fassung", "bearb", "bearbeitet", "bearbeitung",
    "versione", "versao", "transcripcion", "trascrizione", "transcricao", "arrangiamento", "arranjo", "адаптация", "версия", "переложение", "транскрипция"];
/// Of those, the ones an instrument may stand before ("Guitar Version").
const VERSIONS: &[&str] = &["version", "transcription", "transkription", "arrangement", "fassung", "bearbeitung"];

struct Name { words: Vec<String>, instrument: Option<usize>, whole: bool }

struct Table {
    ids: Vec<&'static str>,
    /// By first word, the longest phrase first.
    names: HashMap<String, Vec<Name>>,
    /// The longest first.
    stems: Vec<(String, usize)>,
}

fn table() -> &'static Table {
    static TABLE_READ: OnceLock<Table> = OnceLock::new();
    TABLE_READ.get_or_init(|| {
        let mut read = Table { ids: Vec::new(), names: HashMap::new(), stems: Vec::new() };
        for line in TABLE.lines().filter(|line| !line.starts_with('#') && !line.trim().is_empty()) {
            let mut cells = line.split('\t');
            let (Some(id), Some(kind), Some(words)) = (cells.next(), cells.next(), cells.next()) else { continue };
            let instrument = (id != "-").then(|| read.ids.iter().position(|known| *known == id).unwrap_or_else(|| { read.ids.push(id); read.ids.len() - 1 }));
            for phrase in words.split('|') {
                let words: Vec<String> = fold(phrase).split(' ').map(str::to_string).collect();
                match (kind, instrument) {
                    ("stem", Some(at)) => read.stems.push((words.concat(), at)),
                    _ => read.names.entry(words[0].clone()).or_default().push(Name { words, instrument, whole: kind == "whole" }),
                }
            }
        }
        for names in read.names.values_mut() { names.sort_by_key(|name| std::cmp::Reverse(name.words.len())); }
        read.stems.sort_by_key(|(stem, _)| std::cmp::Reverse(stem.len()));
        read
    })
}

pub(crate) fn ids() -> &'static [&'static str] { &table().ids }

#[derive(Clone, Copy, PartialEq)]
enum Gap { Close, Comma, Wide }

/// A word of a title and what stands before it: nothing, a comma, or a
/// break that ends whatever was being said (a colon, a dash). `opens` when
/// a parenthesis opens just before it.
struct Word { text: String, gap: Gap, opens: bool }

/// The words of a title without what it puts in quotes, which is a nickname.
fn words(title: &str) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let (mut word, mut gap, mut opens) = (String::new(), Gap::Close, false);
    let letters: Vec<char> = title.chars().collect();
    let mut at = 0;
    let mut push = |word: &mut String, gap: &mut Gap, opens: &mut bool| {
        if word.is_empty() { return; }
        out.push(Word { text: fold(word), gap: *gap, opens: std::mem::take(opens) });
        word.clear();
        *gap = Gap::Close;
    };
    while at < letters.len() {
        let c = letters[at];
        if c.is_alphanumeric() { word.push(c); at += 1; continue; }
        let after_letter = !word.is_empty();
        push(&mut word, &mut gap, &mut opens);
        if let Some(end) = quoted(&letters, at, after_letter) { gap = Gap::Wide; at = end + 1; continue; }
        let spaced = at > 0 && letters[at - 1] == ' ' && letters.get(at + 1) == Some(&' ');
        match c {
            '&' | '+' => { let mut and = "and".to_string(); push(&mut and, &mut gap, &mut opens); }
            ':' | ';' | '|' => gap = Gap::Wide,
            '-' | '–' | '—' | '/' if spaced => gap = Gap::Wide,
            '(' | '[' => opens = true,
            ',' if gap == Gap::Close => gap = Gap::Comma,
            _ => {}
        }
        at += 1;
    }
    push(&mut word, &mut gap, &mut opens);
    out
}

/// Where the quotation that opens at `at` ends. A quote with no end is an
/// apostrophe, as in "Sonata for 'Cello".
fn quoted(letters: &[char], at: usize, after_letter: bool) -> Option<usize> {
    let close: &[char] = match letters[at] { '"' => &['"'], '“' => &['”', '“'], '„' => &['“', '”'], '«' => &['»'], '\'' => &['\''], '‘' => &['’'], '‚' => &['‘'], _ => return None };
    let single = matches!(letters[at], '\'' | '‘');
    if single && (after_letter || !letters.get(at + 1).is_some_and(|next| next.is_alphanumeric())) { return None; }
    (at + 1..letters.len()).find(|&end| close.contains(&letters[end]) && (!single || !letters.get(end + 1).is_some_and(|next| next.is_alphanumeric())))
}

/// The longest name at `at`: how many words it takes and what it names.
fn name_at(words: &[Word], at: usize) -> Option<(usize, &'static Name)> {
    table().names.get(&words[at].text)?.iter().find(|name| {
        name.words.len() <= words.len() - at
            && name.words.iter().zip(&words[at..]).enumerate().all(|(n, (known, word))| *known == word.text && (n == 0 || word.gap == Gap::Close))
    }).map(|name| (name.words.len(), name))
}

/// "Klavierkonzert": the instrument that opens a compound ending in a form.
fn compound(word: &str) -> Option<usize> {
    if table().names.contains_key(word) { return None; }
    table().stems.iter().find(|(stem, _)| word.strip_prefix(stem.as_str()).is_some_and(|form| FORMS.contains(&form.strip_suffix('s').unwrap_or(form)) || FORMS.contains(&form)))
        .map(|(_, at)| *at)
}

fn number(word: &str) -> bool { word.chars().all(|c| c.is_ascii_digit()) }

/// Adds the instruments of the list that starts at `at` and says where it ended.
fn list(words: &[Word], mut at: usize, french: bool, orchestral: bool, found: &mut Vec<usize>) -> usize {
    while at < words.len() && words[at].gap != Gap::Wide {
        let text = words[at].text.as_str();
        // "pour alto" is a viola; "saxophone alto" and "for alto" are not.
        let alone = at > 0 && (words[at].gap == Gap::Comma || BETWEEN.contains(&words[at - 1].text.as_str()) || AND.contains(&words[at - 1].text.as_str()) || words[at - 1].text == "pour");
        if french && text == "alto" && alone && !words.get(at + 1).is_some_and(|next| next.text.starts_with("sax")) {
            found.extend(ids().iter().position(|id| *id == "viola"));
            at += 1;
        } else if let Some((length, name)) = name_at(words, at) {
            found.extend(name.instrument);
            at += length;
        } else if WITH.contains(&text) {
            // A symphony "with organ" is still the orchestra's.
            if orchestral { break; }
            at += 1;
        } else if number(text) || AND.contains(&text) || BETWEEN.contains(&text) {
            at += 1;
        } else {
            break;
        }
    }
    at
}

/// The instruments before a form, as in "Flute and Harp Concerto".
fn before_form(words: &[Word], start: usize) -> Vec<usize> {
    let (mut at, mut found, mut last) = (start, Vec::new(), "");
    while at < words.len() && (at == start || words[at].gap != Gap::Wide) {
        let text = words[at].text.as_str();
        if let Some((length, name)) = name_at(words, at) {
            found.extend(name.instrument);
            last = name.instrument.map_or("", |instrument| ids()[instrument]);
            at += length;
        } else if AND.contains(&text) || text == "solo" {
            at += 1;
        } else if FORMS.contains(&text) {
            // "Organ Symphony" alone is what an orchestra's symphony is
            // called; a numbered one belongs to a series for the organ.
            let numbered = words.get(at + 1).is_some_and(|next| next.gap != Gap::Wide && (number(&next.text) || matches!(next.text.as_str(), "no" | "nos" | "nr")));
            return if last == "organ" && text.starts_with("symphon") && !numbered { Vec::new() } else { found };
        } else {
            break;
        }
    }
    Vec::new()
}

fn scan(words: &[Word], orchestral: bool) -> Vec<usize> {
    let (mut found, mut at) = (Vec::new(), 0);
    while at < words.len() {
        let text = words[at].text.as_str();
        let next = at + 1 < words.len() && words[at + 1].gap != Gap::Wide;
        if FOR.contains(&text) && next {
            at = list(words, at + 1, text == "pour", orchestral, &mut found).max(at + 1);
            continue;
        }
        if let Some((length, name)) = name_at(words, at) {
            if name.whole { found.extend(name.instrument); } else { found.extend(before_form(words, at)); }
            at += length;
            continue;
        }
        if let Some(instrument) = compound(text) {
            found.push(instrument);
        } else if (FORMS.contains(&text) || BEFORE.contains(&text)) && !text.starts_with("symphon") && next && OF.contains(&words[at + 1].text.as_str()) {
            let from = at + 2;
            // "Sonata a due violini": a number may stand before the instrument.
            let to = from + words[from..].iter().take_while(|word| word.gap != Gap::Wide && (number(&word.text) || BETWEEN.contains(&word.text.as_str()))).count();
            if to < words.len() && words[to].gap != Gap::Wide && name_at(words, to).is_some() {
                at = list(words, to, true, orchestral, &mut found);
                continue;
            }
        }
        at += 1;
    }
    found
}

/// "Guitar Version", "Klavierfassung", "version guitare": what the word at
/// `at` says the recorded version is for, before it or after it.
fn arranged(words: &[Word], at: usize, orchestral: bool) -> Vec<usize> {
    let text = words[at].text.as_str();
    if let Some((_, instrument)) = table().stems.iter().find(|(stem, _)| text.strip_prefix(stem.as_str()).is_some_and(|rest| VERSIONS.contains(&rest))) { return vec![*instrument]; }
    if !ARRANGED.contains(&text) { return Vec::new(); }
    let follows = words.get(at + 1).filter(|next| next.gap == Gap::Close && !next.opens);
    if VERSIONS.contains(&text) && !follows.is_some_and(|next| FOR.contains(&next.text.as_str())) {
        let before = before_version(words, at);
        if !before.is_empty() { return before; }
        if follows.is_some() && name_at(words, at + 1).is_some() {
            let mut found = Vec::new();
            list(words, at + 1, false, orchestral, &mut found);
            return found;
        }
    }
    scan(&words[at..], orchestral)
}

/// The list of instruments that ends just before the word at `end`, no
/// further back than the parenthesis or the break it is in.
fn before_version(words: &[Word], end: usize) -> Vec<usize> {
    if words[end].opens || words[end].gap != Gap::Close { return Vec::new(); }
    let first = (0..end).rev().find(|&at| words[at].opens || words[at].gap == Gap::Wide).unwrap_or(0);
    // A comma belongs to the list only when an "and" closes it.
    let joined = |at: usize| words[at..end].iter().any(|word| AND.contains(&word.text.as_str()));
    (first..end).find_map(|start| {
        let (mut at, mut found) = (start, Vec::new());
        while at < end {
            let text = words[at].text.as_str();
            if at > start && words[at].gap == Gap::Comma && !joined(at) { return None; }
            if let Some((length, name)) = name_at(words, at).filter(|(length, _)| at + length <= end) {
                found.extend(name.instrument);
                at += length;
            } else if number(text) || AND.contains(&text) || BETWEEN.contains(&text) {
                at += 1;
            } else {
                return None;
            }
        }
        Some(found)
    }).unwrap_or_default()
}

/// Titles with no spaces between words: an instrument, then a form.
const JOINED: &[(&str, &[&str])] = &[
    ("english_horn", &["イングリッシュホルン", "コーラングレ", "英國管"]), ("viola_da_gamba", &["ヴィオラダガンバ"]), ("double_bass", &["コントラバス", "低音提琴"]),
    ("harpsichord", &["チェンバロ", "ハープシコード", "大鍵琴"]), ("violin", &["ヴァイオリン", "バイオリン", "小提琴"]), ("viola", &["ヴィオラ", "中提琴"]),
    ("cello", &["チェロ", "大提琴"]), ("piano", &["ピアノ", "鋼琴"]), ("organ", &["オルガン", "管風琴"]), ("harp", &["ハープ", "豎琴"]), ("guitar", &["ギター", "吉他"]),
    ("flute", &["フルート", "長笛"]), ("oboe", &["オーボエ", "雙簧管"]), ("clarinet", &["クラリネット", "單簧管"]), ("bassoon", &["ファゴット", "低音管"]),
    ("horn", &["ホルン", "法國號"]), ("trumpet", &["トランペット", "小號"]), ("trombone", &["トロンボーン", "長號"]),
];
const JOINED_FORMS: &[&str] = &["協奏曲", "ソナタ", "奏鳴曲", "組曲", "三重奏", "四重奏", "五重奏", "パルティータ", "独奏", "獨奏", "作品集"];

fn joined(title: &str) -> Vec<usize> {
    let mut plain: String = title.chars().filter(|c| !c.is_whitespace() && !matches!(c, '・' | '=' | '＝' | '-')).collect();
    let mut found = Vec::new();
    // "ギター版", "ギター編曲": the version recorded.
    if let Some((id, _)) = JOINED.iter().find(|(_, names)| names.iter().any(|name| ["版", "編曲"].iter().any(|version| plain.contains(&format!("{name}{version}"))))) {
        return ids().iter().position(|known| known == id).into_iter().collect();
    }
    for (id, names) in JOINED {
        for name in *names {
            if !plain.contains(name) { continue; }
            if JOINED_FORMS.iter().any(|form| plain.contains(&format!("{name}{form}")) || plain.contains(&format!("{name}のための"))) {
                found.extend(ids().iter().position(|known| known == id));
            }
            plain = plain.replace(name, " ");
        }
    }
    found
}

/// The instruments `title` names, each once, in the order it names them.
pub(crate) fn of_title(title: &str, composers: &[String]) -> Vec<usize> {
    let mut all = words(title);
    if all.is_empty() { all = words(&title.replace(['"', '“', '”', '„', '«', '»'], " ")); }
    // "Horn: Sonata" and "Horn Sonata" by a Horn begin with the composer.
    let surname = |name: &String| fold(name).split(|c: char| !c.is_alphanumeric()).rfind(|word| !word.is_empty()).map(str::to_string);
    if all.first().is_some_and(|first| composers.iter().any(|name| surname(name).is_some_and(|last| last == first.text))) { all.remove(0); }
    let orchestral = form_of(title) == Some("symphony");
    let arranged = (0..all.len()).map(|at| arranged(&all, at, orchestral)).find(|found| !found.is_empty()).unwrap_or_default();
    let mut found = if arranged.is_empty() { scan(&all, orchestral) } else { arranged };
    if found.is_empty() { found = joined(title); }
    let mut seen = std::collections::HashSet::new();
    found.retain(|instrument| seen.insert(*instrument));
    found
}

/// The one instrument these words are, and nothing beside it but "solo".
pub(crate) fn exactly(text: &str) -> Option<usize> {
    let all: Vec<Word> = words(text).into_iter().filter(|word| !matches!(word.text.as_str(), "solo" | "soloist")).collect();
    let (length, name) = (!all.is_empty()).then(|| name_at(&all, 0)).flatten()?;
    if length == all.len() && !name.whole { name.instrument } else { None }
}

/// Whether a catalogue's scoring asks for an orchestra or a string section.
pub(crate) fn section(text: &str) -> bool {
    words(text).iter().any(|word| word.text.starts_with("orchest") || matches!(word.text.as_str(), "orquesta" | "strings" | "streicher" | "cordes" | "archi"))
}

/// A form an orchestra, a stage or a choir gives a work, or a sung work
/// whose title says no form ("Messiah", "Stabat Mater"): who plays in it
/// does not make it a work for their instrument.
pub(crate) fn of_many(title: &str) -> bool {
    match form_of(title) {
        Some("symphony" | "tone_poem" | "overture" | "ballet" | "opera" | "operetta" | "oratorio" | "cantata" | "mass" | "requiem" | "passion" | "motet" | "madrigal") => true,
        // "Fugue on the Magnificat" is a fugue.
        None | Some("aria" | "song" | "chorale") => sung(title),
        Some(_) => false,
    }
}

fn sung(title: &str) -> bool {
    let folded = fold(title);
    let words: Vec<&str> = folded.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let plain = format!(" {} ", words.join(" "));
    SUNG.lines().filter(|line| !line.starts_with('#') && !line.is_empty()).any(|name| match name.strip_prefix('-') {
        // "-passion" ends a compound: "Johannespassion".
        Some(end) => words.iter().any(|word| word.ends_with(end) && word.len() > end.len() && *word != "compassion"),
        None => plain.contains(&format!(" {name} ")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(title: &str) -> Vec<&'static str> { by(title, &[]) }
    fn by(title: &str, composers: &[&str]) -> Vec<&'static str> {
        of_title(title, &composers.iter().map(|name| name.to_string()).collect::<Vec<_>>()).into_iter().map(|at| ids()[at]).collect()
    }

    #[test]
    fn a_form_or_a_for_says_what_a_work_is_for() {
        for (title, expected) in [
            ("Cello Suite No. 1 in G major, BWV 1007", &["cello"][..]),
            ("Sonata for Violin and Piano No. 9 in A major, Op. 47", &["violin", "piano"]),
            ("24 Caprices for Solo Violin, Op. 1", &["violin"]),
            ("6 Suites for Violoncello Solo", &["cello"]),
            ("Concerto for Two Violins in D minor, BWV 1043", &["violin"]),
            ("Romance for Violin and Orchestra No. 1 in G major, Op. 40", &["violin"]),
            ("5 Pieces for Violin & Piano, Op. 81", &["violin", "piano"]),
            ("Flute and Harp Concerto in C major, K. 299", &["flute", "harp"]),
            ("Trio for Clarinet, Viola and Piano in E flat major, K. 498", &["clarinet", "viola", "piano"]),
            ("Trio for Violin (Clarinet), Violoncello and Piano, Op. 11", &["violin", "clarinet", "cello", "piano"]),
            ("Piano Concerto No. 21", &["piano"]),
            ("Partita for Violoncello piccolo in E major, BWV 1006", &["cello"]),
            ("Sonata for 'Cello and Piano", &["cello", "piano"]),
            ("Unaccompanied Cello Suites", &["cello"]),
            ("Konzertstück for 4 Horns and Orchestra", &["horn"]),
            ("Keyboard Sonata in D minor, K. 141", &["keyboard"]),
            ("The Well-Tempered Clavier, Book I, BWV 846–869", &["keyboard"]),
        ] {
            assert_eq!(named(title), expected, "{title}");
        }
    }

    #[test]
    fn titles_are_read_in_the_languages_releases_print() {
        let cases = include_str!("../data/title-cases.tsv").lines().filter(|line| !line.starts_with('#'));
        for (title, expected) in cases.map(|line| line.split_once('\t').unwrap()) {
            assert_eq!(named(title).join(", "), expected, "{title}");
        }
    }

    #[test]
    fn an_instrument_inside_another_name_is_not_named() {
        for (title, expected) in [
            ("Sonata for Viola da Gamba and Harpsichord No. 1", &["viola_da_gamba", "harpsichord"][..]),
            ("Concerto for Viola d'amore in D minor", &["viola_damore"]),
            ("Concerto for English Horn and Orchestra", &["english_horn"]),
            ("Sonate pour cor anglais", &["english_horn"]),
            ("Basset Horn Concerto", &["basset_horn"]),
            ("Study No. 3a for Player Piano", &[]),
            ("Harp Quartet", &[]),
            ("Trumpet Voluntary", &[]),
            ("The Magic Flute Variations", &[]),
        ] {
            assert_eq!(named(title), expected, "{title}");
        }
    }

    #[test]
    fn a_nickname_a_surname_or_a_story_names_no_instrument() {
        for title in [
            "Symphony No. 3 in C minor, Op. 78 “Organ”", "Symphony No. 3 'Organ Symphony'", "Organ Symphony", "Symphonie n° 3 avec orgue", "Symphony No. 3 in C minor with Organ",
            "String Quartet No. 10 in E flat major, Op. 74 'Harp'", "Horn: Sonata in C", "Elegy for Paul Horn", "The Soldier's Violin", "Magic Flute Overture",
            "Concerto for Orchestra", "Music for Strings", "Sonata da chiesa", "Rhapsody for Alto, Chorus and Orchestra", "Brandenburg Concerto No. 3", "Das Rheingold",
        ] {
            assert_eq!(named(title), [""; 0], "{title}");
        }
        assert_eq!(by("Horn Sonata No. 2", &["Charles Edward Horn"]), [""; 0]);
        assert_eq!(by("Horn Concerto No. 2", &["Wolfgang Amadeus Mozart"]), ["horn"]);
    }

    #[test]
    fn a_symphony_is_an_instruments_only_when_it_says_so() {
        assert_eq!(named("Organ Symphony No. 5 in F minor, Op. 42"), ["organ"]);
        assert_eq!(named("Symphony for Cello and Orchestra, Op. 68"), ["cello"]);
        assert_eq!(named("Cello Symphony, Op. 68"), ["cello"]);
        assert_eq!(named("Sinfonia concertante for Violin, Viola and Orchestra"), ["violin", "viola"]);
    }

    #[test]
    fn an_arrangement_is_for_what_it_was_arranged_for() {
        assert_eq!(named("Cello Suite No. 1 (Arr. for Guitar)"), ["guitar"]);
        assert_eq!(named("Fantasia on Themes from Gounod's Faust, Op. 20 (Version for Violin & Piano)"), ["violin", "piano"]);
        assert_eq!(named("Violin Concerto (1947 version)"), ["violin"], "a version that names nothing changes nothing");
    }

    #[test]
    fn what_a_version_is_named_after_is_what_it_is_for() {
        for (title, expected) in [
            ("Cello Suite No. 1 (Guitar Version)", &["guitar"][..]),
            ("Violin Concerto, Op. 61a (Piano Version)", &["piano"]),
            ("Sonata for Violin (Solo Guitar Transcription)", &["guitar"]),
            ("Sonata for Violin and Guitar Version", &["violin", "guitar"]),
            ("Concerto for Violin - Flute Arrangement by Somebody", &["flute"]),
            ("Cello Suite No. 1, Viola da Gamba Version", &["viola_da_gamba"]),
            ("Violin Sonata (Flute, Viola and Harp Version)", &["flute", "viola", "harp"]),
            ("Guitar Transcription of the Cello Suite No. 1", &["guitar"]),
            ("Violin Sonata (Arr. Smith) [Piano Version]", &["piano"]),
            ("Sonata for Violin arr. for Guitar", &["guitar"]),
            ("Cello Suite No. 1 (Original Version)", &["cello"]),
            ("Violin Concerto (Version for Orchestra)", &["violin"]),
        ] {
            assert_eq!(named(title), expected, "{title}");
        }
    }

    #[test]
    fn a_sung_work_is_of_many_with_or_without_a_form_in_its_title() {
        for title in ["Messiah, HWV 56", "Magnificat in D major, BWV 243", "Stabat Mater", "Te Deum in D major", "Gloria in D major, RV 589", "Vespers, Op. 37", "Vespro della Beata Vergine",
            "Requiem in D minor, K. 626", "Mass in B minor, BWV 232", "St. Matthew Passion, BWV 244", "Johannespassion", "Cantata No. 140", "Weihnachtsoratorium", "Dixit Dominus", "Miserere", "Psalm 150"] {
            assert!(of_many(title), "{title}");
        }
        for title in ["Goldberg Variations, BWV 988", "Fugue on the Magnificat", "Variations on a Theme from Messiah", "Glorious Morning", "Ave Maria", "Massenet Album", "Winterreise, D. 911"] {
            assert!(!of_many(title), "{title}");
        }
    }

    #[test]
    fn a_credit_is_an_instrument_only_when_it_says_nothing_else() {
        let one = |text| exactly(text).map(|at| ids()[at]);
        assert_eq!((one("violin"), one("solo cello"), one("viola da gamba"), one("cor anglais")), (Some("violin"), Some("cello"), Some("viola_da_gamba"), Some("english_horn")));
        for text in ["vocals", "piano tuner", "bass vocals", "violin section", "strings", "hermann)", "orchestra member", "sound editor", ""] { assert_eq!(one(text), None, "{text}"); }
    }

    #[test]
    fn every_instrument_has_a_name() {
        for id in ids() { assert!(!crate::instruments::label(id).is_empty(), "{id}"); }
    }

    #[test]
    fn a_word_that_only_ends_like_a_sung_form_is_not_one() {
        assert!(sung("Johannespassion"));
        assert!(!sung("Compassion"));
    }
}
