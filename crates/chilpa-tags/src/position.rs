//! A track's place on a record whose sides are lettered.
//!
//! Vinyl and tape rips number their tracks the way the sleeve does: side
//! and place, "A1", "B12", "D3". The track field holds that text, so a
//! reader that only takes numbers finds no number at all, and the record
//! falls back to its titles' order.

/// Where a track sits on a record with lettered sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    /// As the tag writes it, in capitals: "A1", "A-1", "AA1", "A".
    pub label: String,
    /// What it sorts by: its side times a hundred plus its place on that
    /// side. Sides count A = 1 to Z = 26 and then AA = 27, AB = 28, so a
    /// box set's "AA" comes after its "Z", and "A" alone is 100, ahead of
    /// "A1".
    pub order: u16,
}

/// Reads "A1", "B12", "a1", "A-1", "AA1" or a side alone ("A"). A total
/// after a slash, "A1/13", is not part of the place and is left out.
/// Anything else is not a side and a place: a plain number, a side of
/// more than two letters, a place past 99, or a sort number that does not
/// fit in sixteen bits.
pub fn position(text: &str) -> Option<Position> {
    let (place, total) = match text.split_once('/') {
        Some((place, total)) => (place.trim(), Some(total.trim())),
        None => (text.trim(), None),
    };
    if total.is_some_and(|total| total.is_empty() || !total.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let letters = place.bytes().take_while(u8::is_ascii_alphabetic).count();
    if !(1..=2).contains(&letters) {
        return None;
    }
    let (side, rest) = place.split_at(letters);
    let number = rest.strip_prefix('-').unwrap_or(rest);
    if rest.starts_with('-') && number.is_empty() {
        return None;
    }
    let on_side: u16 = match number {
        "" => 0,
        digits if digits.len() <= 2 && digits.bytes().all(|b| b.is_ascii_digit()) => digits.parse().ok()?,
        _ => return None,
    };
    let side = side.bytes().fold(0u16, |index, letter| index * 26 + u16::from(letter.to_ascii_uppercase() - b'A' + 1));
    let order = side.checked_mul(100)?.checked_add(on_side)?;
    Some(Position { label: place.to_ascii_uppercase(), order })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<(String, u16)> {
        position(text).map(|p| (p.label, p.order))
    }

    #[test]
    fn a_side_and_a_place_are_read_as_the_sleeve_writes_them() {
        assert_eq!(read("A1"), Some(("A1".into(), 101)));
        assert_eq!(read("B12"), Some(("B12".into(), 212)));
        assert_eq!(read("D3"), Some(("D3".into(), 403)));
        assert_eq!(read("a1"), Some(("A1".into(), 101)), "lowercase is the same place");
        assert_eq!(read("A-1"), Some(("A-1".into(), 101)), "the dash stays in the label");
        assert_eq!(read(" C2 "), Some(("C2".into(), 302)));
        assert_eq!(read("A1/13"), Some(("A1".into(), 101)), "a total is not part of the place");
        assert_eq!(read("A"), Some(("A".into(), 100)), "a side alone");
        assert_eq!(read("AA1"), Some(("AA1".into(), 2701)));
        assert_eq!(read("A01"), Some(("A01".into(), 101)));
    }

    #[test]
    fn sides_sort_before_places_and_aa_comes_after_z() {
        let order = |text: &str| position(text).unwrap().order;
        let labels = ["A", "A1", "A2", "A10", "B1", "C1", "D3", "Z9", "AA1", "AB1", "BB1"];
        let mut sorted = labels.to_vec();
        sorted.sort_by_key(|label| order(label));
        assert_eq!(sorted, labels);
    }

    #[test]
    fn a_plain_number_or_anything_else_is_not_a_place() {
        for text in ["3", "3/12", "03", "", " ", "-", "A-", "1A", "Track 3", "ABC1", "A100", "A1B", "A 1", "A.1", "N/A", "A1/", "A1/x", "Á1", "?", "A-1-2"] {
            assert_eq!(read(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_side_whose_order_does_not_fit_is_not_read() {
        assert_eq!(read("ZZ1"), None, "702 sides do not fit in sixteen bits");
        assert!(position("AZ99").is_some_and(|p| p.order == 5299));
    }
}
