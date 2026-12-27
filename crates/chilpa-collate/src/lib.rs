//! The order a person expects a list in: a run of digits compares as the
//! number it writes, so "B2" comes before "B10", "Track 9" before
//! "Track 10" and "2 Unlimited" before "10cc"; and a letter files with its
//! accent taken off, so "Øresund" sorts with the O and "Émile" with the E.
//!
//! [`natural`] is a total order, which SQLite asks of a collation and
//! `sort_by` of a comparison. Two strings compare first by their text,
//! folded to lower case and without accents, with each run of ASCII digits
//! taken by value; when all of that ties, by the leading zeros each number
//! carried, so "7" comes before "07"; and when that ties too, by their bytes,
//! so "Angel", "angel" and "Ángel" always come out in one order. Letters
//! outside the Latin alphabet compare by code point.
//!
//! [`natural_key`] writes that order down: plain byte order of two keys is
//! [`natural`] of their texts, so a column of keys is ordered by SQLite's
//! `BINARY` and by an index on it.
//!
//! [`natural`] never parses a number and never allocates: a run of forty
//! digits compares by its length and then digit by digit.

use std::cmp::Ordering;
use std::iter::Peekable;

/// The name the library registers [`natural`] under in SQLite, for
/// `ORDER BY name COLLATE NATURAL_ORDER`. Not `NATURAL`: that is a keyword
/// (`NATURAL JOIN`), and `COLLATE NATURAL` is a syntax error.
pub const SQL_NAME: &str = "NATURAL_ORDER";

/// The name the library registers [`natural_folded`] under, for a list
/// grouped by a name: `ORDER BY genre COLLATE NATURAL_FOLDED` keeps
/// "Jazz" and "jazz" in one group.
pub const SQL_FOLDED_NAME: &str = "NATURAL_FOLDED";

/// `a` against `b`, in natural order.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (text, zeros) = folded(a, b);
    text.then(zeros).then_with(|| a.cmp(b))
}

/// `a` against `b` in natural order with no tie broken: two spellings of
/// one name, in other letters, with or without accents or leading zeros
/// ("Jazz" and "jazz", "Electro" and "Électro", "7" and "07"), are
/// equal. What tells one group from another; [`natural`] orders the rest.
pub fn natural_folded(a: &str, b: &str) -> Ordering {
    folded(a, b).0
}

/// The folded texts against each other, and the leading zeros of their
/// numbers for when the texts tie.
fn folded(a: &str, b: &str) -> (Ordering, Ordering) {
    // The same order either way: an ASCII letter folds alike in both, so
    // the cheaper one is taken when it can be.
    if a.is_ascii() && b.is_ascii() {
        compare(a.bytes().map(ascii_lower), b.bytes().map(ascii_lower))
    } else {
        compare(fold(a), fold(b))
    }
}

fn ascii_lower(byte: u8) -> char {
    char::from(byte.to_ascii_lowercase())
}

/// The text as it is compared: each character in lower case, and a Latin
/// letter without its accent.
fn fold(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(char::to_lowercase).flat_map(base_of)
}

/// A lower-case letter without its marks: "ñ" is "n" and "ß" is "ss". A
/// combining mark on its own is nothing, as it is in a decomposed "n\u{303}";
/// anything else is itself.
fn base_of(c: char) -> Base {
    if c.is_ascii() {
        return Base::of(&[c]);
    }
    if ('\u{300}'..='\u{36f}').contains(&c) {
        return Base::of(&[]);
    }
    match FOLDS.binary_search_by_key(&c, |&(letter, _)| letter) {
        Ok(at) => {
            let base = FOLDS[at].1.as_bytes();
            Base::of(&[char::from(base[0]), base.get(1).map_or('\0', |&b| char::from(b))][..base.len()])
        }
        Err(_) => Base::of(&[c]),
    }
}

/// Up to two characters, without allocating.
struct Base {
    chars: [char; 2],
    at: usize,
    len: usize,
}

impl Base {
    fn of(chars: &[char]) -> Self {
        let mut held = ['\0'; 2];
        held[..chars.len()].copy_from_slice(chars);
        Base { chars: held, at: 0, len: chars.len() }
    }
}

impl Iterator for Base {
    type Item = char;
    fn next(&mut self) -> Option<char> {
        if self.at == self.len {
            return None;
        }
        self.at += 1;
        Some(self.chars[self.at - 1])
    }
}

