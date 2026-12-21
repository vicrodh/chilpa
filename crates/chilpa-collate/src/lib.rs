//! The order a person expects a list in: a run of digits compares as the
//! number it writes, so "B2" comes before "B10", "Track 9" before
//! "Track 10" and "2 Unlimited" before "10cc".
//!
//! [`natural`] is a total order, which SQLite asks of a collation and
//! `sort_by` of a comparison. Two strings compare first by their text,
//! folded to lower case, with each run of ASCII digits taken by value; only
//! when all of that ties, by the leading zeros each number carried, so "7"
//! comes before "07" and neither is equal to the other. Everything else
//! compares by code point, as SQLite's NOCASE does: accented letters keep
//! the place they had.
//!
//! It never parses a number and never allocates: a run of forty digits
//! compares by its length and then digit by digit.

use std::cmp::Ordering;
use std::iter::Peekable;

/// The name the library registers [`natural`] under in SQLite, for
/// `ORDER BY name COLLATE NATURAL_ORDER`. Not `NATURAL`: that is a keyword
/// (`NATURAL JOIN`), and `COLLATE NATURAL` is a syntax error.
pub const SQL_NAME: &str = "NATURAL_ORDER";

/// `a` against `b`, in natural order.
pub fn natural(a: &str, b: &str) -> Ordering {
    // The same order either way: lower-casing an ASCII letter is the
    // same in both foldings, so the cheaper one is taken when it can be.
    if a.is_ascii() && b.is_ascii() {
        compare(a.bytes().map(ascii_lower), b.bytes().map(ascii_lower))
    } else {
        compare(a.chars().flat_map(char::to_lowercase), b.chars().flat_map(char::to_lowercase))
    }
}

fn ascii_lower(byte: u8) -> char {
    char::from(byte.to_ascii_lowercase())
}

fn compare<I: Iterator<Item = char>>(a: I, b: I) -> Ordering {
    let (mut a, mut b) = (a.peekable(), b.peekable());
    // The first number whose leading zeros differ, for when nothing else does.
    let mut zeros = Ordering::Equal;
    loop {
        let (x, y) = match (a.peek(), b.peek()) {
            (None, None) => return zeros,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&x), Some(&y)) => (x, y),
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let by_value = number(&mut a, &mut b, &mut zeros);
            if by_value.is_ne() {
                return by_value;
            }
        } else if x != y {
            // A number against a letter goes where its digits would: after
            // a space or a hyphen, before a letter.
            return x.cmp(&y);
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

#[cfg(test)]
mod tests {
    use super::*;
    use Ordering::{Equal, Greater, Less};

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
    fn case_does_not_order() {
        assert_eq!(natural("abc", "ABC"), Equal);
        assert_eq!(natural("Track 2", "track 2"), Equal);
        assert_eq!(sorted(&["cherry", "Banana", "apple"]), ["apple", "Banana", "cherry"]);
        assert_eq!(natural("b2", "B10"), Less);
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
    fn unicode_keeps_its_place_and_folds_its_case() {
        assert_eq!(natural("Émile", "émile"), Equal);
        assert_eq!(natural("Ölander 2", "Ölander 10"), Less);
        // Accented letters keep the place NOCASE gives them: after Z.
        assert_eq!(natural("Ñandú", "Zulu"), Greater);
        assert_eq!(natural("Échelle", "zebra"), Greater);
        // Digits that are not ASCII are text, and compare as text.
        assert_eq!(natural("Track \u{ff12}", "Track \u{ff11}\u{ff10}"), Greater);
        assert_eq!(natural("交響曲第9番", "交響曲第10番"), Less);
        assert_eq!(natural("\u{130}stanbul 3", "i\u{307}stanbul 3"), Equal);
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
            "1a01", "_", "z_", "z9",
        ];
        for a in names {
            assert_eq!(natural(a, a), Equal, "{a:?} against itself");
            for b in names {
                assert_eq!(natural(a, b), natural(b, a).reverse(), "{a:?} and {b:?} disagree");
                for c in names {
                    if natural(a, b).is_le() && natural(b, c).is_le() {
                        assert!(natural(a, c).is_le(), "{a:?} <= {b:?} <= {c:?} but not {a:?} <= {c:?}");
                    }
                    if natural(a, b).is_eq() && natural(b, c).is_eq() {
                        assert_eq!(natural(a, c), Equal, "{a:?} = {b:?} = {c:?}");
                    }
                }
            }
        }
    }
}
