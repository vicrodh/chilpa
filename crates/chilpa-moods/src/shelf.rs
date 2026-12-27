//! What an open page takes in without being made again.
//!
//! Only its gaps are filled. A mood that can be played already does not
//! change under the listener's hand, however many tracks joined it since: it
//! does the next time the page is opened.

use chilpa_sonic::MoodCard;

/// Of the moods as they are `now`, the ones `shown` had no use for yet and
/// that can be played by now.
pub fn filled(shown: &[MoodCard], now: Vec<MoodCard>) -> Vec<MoodCard> {
    let gap = |card: &MoodCard| !shown.iter().any(|before| before.key == card.key && before.enough);
    now.into_iter().filter(|card| card.enough && gap(card)).collect()
}

/// The tracks to offer more like, for a page that had none to offer.
pub fn filled_seeds(shown: &[i64], now: Vec<i64>) -> Vec<i64> {
    if shown.is_empty() { now } else { Vec::new() }
}

/// Whether a page has gaps at all: one that has none is not worth reading the
/// library again for.
pub fn has_gaps(shown: &[MoodCard], seeds: &[i64]) -> bool {
    seeds.is_empty() || shown.iter().any(|card| !card.enough)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_sonic::FEWEST;

    fn card(key: &'static str, tracks: usize) -> MoodCard {
        MoodCard { key, name: key, tracks, enough: tracks >= FEWEST, covers: Vec::new() }
    }

    #[test]
    fn a_mood_with_music_stays_as_it_was_and_an_empty_one_fills() {
        let shown = [card("relaxed", 31), card("happy", 0), card("party", 4)];
        let now = vec![card("relaxed", 60), card("happy", 22), card("party", 19)];
        assert_eq!(filled(&shown, now), [card("happy", 22)]);
        assert!(filled(&shown, vec![card("relaxed", 0), card("happy", 3)]).is_empty(), "and one that emptied stays too");
    }

    #[test]
    fn the_tracks_to_offer_more_like_come_in_once() {
        assert_eq!(filled_seeds(&[], vec![4, 5]), [4, 5]);
        assert!(filled_seeds(&[4], vec![6, 7]).is_empty());
    }

    #[test]
    fn a_full_page_has_nothing_to_wait_for() {
        assert!(!has_gaps(&[card("happy", 20)], &[1]));
        assert!(has_gaps(&[card("happy", 20)], &[]) && has_gaps(&[card("happy", 19)], &[1]));
    }
}