/// The text against each other, and the first number whose leading zeros
/// differ, for when nothing else does.
fn compare<I: Iterator<Item = char>>(a: I, b: I) -> (Ordering, Ordering) {
    let (mut a, mut b) = (a.peekable(), b.peekable());
    let mut zeros = Ordering::Equal;
    loop {
        let (x, y) = match (a.peek(), b.peek()) {
            (None, None) => return (Ordering::Equal, zeros),
            (None, Some(_)) => return (Ordering::Less, zeros),
            (Some(_), None) => return (Ordering::Greater, zeros),
            (Some(&x), Some(&y)) => (x, y),
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let by_value = number(&mut a, &mut b, &mut zeros);
            if by_value.is_ne() {
                return (by_value, zeros);
            }
        } else if x != y {
            // A number against a letter goes where its digits would: after
            // a space or a hyphen, before a letter.
            return (x.cmp(&y), zeros);
        } else {
            a.next();
            b.next();
        }
    }
}

/// Two runs of digits by the numbers they write. Without its leading
/// zeros, the longer number is the larger; two of the same length differ at
/// their first different digit.
fn number<I: Iterator<Item = char>>(a: &mut Peekable<I>, b: &mut Peekable<I>, zeros: &mut Ordering) -> Ordering {
    let (padded_a, padded_b) = (leading_zeros(a), leading_zeros(b));
    let mut first_difference = Ordering::Equal;
    loop {
        match (a.next_if(char::is_ascii_digit), b.next_if(char::is_ascii_digit)) {
            (Some(x), Some(y)) => {
                if first_difference.is_eq() {
                    first_difference = x.cmp(&y);
                }
            }
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => break,
        }
    }
    if zeros.is_eq() {
        *zeros = padded_a.cmp(&padded_b);
    }
    first_difference
}

fn leading_zeros<I: Iterator<Item = char>>(digits: &mut Peekable<I>) -> usize {
    let mut count = 0usize;
    while digits.next_if_eq(&'0').is_some() {
        count = count.saturating_add(1);
    }
    count
}

/// Ends the folded text, before the text itself breaks a tie.
const TIE: char = '\u{1}';
/// Opens the leading zeros of the numbers, after the folded text.
const ZEROS: char = '\u{2}';
/// Stands before a character at or below it, so none of the three is ever
/// read as the other two.
const LOW: char = '\u{3}';

/// A key whose byte order is [`natural`]: `natural_key(a).cmp(&natural_key(b))`
/// is `natural(a, b)` for any two texts, so SQLite orders a column of them
/// with `BINARY`, and an index on it serves that order.
///
/// The folded text, with each number written as how many digits it has and
/// then its digits, so a shorter number is a smaller one; then the leading
/// zeros of every number, when one had any; then the text, for the tie.
pub fn natural_key(text: &str) -> String {
    let mut key = String::with_capacity(text.len() * 2 + 2);
    let mut zeros: Vec<usize> = Vec::new();
    let mut chars = fold(text).peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            zeros.push(leading_zeros(&mut chars));
            let mut digits = String::new();
            while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                digits.push(digit);
            }
            // Every byte of a number sits among the digits, where `natural`
            // puts a number against anything that is not one.
            if digits.len() < 9 {
                key.push(char::from(b'0' + digits.len() as u8));
            } else {
                key.push('9');
                push_count(&mut key, digits.len());
            }
            key.push_str(&digits);
        } else {
            chars.next();
            if c <= LOW {
                key.push(LOW);
                key.push(char::from(c as u8 + 4));
            } else {
                key.push(c);
            }
        }
    }
    if zeros.iter().any(|&count| count > 0) {
        key.push(ZEROS);
        for count in zeros {
            push_count(&mut key, count);
        }
    }
    key.push(TIE);
    key.push_str(text);
    key
}

/// The part of a [`natural_key`] that is the same for two texts that differ
/// only in capitals, accents or the zeros before a number.
pub fn folded_part(key: &str) -> &str {
    key.find([ZEROS, TIE]).map_or(key, |end| &key[..end])
}

/// The same part, of a text.
pub fn folded_text(text: &str) -> String {
    let mut key = natural_key(text);
    key.truncate(folded_part(&key).len());
    key
}

/// The keys whose folded part is `folded`: from the first text, up to and
/// without the second.
pub fn folded_range(folded: &str) -> (String, String) {
    (format!("{folded}{TIE}"), format!("{folded}{LOW}"))
}

/// A count that orders by value: how many digits it has, then the digits.
fn push_count(key: &mut String, count: usize) {
    let digits = if count == 0 { String::new() } else { count.to_string() };
    key.push(char::from(b'0' + digits.len() as u8));
    key.push_str(&digits);
}

/// The lower-case Latin letters an accent or a stroke was put on, with the
/// letters they file under. Ordered by letter, for a binary search.
const FOLDS: &[(char, &str)] = &[
    ('\u{00df}', "ss"), ('\u{00e0}', "a"), ('\u{00e1}', "a"), ('\u{00e2}', "a"), ('\u{00e3}', "a"), ('\u{00e4}', "a"),
    ('\u{00e5}', "a"), ('\u{00e6}', "ae"), ('\u{00e7}', "c"), ('\u{00e8}', "e"), ('\u{00e9}', "e"), ('\u{00ea}', "e"),
    ('\u{00eb}', "e"), ('\u{00ec}', "i"), ('\u{00ed}', "i"), ('\u{00ee}', "i"), ('\u{00ef}', "i"), ('\u{00f0}', "d"),
    ('\u{00f1}', "n"), ('\u{00f2}', "o"), ('\u{00f3}', "o"), ('\u{00f4}', "o"), ('\u{00f5}', "o"), ('\u{00f6}', "o"),
    ('\u{00f8}', "o"), ('\u{00f9}', "u"), ('\u{00fa}', "u"), ('\u{00fb}', "u"), ('\u{00fc}', "u"), ('\u{00fd}', "y"),
    ('\u{00fe}', "th"), ('\u{00ff}', "y"), ('\u{101}', "a"), ('\u{103}', "a"), ('\u{105}', "a"), ('\u{107}', "c"),
    ('\u{109}', "c"), ('\u{10b}', "c"), ('\u{10d}', "c"), ('\u{10f}', "d"), ('\u{111}', "d"), ('\u{113}', "e"),
    ('\u{115}', "e"), ('\u{117}', "e"), ('\u{119}', "e"), ('\u{11b}', "e"), ('\u{11d}', "g"), ('\u{11f}', "g"),
    ('\u{121}', "g"), ('\u{123}', "g"), ('\u{125}', "h"), ('\u{127}', "h"), ('\u{129}', "i"), ('\u{12b}', "i"),
    ('\u{12d}', "i"), ('\u{12f}', "i"), ('\u{131}', "i"), ('\u{133}', "ij"), ('\u{135}', "j"), ('\u{137}', "k"),
    ('\u{138}', "k"), ('\u{13a}', "l"), ('\u{13c}', "l"), ('\u{13e}', "l"), ('\u{140}', "l"), ('\u{142}', "l"),
    ('\u{144}', "n"), ('\u{146}', "n"), ('\u{148}', "n"), ('\u{149}', "n"), ('\u{14b}', "n"), ('\u{14d}', "o"),
    ('\u{14f}', "o"), ('\u{151}', "o"), ('\u{153}', "oe"), ('\u{155}', "r"), ('\u{157}', "r"), ('\u{159}', "r"),
    ('\u{15b}', "s"), ('\u{15d}', "s"), ('\u{15f}', "s"), ('\u{161}', "s"), ('\u{163}', "t"), ('\u{165}', "t"),
    ('\u{167}', "t"), ('\u{169}', "u"), ('\u{16b}', "u"), ('\u{16d}', "u"), ('\u{16f}', "u"), ('\u{171}', "u"),
    ('\u{173}', "u"), ('\u{175}', "w"), ('\u{177}', "y"), ('\u{17a}', "z"), ('\u{17c}', "z"), ('\u{17e}', "z"),
    ('\u{17f}', "s"), ('\u{180}', "b"), ('\u{192}', "f"), ('\u{19a}', "l"), ('\u{1a1}', "o"), ('\u{1b0}', "u"),
    ('\u{1b6}', "z"), ('\u{1c6}', "dz"), ('\u{1c9}', "lj"), ('\u{1cc}', "nj"), ('\u{1ce}', "a"), ('\u{1d0}', "i"),
    ('\u{1d2}', "o"), ('\u{1d4}', "u"), ('\u{1d6}', "u"), ('\u{1d8}', "u"), ('\u{1da}', "u"), ('\u{1dc}', "u"),
    ('\u{1df}', "a"), ('\u{1e1}', "a"), ('\u{1e3}', "ae"), ('\u{1e5}', "g"), ('\u{1e7}', "g"), ('\u{1e9}', "k"),
    ('\u{1eb}', "o"), ('\u{1ed}', "o"), ('\u{1f0}', "j"), ('\u{1f3}', "dz"), ('\u{1f5}', "g"), ('\u{1f9}', "n"),
    ('\u{1fb}', "a"), ('\u{1fd}', "ae"), ('\u{1ff}', "o"), ('\u{201}', "a"), ('\u{203}', "a"), ('\u{205}', "e"),
    ('\u{207}', "e"), ('\u{209}', "i"), ('\u{20b}', "i"), ('\u{20d}', "o"), ('\u{20f}', "o"), ('\u{211}', "r"),
    ('\u{213}', "r"), ('\u{215}', "u"), ('\u{217}', "u"), ('\u{219}', "s"), ('\u{21b}', "t"), ('\u{21f}', "h"),
    ('\u{225}', "z"), ('\u{227}', "a"), ('\u{229}', "e"), ('\u{22b}', "o"), ('\u{22d}', "o"), ('\u{22f}', "o"),
    ('\u{231}', "o"), ('\u{233}', "y"), ('\u{23c}', "c"), ('\u{247}', "e"), ('\u{249}', "j"), ('\u{24d}', "r"),
    ('\u{24f}', "y"), ('\u{1e01}', "a"), ('\u{1e03}', "b"), ('\u{1e05}', "b"), ('\u{1e07}', "b"),
    ('\u{1e09}', "c"), ('\u{1e0b}', "d"), ('\u{1e0d}', "d"), ('\u{1e0f}', "d"), ('\u{1e11}', "d"),
    ('\u{1e13}', "d"), ('\u{1e15}', "e"), ('\u{1e17}', "e"), ('\u{1e19}', "e"), ('\u{1e1b}', "e"),
    ('\u{1e1d}', "e"), ('\u{1e1f}', "f"), ('\u{1e21}', "g"), ('\u{1e23}', "h"), ('\u{1e25}', "h"),
    ('\u{1e27}', "h"), ('\u{1e29}', "h"), ('\u{1e2b}', "h"), ('\u{1e2d}', "i"), ('\u{1e2f}', "i"),
    ('\u{1e31}', "k"), ('\u{1e33}', "k"), ('\u{1e35}', "k"), ('\u{1e37}', "l"), ('\u{1e39}', "l"),
    ('\u{1e3b}', "l"), ('\u{1e3d}', "l"), ('\u{1e3f}', "m"), ('\u{1e41}', "m"), ('\u{1e43}', "m"),
    ('\u{1e45}', "n"), ('\u{1e47}', "n"), ('\u{1e49}', "n"), ('\u{1e4b}', "n"), ('\u{1e4d}', "o"),
    ('\u{1e4f}', "o"), ('\u{1e51}', "o"), ('\u{1e53}', "o"), ('\u{1e55}', "p"), ('\u{1e57}', "p"),
    ('\u{1e59}', "r"), ('\u{1e5b}', "r"), ('\u{1e5d}', "r"), ('\u{1e5f}', "r"), ('\u{1e61}', "s"),
    ('\u{1e63}', "s"), ('\u{1e65}', "s"), ('\u{1e67}', "s"), ('\u{1e69}', "s"), ('\u{1e6b}', "t"),
    ('\u{1e6d}', "t"), ('\u{1e6f}', "t"), ('\u{1e71}', "t"), ('\u{1e73}', "u"), ('\u{1e75}', "u"),
    ('\u{1e77}', "u"), ('\u{1e79}', "u"), ('\u{1e7b}', "u"), ('\u{1e7d}', "v"), ('\u{1e7f}', "v"),
    ('\u{1e81}', "w"), ('\u{1e83}', "w"), ('\u{1e85}', "w"), ('\u{1e87}', "w"), ('\u{1e89}', "w"),
    ('\u{1e8b}', "x"), ('\u{1e8d}', "x"), ('\u{1e8f}', "y"), ('\u{1e91}', "z"), ('\u{1e93}', "z"),
    ('\u{1e95}', "z"), ('\u{1e96}', "h"), ('\u{1e97}', "t"), ('\u{1e98}', "w"), ('\u{1e99}', "y"),
    ('\u{1e9a}', "a"), ('\u{1e9b}', "s"), ('\u{1e9c}', "s"), ('\u{1e9d}', "s"), ('\u{1ea1}', "a"),
    ('\u{1ea3}', "a"), ('\u{1ea5}', "a"), ('\u{1ea7}', "a"), ('\u{1ea9}', "a"), ('\u{1eab}', "a"),
    ('\u{1ead}', "a"), ('\u{1eaf}', "a"), ('\u{1eb1}', "a"), ('\u{1eb3}', "a"), ('\u{1eb5}', "a"),
    ('\u{1eb7}', "a"), ('\u{1eb9}', "e"), ('\u{1ebb}', "e"), ('\u{1ebd}', "e"), ('\u{1ebf}', "e"),
    ('\u{1ec1}', "e"), ('\u{1ec3}', "e"), ('\u{1ec5}', "e"), ('\u{1ec7}', "e"), ('\u{1ec9}', "i"),
    ('\u{1ecb}', "i"), ('\u{1ecd}', "o"), ('\u{1ecf}', "o"), ('\u{1ed1}', "o"), ('\u{1ed3}', "o"),
    ('\u{1ed5}', "o"), ('\u{1ed7}', "o"), ('\u{1ed9}', "o"), ('\u{1edb}', "o"), ('\u{1edd}', "o"),
    ('\u{1edf}', "o"), ('\u{1ee1}', "o"), ('\u{1ee3}', "o"), ('\u{1ee5}', "u"), ('\u{1ee7}', "u"),
    ('\u{1ee9}', "u"), ('\u{1eeb}', "u"), ('\u{1eed}', "u"), ('\u{1eef}', "u"), ('\u{1ef1}', "u"),
    ('\u{1ef3}', "y"), ('\u{1ef5}', "y"), ('\u{1ef7}', "y"), ('\u{1ef9}', "y"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use Ordering::{Equal, Greater, Less};

    #[test]
    fn one_range_holds_the_keys_of_every_way_to_write_a_text() {
        let (from, to) = folded_range(&folded_text("Two Öf 7"));
        let within = |text: &str| (from.as_str()..to.as_str()).contains(&natural_key(text).as_str());
        for same in ["two of 7", "TWO OF 07", "Two of 007"] {
            assert!(within(same), "{same}");
            assert_eq!(folded_part(&natural_key(same)), folded_text("Two of 7"));
        }
        for other in ["two of", "two of 7 ", "two of 7\u{1}", "two of 7\u{2}x", "two of 70", "two of 7a", "two og 7", ""] {
            assert!(!within(other), "{other:?}");
        }
        assert_eq!(folded_text(""), "");
    }

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        names.sort_by(|a, b| natural(a, b));
        names
    }

    #[test]
    fn b_labels_count_up() {
        assert_eq!(
            sorted(&["B10", "B2", "B11", "B1", "B9", "B3", "B4"]),
            ["B1", "B2", "B3", "B4", "B9", "B10", "B11"]
        );
    }

    #[test]
    fn numbers_inside_names_compare_by_value() {
        assert_eq!(natural("Track 2", "Track 10"), Less);
        assert_eq!(natural("Disc 9", "Disc 10"), Less);
        assert_eq!(natural("2 Unlimited", "10cc"), Less);
        assert_eq!(natural("Record 100", "Record 99"), Greater);
        assert_eq!(natural("Op. 2 No. 10", "Op. 2 No. 9"), Greater);
        assert_eq!(natural("Op. 10 No. 1", "Op. 2 No. 9"), Greater);
        assert_eq!(sorted(&["Track 10", "Track 1", "Track 2"]), ["Track 1", "Track 2", "Track 10"]);
    }

    #[test]
    fn leading_zeros_only_break_a_tie() {
        assert_eq!(natural("Track 07", "Track 8"), Less);
        assert_eq!(natural("B01", "B2"), Less);
        assert_eq!(natural("7", "07"), Less, "the fewer zeros first");
        assert_eq!(natural("07", "007"), Less);
        assert_eq!(natural("0", "00"), Less);
        assert_eq!(natural("00", "0"), Greater);
        // The letters after the number decide before the zeros do.
        assert_eq!(natural("a01b", "a1c"), Less);
        assert_eq!(natural("a1b", "a01b"), Less);
        assert_eq!(sorted(&["01", "1", "001", "2", "0"]), ["0", "1", "01", "001", "2"]);
    }

    #[test]
    fn case_only_breaks_a_tie() {
        assert_eq!(natural("ABC", "abc"), Less, "by their bytes, once the folded text ties");
        assert_eq!(natural("Track 2", "track 2"), Less);
        assert_eq!(sorted(&["cherry", "Banana", "apple"]), ["apple", "Banana", "cherry"]);
        assert_eq!(natural("b2", "B10"), Less);
        assert_eq!(natural("abd", "ABC"), Greater, "the text decides before the case does");
    }

    #[test]
    fn forty_digits_compare_without_overflow() {
        let forty_ones = format!("x{}", "1".repeat(40));
        let thirty_nine_nines = format!("x{}", "9".repeat(39));
        assert_eq!(natural(&forty_ones, &thirty_nine_nines), Greater);
        let higher = format!("x{}2", "1".repeat(39));
        assert_eq!(natural(&forty_ones, &higher), Less);
        let padded = format!("x{}{}", "0".repeat(40), "1".repeat(40));
        assert_eq!(natural(&forty_ones, &padded), Less, "same value, fewer zeros");
        assert_eq!(natural(&"9".repeat(400), &"9".repeat(401)), Less);
    }

    #[test]
    fn empty_strings_go_first() {
        assert_eq!(natural("", ""), Equal);
        assert_eq!(natural("", "a"), Less);
        assert_eq!(natural("0", ""), Greater);
        assert_eq!(natural("", " "), Less);
    }

    #[test]
    fn an_accent_files_with_its_letter() {
        assert_eq!(sorted(&["Zulu", "Ñandú", "Nube", "Oso", "Ángel", "Azul", "Échelle", "Edén"]), ["Ángel", "Azul", "Échelle", "Edén", "Ñandú", "Nube", "Oso", "Zulu"]);
        assert_eq!(natural("Ölander 2", "Ölander 10"), Less);
        assert_eq!(natural("Straße", "Strasse"), Greater, "ß files as ss, and the bytes break the tie");
        assert_eq!(natural("Ærøskøbing", "Aerz"), Less, "æ is ae and ø is o");
        assert_eq!(natural("Łódź", "Lodz"), Greater);
        assert_eq!(natural("Łódź", "Lodzi"), Less);
        // A decomposed accent folds as the composed one does.
        assert_eq!(natural("A\u{301}ngel", "Azul"), Less);
        assert_eq!(natural("\u{130}stanbul 3", "istanbul 4"), Less);
        // The tie between spellings of one name is always the same one.
        assert_eq!(sorted(&["ángel", "Ángel", "angel", "Angel"]), ["Angel", "angel", "Ángel", "ángel"]);
        // Digits that are not ASCII are text, and compare as text.
        assert_eq!(natural("Track \u{ff12}", "Track \u{ff11}\u{ff10}"), Greater);
        assert_eq!(natural("交響曲第9番", "交響曲第10番"), Less);
        // Letters outside the Latin alphabet keep their code point.
        assert_eq!(natural("Ωmega", "Zulu"), Greater);
    }

    #[test]
    fn spellings_of_one_name_are_one_group() {
        assert_eq!(natural_folded("Jazz", "jazz"), Equal);
        assert_eq!(natural_folded("\u{c9}lectro", "electro"), Equal);
        assert_eq!(natural_folded("Track 07", "track 7"), Equal);
        assert_eq!(natural_folded("Stra\u{df}e", "strasse"), Equal);
        assert_eq!(natural_folded("B2", "b10"), Less);
        assert_eq!(natural_folded("Jazz", "Jazz Funk"), Less);
        // It agrees with `natural` wherever it does not tie.
        let names = awkward_names();
        for a in &names {
            for b in &names {
                let folded = natural_folded(a, b);
                if folded.is_ne() {
                    assert_eq!(folded, natural(a, b), "{a:?} against {b:?}");
                }
            }
        }
    }

    #[test]
    fn numbers_sit_where_their_digits_would() {
        assert_eq!(natural("A 2", "A2"), Less, "a space before a digit");
        assert_eq!(natural("A-2", "A2"), Less);
        assert_eq!(natural("A2", "Ab"), Less, "a digit before a letter");
        assert_eq!(natural("A2", "A_"), Less);
        assert_eq!(natural("10", "9a"), Greater);
    }

    /// A collation that is not a total order corrupts an index and makes a
    /// sort's result depend on its input: every pair and triple is checked.
    #[test]
    fn it_is_a_total_order() {
        let names = [
            "", " ", "0", "00", "000", "01", "1", "001", "2", "9", "10", "010", "a", "A", "a1", "a01", "A1", "a01b", "a1b",
            "a1c", "a10", "a2", "a 2", "a-2", "b", "B10", "b2", "Track 2", "track 02", "Track 10", "Émile", "émile", "Zulu",
            "Ñandú", "x99999999999999999999999999999999999999", "x0099999999999999999999999999999999999999", "1a", "1a1",
            "1a01", "_", "z_", "z9", "Straße", "strasse", "ß", "ss", "A\u{301}", "\u{c1}", "a\u{1}", "a\u{3}b",
        ];
        for a in names {
            assert_eq!(natural(a, a), Equal, "{a:?} against itself");
            for b in names {
                assert_eq!(natural(a, b), natural(b, a).reverse(), "{a:?} and {b:?} disagree");
                assert_eq!(natural(a, b).is_eq(), a == b, "only a text equals itself: {a:?} and {b:?}");
                for c in names {
                    if natural(a, b).is_le() && natural(b, c).is_le() {
                        assert!(natural(a, c).is_le(), "{a:?} <= {b:?} <= {c:?} but not {a:?} <= {c:?}");
                    }
                }
            }
        }
    }

    /// Texts that stress the key: numbers with and without zeros, long
    /// numbers, the characters the key writes for itself, case, accents, a
    /// decomposed accent, and every three-piece string of them.
    fn awkward_names() -> Vec<String> {
        let mut names: Vec<String> = [
            "", " ", "0", "00", "000", "01", "1", "001", "2", "9", "10", "010", "a", "A", "a1", "a01", "A1", "a01b", "a1b",
            "a1c", "a10", "a2", "a 2", "a-2", "b", "B10", "b2", "Track 2", "track 02", "Track 10", "Émile", "émile", "Zulu",
            "Ñandú", "Nandu", "1a", "1a1", "1a01", "_", "z_", "z9", "123456789", "0123456789", "1234567890", "99999999",
            "100000000", "x99999999999999999999999999999999999999", "x0099999999999999999999999999999999999999",
            "\u{0}", "\u{1}", "\u{2}", "\u{3}", "\u{4}", "a\u{0}", "a\u{1}b", "Straße", "strasse", "Ærø", "A\u{301}",
            "\u{c1}", "\u{130}", "Ωmega", "交響曲第9番", "交響曲第10番",
        ]
        .iter()
        .map(|name| name.to_string())
        .collect();
        let pieces = ["", "0", "7", "07", "12", "a", "B", " ", "-", "\u{1}", "é", "~", "ß"];
        for x in pieces {
            for y in pieces {
                for z in pieces {
                    names.push(format!("{x}{y}{z}"));
                }
            }
        }
        names
    }

    #[test]
    fn the_key_s_byte_order_is_the_natural_order() {
        let names = awkward_names();
        let keys: Vec<String> = names.iter().map(|name| natural_key(name)).collect();
        for (a, key_a) in names.iter().zip(&keys) {
            for (b, key_b) in names.iter().zip(&keys) {
                assert_eq!(key_a.as_bytes().cmp(key_b.as_bytes()), natural(a, b), "{a:?} against {b:?}: keys {key_a:?} and {key_b:?}");
            }
        }
    }

    #[test]
    fn the_key_counts_up_and_files_accents_with_their_letter() {
        let mut names = vec!["10cc", "2 Unlimited", "B10", "B2", "Zulu", "Ñandú", "Ángel", "b1"];
        names.sort_by_key(|name| natural_key(name));
        assert_eq!(names, ["2 Unlimited", "10cc", "Ángel", "b1", "B2", "B10", "Ñandú", "Zulu"]);
        assert!(natural_key("Ñandú").starts_with('n'), "the first letter of a key is the one an A-Z bar files it under");
    }
}
